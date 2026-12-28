#pragma once
// Linux filesystem backend for the Qt shell. Filesystem paths in this API are
// absolute local paths, except for the virtual location trash:///.
#include "FileKind.h"
#include "AlbumGrant.h"
#include "ReferenceImage.h"
#include <QClipboard>
#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDBusConnection>
#include <QDateTime>
#include <QDir>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeData>
#include <QMimeDatabase>
#include <QPointer>
#include <QProcess>
#include <QSettings>
#include <QStandardPaths>
#include <QStorageInfo>
#include <QScopeGuard>
#include <QTimer>
#include <QUrl>
#include <QVariant>
#include <QVector>
#include <algorithm>
#include <atomic>
#include <cerrno>
#include <condition_variable>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <functional>
#include <memory>
#include <mutex>
#include <thread>
#include <dirent.h>
#include <fcntl.h>
#include <linux/fs.h>
#include <linux/openat2.h>
#include <linux/magic.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <sys/vfs.h>
#include <sys/syscall.h>
#include <unistd.h>

class FileOps final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool busy READ busy NOTIFY statusChanged)
    Q_PROPERTY(QString progress READ progress NOTIFY statusChanged)
    Q_PROPERTY(QVariantList devices READ devices NOTIFY devicesChanged)
    Q_PROPERTY(QStringList favorites READ favorites NOTIFY favoritesChanged)

    struct Result {
        bool ok=false;
        QString message, path;
        static Result fail(const QString &msg) { return {false,msg,{}}; }
        static Result done(const QString &msg,const QString &p={}) { return {true,msg,p}; }
    };
    using Cancel=std::atomic_bool;
    using Dispatch=std::function<void(FileOps *)>;
    struct Task { QString key; std::function<void()> run; std::shared_ptr<Cancel> obsolete; };
    struct Queue {
        std::mutex lock;
        std::condition_variable awake;
        std::deque<Task> tasks;
        QString activeKey;
        std::shared_ptr<Cancel> activeRead;
        std::atomic_bool stopping{false};
        bool done=false;
        FileOps *owner;
        explicit Queue(FileOps *p):owner(p){}
        // The UI thread withdraws owner while holding this same lock. The
        // queued invocation is tied to its QObject context, never a bare timer.
        void post(Dispatch reply) {
            std::lock_guard<std::mutex> guard(lock);
            if (owner) QMetaObject::invokeMethod(owner,[p=owner,reply=std::move(reply)](){reply(p);},Qt::QueuedConnection);
        }
        void push(QString key,std::function<void()> run,std::shared_ptr<Cancel> token) {
            std::lock_guard<std::mutex> guard(lock);
            if (stopping) return;
            // Replace stale directory reads for the same view before dispatch.
            if (activeRead&&activeKey==key) activeRead->store(true);
            if (!key.isEmpty()) for (auto &entry : tasks)
                if (entry.key==key) {entry.run=std::move(run);entry.obsolete=std::move(token);return;}
            tasks.push_back({std::move(key),std::move(run),std::move(token)});
            awake.notify_one();
        }
        void run() {
            std::unique_lock<std::mutex> guard(lock);
            while (true) {
                awake.wait(guard,[this]{return stopping||!tasks.empty();});
                if (stopping) break;
                auto task=std::move(tasks.front());
                tasks.pop_front();
                activeKey=task.key;activeRead=task.obsolete;
                guard.unlock();
                task.run();
                guard.lock();
                activeRead.reset();activeKey.clear();
            }
            done=true;
            awake.notify_all();
        }
    };
    struct Worker {
        std::shared_ptr<Queue> q;
        std::thread thread;
        explicit Worker(FileOps *p):q(std::make_shared<Queue>(p)){}
        void push(const QString &key,std::function<void()> fn,std::shared_ptr<Cancel> token={}) {
            if (!thread.joinable()) thread=std::thread([s=q](){s->run();});
            q->push(key,std::move(fn),std::move(token));
        }
        ~Worker() {
            if (!thread.joinable()) return;
            std::unique_lock<std::mutex> guard(q->lock);
            q->owner=nullptr;
            q->stopping=true;
            if (q->activeRead) q->activeRead->store(true);
            q->tasks.clear();
            q->awake.notify_one();
            // A user-space mounted volume can disappear under a blocking
            // syscall. In this case let the self-contained task finish without
            // a UI reference. Never asynchronously terminate a copying thread.
            if (q->awake.wait_for(guard,std::chrono::milliseconds(1200),[this]{return q->done;})) {
                guard.unlock();
                thread.join();
            } else thread.detach();
        }
    };
    Worker reads{this},writes{this};
    std::shared_ptr<Cancel> cancellation;
    QString current;
    QStringList bookmarks;
    QVariantList volumes;
    QPointer<QMimeData> cutData;
    bool isolated=false,refreshing=false,refreshAgain=false;
    QTimer deviceDelay,shareDelay;
    bool watchingDevices=false;
    Q_SLOT void scheduleDevices() { deviceDelay.start(); }
    Q_SLOT void scheduleShares() {
        // MountTracker and gvfsd-fuse receive the same notification. FUSE can
        // lag behind, especially on first activation. No idle polling.
        scheduleDevices();
        shareDelay.start();
    }
    void watchDevices() {
        watchingDevices=true;
        deviceDelay.setSingleShot(true);
        deviceDelay.setInterval(350);
        connect(&deviceDelay,&QTimer::timeout,this,&FileOps::refreshDevices);
        shareDelay.setSingleShot(true);
        shareDelay.setInterval(1450);
        connect(&shareDelay,&QTimer::timeout,this,&FileOps::refreshDevices);
        auto session=QDBusConnection::sessionBus();
        const QString gvfs="org.gtk.vfs.Daemon";
        for (const auto member:{"Mounted","Unmounted"})
            session.connect(gvfs,"/org/gtk/vfs/mounttracker","org.gtk.vfs.MountTracker",
                            member,this,SLOT(scheduleShares()));
        session.connect("org.freedesktop.DBus","/org/freedesktop/DBus","org.freedesktop.DBus",
                        "NameOwnerChanged",QStringList{gvfs},QString(),this,SLOT(scheduleShares()));
#ifndef TANDEM_FILEOPS_TEST
        // Subscribe lazily. No periodic lsblk or service activation is needed.
        auto bus=QDBusConnection::systemBus();
        const QString service="org.freedesktop.UDisks2";
        for (const auto member:{"InterfacesAdded","InterfacesRemoved"})
            bus.connect(service,"/org/freedesktop/UDisks2","org.freedesktop.DBus.ObjectManager",
                        member,this,SLOT(scheduleDevices()));
        for (const auto kind:{"Block","Filesystem","Partition"})
            bus.connect(service,"","org.freedesktop.DBus.Properties","PropertiesChanged",
                        QStringList{service+"."+kind},QString(),this,SLOT(scheduleDevices()));
        bus.connect("org.freedesktop.DBus","/org/freedesktop/DBus","org.freedesktop.DBus",
                    "NameOwnerChanged",QStringList{service},QString(),this,SLOT(scheduleDevices()));
#endif
    }

    struct FD {
        int value;
        explicit FD(int raw):value(raw){}
        FD(const FD &)=delete;
        FD &operator=(const FD &)=delete;
        ~FD() { if (value>=0) ::close(value); }
        int release() {int ret=value;value=-1;return ret;}
    };
    struct DirClose {void operator()(DIR *p)const{::closedir(p);}};
    using Dir=std::unique_ptr<DIR,DirClose>;
    static bool clean(const QString &path) {
        return path.startsWith('/')&&!path.contains(QChar(0))&&QDir::cleanPath(path)==path
                &&QFile::decodeName(QFile::encodeName(path))==path;
    }
    static bool simpleName(const QString &name) {
        return !name.trimmed().isEmpty()&&name!="."&&name!=".."&&!name.contains('/')&&!name.contains(QChar(0))
                &&QFile::decodeName(QFile::encodeName(name))==name;
    }
    static bool inside(const QString &path,const QString &base) {
        return path==base||path.startsWith(base=="/"?"/":base+"/");
    }
    static bool allowedSource(const QString &path) {
        return clean(path)&&path!="/"&&path!=QDir::homePath();
    }
    static QString systemError(int code) {
        if (code==EEXIST||code==ENOTEMPTY) return "同名项目已存在，未覆盖";
        if (code==EACCES||code==EPERM) return "没有访问权限";
        if (code==EROFS) return "设备是只读的";
        if (code==ENOSPC) return "磁盘空间不足";
        if (code==ENOENT) return "文件或原目录不存在";
        if (code==EXDEV) return "跨磁盘操作未完成";
        if (code==ENOTSUP||code==ENOSYS||code==EINVAL) return "文件系统不支持本次安全操作";
        return QString::fromLocal8Bit(::strerror(code));
    }
    static Result failErrno(int code=errno) {return Result::fail(systemError(code));}
    static int noReplace(const QString &src,const QString &dst) {
        const auto from=QFile::encodeName(src),to=QFile::encodeName(dst);
        if (::syscall(SYS_renameat2,AT_FDCWD,from.constData(),AT_FDCWD,to.constData(),RENAME_NOREPLACE)==0) return 0;
        return errno;
    }
    static QVariantMap row(const QFileInfo &f) {
        return {{"path",f.absoluteFilePath()},{"name",f.fileName()},{"kind",fileKind(f)},
                {"size",f.size()},{"modified",f.lastModified().toMSecsSinceEpoch()},
                {"link",f.isSymLink()},{"hidden",f.isHidden()}};
    }
    // Recent items are a local convenience, never an authorization for an
    // action. Reject cross-mount traversal, aliases and private paths even
    // when restoring old records from a user-editable settings file.
    static QString localIdentity(const QString &path, bool photo=false) {
        const auto home=QDir::homePath();
        if (!clean(path)||home=="/"||!path.startsWith(home+"/")) return {};
        const auto local=path.mid(home.size()+1);
        static const QSet<QString> privateNames={"node_modules","__pycache__","credentials","secrets","private keys","id_rsa","id_ed25519","id_dsa","desktop.ini","passwords","cache","trash"};
        static const QSet<QString> privateExt={"key","pem","p12","pfx","kdbx","kdb","jks","gpg","asc","ovpn","ppk","wallet","keystore"};
        for (const auto &part:local.toLower().split('/'))
            if (part.startsWith('.')||part.endsWith('~')||privateNames.contains(part)||
                privateExt.contains(part.section('.',-1))) return {};
        FD base(::open(QFile::encodeName(home).constData(),O_PATH|O_DIRECTORY|O_NOFOLLOW|O_CLOEXEC));
        struct statfs fs{};
        if (base.value<0||::fstatfs(base.value,&fs)) return {};
        switch (fs.f_type) {
        case EXT4_SUPER_MAGIC: case XFS_SUPER_MAGIC: case BTRFS_SUPER_MAGIC:
        case OVERLAYFS_SUPER_MAGIC: case TMPFS_MAGIC: case F2FS_SUPER_MAGIC:
        case 0x2fc12fc1: break; // ZFS
        default: return {};
        }
        struct open_how how{};
        how.flags=O_PATH|O_CLOEXEC;
        how.resolve=RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS|RESOLVE_NO_XDEV;
        FD fd(int(::syscall(SYS_openat2,base.value,QFile::encodeName(local).constData(),&how,sizeof how)));
        // Capture a version from the same O_PATH descriptor. Selection must
        // not open file contents or decode an image in the UI thread.
        if (photo) return fd.value<0 ? QString() : AlbumGrant::version(fd.value);
        struct statx st{};
        if (fd.value<0||::statx(fd.value,"",AT_EMPTY_PATH,STATX_TYPE|STATX_INO|STATX_BTIME,&st)||
            (!S_ISREG(st.stx_mode)&&!S_ISDIR(st.stx_mode))) return {};
        return QStringLiteral("%1:%2:%3:%4:%5").arg(st.stx_dev_major).arg(st.stx_dev_minor)
                .arg(st.stx_ino).arg(st.stx_btime.tv_sec).arg(st.stx_btime.tv_nsec);
    }
    static QString trashHome() {
        return QDir(QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation)).filePath("Trash");
    }
    static bool privateDir(const QString &p) {
        struct stat st{};
        return clean(p)&&!::lstat(QFile::encodeName(p).constData(),&st)&&S_ISDIR(st.st_mode)
             &&st.st_uid==::geteuid()&&!(st.st_mode&0022);
    }
    struct Bin { QString root,mount; };
    static QList<Bin> bins() {
        QList<Bin> all;
        auto add=[&](const QString &base,const QString &mount) {
            if (privateDir(base)&&privateDir(base+"/files")&&privateDir(base+"/info")) all.append(Bin{base,mount});
        };
        add(trashHome(),{});
#ifdef TANDEM_FILEOPS_TEST
        // A test account may have genuine removable-media trash. Do not
        // enumerate those records when exercising the temporary XDG store.
        return all;
#endif
        const auto uid=QString::number(::geteuid());
        for (const auto &v : QStorageInfo::mountedVolumes()) {
            if (!v.isValid()||!v.isReady()) continue;
            QString m=v.rootPath();
            if (!clean(m)||m=="/"||(!m.startsWith("/media/")&&!m.startsWith("/run/media/")&&!m.startsWith("/mnt/"))) continue;
            add(m+"/.Trash-"+uid,m);
            auto shared=m+"/.Trash";
            struct stat st{};
            if (!::lstat(QFile::encodeName(shared).constData(),&st)&&S_ISDIR(st.st_mode)&&(st.st_mode&S_ISVTX))
                add(shared+"/"+uid,m);
        }
        return all;
    }
    static QString original(const QString &p,const Bin &bin,QString *metadata=nullptr) {
        const QFileInfo src(p);
        if (src.absolutePath()!=bin.root+"/files") return {};
        const QString meta=bin.root+"/info/"+src.fileName()+".trashinfo";
        FD fd(::open(QFile::encodeName(meta).constData(),O_RDONLY|O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC));
        struct stat st{};
        if (fd.value<0||::fstat(fd.value,&st)||!S_ISREG(st.st_mode)||st.st_uid!=::geteuid()
                ||(st.st_mode&0022)||st.st_size>65536) return {};
        QFile file;
        if (!file.open(fd.value,QIODevice::ReadOnly)) return {};
        if (file.readLine(128).trimmed()!="[Trash Info]") return {};
        while (!file.atEnd()) {
            const auto line=file.readLine(65537).trimmed();
            if (!line.startsWith("Path=")) continue;
            const auto bytes=QByteArray::fromPercentEncoding(line.mid(5));
            auto path=QFile::decodeName(bytes);
            if (QFile::encodeName(path)!=bytes) return {};
            if (!bin.mount.isEmpty()) {
                if (!path.startsWith('/')) path=bin.mount+"/"+path;
                if (!inside(path,bin.mount)) return {};
            }
            if (!allowedSource(path)||inside(path,bin.root)) return {};
            if (metadata) *metadata=meta;
            return path;
        }
        return {};
    }
    static Result restoreOne(const QString &p) {
        if (!clean(p)) return Result::fail("无效的回收项目");
        for (const auto &bin:bins()) {
            QString meta;
            const auto target=original(p,bin,&meta);
            if (target.isEmpty()) continue;
            QString parent=QFileInfo(target).absolutePath();
            if (QFileInfo(parent).canonicalFilePath()!=parent)
                return Result::fail("原目录不存在或包含链接，请先恢复原目录");
            const int status=noReplace(p,target);
            if (status) return failErrno(status);
            if (!QFile::remove(meta)) return Result::done("已还原，回收记录无法清理",target);
            return Result::done("已还原",target);
        }
        return Result::fail("缺少可信的回收记录");
    }

    // Subprocesses are invoked by absolute executable name. Both pipes are
    // consumed during the wait, and only capped diagnostics return to the UI.
