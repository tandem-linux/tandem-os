// Linux systemd --user socket activation. Local desktop peers run as the
// same account. This is NOT an authorization interface for untrusted agents.
#include "FileIndex.h"
#include <QtCore>
#include <QLocalServer>
#include <QLocalSocket>
#include <fcntl.h>
#include <signal.h>
#include <sys/eventfd.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>
#include <utility>

namespace {
constexpr int listener = 3;
constexpr int maxClients = 12, maxRequest = 65536, maxFrame = 1024 * 1024;
volatile sig_atomic_t stopFd = -1;

void requestStop(int) {
    const int saved = errno;
    const uint64_t one = 1;
    // A second signal can interrupt the write. A full nonblocking eventfd
    // already contains a wakeup, so only retry an interrupted call.
    while (::write(stopFd, &one, sizeof(one)) < 0 && errno == EINTR) {}
    errno = saved;
}

bool activated() {
    if (qgetenv("LISTEN_PID") != QByteArray::number(getpid()) || qgetenv("LISTEN_FDS") != "1")
        return false;
    qunsetenv("LISTEN_PID");
    qunsetenv("LISTEN_FDS");
    qunsetenv("LISTEN_FDNAMES");
    sockaddr_un addr{};
    socklen_t size = sizeof(addr);
    if (getsockname(listener, reinterpret_cast<sockaddr*>(&addr), &size) ||
        addr.sun_family != AF_UNIX || addr.sun_path[0] != '/' ||
        !memchr(addr.sun_path, 0, sizeof(addr.sun_path))) return false;
    struct stat st{};
    if (lstat(addr.sun_path, &st) || !S_ISSOCK(st.st_mode) ||
        st.st_uid != geteuid() || (st.st_mode & 0777) != 0600) return false;
    int type = 0, listening = 0;
    size = sizeof(int);
    const int flags = fcntl(listener,F_GETFL);
    return !getsockopt(listener,SOL_SOCKET,SO_TYPE,&type,&size) && type == SOCK_STREAM &&
           !getsockopt(listener,SOL_SOCKET,SO_ACCEPTCONN,&listening,&size) && listening &&
           flags >= 0 && !fcntl(listener,F_SETFD,FD_CLOEXEC) &&
           !fcntl(listener,F_SETFL,flags | O_NONBLOCK);
}

bool stringField(const QJsonObject &obj, const QString &key, int limit) {
    const auto v = obj.value(key);
    return v.isString() && v.toString().size() <= limit && !v.toString().contains(QChar::Null);
}
bool pathField(const QJsonObject &obj, const QString &key) {
    if (!stringField(obj,key,4096)) return false;
    const auto path = obj[key].toString();
    return path.isEmpty() || (path.startsWith('/') && QDir::cleanPath(path) == path);
}
struct Client {
    QTimer *partial = nullptr;
    bool ready = false;
    int budget = 128;
    QElapsedTimer window;
};
struct Request {
    QPointer<QLocalSocket> socket;
    QString tag,revision;
};

class Daemon final : public QLocalServer {
    FileIndex &index;
    QSocketNotifier incoming{listener,QSocketNotifier::Read};
    QHash<QLocalSocket*,Client> clients;
    QHash<QString,Request> pending;
    quint64 serial = 0;
    QString current;

