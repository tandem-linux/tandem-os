#pragma once
#include <QDBusConnectionInterface>
#include <QDBusContext>
#include <QDBusMessage>
#include <QDBusReply>
#include <QDir>
#include <QFile>
#include <QPointer>
#include <QScopedValueRollback>
#include <QUrl>
#include <fcntl.h>
#include <functional>
#include <linux/magic.h>
#include <linux/openat2.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/vfs.h>
#include <unistd.h>
#include <utility>

// A single visible location in the current user's home. A request neither
// opens the file nor conveys an application/agent grant or a startup token.
class FileManagerService final : public QObject, protected QDBusContext {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface","org.freedesktop.FileManager1")
    Q_PROPERTY(bool active READ active CONSTANT)
    const QString interface="org.freedesktop.FileManager1", path="/org/freedesktop/FileManager1";
    const std::function<bool()> available;
    QPointer<QObject> root;
    bool registered=false, dispatching=false;

    struct FD {
        int value;
        FD(int parent,const QByteArray &name,bool relative=true) {
            struct open_how how{};
            how.flags=O_PATH|O_CLOEXEC;
            how.resolve=RESOLVE_NO_SYMLINKS;
            if(relative)how.resolve|=RESOLVE_BENEATH|RESOLVE_NO_XDEV;
            value=int(::syscall(SYS_openat2,parent,name.constData(),&how,sizeof how));
        }
        ~FD(){if(value>=0)::close(value);}
        Q_DISABLE_COPY(FD)
    };
    static bool readable(int fd,bool folder) {
        return fd>=0 && ::faccessat(fd,"",R_OK|(folder?X_OK:0),AT_EMPTY_PATH)==0;
    }
    static QString location(const QString &uri,bool item) {
        if(uri.size()>16384 || !uri.startsWith("file:/",Qt::CaseInsensitive) ||
           uri.contains("%2f",Qt::CaseInsensitive))return {};
        const QUrl url(uri,QUrl::StrictMode);
        if(!url.isValid() || !url.isLocalFile() || !url.authority().isEmpty() ||
           url.hasQuery() || url.hasFragment())return {};
        QString file=url.toLocalFile();
        const auto bytes=QByteArray::fromPercentEncoding(url.path(QUrl::FullyEncoded).toLatin1());
        if(bytes!=file.toUtf8() || bytes!=QFile::encodeName(file) || bytes.size()>=4096)return {};
        for(auto c:file)if(c.category()==QChar::Other_Control || c.category()==QChar::Other_Format)return {};
        const bool slash=file.endsWith('/');
        if(slash)file.chop(1);
        const auto home=QDir::homePath();
        if(home=="/" || !home.startsWith('/') || !(file==home || file.startsWith(home+"/")))return {};
        if(file==home && item)return {};
        const auto relative=file.mid(home.size()+1);
        if(file!=home)for(const auto &part:relative.split('/'))
            if(part.isEmpty() || part.startsWith('.'))return {};

        // Only the desktop's own HOME may be on a separate local filesystem.
        // Never canonicalize/stat an untrusted path first. O_PATH avoids
        // opening devices/FIFOs; NO_XDEV blocks even nested GVFS/autofs trees.
        FD base(AT_FDCWD,QFile::encodeName(home),false);
        struct statfs fs{};
        if(base.value<0 || ::fstatfs(base.value,&fs))return {};
        switch(fs.f_type){
        case EXT4_SUPER_MAGIC: case XFS_SUPER_MAGIC: case BTRFS_SUPER_MAGIC:
        case OVERLAYFS_SUPER_MAGIC: case TMPFS_MAGIC: case F2FS_SUPER_MAGIC:
        case 0x2fc12fc1: break; // ZFS
        default:return {};
        }
        if(file==home)return readable(base.value,true)?file:QString();
        const auto split=relative.lastIndexOf('/');
        FD parent(base.value,split<0?QByteArray("."):QFile::encodeName(relative.left(split)));
        if(!readable(parent.value,true))return {};
        FD target(parent.value,QFile::encodeName(relative.mid(split+1)));
        struct stat st{};
        if(target.value<0 || ::fstat(target.value,&st))return {};
        const bool folder=S_ISDIR(st.st_mode);
        if(!folder && (!item || slash || !S_ISREG(st.st_mode)))return {};
        return readable(target.value,folder)?file:QString();
    }
    void request(const QStringList &uris,bool item) {
        if(!calledFromDBus())return;
        if(uris.size()!=1) {
            sendErrorReply(QDBusError::InvalidArgs,"Expected one local file URI");
            return;
        }
        const auto owner=connection().interface()->serviceUid(message().service());
        if(!registered || !root || dispatching || !owner.isValid() || owner.value()!=::getuid() ||
           !available || !available()){
            sendErrorReply(QDBusError::AccessDenied,"File manager unavailable");
            return;
        }
        const auto file=location(uris.first(),item);
        if(file.isEmpty()){
            sendErrorReply(QDBusError::InvalidArgs,"Unsupported file location");
            return;
        }
        QScopedValueRollback<bool> busy(dispatching,true);
        QVariant result;
        if(root->metaObject()->indexOfMethod("showFileRequest(QVariant,QVariant)")<0 ||
           !QMetaObject::invokeMethod(root,"showFileRequest",Qt::DirectConnection,
                                      Q_RETURN_ARG(QVariant,result),Q_ARG(QVariant,QVariant(file)),
                                      Q_ARG(QVariant,QVariant(item))) ||
           result.userType()!=QMetaType::Bool || !result.toBool())
            sendErrorReply(QDBusError::AccessDenied,"Desktop declined request");
    }
public:
    FileManagerService(bool requested,std::function<bool()> gate):available(std::move(gate)) {
        if(!requested)return;
        auto bus=QDBusConnection::sessionBus();
        if(!bus.isConnected() || !bus.registerObject(path,this,QDBusConnection::ExportScriptableSlots))return;
        auto reply=bus.interface()->registerService(interface,QDBusConnectionInterface::DontQueueService,
                                                    QDBusConnectionInterface::DontAllowReplacement);
        registered=reply.isValid() && reply.value()==QDBusConnectionInterface::ServiceRegistered;
        if(!registered)bus.unregisterObject(path);
    }
    ~FileManagerService() override {
        if(!registered)return;
        auto bus=QDBusConnection::sessionBus();
        bus.unregisterService(interface);
        bus.unregisterObject(path);
    }
    bool active() const{return registered;}
    // Internal, user-initiated navigation. Never exported as a D-Bus slot.
    Q_INVOKABLE bool canReveal(const QString &file) const {
        return file.startsWith('/') && file==location(QString::fromLatin1(QUrl::fromLocalFile(file).toEncoded()),true);
    }
    void attach(QObject *desktop){root=desktop;}
public slots:
    Q_SCRIPTABLE void ShowItems(const QStringList &uris,const QString &){request(uris,true);}
    Q_SCRIPTABLE void ShowFolders(const QStringList &uris,const QString &){request(uris,false);}
};