#ifdef TANDEM_FILEOPS_TEST
    static Result testVolumeCommand(const QString &,const QStringList &,QByteArray *);
#endif
    static Result command(const QString &program,const QStringList &args,const Cancel &cancel,
                          QByteArray *output=nullptr,int timeout=15000) {
        if (cancel) return Result::fail("已取消");
#ifdef TANDEM_FILEOPS_TEST
        if (program!="/usr/bin/gio"||args.value(0)!="trash")
            return testVolumeCommand(program,args,output);
#endif
        if (!QFileInfo(program).isExecutable()) return Result::fail("缺少系统组件 "+QFileInfo(program).fileName());
        // Some SDDM sessions inherit umask 0002. gio would then create
        // group-writable .trashinfo records that original() rightly rejects.
        // Change only the forked helper, never the multithreaded desktop.
        struct Helper final : QProcess {
            bool trash=false;
            void setupChildProcess() override { if (trash) ::umask(0077); }
        } p;
        p.trash=program=="/usr/bin/gio" && args.value(0)=="trash";
        QProcessEnvironment env=QProcessEnvironment::systemEnvironment();
        env.insert("LC_ALL","C.UTF-8");
        env.remove("LD_LIBRARY_PATH");
        env.remove("QT_PLUGIN_PATH");
        env.remove("QML2_IMPORT_PATH");
        p.setProcessEnvironment(env);
        p.setStandardInputFile(QProcess::nullDevice());
        if (!output) p.setStandardOutputFile(QProcess::nullDevice());
        QElapsedTimer elapsed;elapsed.start();
        p.start(program,args,QIODevice::ReadOnly);
        if (!p.waitForStarted(1800)) return Result::fail("无法启动系统服务");
        QByteArray diagnostics;
        do {
            p.waitForFinished(80);
            if (output) {
                *output+=p.readAllStandardOutput();
                if (output->size()>2*1024*1024) {
                    p.kill();p.waitForFinished(1500);
                    return Result::fail("系统返回的信息过长");
                }
            }
            diagnostics+=p.readAllStandardError().left(qMax(0,600-diagnostics.size()));
            if (p.state()==QProcess::NotRunning) break;
            if (cancel||elapsed.elapsed()>timeout) {
                p.kill();p.waitForFinished(1500);
                return Result::fail(cancel?"已取消，请核对设备状态":"系统响应超时");
            }
        } while(true);
        if (p.exitStatus()!=QProcess::NormalExit||p.exitCode()!=0) {
            auto details=QString::fromUtf8(diagnostics).simplified().left(210);
            return Result::fail(details.isEmpty()?QStringLiteral("系统拒绝了本次操作"):details);
        }
        return Result::done("操作完成");
    }
    static Result trashOne(const QString &p,const Cancel &cancel) {
        if (!allowedSource(p)) return Result::fail("不可回收此路径");
        for (const auto &bin:bins()) if (inside(p,bin.root)) return Result::fail("项目已在废纸篓中");
        const auto r=command("/usr/bin/gio",{"trash","--",p},cancel);
        return r.ok?Result::done("已移入废纸篓"):r;
    }

    static void sorted(QVariantList &rows) {
        // Cache type and basename once. Avoid repeated QVariantMap extraction
        // and dynamic key conversion in an O(n log n) comparison loop.
        struct Key {QString name;int pos;bool directory;};
        QVector<Key> keys;
        keys.reserve(rows.size());
        for (int i=0;i<rows.size();++i) {
            auto item=rows[i].toMap();
            keys.append(Key{item.value("name").toString(),i,item.value("kind")=="folder"});
        }
        std::sort(keys.begin(),keys.end(),[](const Key &a,const Key &b){
            if (a.directory!=b.directory) return a.directory;
            int cmp=QString::compare(a.name,b.name,Qt::CaseInsensitive);
            return cmp?cmp<0:a.name<b.name;
        });
        QVariantList ordered;
        ordered.reserve(rows.size());
        for (const auto &k:keys) ordered.append(rows[k.pos]);
        rows.swap(ordered);
    }
    static QString scan(const QString &p,bool hidden,const Cancel &stop,QVariantList &rows,const Bin *bin=nullptr) {
        if (!clean(p)) return "请输入绝对目录路径";
        Dir dir(::opendir(QFile::encodeName(p).constData()));
        if (!dir) return systemError(errno);
        bool skipped=false;
        while (!stop) {
            errno=0;
            auto file=::readdir(dir.get());
            if (!file) return errno?systemError(errno):(skipped?QStringLiteral("部分文件名无法转换为 UTF-8"):QString());
            const QByteArray bytes(file->d_name);
            if (bytes=="."||bytes==".."||(!hidden&&bytes.startsWith('.'))) continue;
            const auto name=QFile::decodeName(bytes);
            if (QFile::encodeName(name)!=bytes){skipped=true;continue;}
            const auto path=QDir(p).filePath(name);
            auto item=row(QFileInfo(path));
            if (bin) {
                const auto orig=original(path,*bin);
                item["original"]=orig;
                if (!orig.isEmpty()) item["name"]=QFileInfo(orig).fileName();
            }
            rows.append(item);
        }
        return "已取消";
    }
    using Report=std::function<void(const QString &)>;
    using Operation=std::function<Result(const Cancel &,const Report &)>;
    struct Copy {
        const Cancel &cancel;
        const Report &report;
        dev_t rootDevice;
        qint64 written=0;
        QElapsedTimer elapsed;
        Copy(const Cancel &c,const Report &r,dev_t d):cancel(c),report(r),rootDevice(d) { elapsed.start(); }
        static bool unchanged(const struct stat &a,const struct stat &b) {
            return a.st_dev==b.st_dev&&a.st_ino==b.st_ino&&a.st_size==b.st_size
                &&a.st_ctim.tv_sec==b.st_ctim.tv_sec&&a.st_ctim.tv_nsec==b.st_ctim.tv_nsec;
        }
        Result item(int parent,const QByteArray &name,int target,const QByteArray &newName,unsigned depth=0) {
            if (cancel) return Result::fail("已取消");
            if (depth>120) return Result::fail("目录层级过深");
            struct stat st{},st2{};
            if (::fstatat(parent,name.constData(),&st,AT_SYMLINK_NOFOLLOW)) return failErrno();
            if (st.st_dev!=rootDevice) return Result::fail("遇到嵌套挂载点，请单独复制");
            if (S_ISLNK(st.st_mode)) {
                QByteArray link(65536,0);
                auto n=::readlinkat(parent,name.constData(),link.data(),size_t(link.size()));
                if (n<0) return failErrno();
                if (n>=link.size()) return failErrno(ENAMETOOLONG);
                link.resize(int(n));
                if (::symlinkat(link.constData(),target,newName.constData())) return failErrno();
                return Result::done({});
            }
            if (!S_ISDIR(st.st_mode)&&!S_ISREG(st.st_mode)) return Result::fail("跳过设备、套接字或管道，未完成复制");
            FD from(::openat(parent,name.constData(),O_RDONLY|O_CLOEXEC|O_NOFOLLOW|O_NONBLOCK|(S_ISDIR(st.st_mode)?O_DIRECTORY:0)));
            if (from.value<0||::fstat(from.value,&st2)) return failErrno();
            if (!unchanged(st,st2)) return Result::fail("源文件已改变，未完成复制");
            const bool directory=S_ISDIR(st.st_mode);
            if (directory&&::mkdirat(target,newName.constData(),0700)) return failErrno();
            FD to(::openat(target,newName.constData(),O_NOFOLLOW|O_CLOEXEC|
                           (directory?(O_RDONLY|O_DIRECTORY):(O_WRONLY|O_CREAT|O_EXCL)),0600));
            if (to.value<0) return failErrno();
            if (directory) {
                Dir files(::fdopendir(from.value));
                if (!files) return failErrno();
                from.release();
                while (!cancel) {
                    errno=0;
                    auto next=::readdir(files.get());
                    if (!next) {if(errno) return failErrno();break;}
                    const QByteArray child(next->d_name);
                    if (child=="."||child=="..") continue;
                    Result r=item(::dirfd(files.get()),child,to.value,child,depth+1);
                    if (!r.ok) return r;
                }
                if (::fstat(::dirfd(files.get()),&st2)) return failErrno();
            } else {
                QByteArray block(256*1024,Qt::Uninitialized);
                while (!cancel) {
                    auto bytes=::read(from.value,block.data(),size_t(block.size()));
                    if (bytes<0&&errno==EINTR) continue;
                    if (bytes<0) return failErrno();
                    if (!bytes) break;
                    ssize_t n=0;
                    while (n<bytes) {
                        auto chunk=::write(to.value,block.constData()+n,size_t(bytes-n));
                        if (chunk<0&&errno==EINTR) continue;
                        if (chunk<=0) return failErrno(chunk==0?EIO:errno);
                        n+=chunk;
                    }
                    written+=bytes;
                    if (elapsed.elapsed()>180) {
                        elapsed.restart();
                        report(QString("已复制 %1 MiB").arg(written/1048576.0,0,'f',1));
                    }
                }
                if (::fstat(from.value,&st2)) return failErrno();
            }
            if (cancel) return Result::fail("已取消");
            if (!unchanged(st,st2)) return Result::fail("复制时源文件已改变");
            const timespec times[2]{st.st_atim,st.st_mtim};
            ::futimens(to.value,times);
            // Never grant set-id bits. Filesystems without POSIX modes use
            // their own mount policy. Keep copied directories traversable.
            if (::fchmod(to.value,(st.st_mode&0777)|(directory?0700:0))&&errno!=EPERM&&errno!=ENOTSUP)
                return failErrno();
            if (!directory&&::fsync(to.value)&&errno!=EINVAL&&errno!=ENOTSUP) return failErrno();
            if (::close(to.release())) return failErrno();
            return Result::done({});
        }
    };
    static Result transferOne(const QString &source,const QString &dest,bool move,
                              const Cancel &cancel,const Report &report) {
        if (!allowedSource(source)||!clean(dest)) return Result::fail("无效的文件路径");
        const QFileInfo src(source),dir(dest);
        if (!dir.isDir()) return Result::fail("目标文件夹不存在");
        const auto from=QFile::encodeName(source);
        const QString target=QDir(dest).filePath(src.fileName());
        struct stat top{};
        if (::lstat(from.constData(),&top)) return failErrno();
        if (S_ISDIR(top.st_mode)) {
            QString real=src.canonicalFilePath(),where=dir.canonicalFilePath();
            if (real.isEmpty()||where.isEmpty()||inside(where,real)) return Result::fail("不能将目录放入自身");
        }
        if (move) {
            const int status=noReplace(source,target);
            if (!status) return Result::done("已移动",target);
            if (status!=EXDEV) return failErrno(status);
        }
        if (QFileInfo(target).exists()||QFileInfo(target).isSymLink()) return failErrno(EEXIST);
        // Build under a private, destination-local directory. A partially
        // written file is never exposed under the requested final name.
        // Ask for 0700 at creation. GVFS SMB can create this directory
        // but rejects the separate chmod performed by Qt 5 QTemporaryDir.
        auto temp=QFile::encodeName(QDir(dest).filePath(".tandem-copy-XXXXXX"));
        if (!::mkdtemp(temp.data())) return failErrno();
        FD stage(::open(temp.constData(),O_NOFOLLOW|O_DIRECTORY|O_CLOEXEC|O_RDONLY));
        if (stage.value<0) {
            const int error=errno;
            ::rmdir(temp.constData());
            return failErrno(error);
        }
        auto cleanup=qScopeGuard([&]{
            struct stat held{},current{};
            if (::fstat(stage.value,&held)||::lstat(temp.constData(),&current)||
                !S_ISDIR(current.st_mode)||held.st_dev!=current.st_dev||held.st_ino!=current.st_ino) return;
            if (!::rmdir(temp.constData())||errno!=ENOTEMPTY) return;
            // Only the partially copied entry belongs to this operation.
            struct stat entry{};
            if (!::fstatat(stage.value,"entry",&entry,AT_SYMLINK_NOFOLLOW)) {
                if (S_ISDIR(entry.st_mode)) QDir(QFile::decodeName(temp)+"/entry").removeRecursively();
                else ::unlinkat(stage.value,"entry",0);
            }
            ::rmdir(temp.constData());
        });
        Copy copy(cancel,report,top.st_dev);
        auto result=copy.item(AT_FDCWD,from,stage.value,"entry");
        if (!result.ok) return result;
        if (cancel) return Result::fail("已取消");
        if (::syscall(SYS_renameat2,stage.value,"entry",AT_FDCWD,QFile::encodeName(target).constData(),
                      RENAME_NOREPLACE)) return failErrno();
        if (!move) return Result::done("已复制",target);
        // Crossing a mount boundary cannot be an atomic rename. Keep the
        // source recoverable, even if the target is unplugged after copying.
        struct stat now{};
        if (::lstat(from.constData(),&now)||!Copy::unchanged(top,now)||!trashOne(source,cancel).ok)
            return {false,"已复制，源项目未能安全回收，请检查两端",target};
        return Result::done("跨盘移动完成，原项目已移入废纸篓",target);
    }
    void submit(const QString &label,Operation job,bool updateVolumes=false,QPointer<QMimeData> clearCut=nullptr) {
        if (busy()) {emit finished(false,"请等待当前操作完成",{});return;}
        cancellation=std::make_shared<Cancel>(false);
        current=label;emit statusChanged();
        writes.push({},[q=writes.q,c=cancellation,job=std::move(job),updateVolumes,clearCut]{
            Report report=[q](const QString &s){q->post([s](FileOps *o){o->current=s;emit o->statusChanged();});};
            Result result=*c?Result::fail("已取消"):job(*c,report);
            q->post([result,updateVolumes,clearCut](FileOps *o){
                if (result.ok&&clearCut&&QGuiApplication::clipboard()->mimeData()==clearCut) {
                    o->cutData=nullptr;
                    QGuiApplication::clipboard()->clear();
                }
                o->cancellation.reset();o->current.clear();emit o->statusChanged();
                if (updateVolumes) o->refreshDevices();
                emit o->finished(result.ok,result.message,result.path);
            });
        });
    }
    using ItemOp=std::function<Result(const QString &,const Cancel &,const Report &)>;
    void batch(const QString &label,const QStringList &paths,ItemOp op,QPointer<QMimeData> clearCut=nullptr) {
        submit(label,[=](const Cancel &cancel,const Report &report){
            if (paths.isEmpty()) return Result::fail("没有选中项目");
            QElapsedTimer clock;clock.start();
            QString first;
            Result r;
            for (int i=0;i<paths.size();++i) {
                if (clock.elapsed()>180) {
                    report(QString("%1 · %2 / %3").arg(label).arg(i+1).arg(paths.size()));
                    clock.restart();
                }
                r=cancel?Result::fail("已取消"):op(paths[i],cancel,report);
                if (!r.ok) {
                    if (i) r.message=QString("已处理 %1 项 · ").arg(i)+r.message;
                    return r;
                }
                if (!i) first=r.path;
            }
            return Result::done(paths.size()==1?r.message:QString("%1 · %2 项").arg(r.message).arg(paths.size()),first);
        },false,clearCut);
    }
    void doTransfer(const QStringList &paths,const QString &dest,bool move,QPointer<QMimeData> clearCut=nullptr) {
        batch(move?"正在移动":"正在复制",paths,[dest,move](const QString &source,const Cancel &cancel,const Report &report){
            return transferOne(source,dest,move,cancel,report);
        },clearCut);
    }
    static bool usableMount(const QString &p) {
        return clean(p)&&(p.startsWith("/media/")||p.startsWith("/run/media/")||p.startsWith("/mnt/"));
    }
    static QString diskSequence(const QJsonObject &obj) {
#ifdef TANDEM_FILEOPS_TEST
        return obj.value("diskseq").toString();
#else
        const auto key=obj.value("maj:min").toString();
        if (key.isEmpty()||key.contains('/')||key.contains(QChar(0))) return {};
        QFile seq("/sys/dev/block/"+key+"/diskseq");
        return seq.open(QIODevice::ReadOnly)?QString::fromLatin1(seq.read(32).trimmed()):QString();
#endif
    }
    static QString volumeIdentity(const QJsonObject &obj,QString sequence) {
        const auto device=obj.value("path").toString(),path=obj.value("mountpoint").toString();
        const auto key=obj.value("maj:min").toString();
        if (!clean(device)||key.isEmpty()) return {};
        QString mount;
#ifdef TANDEM_FILEOPS_TEST
        if (!path.isEmpty()) mount=obj.value("mountid").toString();
#else
        struct stat node{};
        if (::lstat(QFile::encodeName(device).constData(),&node)||!S_ISBLK(node.st_mode)||
            key!=QString("%1:%2").arg(major(node.st_rdev)).arg(minor(node.st_rdev))) return {};
        // Older kernels do not expose diskseq. Bind to this devtmpfs node.
        if (sequence.isEmpty()) sequence=QString("node:%1:%2:%3").arg(node.st_ino)
                .arg(node.st_ctim.tv_sec).arg(node.st_ctim.tv_nsec);
        if (!path.isEmpty()) {
            struct statx point{};
            if (::statx(AT_FDCWD,QFile::encodeName(path).constData(),AT_SYMLINK_NOFOLLOW|AT_NO_AUTOMOUNT,
                        STATX_MNT_ID|STATX_TYPE,&point)||!(point.stx_mask&STATX_MNT_ID)||
                !S_ISDIR(point.stx_mode)) return {};
            mount=QString::number(point.stx_mnt_id);
        }
#endif
        if (sequence.isEmpty()||(!path.isEmpty()&&mount.isEmpty())) return {};
        // The disk lifetime survives mounting. The mount ID changes even
        // when the same volume is remounted at exactly the same location.
        const QJsonArray fields{device,key,sequence,obj.value("uuid"),obj.value("partuuid"),obj.value("fstype")};
        return QString::fromLatin1(QCryptographicHash::hash(QJsonDocument(fields).toJson(QJsonDocument::Compact),
                                                            QCryptographicHash::Sha256).toHex())+":"+mount;
    }
    static void collectVolumes(QVariantList &out,const QJsonArray &items,bool allBlocks,
                               bool parentRemovable=false,const QString &parentSequence={}) {
        for (const auto raw:items) {
            auto obj=raw.toObject();
            QString device=obj.value("path").toString(),path=obj.value("mountpoint").toString();
            const auto type=obj.value("type").toString();
            const auto sequence=type=="part"?parentSequence:diskSequence(obj);
            bool removable=parentRemovable||obj.value("rm").toBool()||obj.value("hotplug").toBool()
                         ||obj.value("tran")=="usb"||type=="rom";
            if (device.startsWith("/dev/")&&(type=="part"||type=="disk"||type=="rom")
                    &&!obj.value("fstype").toString().isEmpty()&&(allBlocks||removable||usableMount(path))
                    &&(path.isEmpty()||usableMount(path))) {
                auto label=obj.value("label").toString();
                if (label.isEmpty()) label=QFileInfo(device).fileName();
                out.append(QVariantMap{{"device",device},{"name",label},{"path",path},{"uri",""},
                              {"identity",volumeIdentity(obj,sequence)},
                              {"mounted",!path.isEmpty()},{"removable",removable},{"readOnly",obj.value("ro").toBool()}});
            }
            if (obj.contains("children")) collectVolumes(out,obj.value("children").toArray(),allBlocks,removable,sequence);
        }
    }
    static QString gvfsDir() {
        auto rt=qEnvironmentVariable("XDG_RUNTIME_DIR");
        if (rt.isEmpty()) rt="/run/user/"+QString::number(::geteuid());
        if (!privateDir(rt)) return {};
        return rt+"/gvfs";
    }
    static QVariantList sharedVolumes() {
        const auto root=gvfsDir();
        if (root.isEmpty()||!QFileInfo(root).isDir()||QFileInfo(root).isSymLink()) return {};
#ifndef TANDEM_FILEOPS_TEST
        // gvfsd-fuse can leave its directory behind when it stops.
        struct statfs fs{};
        if (::statfs(QFile::encodeName(root).constData(),&fs)||fs.f_type!=FUSE_SUPER_MAGIC) return {};
#endif
        QVariantList out;
        for (const auto &name:QDir(root).entryList(QDir::Dirs|QDir::NoDotAndDotDot|QDir::NoSymLinks)) {
            const bool smb=name.startsWith("smb-share:");
            if (!smb&&!name.startsWith("sftp:")) continue;
            QMap<QString,QString> fields;
            // GMountSpec escapes each value separately, including commas
            // and slashes in a non-root mount prefix.
            for (const auto &kv:name.section(':',1).split(',')) {
                const int eq=kv.indexOf('=');
                const auto key=kv.left(eq);
                const auto value=QUrl::fromPercentEncoding(kv.mid(eq+1).toUtf8());
                if (eq<=0||fields.contains(key)||value.contains(QChar(0))) {fields.clear();break;}
                fields.insert(key,value);
            }
            const auto host=fields.value(smb?"server":"host");
            const auto prefix=fields.value("prefix","/");
            const auto share=fields.value("share");
            if (host.isEmpty()||!clean(prefix)||(smb&&!simpleName(share))) continue;
            QUrl uri;
            uri.setScheme(smb?"smb":"sftp");uri.setHost(host);
            QString user=fields.value("user");
            if (smb&&!fields.value("domain").isEmpty()) user=fields.value("domain")+";"+user;
            if (!user.isEmpty()) uri.setUserName(user);
            if (fields.contains("port")) {
                const int port=fields.value("port").toInt();
                if (port<1||port>65535||QString::number(port)!=fields.value("port")) continue;
                uri.setPort(port);
            }
            uri.setPath((smb?"/"+share:QString())+(prefix=="/"?QString():prefix));
            if (!shareAllowed(uri)) continue;
            out.append(QVariantMap{{"device",""},{"identity",""},{"path",QDir(root).filePath(name)},{"mounted",true},
                     {"name",smb?fields.value("share")+" · "+host:host},{"removable",false},
                     {"uri",uri.toString(QUrl::FullyEncoded)}});
        }
        return out;
    }
    static QVariantList findVolumes(const Cancel &cancel,bool allBlocks=false) {
        QVariantList out;
        QByteArray raw;
        auto r=command("/usr/bin/lsblk",{"--json","--tree","--paths","-o",
                 "NAME,PATH,FSTYPE,LABEL,RM,HOTPLUG,TYPE,MOUNTPOINT,TRAN,RO,MAJ:MIN,UUID,PARTUUID"},cancel,&raw,4500);
        if (r.ok) collectVolumes(out,QJsonDocument::fromJson(raw).object().value("blockdevices").toArray(),allBlocks);
        if (cancel||allBlocks) return out;
        out.append(sharedVolumes());
        return out;
    }
    static QString sharePath(const QUrl &uri) {
        const bool smb=uri.scheme()=="smb";
        const int defaultPort=smb?445:22;
        const auto path=uri.path();
        const auto requested=QDir::cleanPath("/"+(smb?path.section('/',2):path.mid(1)));
        QString base,scope;
        for (const auto &v:sharedVolumes()) {
            const auto item=v.toMap();
            const QUrl mounted(item.value("uri").toString());
            if (mounted.scheme()!=uri.scheme()||mounted.host()!=uri.host()
                    ||mounted.userName()!=uri.userName()
                    ||mounted.port(defaultPort)!=uri.port(defaultPort)) continue;
            if (smb&&path.section('/',1,1).compare(mounted.path().section('/',1,1),Qt::CaseInsensitive)) continue;
            const auto prefix=smb?"/"+mounted.path().section('/',2):mounted.path().isEmpty()?"/":mounted.path();
            if (!inside(requested,prefix)||prefix.size()<=scope.size()) continue;
            scope=prefix;
            base=item.value("path").toString();
        }
        if (base.isEmpty()) return {};
        const QString location=QDir::cleanPath(base+"/"+requested.mid(scope.size()));
        const QFileInfo dir(location);
        return dir.isDir()&&inside(dir.canonicalFilePath(),base)?location:QString();
    }
    // Only wait after gio reports success. Keep retries on the worker and
    // inspect the exact requested mapping, never just the GVFS root.
    static Result awaitShare(const QUrl &uri,const QString &detach,const Cancel &cancel) {
        QElapsedTimer timer;timer.start();
        while (!cancel) {
            if (detach.isEmpty()) {
                const auto path=sharePath(uri);
                if (!cancel&&!path.isEmpty()) return Result::done("已连接",path);
            } else {
                struct stat st{};
                if (::lstat(QFile::encodeName(detach).constData(),&st)&&errno==ENOENT&&!cancel)
                    return Result::done("已卸载");
            }
            if (timer.elapsed()>=1200) break;
            std::this_thread::sleep_for(std::chrono::milliseconds(60));
        }
        if (cancel) return Result::fail("已取消，请刷新设备核对状态");
        return Result::fail(detach.isEmpty()?"尚未找到挂载目录，请检查 gvfs-fuse 或刷新设备":
                                               "未能确认网络卷已卸载，请刷新后再试");
    }
    static Result deviceResult(const Result &commandResult,const Cancel &cancel,const QString &device,
                               const QString &identity,bool mounting) {
        if (cancel) return Result::fail("已取消，请刷新设备核对状态");
        if (!commandResult.ok) return Result::fail(mounting?"挂载失败，请检查设备、文件系统和访问权限":
                                                          "卸载失败，请关闭正在使用此设备的文件后重试");
        // A successful command alone is not proof. Even a non-removable
        // disk hidden from the sidebar after unmount must still be present.
        for (const auto &item:findVolumes(cancel,true)) {
            const auto v=item.toMap();
            if (v.value("device")!=device) continue;
            const auto current=v.value("identity").toString();
            if (current.isEmpty()||current.section(':',0,0)!=identity.section(':',0,0)) break;
            if (!cancel&&v.value("mounted").toBool()==mounting)
                return mounting?Result::done("设备已挂载",v.value("path").toString()):Result::done("已卸载");
            break;
        }
        return Result::fail(mounting?"未能确认挂载，请刷新设备":"未能确认卸载，请勿拔出设备，刷新后再试");
    }
    static bool shareAllowed(const QUrl &uri) {
        if (!uri.isValid()||(uri.scheme()!="sftp"&&uri.scheme()!="smb")||uri.host().isEmpty()||uri.port()==0
                ||uri.userName().contains(QChar(0))
                ||!uri.password().isEmpty()||uri.hasQuery()||uri.hasFragment()||uri.path().contains(QChar(0))) return false;
        if (uri.scheme()=="smb"&&uri.path().section('/',1,1).isEmpty()) return false;
        const auto parts=uri.path().split('/');
        return !parts.contains("..")&&!parts.contains(".");
    }
    void saveFavorites() const {
        if (!isolated) {
            QSettings s(QSettings::IniFormat,QSettings::UserScope,"tandem","folders");
            s.setValue("favorites",bookmarks);
        }
    }
