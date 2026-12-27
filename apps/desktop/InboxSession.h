#pragma once
#include <QCoreApplication>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QTimer>
#include <QUuid>

// The desktop starts a fixed local host, never a command supplied by an app.
// Its pipe is separate from the task broker and from the window MCP grant.
class InboxSession final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    const QString base = QCoreApplication::applicationDirPath();
    const bool persistent;
    QProcess *child = nullptr;
    QTimer timer;
    QString id, waiting, permitted;
    int expectedCount = 0;

    void failed() {
        stop();
        emit result("error", 0);
    }
    void send(const QJsonObject &message) {
        timer.start(18000);
        const auto bytes = QJsonDocument(message).toJson(QJsonDocument::Compact) + '\n';
        if (bytes.size() > 98304 || child->write(bytes) != bytes.size()) failed();
    }
    void receive() {
        if (!child) return;
        while (child && child->canReadLine()) {
            const auto line = child->readLine(1025);
            if (waiting.isEmpty() || line.size() > 1024 || !line.endsWith('\n')) return failed();
            const auto msg = QJsonDocument::fromJson(line).object();
            const auto state = msg.value("status").toString();
            const int count = msg.value("count").toInt(-1);
            if (msg.size() != 3 || msg.value("op_id") != id || count < 0 || count > 150)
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
        if (child && child->bytesAvailable() > 1024) failed();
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
        id.clear(); waiting.clear(); permitted.clear();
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
    Q_INVOKABLE void check(const QString &op, const QString &title, const QStringList &items) {
        stop();
        if (!available() || QUuid(op).isNull() || QUuid(op).toString(QUuid::WithoutBraces) != op ||
            title.isEmpty() || title.size() > 72 || items.size() > 150) return failed();
        for (const auto &s : items) if (s.isEmpty() || s.size() > 90) return failed();
        child = new QProcess(this);
        QProcessEnvironment env;
        env.insert("LANG","C.UTF-8");
        env.insert("PATH","/usr/bin:/bin");
        for (auto name : {"HOME","XDG_DATA_HOME"})
            if (qEnvironmentVariableIsSet(name)) env.insert(name,qEnvironmentVariable(name));
        child->setProcessEnvironment(env);
        child->setWorkingDirectory("/");
        child->setStandardErrorFile(QProcess::nullDevice());
        connect(child,&QProcess::readyReadStandardOutput,this,&InboxSession::receive);
        connect(child,&QProcess::errorOccurred,this,[this](QProcess::ProcessError){failed();});
        connect(child,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,[this]{
            receive();
            if (child) failed();
        });
        id = op;
        waiting = "check";
        expectedCount = items.size();
        child->start("/usr/bin/python3", {"-IB", base+"/tools/inbox_host.py"});
        send({{"op_id",id},{"title",title},{"items",QJsonArray::fromStringList(items)}});
    }
    Q_INVOKABLE void confirm(const QString &op, const QString &action) {
        if (!child || op != id || permitted.isEmpty() || permitted != action || !timer.isActive())
            return failed();
        waiting = permitted;
        permitted.clear();
        send({{"confirm",action},{"op_id",op}});
    }
signals:
    void result(QString status, int count);
};