    QJsonObject state() const {
        return {{"op","state"},{"version",FileIndex::protocolVersion},{"revision",index.revision()},
                {"root",index.root()},{"grantId",index.grantId()},{"status",index.status()},
                {"referenceSearch",true},{"reviewSearch",true},
                {"modelStatus",index.modelStatus()},{"busy",index.busy()},
                {"paused",index.paused()},{"lowBattery",index.lowBattery()},
                {"ocr",index.ocr()},{"ocrAvailable",index.ocrAvailable()},{"count",index.count()}};
    }
    void send(QLocalSocket *s, QJsonObject obj) {
        if (!s || !clients.contains(s)) return;
        QByteArray line = QJsonDocument(obj).toJson(QJsonDocument::Compact) + '\n';
        if (line.size()>maxFrame && obj.value("op")=="results") {
            obj["entries"] = QJsonArray();
            obj["error"] = "结果过大，请缩小范围";
            line = QJsonDocument(obj).toJson(QJsonDocument::Compact) + '\n';
        }
        if (line.size()>maxFrame || s->bytesToWrite()+line.size()>2*maxFrame ||
            s->write(line)!=line.size()) s->abort();
    }
    void broadcast(const QJsonObject &obj) {
        for (auto *s : clients.keys()) if (clients.value(s).ready) send(s,obj);
    }
    void reply(const Request &r, const QVariantList &entries, const QString &error) {
        const bool stale=r.revision!=index.revision();
        send(r.socket,{{"op","results"},{"tag",r.tag},{"revision",r.revision},
                       {"entries",stale?QJsonArray():QJsonArray::fromVariantList(entries)},
                       {"error",stale?QStringLiteral("索引设置已更新，请重试"):error}});
    }
    void invalidate() {
        // The index silently drops queries submitted against an old generation.
        const auto old = std::exchange(pending,{});
        for (const auto &r : old) reply(r,{},"索引设置已更新，请重试");
    }
    bool dispatch(QLocalSocket *s, const QJsonObject &obj) {
        auto &peer = clients[s];
        if (peer.window.elapsed()>=1000) { peer.window.restart(); peer.budget=128; }
        if (--peer.budget < 0) return false;
        const auto op = obj.value("op").toString();
        if (!peer.ready) {
            if (op!="hello" || obj.size()!=4 || obj["version"].toInt(-1)!=FileIndex::protocolVersion ||
                !pathField(obj,"store") || !pathField(obj,"config") ||
                obj["store"]!=QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation) ||
                obj["config"]!=QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation))
                return false;
            peer.ready=true;
            send(s,state());
            return true;
        }
        if(!stringField(obj,"revision",36)||obj["revision"].toString().size()!=36)return false;
        const auto revision=obj["revision"].toString();
        const bool stale=revision!=index.revision();
        if (op=="search") {
            const bool versioned=obj.contains("imageVersion");
            const bool review=obj["review"].toBool();
            if (obj.size()!=(versioned?7:6)+int(review) || !stringField(obj,"tag",256) || obj["tag"].toString().isEmpty() ||
                (versioned&&(!stringField(obj,"imageVersion",128)||obj["imageVersion"].toString().isEmpty()||
                             obj["image"].toString().isEmpty())) ||
                !stringField(obj,"query",4096) || !pathField(obj,"scope") || !pathField(obj,"image"))
                return false;
            Request request{s,obj["tag"].toString(),revision};
            if(stale){reply(request,{},{});return true;}
            int outstanding=0;
            for (const auto &r : std::as_const(pending)) if (r.socket==s) ++outstanding;
            if (outstanding>=12 || pending.size()>=48) {
                reply(request,{},"搜索请求过多，请稍后再试");
            } else {
                const QString key=QString::number(++serial);
                pending.insert(key,request);
                index.search(key,obj["query"].toString(),obj["scope"].toString(),obj["image"].toString(),
                             obj["imageVersion"].toString(),review);
            }
        } else if (op=="apply" || op=="options") {
            const bool selected=op=="apply";
            const auto path=obj["path"].toString();
            const bool choosing=selected&&!path.isEmpty();
            if (obj.size()!=((choosing||!selected)?6:5) || !pathField(obj,"path") ||
                !obj["ocr"].isBool() || obj["id"].toInt(-1)<0 ||
                (choosing&&!stringField(obj,"selection",128))||
                (!selected&&!stringField(obj,"grantId",36)))return false;
            const auto replyApply=[this,client=QPointer<QLocalSocket>(s),id=obj["id"],revision](bool ok){
                send(client,{{"op","applied"},{"id",id},{"ok",ok},{"basis",revision},
                             {"revision",index.revision()}});
            };
            if(stale||(!selected&&obj["grantId"]!=index.grantId())||
               (choosing&&obj["selection"].toString().isEmpty())){
                replyApply(false);
                return true;
            }
            // Bind the identity captured when the folder was chosen. This
            // also covers a rename between the UI gesture and dispatch.
            index.applySettings(path,obj["ocr"].toBool(),replyApply,selected,obj["selection"].toString());
        } else if (op=="pause") {
            if (obj.size()!=3 || !obj["value"].isBool()) return false;
            const bool value=obj["value"].toBool();
            if(stale){auto now=state();now["stale"]=true;send(s,now);}
            else if(value==index.paused())send(s,state());
            else index.setPaused(value);
        } else if (op=="refresh" && obj.size()==2) {
            if(stale){auto now=state();now["stale"]=true;send(s,now);}
            else if(index.root().isEmpty())send(s,state());
            else index.refresh();
        } else return false;
        return true;
    }
    void read(QLocalSocket *s) {
        while (clients.contains(s) && s->canReadLine()) {
            const auto line=s->readLine(maxRequest+1);
            if (!line.endsWith('\n') || line.size()>maxRequest ||
                !dispatch(s,QJsonDocument::fromJson(line).object())) {
                s->abort();
                return;
            }
        }
        if (!clients.contains(s)) return;
        if (s->bytesAvailable()>=maxRequest) {s->abort();return;}
        auto &peer=clients[s];
        if (!s->bytesAvailable() && peer.ready) peer.partial->stop();
        else if (!peer.partial->isActive()) peer.partial->start();
    }
    void acceptClient() {
        const int fd=accept4(listener,nullptr,nullptr,SOCK_NONBLOCK|SOCK_CLOEXEC);
        if (fd<0) {
            if (errno!=EAGAIN && errno!=EINTR) {
                incoming.setEnabled(false);
                QTimer::singleShot(500,this,[this]{incoming.setEnabled(true);});
            }
            return;
        }
        ucred creds{};
        socklen_t len=sizeof(creds);
        if (clients.size()>=maxClients || getsockopt(fd,SOL_SOCKET,SO_PEERCRED,&creds,&len) ||
            len!=sizeof(creds) || creds.uid!=geteuid()) {::close(fd);return;}
        // Qt 5's listen(fd) unlinks fullServerName on close, including inherited
        // sockets. Only hand accepted connections to Qt. systemd owns the path.
        incomingConnection(fd);
    }
    void incomingConnection(quintptr fd) override {
        // The default pending-connection queue assumes listen() created an
        // internal notifier. Adopt the client without touching that queue.
        auto *s=new QLocalSocket(this);
        if (!s->setSocketDescriptor(fd)) { delete s; ::close(int(fd)); return; }
        s->setReadBufferSize(maxRequest+1);
        auto &peer=clients[s];
        peer.window.start();
        peer.partial=new QTimer(s);
        peer.partial->setSingleShot(true);
        connect(peer.partial,&QTimer::timeout,s,&QLocalSocket::abort);
        peer.partial->start(10000);
        connect(s,&QLocalSocket::disconnected,this,[this,s]{
            clients.remove(s);
            // Keep outstanding work in the global count until the worker
            // replies. A reconnect must not bypass the queue bound.
            s->deleteLater();
        });
        connect(s,&QLocalSocket::readyRead,this,[this,s]{read(s);});
    }
