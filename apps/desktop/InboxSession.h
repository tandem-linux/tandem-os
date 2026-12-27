#pragma once
#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMap>
#include <QProcess>
#include <QRegularExpression>
#include <QSet>
#include <QTimer>
#include <QUuid>
#include <QVariantList>

// The desktop starts a fixed local host, never a command supplied by an app.
// Its pipe is separate from the task broker and from the window MCP grant.
class InboxSession final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    const QString base = QCoreApplication::applicationDirPath();
    const bool persistent;
    QProcess *child = nullptr;
    QTimer timer;
    QString id, waiting, permitted, target;
    QMap<QString,QString> bindings;
    QSet<QString> readable;
    QString copyOp, copyApp;
    int expectedCount = 0;
    QVariantMap inspecting;
    quint64 session = 0;

    static bool validOperation(const QString &op) {
        const QUuid uuid(op);
        return !uuid.isNull() && uuid.toString(QUuid::WithoutBraces) == op;
    }
    static bool validApp(const QJsonObject &app) {
        static const QRegularExpression appId("^[A-Za-z][A-Za-z0-9]*(?:\\.[A-Za-z][A-Za-z0-9]*){2,}\\z");
        static const QRegularExpression digest("^[0-9a-f]{64}\\z");
        const auto key = app.value("id").toString(), name = app.value("name").toString();
        return app.size() == 3 && key.size() <= 80 && appId.match(key).hasMatch() &&
            validLine(name, 24) && digest.match(app.value("binding").toString()).hasMatch();
    }
    void failed() {
        const bool history = waiting == "status";
        const auto op = id;
        const auto app = inspecting;
        stop();
        if (history) emit statusReady(op, app, "error", 0);
        else emit result("error", 0);
    }
    void send(QJsonObject message) {
        timer.start(18000);
        if (!target.isEmpty()) {
            message.insert("target", target);
            message.insert("binding", bindings.value(target));
        }
        const auto bytes = QJsonDocument(message).toJson(QJsonDocument::Compact) + '\n';
        if (bytes.size() > 98304 || child->write(bytes) != bytes.size()) failed();
    }
    void catalog(const QJsonObject &msg) {
        if (msg.size() != 1 || !msg.value("apps").isArray()) return failed();
        const auto rows = msg.value("apps").toArray();
        if (rows.size() > 8) return failed();
        QMap<QString,QString> checked;
        QSet<QString> allowRead;
        QVariantList apps;
        for (const auto &row : rows) {
            auto app = row.toObject();
            const auto key = app.value("id").toString();
            const auto name = app.value("name").toString();
            const auto pin = app.value("binding").toString();
            const bool canRead = app.value("read_copy") == QJsonValue(true);
            if (canRead) app.remove("read_copy");
            if (!validApp(app) || checked.contains(key)) return failed();
            checked.insert(key, pin);
            // This fingerprint is a public package identity, never a grant.
            // A resumed proposal must match a fresh catalog before a status call.
            QVariantMap item{{"id",key},{"name",name},{"binding",pin}};
            if (canRead) {
                if (key.startsWith("org.tandem.") || key == "org.example.Inbox") return failed();
                allowRead.insert(key);
                item.insert("read_copy",true);
            }
            apps.append(item);
        }
        bindings = checked;
        readable = allowRead;
        stop();
        emit discovered(apps);
    }
    static bool validLine(const QString &s, int limit) {
        static const QRegularExpression controls(
            "[\\x{0000}-\\x{001f}\\x{007f}-\\x{009f}\\x{2028}-\\x{202e}\\x{2066}-\\x{2069}]");
        return !s.trimmed().isEmpty() && s.toUcs4().size() <= limit &&
               s == QString::fromUtf8(s.toUtf8()) && !controls.match(s).hasMatch();
    }
    void receiveCopy(const QJsonObject &msg) {
        const auto title = msg.value("title").toString();
        const auto rows = msg.value("items").toArray();
        if (msg.size() != 6 || msg.value("status") != "copy" ||
            msg.value("target") != target || msg.value("op_id") != id ||
            !validLine(title,72) || rows.isEmpty() || rows.size() > 150 ||
            rows.size() != msg.value("count").toInt(-1)) return failed();
        QStringList items;
        for (const auto &row : rows) {
            if (!validLine(row.toString(),90)) return failed();
            items.append(row.toString());
        }
        const auto op = id, app = target, pin = bindings.value(target);
        stop();
        copyOp = op;
        copyApp = app;
        emit copyReady(op,app,pin,title,items);
    }
    int replyLimit() const {
        return waiting == "copy" ? 98304 : waiting == "discover" ? 8192 : 1024;
    }
    void receive() {
        if (!child) return;
        auto *p = child;
        while (child == p && p->canReadLine()) {
            const int limit = replyLimit();
            const auto line = p->readLine(limit+1);
            if (waiting.isEmpty() || line.size() > limit || !line.endsWith('\n')) return failed();
            const auto msg = QJsonDocument::fromJson(line).object();
            if (waiting == "discover") return catalog(msg);
            if (waiting == "copy") return receiveCopy(msg);
            const auto state = msg.value("status").toString();
            const int count = msg.value("count").toInt(-1);
            const auto appInfo = msg.value("app").toObject();
            const bool exists = state == "created" || state == "changed" || state == "undone";
            if (msg.value("op_id") != id || count < 0 || count > 150) return failed();
            if (waiting == "status") {
                if (msg.size() != 4 || appInfo != QJsonObject::fromVariantMap(inspecting) ||
                    !(exists ? count > 0 : state == "missing" && count == 0)) return failed();
                const auto op = id;
                const auto checked = inspecting;
                stop();
                emit statusReady(op, checked, state, count);
                return;
            }
            if (msg.size() != (target.isEmpty() ? 3 : 4) + int(exists) ||
                msg.value("target").toString() != target) return failed();
            if (exists && (!validApp(appInfo) ||
                appInfo.value("id") != (target.isEmpty() ? QStringLiteral("org.example.Inbox") : target) ||
                (!target.isEmpty() && appInfo.value("binding") != bindings.value(target)))) return failed();
            if (state == "draft" && waiting == "check" && count > 0 && count == expectedCount)
                permitted = "create";
            else if (state == "created" && count > 0 &&
                     (waiting == "check" || (waiting == "create" && count == expectedCount)))
                permitted = "undo";
            else if ((state == "changed" || state == "undone") && count > 0)
                permitted.clear();
            else if (state == "empty" && waiting == "check" && expectedCount == 0 && count == 0)
                permitted.clear();
            else return failed();
            const auto op = id, app = target;
            waiting.clear();
            if (permitted.isEmpty()) stop();
            else timer.start(120000);
            if ((state == "created" || state == "changed") && readable.contains(app)) {
                copyOp = op;
                copyApp = app;
            } else {
                copyOp.clear();
                copyApp.clear();
            }
            if (exists) {
                const auto current = session;
                emit verifiedDelivery(op, appInfo.toVariantMap(), state, count);
                if (session != current) return; // QML may have closed or switched targets.
            }
            emit result(state, count);
        }
        if (child == p && p->bytesAvailable() > replyLimit()) failed();
    }
    void startRequest(const QJsonObject &message) {
        auto *p = child = new QProcess(this);
        QProcessEnvironment env;
        env.insert("LANG","C.UTF-8");
        env.insert("PATH","/usr/bin:/bin");
        for (auto name : {"HOME","XDG_DATA_HOME"})
            if (qEnvironmentVariableIsSet(name)) env.insert(name,qEnvironmentVariable(name));
        p->setProcessEnvironment(env);
        p->setWorkingDirectory("/");
        p->setStandardErrorFile(QProcess::nullDevice());
        connect(p,&QProcess::readyReadStandardOutput,this,[this,p]{ if (child == p) receive(); });
        connect(p,&QProcess::errorOccurred,this,[this,p](QProcess::ProcessError){
            if (child == p) failed();
        });
        connect(p,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,[this,p]{
            if (child == p) receive();
            if (child == p) failed();
        });
        p->start("/usr/bin/python3", {"-IB", base+"/tools/inbox_host.py"});
        if (child == p) send(message);
    }