public:
    explicit FileOps(QObject *p=nullptr):QObject(p) {
        isolated=QCoreApplication::arguments().contains("--fresh");
        if (!isolated) {
            QSettings s(QSettings::IniFormat,QSettings::UserScope,"tandem","folders");
            for (const auto &path:s.value("favorites").toStringList())
                if (clean(path)&&!bookmarks.contains(path)) bookmarks.append(path);
        }
    }
    ~FileOps() override { cancel(); }
    bool busy() const {return bool(cancellation);}
    QString progress() const {return current;}
    QVariantList devices() const {return volumes;}
    QStringList favorites() const {return bookmarks;}

    Q_INVOKABLE QString home() const {return QDir::homePath();}
    Q_INVOKABLE QString parent(const QString &path) const {
        if (!clean(path)) return home();
        return path=="/"?path:QFileInfo(path).absolutePath();
    }
    Q_INVOKABLE QString special(const QString &type) const {
        if (type=="trash") return "trash:///";
        if (type=="root") return "/";
        auto id=type=="desk"?QStandardPaths::DesktopLocation:type=="dl"?QStandardPaths::DownloadLocation:
                type=="pictures"?QStandardPaths::PicturesLocation:type=="documents"?QStandardPaths::DocumentsLocation:
                type=="music"?QStandardPaths::MusicLocation:type=="videos"?QStandardPaths::MoviesLocation:QStandardPaths::HomeLocation;
        return QStandardPaths::writableLocation(id);
    }
    Q_INVOKABLE QString url(const QString &path) const {
        return clean(path)?QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded):QString();
    }
    Q_INVOKABLE QStringList localPaths(const QVariantList &urls) const {
        QStringList list;
        for (const auto &v:urls) {
            const auto u=v.toUrl();
            if (u.isLocalFile()&&u.host().isEmpty()&&!u.hasQuery()&&!u.hasFragment()&&clean(u.toLocalFile()))
                list.append(u.toLocalFile());
        }
        list.removeDuplicates();
        return list;
    }
    Q_INVOKABLE QVariantMap info(const QString &path) const {
        struct stat st{};
        if (!clean(path)||::lstat(QFile::encodeName(path).constData(),&st)) return {};
        QFileInfo f(path);
        QVariantMap item=row(f);
        item["mode"]=int(st.st_mode&0777);
        item["owner"]=f.owner();item["group"]=f.group();
        item["mime"]=S_ISLNK(st.st_mode)?"inode/symlink":S_ISDIR(st.st_mode)?"inode/directory":
                     QMimeDatabase().mimeTypeForFile(f,QMimeDatabase::MatchExtension).name();
        item["readable"]=f.isReadable();item["writable"]=f.isWritable();
        item["target"]=f.isSymLink()?f.symLinkTarget():QString();
        item["regular"]=bool(S_ISREG(st.st_mode));
        return item;
    }
    Q_INVOKABLE QString historyIdentity(const QString &path) const {return localIdentity(path);}
    Q_INVOKABLE QString referenceIdentity(const QString &path) const {
        const auto ext=path.section('.',-1).toLower();
        if(!clean(path)||(ext!="png"&&ext!="jpg"&&ext!="jpeg"&&ext!="webp"))return {};
        struct open_how how{};
        how.flags=O_PATH|O_CLOEXEC;
        how.resolve=RESOLVE_NO_SYMLINKS|RESOLVE_NO_MAGICLINKS;
        FD fd(int(::syscall(SYS_openat2,AT_FDCWD,QFile::encodeName(path).constData(),&how,sizeof how)));
        return ReferenceImage::version(fd.value);
    }
    Q_INVOKABLE QString photoIdentity(const QString &path) const {
        const auto ext=path.section('.',-1).toLower();
        if (ext!="png" && ext!="jpg" && ext!="jpeg") return {};
        return localIdentity(path,true);
    }
    Q_INVOKABLE void listCollection(const QString &tag,const QString &place,const QVariantList &items) {
        auto obsolete=std::make_shared<Cancel>(false);
        reads.push("list:"+tag.section('#',0,0),[q=reads.q,tag,place,items,obsolete]{
            QVariantList result;
            for (const auto &record:items) {
                if (*obsolete) return;
                const auto item=record.toMap();
                const auto path=item.value("path").toString(),id=item.value("id").toString();
                if (id.isEmpty()||localIdentity(path)!=id) continue;
                auto entry=row(QFileInfo(path));
                entry["used"]=item.value("used").toLongLong();
                result.append(entry);
            }
            if (!*obsolete) q->post([tag,place,result](FileOps *o){emit o->listed(tag,place,result,{});});
        },obsolete);
    }
    Q_INVOKABLE void list(const QString &tag,const QString &path,bool hidden) {
        auto obsolete=std::make_shared<Cancel>(false);
        reads.push("list:"+tag.section('#',0,0),[q=reads.q,tag,path,hidden,obsolete]{
            QVariantList result;
            QString error,location=path;
            if (path=="trash:///") {
                for (const auto &bin:bins()) {
                    error=scan(bin.root+"/files",true,*obsolete,result,&bin);
                    if (!error.isEmpty()) break;
                }
            } else {
                // Let the kernel resolve ../ relative to the physical target
                // of a symlink. Never turn relative user input into a CWD path.
                if (!clean(path)&&path.startsWith('/')&&!path.contains(QChar(0)))
                    location=QFileInfo(path).canonicalFilePath();
                if (location.isEmpty()) error="目录不存在或无访问权限";
                else error=scan(location,hidden,*obsolete,result);
            }
            if (*obsolete) return;
            sorted(result);
            if (*obsolete) return;
            q->post([tag,location,result,error](FileOps *o){emit o->listed(tag,location,result,error);});
        },obsolete);
    }
    Q_INVOKABLE void favorite(const QString &path,bool add) {
        if (add) {
            if (!clean(path)||bookmarks.contains(path)) return;
            bookmarks.append(path);
        } else if (!bookmarks.removeAll(path)) return;
        saveFavorites();emit favoritesChanged();
    }
    Q_INVOKABLE void cancel() { if (cancellation) cancellation->store(true); }
    Q_INVOKABLE void mkdir(const QString &dir,const QString &name) {
        submit("新建文件夹",[=](const Cancel &,const Report &){
            if (!clean(dir)||!simpleName(name)) return Result::fail("请输入有效的文件夹名");
            const auto p=QDir(dir).filePath(name);
            if (::mkdir(QFile::encodeName(p).constData(),0777)) return failErrno();
            return Result::done("已创建文件夹",p);
        });
    }
    Q_INVOKABLE void rename(const QString &path,const QString &name) {
        submit("重命名",[=](const Cancel &,const Report &){
            if (!allowedSource(path)||!simpleName(name)) return Result::fail("请输入有效的名称");
            const auto target=QFileInfo(path).dir().filePath(name);
            if (path!=target) {
                int status=noReplace(path,target);
                if (status) return failErrno(status);
            }
            return Result::done("已重命名",target);
        });
    }
    Q_INVOKABLE void chmod(const QString &path,int mode) {
        submit("更改访问权限",[=](const Cancel &,const Report &){
            if (!clean(path)||path=="/"||mode<0||mode>0777) return Result::fail("无效的权限");
            FD fd(::open(QFile::encodeName(path).constData(),O_PATH|O_CLOEXEC|O_NOFOLLOW));
            struct stat st{};
            if (fd.value<0||::fstat(fd.value,&st)) return failErrno();
            if (!S_ISREG(st.st_mode)&&!S_ISDIR(st.st_mode)) return Result::fail("不能修改链接或特殊文件权限");
            if (st.st_mode&(S_ISUID|S_ISGID)) return Result::fail("请用系统工具修改带特殊权限的项目");
            auto ref=QByteArray("/proc/self/fd/")+QByteArray::number(fd.value);
            if (::chmod(ref.constData(),mode_t(mode)|(st.st_mode&S_ISVTX))) return failErrno();
            return Result::done("已更新权限",path);
        });
    }
    Q_INVOKABLE void transfer(const QStringList &sources,const QString &dest,bool move) {
        doTransfer(sources,dest,move);
    }
    Q_INVOKABLE void copy(const QStringList &sources,bool cut) {
        if (sources.isEmpty()) {emit finished(false,"请先选择文件",{});return;}
        QList<QUrl> urls;
        QByteArray gnome=cut?"cut":"copy";
        for (const auto &path:sources) {
            if (!allowedSource(path)) {emit finished(false,"无效的路径",{});return;}
            const auto u=QUrl::fromLocalFile(path);
            urls.append(u);
            gnome+='\n';gnome+=u.toEncoded();
        }
        auto *data=new QMimeData;
        data->setUrls(urls);
        data->setData("x-special/gnome-copied-files",gnome);
        data->setData("application/x-kde-cutselection",cut?"1":"0");
        cutData=cut?data:nullptr;
        QGuiApplication::clipboard()->setMimeData(data);
        emit finished(true,QString(cut?"已剪切 %1 项":"已复制 %1 项").arg(sources.size()),{});
    }
    Q_INVOKABLE void paste(const QString &dest) {
        auto *data=QGuiApplication::clipboard()->mimeData();
        QVariantList urls;
        if (data) for (const auto &u:data->urls()) urls.append(u);
        if (urls.isEmpty()&&data&&data->hasFormat("x-special/gnome-copied-files")) {
            const auto lines=data->data("x-special/gnome-copied-files").split('\n');
            for (int i=1;i<lines.size();++i) if (!lines[i].isEmpty()) urls.append(QUrl::fromEncoded(lines[i]));
        }
        const auto paths=localPaths(urls);
        if (paths.isEmpty()||paths.size()!=urls.size()) {
            emit finished(false,"剪贴板中没有可粘贴的本机文件",{});return;
        }
        // Never trust an arbitrary sender's cut marker to move user data.
        const bool move=cutData&&data==cutData;
        doTransfer(paths,dest,move,move?cutData:QPointer<QMimeData>());
    }
    Q_INVOKABLE void trash(const QStringList &paths) {
        batch("移入废纸篓",paths,[](const QString &src,const Cancel &cancel,const Report &){return trashOne(src,cancel);});
    }
    Q_INVOKABLE void restore(const QStringList &paths) {
        batch("正在还原",paths,[](const QString &src,const Cancel &,const Report &){return restoreOne(src);});
    }
    Q_INVOKABLE void open(const QString &path) {
        submit("正在打开",[=](const Cancel &cancel,const Report &){
            if (!clean(path)||!QFileInfo(path).exists()) return Result::fail("文件不存在");
            auto r=command("/usr/bin/gio",{"open","--",path},cancel);
            return r.ok?Result::done("已请求默认应用打开"):r;
        });
    }
    Q_INVOKABLE void refreshDevices() {
        if (!watchingDevices) watchDevices();
        deviceDelay.stop();
        if (refreshing) {refreshAgain=true;return;}
        refreshing=true;
        reads.push("volumes",[q=reads.q]{
            auto devices=findVolumes(q->stopping);
            q->post([devices](FileOps *o){
                o->refreshing=false;
                if (o->volumes!=devices) {o->volumes=devices;emit o->devicesChanged();}
                if (o->refreshAgain){o->refreshAgain=false;o->refreshDevices();}
            });
        });
    }
    Q_INVOKABLE void mount(const QString &device,const QString &identity) {
        submit("挂载设备",[=](const Cancel &cancel,const Report &){
            if (!device.startsWith("/dev/")||!clean(device)) return Result::fail("无效的设备名称");
            if (identity.isEmpty()) return Result::fail("无法确认设备身份，请刷新后重新选择");
            for (auto value:findVolumes(cancel)) {
                const auto v=value.toMap();
                if (v.value("device")!=device) continue;
                if (v.value("identity")!=identity||v.value("mounted").toBool()||!v.value("removable").toBool()) break;
                const auto result=QFileInfo("/usr/bin/udisksctl").isExecutable()
                    ?command("/usr/bin/udisksctl",{"mount","-b",device},cancel,nullptr,30000)
                    :command("/usr/bin/gio",{"mount","-d",device},cancel,nullptr,30000);
                return deviceResult(result,cancel,device,identity,true);
            }
            return Result::fail("设备或挂载状态已变化，请刷新后重新选择");
        },true);
    }
    Q_INVOKABLE void unmount(const QString &path,const QString &identity) {
        submit("卸载设备",[=](const Cancel &cancel,const Report &){
            if (!clean(path)) return Result::fail("无效的挂载点");
            for (auto value:findVolumes(cancel)) {
                const auto v=value.toMap();
                if (v.value("path")!=path||!v.value("mounted").toBool()) continue;
                const auto uri=v.value("uri").toString();
                bool shared=!uri.isEmpty();
                if (v.value("identity")!=identity||(!shared&&identity.isEmpty())) break;
                auto result=!shared&&QFileInfo("/usr/bin/udisksctl").isExecutable()
                   ?command("/usr/bin/udisksctl",{"unmount","-b",v.value("device").toString()},cancel,nullptr,30000)
                   :command("/usr/bin/gio",{"mount","-u","--",shared?uri:path},cancel,nullptr,30000);
                if (!shared) return deviceResult(result,cancel,v.value("device").toString(),identity,false);
                if (cancel) return Result::fail("已取消，请刷新设备核对状态");
                if (!result.ok) return Result::fail("网络卷卸载失败，请检查连接或稍后重试");
                return awaitShare({},path,cancel);
            }
            return Result::fail("设备或挂载点已变化，请刷新后重新选择");
        },true);
    }
    Q_INVOKABLE void connectShare(QString address,bool guest=false) {
        address=address.trimmed();
        QUrl uri(address,QUrl::StrictMode);
        if (!shareAllowed(uri)) {
            emit finished(false,"请输入 smb://主机/共享名 或 sftp://用户@主机，不要包含密码",{});
            return;
        }
        if (guest&&(uri.scheme()!="smb"||!uri.userInfo().isEmpty())) {
            emit finished(false,"访客连接仅适用于不含用户名的 SMB 共享",{});
            return;
        }
        submit("连接服务器",[uri,guest](const Cancel &cancel,const Report &){
            auto existing=sharePath(uri);
            if (cancel) return Result::fail("已取消");
            if (guest&&!existing.isEmpty()) return Result::fail("此共享已连接，请先卸载再以访客身份连接");
            if (!existing.isEmpty()) return Result::done("已连接",existing);
            QStringList args{"mount"};
            if (guest) args<<"--anonymous";
            args<<"--"<<uri.toString(QUrl::FullyEncoded);
            auto result=command("/usr/bin/gio",args,cancel,nullptr,25000);
            if (cancel) return Result::fail("已取消，请刷新设备核对状态");
            if (!result.ok) return Result::fail("连接失败，请检查网络、系统凭据和 GVFS 支持");
            return awaitShare(uri,{},cancel);
        },true);
    }
signals:
    void listed(QString tag,QString path,QVariantList entries,QString error);
    void finished(bool ok,QString message,QString path);
    void statusChanged();
    void devicesChanged();
    void favoritesChanged();
};
