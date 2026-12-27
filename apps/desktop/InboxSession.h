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
    int expectedCount = 0;

    static bool validOperation(const QString &op) {
        const QUuid uuid(op);
        return !uuid.isNull() && uuid.toString(QUuid::WithoutBraces) == op;
    }
    void failed() {
        stop();
        emit result("error", 0);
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
        static const QRegularExpression appId("^[A-Za-z][A-Za-z0-9]*(?:\\.[A-Za-z][A-Za-z0-9]*){2,}$");
        static const QRegularExpression digest("^[0-9a-f]{64}$");
        QMap<QString,QString> checked;
        QVariantList apps;
        for (const auto &row : rows) {
            const auto app = row.toObject();
            const auto key = app.value("id").toString();
            const auto name = app.value("name").toString();
            const auto pin = app.value("binding").toString();
            if (app.size() != 3 || key.size() > 80 || !appId.match(key).hasMatch() ||
                name.trimmed().isEmpty() || name.size() > 48 || checked.contains(key) ||
                !digest.match(pin).hasMatch()) return failed();
            checked.insert(key, pin);
            // This fingerprint is a public package identity, never a grant.
            // A resumed proposal must match a fresh catalog before a status call.
            apps.append(QVariantMap{{"id",key},{"name",name},{"binding",pin}});
        }
        bindings = checked;
        stop();
        emit discovered(apps);
    }
    void receive() {
        if (!child) return;
        auto *p = child;
        while (child == p && p->canReadLine()) {
            const int limit = waiting == "discover" ? 8192 : 1024;
            const auto line = p->readLine(limit+1);
            if (waiting.isEmpty() || line.size() > limit || !line.endsWith('\n')) return failed();
            const auto msg = QJsonDocument::fromJson(line).object();
            if (waiting == "discover") return catalog(msg);
            const auto state = msg.value("status").toString();
            const int count = msg.value("count").toInt(-1);
            if (msg.size() != (target.isEmpty() ? 3 : 4) || msg.value("op_id") != id ||
                msg.value("target").toString() != target || count < 0 || count > 150)
                return failed();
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
            waiting.clear();
            if (permitted.isEmpty()) stop();
            else timer.start(120000);
            emit result(state, count);
        }
        if (child == p && p->bytesAvailable() > (waiting == "discover" ? 8192 : 1024)) failed();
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
        timer.stop();
        id.clear(); waiting.clear(); permitted.clear(); target.clear();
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
        startRequest({{"op_id",id},{"title",title},{"items",QJsonArray::fromStringList(items)}});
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
    void result(QString status, int count);
};