public:
    explicit InboxSession(bool enabled) : persistent(enabled) {
        timer.setSingleShot(true);
        connect(&timer, &QTimer::timeout, this, &InboxSession::failed);
    }
    ~InboxSession() override {
        stop();
        for (auto *p : findChildren<QProcess *>(QString(), Qt::FindDirectChildrenOnly)) {
            if (p->state() != QProcess::NotRunning && !p->waitForFinished(2200)) {
                p->kill();
                p->waitForFinished(500);
            }
        }
    }
    bool available() const {
        return persistent && QFileInfo("/usr/bin/python3").isExecutable()
            && QFileInfo(base+"/aci-manager").isExecutable()
            && QFileInfo(base+"/tools/inbox_host.py").isFile()
            && (QFileInfo(base+"/sdk/python/inbox.py").isFile() ||
                QFileInfo(base+"/../../services/aci/sdk/python/inbox.py").isFile());
    }
    Q_INVOKABLE void stop() {
        ++session;
        timer.stop();
        inspecting.clear();
        id.clear(); waiting.clear(); permitted.clear(); target.clear();
        copyOp.clear(); copyApp.clear();
        if (!child) return;
        auto *p = child;
        child = nullptr;
        p->disconnect(this);
        p->closeWriteChannel();
        if (p->state() == QProcess::NotRunning) p->deleteLater();
        else {
            connect(p, qOverload<int,QProcess::ExitStatus>(&QProcess::finished), p, &QObject::deleteLater);
            QTimer::singleShot(2200, p, [p]{
                if (p->state() != QProcess::NotRunning) p->kill();
            });
        }
    }
    Q_INVOKABLE QString markdownPath(const QString &op, bool archived) const {
        if (!validOperation(op)) return {};
        return QDir::home().filePath("Documents/Tandem/" +
            (archived ? QStringLiteral("archive/") : QString()) + op + ".md");
    }
    Q_INVOKABLE void discoverApps() {
        stop();
        bindings.clear();
        readable.clear();
        if (!available()) return failed();
        waiting = "discover";
        startRequest({{"discover",true}});
    }
    Q_INVOKABLE void check(const QString &op, const QString &title, const QStringList &items) {
        checkTarget(op, title, items, "org.example.Inbox");
    }
    Q_INVOKABLE void checkTarget(const QString &op, const QString &title, const QStringList &items,
                                 const QString &targetId) {
        stop();
        if (!available() || !validOperation(op) ||
            title.isEmpty() || title.size() > 72 || items.size() > 150) return failed();
        for (const auto &s : items) if (s.isEmpty() || s.size() > 90) return failed();
        if (bindings.contains(targetId)) target = targetId;
        else if (targetId != "org.example.Inbox") return failed();
        id = op;
        waiting = "check";
        expectedCount = items.size();
        startRequest({{"op_id",id},{"title",title},{"items",QJsonArray::fromStringList(items)},
                      {"delivery_info",true}});
    }
    // A history row is a public identity, never a catalog grant. Resolve
    // exactly that package in a fresh one-shot host, even after a restart.
    Q_INVOKABLE void statusOnly(const QString &op, const QVariantMap &app) {
        stop();
        bindings.clear();
        readable.clear();
        waiting = "status";
        id = op;
        inspecting = app;
        const auto identity = QJsonObject::fromVariantMap(app);
        if (!available() || !validOperation(op) || !validApp(identity)) return failed();
        startRequest({{"status_only",true},{"op_id",op},{"target",identity.value("id")},
                      {"name",identity.value("name")},{"binding",identity.value("binding")}});
    }
    Q_INVOKABLE void readCopy(const QString &op, const QString &targetId, const QString &binding) {
        if (!available() || !validOperation(op) || !waiting.isEmpty() ||
            op != copyOp || targetId != copyApp || !readable.contains(targetId) ||
            bindings.value(targetId) != binding) return failed();
        // Close any open archive approval before requesting the read-only session.
        stop();
        id = op;
        target = targetId;
        waiting = "copy";
        startRequest({{"op_id",op},{"read_copy",true}});
    }
    Q_INVOKABLE void confirm(const QString &op, const QString &action) {
        if (!child || op != id || permitted.isEmpty() || permitted != action || !timer.isActive())
            return failed();
        waiting = permitted;
        permitted.clear();
        send({{"confirm",action},{"op_id",op}});
    }
signals:
    void discovered(QVariantList apps);
    void copyReady(QString op, QString targetId, QString binding, QString title, QStringList items);
    void verifiedDelivery(QString op, QVariantMap app, QString status, int count);
    void statusReady(QString op, QVariantMap app, QString status, int count);
    void result(QString status, int count);
};
