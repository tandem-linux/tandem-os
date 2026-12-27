#pragma once
#include <QObject>
#include <QSocketNotifier>
#include <QTimer>
#include <charconv>
#include <cstddef>
#include <fcntl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

// One channel per disposable task owned by a private launcher. No socket names,
// compositor IPC, title strings, PID selection or access from the Agent.
class NativeTask final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool running READ running NOTIFY changed)
    Q_PROPERTY(bool minimized READ minimized NOTIFY changed)
    Q_PROPERTY(bool maximized READ maximized NOTIFY changed)
    Q_PROPERTY(bool pending READ pending NOTIFY changed)
public:
    enum class Role { Desktop, Viewer };
    explicit NativeTask(Role role): role_(role) {}
    ~NativeTask() override { if (fd_>=0) ::close(fd_); }
    bool attach() {
        auto bytes=qgetenv("TANDEM_NATIVE_TASK_FD");
        qunsetenv("TANDEM_NATIVE_TASK_FD");
        return attach(bytes);
    }
    bool attach(const QByteArray &bytes, const NativeTask *other=nullptr) {
        if (fd_>=0 || qgetenv("TANDEM_PRIVATE_LAB")!="1") return false;
        const char *end=bytes.constData()+bytes.size();
        int fd=-1;
        auto parsed=std::from_chars(bytes.constData(),end,fd);
        if (parsed.ec!=std::errc{} || parsed.ptr!=end || fd<3) return false;
        struct stat info{};
        if (fstat(fd,&info) || !S_ISSOCK(info.st_mode) ||
                (other && other->socketId_==info.st_ino)) return false;
        sockaddr_un peer{};
        socklen_t n=sizeof peer;
        if (::getpeername(fd,reinterpret_cast<sockaddr*>(&peer),&n)
            || peer.sun_family!=AF_UNIX || n!=offsetof(sockaddr_un,sun_path)) return false;
        int type=0;
        n=sizeof type;
        if (getsockopt(fd,SOL_SOCKET,SO_TYPE,&type,&n) || type!=SOCK_SEQPACKET) return false;
        ucred cred{};
        n=sizeof cred;
        if (getsockopt(fd,SOL_SOCKET,SO_PEERCRED,&cred,&n) || cred.uid!=geteuid()
            || cred.pid<=0 || cred.pid!=getppid() || fcntl(fd,F_SETFD,FD_CLOEXEC)) return false;
        fd_=fd;
        socketId_=info.st_ino;
        deadline_.setSingleShot(true);
        connect(&deadline_,&QTimer::timeout,this,&NativeTask::detach);
        reader_=new QSocketNotifier(fd,QSocketNotifier::Read,this);
        connect(reader_,&QSocketNotifier::activated,this,[this]{
            char s=0;
            if (::recv(fd_,&s,1,MSG_TRUNC|MSG_DONTWAIT)!=1) {detach();return;}
            if (role_==Role::Desktop && (s=='+' || s=='!') && answered_<asked_) {
                emit focusResult(++answered_,s=='+');
                return;
            }
            if (s!='N' && s!='Z' && s!='M') {
                detach();
                return;
            }
            state_=s;
            deadline_.stop();
            waiting_=false;
            emit changed();
        });
        return true;
    }
    // A private menu can ask only whether its own desktop still owns
    // focus. Replies never settle a pending window action or reach QML.
    quint64 checkDesktopFocus() {
        if (role_!=Role::Desktop || !running() || asked_-answered_>=8) return 0;
        const char request='?';
        if (::send(fd_,&request,1,MSG_DONTWAIT|MSG_NOSIGNAL)!=1) {detach();return 0;}
        return ++asked_;
    }
    bool running() const {return state_!=0;}
    bool minimized() const {return state_=='M';}
    bool maximized() const {return state_=='Z';}
    bool pending() const {return waiting_;}
    Q_INVOKABLE void restore() { if (role_==Role::Desktop && minimized()) send('R'); }
    Q_INVOKABLE void activate() { if (role_==Role::Desktop) send(minimized() ? 'R' : 'F'); }
    Q_INVOKABLE void minimize() { if (role_==Role::Viewer && !minimized()) send('M'); }
    Q_INVOKABLE void zoom() { if (role_==Role::Viewer && !minimized()) send('Z'); }
signals:
    void changed();
    void channelLost();
    void focusResult(quint64 ticket, bool desktopFocused);
private:
    void detach() {
        if(fd_<0) return;
        deadline_.stop();
        reader_->setEnabled(false);
        ::close(fd_);
        fd_=-1;
        state_=0;
        waiting_=false;
        emit changed();
        emit channelLost();
    }
    void send(char op) {
        if (!running() || waiting_) return;
        if (::send(fd_,&op,1,MSG_DONTWAIT|MSG_NOSIGNAL)!=1) {detach();return;}
        waiting_=true;
        deadline_.start(2800);
        emit changed();
    }
    const Role role_;
    QTimer deadline_;
    QSocketNotifier *reader_=nullptr;
    quint64 asked_=0, answered_=0;
    int fd_=-1;
    ino_t socketId_=0;
    char state_=0;
    bool waiting_=false;
};
