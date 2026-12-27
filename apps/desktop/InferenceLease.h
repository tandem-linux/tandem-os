#pragma once

#include <QString>
#include <fcntl.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>
#include <cerrno>

// One CPU inference at a time per login runtime. Each attempt opens its own
// file description, so even two jobs in the same Qt process exclude each other.
// Never unlink a lock file on release: another process may already be using it.
class InferenceLease final {
    int fd_ = -1;
public:
    InferenceLease() = default;
    InferenceLease(const InferenceLease &) = delete;
    InferenceLease &operator=(const InferenceLease &) = delete;
    ~InferenceLease(){release();}
    void release(){
        if(fd_>=0){::close(fd_);fd_=-1;}
    }
    QString acquire(){
        const auto busy=QStringLiteral("本机模型正在使用中，请稍后重试");
        const auto invalid=QStringLiteral("无法安全打开本机会话目录，请检查登录环境");
        if(fd_>=0)return busy;
        const auto path=qgetenv("XDG_RUNTIME_DIR");
        if(!path.startsWith('/'))return invalid;
        const int dir=::open(path.constData(),O_DIRECTORY|O_CLOEXEC|O_NOFOLLOW|O_RDONLY);
        if(dir<0)return invalid;
        struct stat st{};
        if(::fstat(dir,&st) || st.st_uid!=::geteuid() || (st.st_mode&0777)!=0700){
            ::close(dir);
            return invalid;
        }
        const int fd=::openat(dir,"tandem-inference.lock",
            O_RDONLY|O_CLOEXEC|O_CREAT|O_NOFOLLOW|O_NONBLOCK|O_NOCTTY,0600);
        ::close(dir);
        if(fd<0)return invalid;
        if(::fstat(fd,&st) || !S_ISREG(st.st_mode) || st.st_uid!=::geteuid()
                || (st.st_mode&07777)!=0600 || st.st_nlink!=1 || st.st_size!=0){
            ::close(fd);
            return invalid;
        }
        if(::flock(fd,LOCK_EX|LOCK_NB)){
            const auto reason=errno==EWOULDBLOCK ? busy : invalid;
            ::close(fd);
            return reason;
        }
        fd_=fd;
        return {};
    }
};