public:
    explicit Daemon(FileIndex &engine):index(engine),current(index.revision()) {
        connect(&incoming,&QSocketNotifier::activated,this,[this]{acceptClient();});
        connect(&index,&FileIndex::changed,this,[this]{
            const bool changed=current!=index.revision();
            current=index.revision();
            broadcast(state());
            if(changed)invalidate();
        });
        connect(&index,&FileIndex::refreshed,this,[this]{broadcast({{"op","refreshed"},{"revision",index.revision()}});});
        connect(&index,&FileIndex::results,this,[this](QString key,QVariantList entries,QString err){
            if (pending.contains(key)) reply(pending.take(key),entries,err);
        });
    }
    ~Daemon() override {
        incoming.setEnabled(false);
        for (auto *s : clients.keys()) { s->disconnect(this); s->abort(); }
    }
};
}

int main(int argc,char **argv) {
    umask(0077);
    if (argc!=1 || !activated()) return 64;
    QCoreApplication app(argc,argv);
    stopFd=eventfd(0,EFD_CLOEXEC|EFD_NONBLOCK);
    struct sigaction action{};
    action.sa_handler=requestStop;
    sigemptyset(&action.sa_mask);
    if (stopFd<0 || sigaction(SIGTERM,&action,nullptr) || sigaction(SIGINT,&action,nullptr)) return 70;
    QSocketNotifier stop(stopFd,QSocketNotifier::Read);
    QObject::connect(&stop,&QSocketNotifier::activated,&app,&QCoreApplication::quit);
    int rc=0;
    {
        FileIndex index;
        if (!index.ownsStore()) return 73;
        Daemon server(index);
        rc=app.exec();
    }
    stop.setEnabled(false);
    ::close(stopFd);
    ::close(listener);
    return rc;
}
