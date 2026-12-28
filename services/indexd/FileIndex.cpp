#include "FileIndex.h"
#include "FileKind.h"
#include "Embedding.h"
#include "VisualQuery.h"
#include "ScreenText.h"
#include "ReferenceImage.h"
#include <QtCore>
#include <QImageReader>
#include <QColor>
#include <sqlite3.h>
#include <sys/inotify.h>
#include <utility>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <linux/openat2.h>
#include <fcntl.h>
#include <dirent.h>
#include <atomic>
#include <memory>
#include <cmath>
#include <algorithm>
#include <functional>
#include <queue>

namespace {
struct Fd {
    int value;
    explicit Fd(int n):value(n) {}
    ~Fd(){if(value>=0)::close(value);}
    Fd(const Fd&)=delete;
    Fd &operator=(const Fd&)=delete;
    void reset(int fd){if(value>=0)::close(value);value=fd;}
    int release(){int old=value;value=-1;return old;}
};
int openSafe(const QString &path, int flags) {
    if(!path.startsWith('/')||path.contains(QChar::Null))return -1;
    const auto p=QFile::encodeName(path);
    flags|=O_CLOEXEC|O_NOFOLLOW|O_NONBLOCK;
#ifdef SYS_openat2
    open_how h{};
    h.flags=flags;
    h.resolve=RESOLVE_NO_SYMLINKS|RESOLVE_NO_MAGICLINKS;
    const int fd=int(::syscall(SYS_openat2, AT_FDCWD,p.constData(),&h,sizeof(h)));
    if(fd>=0 || errno!=ENOSYS)return fd;
#endif
    if(QFileInfo(path).canonicalFilePath()!=path)return -1;
    return ::open(p.constData(),flags);
}
bool below(const QString &path,const QString &dir){
    return path==dir||path.startsWith(dir+"/");
}
bool excluded(const QString &name){
    static const QSet<QString> privateNames={"node_modules","__pycache__","credentials","secrets","private keys","id_rsa","id_ed25519","id_dsa","desktop.ini","passwords","cache","trash"};
    static const QSet<QString> extensions={"key","pem","p12","pfx","kdbx","kdb","jks","gpg","asc","ovpn","ppk","wallet","keystore"};
    return name.startsWith('.')||name.endsWith('~')||privateNames.contains(name.toLower())||
        extensions.contains(name.section('.',-1).toLower());
}
bool allowedRootName(const QString &dir){
    if(dir.isEmpty()||dir=="/"||dir=="/home"||dir=="/tmp"||dir=="/media"||dir=="/mnt")return false;
    for(const QString &base:QStringList{"/dev","/sys","/proc","/boot","/var","/etc","/root","/usr","/run/user"})
        if(below(dir,base))return false;
    for(const QString &part:dir.split('/',Qt::SkipEmptyParts))
        if(excluded(part))return false;
    return QDir::cleanPath(dir)==dir;
}
// Bind a selection to a directory, not the spelling of its path. Birth time
// distinguishes recycled inode numbers on filesystems which provide it.
QString rootKey(int fd){
    struct statx st{};
    if(fd<0||statx(fd,"",AT_EMPTY_PATH,STATX_INO|STATX_BTIME,&st)||
       !(st.stx_mask&STATX_INO)||faccessat(fd,".",X_OK,AT_EACCESS))return {};
    QString id=QString("%1:%2:%3").arg(st.stx_dev_major).arg(st.stx_dev_minor).arg(st.stx_ino);
    if(st.stx_mask&STATX_BTIME)
        id+=QString(":%1:%2").arg(st.stx_btime.tv_sec).arg(st.stx_btime.tv_nsec);
    return id;
}
QString selectedKey(const QString &path){
    if(!allowedRootName(path))return {};
    Fd fd(openSafe(path,O_RDONLY|O_DIRECTORY));
    return rootKey(fd.value);
}
int beneath(int base,const QByteArray &name,int flags){
    open_how h{};
    h.flags=flags|O_CLOEXEC|O_NONBLOCK|O_NOFOLLOW;
    h.resolve=RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS|RESOLVE_NO_MAGICLINKS|RESOLVE_NO_XDEV;
    return int(::syscall(SYS_openat2,base,name.constData(),&h,sizeof h));
}
QString ocrLanguage(){
    if(!QFileInfo("/usr/bin/tesseract").isExecutable())return {};
    QStringList langs;
    const QString configured=qEnvironmentVariable("TESSDATA_PREFIX");
    QStringList dirs{"/usr/share/tesseract-ocr/5/tessdata","/usr/share/tessdata"};
    if(!configured.isEmpty())dirs=QStringList{configured};
    for(auto lang:{"chi_sim","eng","chi_tra"}){
        for(const QString &root:dirs)
            if(QFileInfo(QDir(root).filePath(QString(lang)+".traineddata")).isReadable()){langs<<lang;break;}
    }
    return langs.join('+');
}
struct SqlError { int code; };
void check(int rc){if(rc!=SQLITE_OK)throw SqlError{rc};}
struct Statement {
    sqlite3_stmt *p=nullptr;
    Statement(sqlite3 *db,const char *sql){check(sqlite3_prepare_v2(db,sql,-1,&p,nullptr));}
    ~Statement(){sqlite3_finalize(p);}
    Statement(const Statement&)=delete;
    void bind(int i,const QString &s){auto bytes=s.toUtf8();check(sqlite3_bind_text(p,i,bytes.constData(),bytes.size(),SQLITE_TRANSIENT));}
    void bind(int i,qint64 n){check(sqlite3_bind_int64(p,i,n));}
    void bind(int i,const QByteArray &b){check(sqlite3_bind_blob(p,i,b.constData(),b.size(),SQLITE_TRANSIENT));}
    bool row(){
        int r=sqlite3_step(p);
        if(r==SQLITE_ROW)return true;
        if(r!=SQLITE_DONE)throw SqlError{r};
        return false;
    }
    void run(){while(row()){}}
    qint64 number(int i) const{return sqlite3_column_int64(p,i);}
    QString text(int i) const{return QString::fromUtf8(reinterpret_cast<const char*>(sqlite3_column_text(p,i)));}
    QByteArray bytes(int i) const{return QByteArray(static_cast<const char*>(sqlite3_column_blob(p,i)),sqlite3_column_bytes(p,i));}
    void reset(){check(sqlite3_reset(p));}
};
void sql(sqlite3 *db,const char *s){check(sqlite3_exec(db,s,nullptr,nullptr,nullptr));}
struct Transaction {
    sqlite3 *db;
    explicit Transaction(sqlite3 *d):db(d){sql(db,"begin");}
    void commit(){sql(db,"commit");db=nullptr;}
    ~Transaction(){if(db)sqlite3_exec(db,"rollback",nullptr,nullptr,nullptr);}
};
qint64 ns(timespec ts){return qint64(ts.tv_sec)*1000000000LL+ts.tv_nsec;}

// The five SQLite fields always appear together in this order. A path and
// ctime alone are ambiguous after a same-tick directory exchange.
struct Stamp {
    qint64 dev,ino,size,mtime,ctime;
    static Stamp of(const struct stat &st){
        return {qint64(st.st_dev),qint64(st.st_ino),st.st_size,ns(st.st_mtim),ns(st.st_ctim)};
    }
    static Stamp read(const Statement &q,int i){
        return {q.number(i),q.number(i+1),q.number(i+2),q.number(i+3),q.number(i+4)};
    }
    bool operator==(const Stamp &b)const{
        return dev==b.dev&&ino==b.ino&&size==b.size&&mtime==b.mtime&&ctime==b.ctime;
    }
    bool valid(int fd,bool directory,struct stat &st)const{
        return fd>=0&&!fstat(fd,&st)&&(directory?S_ISDIR(st.st_mode):S_ISREG(st.st_mode))&&
               ino!=0&&*this==of(st);
    }
};

// Debian provides ICU separately from Qt. Use a local handle for ICU's
// versioned C symbols, so the optional transliterator can be absent.
class Pinyin {
    QLibrary lib;
    using Open=void*(*)(const ushort*,int32_t,int,const ushort*,int32_t,void*,int32_t*);
    using Close=void(*)(void*);
    using Convert=void(*)(void*,ushort*,int32_t*,int32_t,int32_t,int32_t*,int32_t*);
    Close close=nullptr;
    Convert convert=nullptr;
    void *handle=nullptr;
    bool tried=false;
    void init(){
        tried=true;
        const QString rules="Han-Latin;Latin-ASCII;Lower";
        for(int i=80;i>=72;--i){
            lib.setFileNameAndVersion("icui18n",i);
            if(!lib.load())continue;
            const QByteArray suffix="_"+QByteArray::number(i);
            auto open=reinterpret_cast<Open>(lib.resolve(("utrans_openU"+suffix).constData()));
            close=reinterpret_cast<Close>(lib.resolve(("utrans_close"+suffix).constData()));
            convert=reinterpret_cast<Convert>(lib.resolve(("utrans_transUChars"+suffix).constData()));
            int32_t status=0;
            if(open&&close&&convert)handle=open(rules.utf16(),rules.size(),0,nullptr,0,nullptr,&status);
            break;
        }
    }
public:
    ~Pinyin(){if(handle&&close)close(handle);}
    QString operator()(const QString &name){
        if(!std::any_of(name.cbegin(),name.cend(),[](QChar c){return c.script()==QChar::Script_Han;}))return {};
        if(!tried)init();
        if(!handle)return {};
        int32_t n=name.size(),limit=n,rc=0;
        QString s(name);s.resize(n*10+32);
        convert(handle,reinterpret_cast<ushort*>(s.data()),&n,s.size(),0,&limit,&rc);
        if(rc>0||n<=0||n>s.size())return {};
        s.truncate(n);
        QString initials,flat;
        for(const QString &piece:s.split(' ',Qt::SkipEmptyParts)){
            initials+=piece.left(1);flat+=piece;
        }
        return flat+" "+initials;
    }
};
QString terms(const QString &text){
    QString result;result.reserve(text.size()*2);
    for(QChar c:text){
        if(c.script()==QChar::Script_Han){result+=' ';result+=c;result+=' ';}
        else if(c.isLetterOrNumber())result+=c.toLower();
        else result+=' ';
    }
    return result.simplified();
}
QString ftsQuery(QString q){
    QStringList parts;
    for(const QString &word:q.split(' ',Qt::SkipEmptyParts)){
        auto t=terms(word);
        if(!t.isEmpty())parts<<("\""+t+"\"");
    }
    return parts.mid(0,12).join(" AND ");
}
// Exact subsequence or a single edit within a substring. Keep the cost
// bounded for pathological filenames and pasted search strings.
bool fuzzy(const QString &s,const QString &q){
    if(q.size()<2||q.size()>48||s.size()+1<q.size())return false;
    int i=0;
    for(auto c:s)if(c==q[i]&&++i==q.size())return true;
    if(q.size()<3)return false;
    int a[49]={0};
    for(int j=1;j<=q.size();j++)a[j]=j;
    for(auto c:s){
        int prev=0;
        for(int j=1;j<=q.size();j++){
            const int orig=a[j];
            a[j]=std::min({a[j-1]+1,orig+1,prev+(c==q[j-1]?0:1)});
            prev=orig;
        }
        if(a[q.size()]<=1)return true;
    }
    return false;
}
QImage decode(const QByteArray &data){
    QBuffer source;source.setData(data);source.open(QIODevice::ReadOnly);
    QImageReader reader(&source);
    const auto fmt=reader.format();
    if(fmt!="png"&&fmt!="jpeg"&&fmt!="webp"&&fmt!="bmp")return {};
    const auto sz=reader.size();
    if(sz.width()<1||sz.height()<1||sz.width()>22000||sz.height()>22000||
       qint64(sz.width())*sz.height()>32000000)return {};
    if(sz.width()>1600||sz.height()>1600)reader.setScaledSize(sz.scaled(1600,1600,Qt::KeepAspectRatio));
    reader.setAutoTransform(true);
    return reader.read();
}
QByteArray readBounded(int fd,qint64 limit,qint64 take){
    struct stat st{};
    if(fd<0||fstat(fd,&st)||!S_ISREG(st.st_mode)||st.st_size<=0||st.st_size>limit)return {};
    QFile f;
    if(!f.open(fd,QIODevice::ReadOnly,QFileDevice::DontCloseHandle))return {};
    auto bytes=f.read(take);
    f.close();
    return bytes;
}
QByteArray visual(const QImage &im){
    if(im.isNull())return {};
    QImage tiny=im.scaled(8,8,Qt::IgnoreAspectRatio,Qt::SmoothTransformation);
    QByteArray sig(192+64,0);
    for(int j=0;j<64;j++){
        auto c=tiny.pixelColor(j%8,j/8);
        sig[j*3]=char(c.red());sig[j*3+1]=char(c.green());sig[j*3+2]=char(c.blue());
        int b=192+(c.red()/64)*16+(c.green()/64)*4+c.blue()/64;
        sig[b]=char(int(sig[b])+1);
    }
    return sig;
}
double compareVisual(const QByteArray &a,const QByteArray &b){
    if(a.size()!=256||b.size()!=256)return -1;
    int pixels=0,hist=0;
    for(int i=0;i<256;i++)(i<192?pixels:hist)+=qAbs(int(uchar(a[i]))-int(uchar(b[i])));
    return 1-.66*pixels/(192.*255)-.34*hist/128.;
}
struct Query {
    QString original,key,kind,color;
    VisualQuery composition;
    bool inDownloads=false;
    qint64 start=0,end=0;
    explicit Query(QString q):original(q.left(160).simplified().toLower()),key(original){
        QDate today=QDate::currentDate();
        QDate a,b;
        auto take=[&](const QString &s){if(!key.contains(s))return false;key.remove(s);return true;};
        if(take("上个月")||take("上月")){b=QDate(today.year(),today.month(),1);a=b.addMonths(-1);}
        else if(take("这个月")||take("本月")){a=QDate(today.year(),today.month(),1);b=a.addMonths(1);}
        else if(take("上周")||take("上星期")){b=today.addDays(1-today.dayOfWeek());a=b.addDays(-7);}
        else if(take("本周")||take("这周")){a=today.addDays(1-today.dayOfWeek());b=a.addDays(7);}
        else if(take("昨天")){a=today.addDays(-1);b=today;}
        else if(take("今天")){a=today;b=today.addDays(1);}
        else if(take("最近七天")||take("近7天")){a=today.addDays(-6);b=today.addDays(1);}
        if(a.isValid()){start=a.startOfDay().toMSecsSinceEpoch();end=b.startOfDay().toMSecsSinceEpoch();}
        // The final noun identifies the result type. In "文件夹图标" the
        // folder is the subject of an image, not a directory filter.
        if(key.endsWith("图标"))kind="photo";
        else if(key.size()>2 && key.endsWith("截图")){key.chop(2);kind="photo";}
        else if(take("图片")||take("照片")||take("壁纸")||take("图像"))kind="photo";
        else if(take("文档")||take("文稿"))kind="doc";
        else if(take("视频"))kind="video";
        else if(take("音频")||take("音乐"))kind="audio";
        else if(take("压缩包"))kind="archive";
        else if(take("文件夹"))kind="folder";
        QString terms=key;
        terms.remove("下载目录");
        for(auto s:{"帮我","查找","找到","找出","搜索","下载的","收到的","拍摄的","拍的","保存的","所有","修改的"})terms.remove(s);
        if(terms.startsWith("找"))terms.remove(0,1);
        if(kind.isEmpty()||kind=="photo"){
            composition=VisualQuery::parse(terms,kind=="photo");
            if(!composition.empty()){kind="photo";terms.clear();}
            else for(auto c:QString("黑白灰红橙黄绿青蓝紫粉")){
                if(!terms.contains(QString(c)+"色"))continue;
                color=c;kind="photo";terms.remove(QString(c)+"色");break;
            }
        }
        if(!kind.isEmpty()||start){
            inDownloads=key.contains("下载的")||key.contains("下载目录");
            key=terms.trimmed();
            if(key.endsWith("的"))key.chop(1);
            if(key.startsWith("的"))key.remove(0,1);
        }
        key=key.simplified();
    }
};
} // namespace

class IndexWorker final : public QObject {
    struct Scan {
        QString path;
        DIR *directory=nullptr;
        bool recursive=false;
        QSet<QString> seen;
        ~Scan(){if(directory)closedir(directory);}
    };
    struct Result {
        double score;
        qint64 id;
        QString path,reason;
        bool literal=false;
        float screenSimilarity=-1;
        float photoSimilarity=-1;
        bool operator<(const Result &r)const{return score>r.score;}
    };
    FileIndex *ui;
    sqlite3 *db=nullptr;
    quint64 epoch=0;
    bool paused=false,ocr=false,fresh=false,limited=false,workActive=false;
    QString root,storage,language,config;
    QQueue<QPair<QString,bool>> dirs;
    struct Pending {QString path;Stamp stamp;};
    QQueue<Pending> pending;
    QSet<QString> dirty;
    std::unique_ptr<Scan> scan;
    QHash<int,QString> watches;
    QHash<QString,int> watchIds;
    QSocketNotifier *notify=nullptr;
    int changes=-1;
    dev_t rootDevice=0;
    QString rootIdentity;
    // Re-open the configured name and check the grant on the descriptor
    // used for lookup. Never follow a moved watch outside the chosen tree.
    int openIndexed(const QString &path,bool directory) const {
        if(rootIdentity.isEmpty()||!below(path,root))return -1;
        Fd base(openSafe(root,O_RDONLY|O_DIRECTORY));
        if(rootKey(base.value)!=rootIdentity)return -1;
        if(path==root)return directory?base.release():-1;
        const auto rel=QFile::encodeName(path.mid(root.size()+1));
        // A searchable (execute-only) ancestor must not expose cached names
        // after the user lost permission to enumerate its contents.
        for(int i=rel.indexOf('/');i>=0;i=rel.indexOf('/',i+1)){
            Fd parent(beneath(base.value,rel.left(i),O_RDONLY|O_DIRECTORY));
            if(parent.value<0)return -1;
        }
        Fd result(beneath(base.value,rel,O_RDONLY|(directory?O_DIRECTORY:0)));
        if(directory&&(result.value<0||faccessat(result.value,".",X_OK,AT_EACCESS)))return -1;
        return result.release();
    }
    bool currentRoot(){
        if(!rootIdentity.isEmpty()&&selectedKey(root)==rootIdentity)return true;
        clearWork();closeDb();rootIdentity.clear();
        QMetaObject::invokeMethod(ui,[u=ui,v=epoch]{
            if(u->generation==v)u->detach();
        },Qt::QueuedConnection);
        return false;
    }
    int known=0;
    QElapsedTimer recentUpdate;
    Embedding embed;
    Pinyin transliterate;
    QTimer *tick,*recheck;
    bool abort() const {return stop.load()||epoch!=wanted.load();}
    bool embedOcr() const {return ocr && !language.isEmpty() && embed.hasText();}
    QString vectorVersion(bool photo) const {
        // Do not re-encode documents when only the screenshot pipeline changes.
        auto version=embed.version();
        if(photo && ocr && language.contains("chi_"))version+="/cjk-tsv-2";
        if(photo && embedOcr())version+="/ocr-text-1";
        return version;
    }
    template<typename F> void protect(F f){
        try{f();}
        catch(const SqlError &e){
            clearWork();
            closeDb();
            publish(e.code==SQLITE_FULL?"索引空间不足":"搜索索引暂不可用 · 请检查存储和 SQLite FTS5",false);
        }
    }
    void publish(const QString &text,bool busy,bool complete=false){
        if(abort())return;
        workActive=busy;
        recentUpdate.start();
        QString model=embed.error();
        if(model.isEmpty())model=embed.enabled()?(embed.hasImage()&&embed.hasText()?"本机图文模型":embed.hasText()?"本机文本模型":"本机图像模型"):"本地关键词与图像特征";
        const int n=known;
        QMetaObject::invokeMethod(ui,[u=ui,v=epoch,text,busy,n,model,complete]{
            if(u->generation!=v)return;
            u->message=text;u->working=busy;u->total=n;u->model=model;
            emit u->changed();
            if(complete)emit u->refreshed();
        },Qt::QueuedConnection);
    }
    void closeDb(){
        if(db){sqlite3_close_v2(db);db=nullptr;}
        root.clear();known=0;
    }
    void clearWork(){
        tick->stop();recheck->stop();dirs.clear();pending.clear();scan.reset();dirty.clear();
        delete notify;notify=nullptr;
        if(changes>=0){::close(changes);changes=-1;}
        watches.clear();watchIds.clear();
        limited=false;embed.idle();
    }
    void watch(const QString &dir){
        if(changes<0)return;
        const auto self=IN_DONT_FOLLOW|IN_ONLYDIR|IN_ATTRIB|IN_DELETE_SELF|IN_MOVE_SELF|IN_UNMOUNT;
        const auto contents=IN_CREATE|IN_MOVED_FROM|IN_MOVED_TO|IN_CLOSE_WRITE|IN_DELETE;
        int wd=::inotify_add_watch(changes,QFile::encodeName(dir).constData(),
                                   self|(paused?0:contents));
        if(wd>=0){
            if(watches.contains(wd))watchIds.remove(watches.value(wd));
            watches.insert(wd,dir);watchIds.insert(dir,wd);
        }else limited=true;
    }
    void readChanges(){
        alignas(inotify_event) char buffer[32768];
        for(int part=0;part<16;++part){
            auto bytes=::read(changes,buffer,sizeof(buffer));
            if(bytes<=0)break;
            for(ssize_t at=0;at<bytes;){
                auto *event=reinterpret_cast<const inotify_event*>(buffer+at);
                at+=sizeof(inotify_event)+event->len;
                if(event->mask&IN_Q_OVERFLOW){dirty.insert(root);limited=true;continue;}
                if(event->mask&IN_IGNORED){
                    auto path=watches.take(event->wd);
                    if(watchIds.value(path,-1)==event->wd)watchIds.remove(path);
                    continue;
                }
                auto dir=watches.value(event->wd);
                if(dir.isEmpty())continue;
                if(event->len){
                    if(paused)continue;
                    auto name=QFile::decodeName(event->name);
                    if(excluded(name)||below(dir+"/"+name,storage)||below(dir+"/"+name,config))continue;
                }
                if(event->mask&(IN_DELETE_SELF|IN_MOVE_SELF|IN_UNMOUNT)){
                    if(dir!=root)dir=QFileInfo(dir).path();
                }
                dirty.insert(dir);
            }
        }
        if(!dirty.isEmpty()&&!recheck->isActive())recheck->start(490);
    }
    void processChanges(){
        if(abort()||!db||!currentRoot())return;
        if(paused){dirty.clear();return;}
        if(limited&&dirty.contains(root)){
            clearWork();start();return;
        }
        for(const auto &path:dirty)dirs.enqueue({path,false});
        dirty.clear();
        if(!workActive)publish("正在同步更改",true);
        if(!tick->isActive())tick->start(0);
    }
    void start(){
        if(abort())return;
        changes=inotify_init1(IN_CLOEXEC|IN_NONBLOCK);
        if(changes>=0){
            notify=new QSocketNotifier(changes,QSocketNotifier::Read,this);
            connect(notify,&QSocketNotifier::activated,this,[this]{readChanges();});
        }else limited=true;
        if(paused){
            // Only watch the grant itself. No content scan or model while paused.
            watch(root);
            if(currentRoot())publish("后台索引已暂停",false,true);
            return;
        }
        dirs.enqueue({root,true});
        publish("正在整理文件",true);tick->start(0);
    }
    QString dbName()const{return storage+"/local-v1.sqlite";}
    void forget(){
        closeDb();
        if(fresh||storage.isEmpty())return;
        // Pin the private directory. A missing entry is fine, but permission
        // errors must not be mistaken for an empty cache.
        Fd folder(openSafe(storage,O_DIRECTORY|O_RDONLY));
        if(folder.value<0&&errno==ENOENT)return;
        struct stat st{};
        if(folder.value<0||fstat(folder.value,&st)||st.st_uid!=getuid())
            throw SqlError{SQLITE_PERM};
        for(const auto *name:{"local-v1.sqlite","local-v1.sqlite-journal","local-v1.sqlite-wal","local-v1.sqlite-shm"}){
            if(fstatat(folder.value,name,&st,AT_SYMLINK_NOFOLLOW)){
                if(errno==ENOENT)continue;
                throw SqlError{SQLITE_PERM};
            }
            if(!S_ISREG(st.st_mode)||st.st_uid!=getuid()||unlinkat(folder.value,name,0))
                throw SqlError{SQLITE_PERM};
        }
    }
    void initDb(const QString &dir){
        if(!fresh){
            if(!QDir().mkpath(storage))throw SqlError{SQLITE_PERM};
            QFileInfo info(storage);
            if(!info.isDir()||info.isSymLink()||info.ownerId()!=getuid())throw SqlError{SQLITE_PERM};
            if((info.permissions()&(QFileDevice::ReadGroup|QFileDevice::ReadOther|QFileDevice::WriteGroup|QFileDevice::WriteOther|QFileDevice::ExeGroup|QFileDevice::ExeOther))&&
                !QFile::setPermissions(storage,QFileDevice::ReadOwner|QFileDevice::WriteOwner|QFileDevice::ExeOwner))
                throw SqlError{SQLITE_PERM};
            if(!QFileInfo::exists(dbName())){
                Fd fd(::open(QFile::encodeName(dbName()).constData(),O_CREAT|O_WRONLY|O_EXCL|O_NOFOLLOW|O_CLOEXEC,0600));
                if(fd.value<0)throw SqlError{SQLITE_PERM};
            }
            QFileInfo f(dbName());
            if(!f.isFile()||f.isSymLink()||f.ownerId()!=getuid())throw SqlError{SQLITE_PERM};
        }
        check(sqlite3_open_v2(fresh?":memory:":QFile::encodeName(dbName()).constData(),&db,
            SQLITE_OPEN_READWRITE|SQLITE_OPEN_CREATE|SQLITE_OPEN_NOMUTEX|SQLITE_OPEN_NOFOLLOW,nullptr));
        sqlite3_busy_timeout(db,450);
        sql(db,
            "PRAGMA temp_store=MEMORY;PRAGMA secure_delete=ON;PRAGMA cache_size=-4096;"
            "CREATE TABLE IF NOT EXISTS meta(root TEXT,lang TEXT);"
            "CREATE TABLE IF NOT EXISTS files(id INTEGER PRIMARY KEY,path TEXT NOT NULL UNIQUE,parent TEXT NOT NULL,"
            "name TEXT NOT NULL,kind TEXT,size INTEGER,mtime INTEGER,ctime INTEGER,py TEXT,signature BLOB,hue TEXT,vec BLOB,"
            "version TEXT,body TEXT,ocr_vec BLOB,dev INTEGER,ino INTEGER);"
            "CREATE INDEX IF NOT EXISTS at_dir ON files(parent);"
            "CREATE INDEX IF NOT EXISTS modified ON files(mtime DESC);"
            "CREATE VIRTUAL TABLE IF NOT EXISTS contents USING fts5(body,tokenize='unicode61');");
        QSet<QString> columns;
        {
            Statement schema(db,"PRAGMA table_info(files)");
            while(schema.row())columns.insert(schema.text(1));
        }
        if(!columns.contains("ocr_vec"))sql(db,"ALTER TABLE files ADD COLUMN ocr_vec BLOB");
        // NULL identities never match. Do not backfill from the current path.
        if(!columns.contains("dev"))sql(db,"ALTER TABLE files ADD COLUMN dev INTEGER");
        if(!columns.contains("ino"))sql(db,"ALTER TABLE files ADD COLUMN ino INTEGER");
        bool wrong=false,empty=false;
        {
            Statement test(db,"select root,lang from meta limit 1");
            empty=!test.row();wrong=!empty&&(test.text(0)!=dir||test.text(1)!=language);
        }
        if(wrong){forget();initDb(dir);return;}
        if(empty){
            Statement put(db,"insert into meta(root,lang)values(?1,?2)");
            put.bind(1,dir);put.bind(2,language);put.run();
        }
        Statement count(db,"select count(*) from files");
        count.row();known=count.number(0);
        root=dir;
    }
    void removePath(const QString &path){
        // An inotify watch follows an inode even after it moves outside
        // the selected tree. Drop stale subtrees as soon as they disappear.
        if(changes>=0&&watchIds.contains(path)){
            for(auto it=watches.begin();it!=watches.end();){
                if(below(it.value(),path)){
                    inotify_rm_watch(changes,it.key());
                    watchIds.remove(it.value());
                    it=watches.erase(it);
                }else ++it;
            }
        }
        // The range covers the directory marker and its children only.
        for(const auto &request:{
            "delete from contents where rowid in (select id from files where path=?1 or (path>=?2 and path<?3))",
            "delete from files where path=?1 or (path>=?2 and path<?3)"}){
            Statement stmt(db,request);
            stmt.bind(1,path);stmt.bind(2,path+"/");stmt.bind(3,path+"0");stmt.run();
        }
        known-=sqlite3_changes(db);
    }
    void finishDirectory(){
        auto parent=scan->path;
        Statement old(db,"select path from files where parent=?1");
        old.bind(1,parent);
        QStringList gone;
        while(old.row()){
            auto path=old.text(0);
            if(!scan->seen.contains(path))gone.append(path);
        }
        for(const QString &path:gone)removePath(path);
        scan.reset();
    }
    bool openDirectory(){
        auto job=dirs.dequeue();
        Fd fd(openIndexed(job.first,true));
        struct stat st{};
        if(fd.value<0||fstat(fd.value,&st)||st.st_dev!=rootDevice){
            if(job.first!=root)removePath(job.first);
            else {clearWork();publish("索引目录不可用",false);}
            return false;
        }
        auto *dir=fdopendir(fd.value);
        if(!dir){limited=true;return false;}
        fd.release();
        scan.reset(new Scan{job.first,dir,job.second,{}});
        watch(job.first);
        return true;
    }
    void scanBatch(){
        // readdir can keep a moved subtree alive across multiple event-loop
        // ticks. Never continue enumerating an obsolete directory handle.
        if(scan){
            Fd current(openIndexed(scan->path,true));
            struct stat now{},original{};
            if(current.value<0||fstat(current.value,&now)||fstat(dirfd(scan->directory),&original)||
               now.st_ino!=original.st_ino||now.st_dev!=original.st_dev){
                dirs.enqueue({scan->path,true});
                scan.reset();
            }
        }
        Transaction tx(db);
        Statement old(db,"select dev,ino,size,mtime,ctime,kind,version from files where path=?1");
        Statement add(db,"insert into files(path,parent,name,kind,size,mtime,ctime,py,version,dev,ino) values(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)");
        QElapsedTimer budget;budget.start();
        for(int part=0;part<450&&!abort()&&budget.elapsed()<32;++part){
            if(!scan){
                if(dirs.isEmpty())break;
                if(!openDirectory())continue;
            }
            errno=0;
            auto *entry=readdir(scan->directory);
            if(!entry){
                if(errno){limited=true;scan.reset();}
                else finishDirectory();
                continue;
            }
            QString name=QFile::decodeName(entry->d_name);
            if(excluded(name)||QFile::encodeName(name)!=entry->d_name)continue;
            QString path=scan->path+"/"+name;
            if(below(path,storage)||below(path,config))continue;
            struct stat st{};
            if(fstatat(dirfd(scan->directory),entry->d_name,&st,AT_SYMLINK_NOFOLLOW)||st.st_dev!=rootDevice)continue;
            bool isDir=S_ISDIR(st.st_mode);
            if(!isDir&&!S_ISREG(st.st_mode))continue;
            if(faccessat(dirfd(scan->directory),entry->d_name,isDir?(X_OK|R_OK):R_OK,AT_EACCESS))continue;
            scan->seen.insert(path);
            old.bind(1,path);
            bool existed=old.row();
            QString kind=isDir?"folder":fileKind(QFileInfo(path));
            const auto stamp=Stamp::of(st);
            const bool sameObject=existed&&old.number(0)==stamp.dev&&old.number(1)==stamp.ino;
            bool same=sameObject&&Stamp::read(old,0)==stamp&&old.text(5)==kind;
            bool retry=same&&(kind=="doc"||kind=="photo")&&old.text(6)!=vectorVersion(kind=="photo");
            bool knownDir=existed&&old.text(5)=="folder";
            old.reset();
            if(isDir&&(scan->recursive||!knownDir||!same))dirs.enqueue({path,true});
            if(same&&!retry)continue;
            if(existed){
                if(knownDir&&isDir&&sameObject){
                    Statement upd(db,"update files set mtime=?1,ctime=?2,size=?4 where path=?3");
                    upd.bind(1,ns(st.st_mtim));upd.bind(2,ns(st.st_ctim));upd.bind(3,path);upd.bind(4,st.st_size);upd.run();
                    continue;
                }
                removePath(path);
            }
            bool extract=!isDir&&(kind=="photo"||kind=="doc");
            add.bind(1,path);add.bind(2,scan->path);add.bind(3,name);add.bind(4,kind);
            add.bind(5,st.st_size);add.bind(6,ns(st.st_mtim));add.bind(7,ns(st.st_ctim));
            add.bind(8,transliterate(QFileInfo(name).completeBaseName()));
            add.bind(9,extract?QStringLiteral("pending"):embed.version());
            add.bind(10,stamp.dev);add.bind(11,stamp.ino);
            add.run();add.reset();++known;
            if(extract)pending.enqueue({path,stamp});
        }
        tx.commit();
    }
    QString subprocess(const QString &program,const QStringList &args,const QByteArray &input,
                       int timeout=5500,int limit=128*1024){
        if(input.isEmpty()||!QFileInfo(program).isExecutable())return {};
        QProcess proc;
        QProcessEnvironment env;
        env.insert("LC_ALL","C.UTF-8");
        env.insert("OMP_THREAD_LIMIT","1");
        env.insert("PATH","/usr/bin:/bin");
        if(program=="/usr/bin/tesseract"&&qEnvironmentVariableIsSet("TESSDATA_PREFIX"))
            env.insert("TESSDATA_PREFIX",qEnvironmentVariable("TESSDATA_PREFIX"));
        proc.setProcessEnvironment(env);
        proc.setStandardErrorFile(QProcess::nullDevice());
        proc.start(program,args);
        if(!proc.waitForStarted(900))return {};
        proc.write(input);proc.closeWriteChannel();
        QElapsedTimer time;time.start();
        while(proc.state()!=QProcess::NotRunning){
            if(abort()||time.elapsed()>timeout||proc.bytesAvailable()>512*1024){
                proc.kill();proc.waitForFinished(600);return {};
            }
            proc.waitForFinished(50);
        }
        return proc.exitStatus()==QProcess::NormalExit && proc.exitCode()==0?
            QString::fromUtf8(proc.read(limit)):QString();
    }
    QString readScreen(const QByteArray &png){
        const QString bin="/usr/bin/tesseract";
        const QStringList base={"stdin","stdout","-l",language,"--psm"};
        if(!language.contains("chi_"))return subprocess(bin,base+QStringList{"11"},png);
        QElapsedTimer budget;budget.start();
        const auto recognize=[&](QString mode,int ms){
            return ScreenText::parse(subprocess(bin,base+QStringList{mode,"-c","tessedit_create_tsv=1"},
                                                 png,ms,512*1024));
        };
        auto sparse=recognize("11",5500);
        const int left=5500-int(budget.elapsed());
        if(sparse.retryAsBlock() && left>=500 && !abort()){
            const auto block=recognize("6",left);
            if(sparse.prefer(block)){
                auto tail=block.continuation(sparse);
                const int remaining=5500-int(budget.elapsed());
                if(tail.isEmpty()&&block.weakEnd()&&remaining>=500&&!abort())
                    tail=block.continuation(recognize("4",remaining));
                return block.body+tail;
            }
        }
        return sparse.body;
    }
    struct Update {Pending job;QString body;QByteArray sig,vec,ocrVec;bool retry=false,photo=false;};
    QByteArray source(const Pending &job,qint64 limit,qint64 take){
        Fd fd(openIndexed(job.path,false));
        struct stat st{};
        if(!job.stamp.valid(fd.value,false,st))return {};
        auto bytes=readBounded(fd.value,limit,take);
        return job.stamp.valid(fd.value,false,st)?bytes:QByteArray();
    }
    Update extractFile(const Pending &job){
        Update out{job,{},{},{},{}};
        const auto &path=job.path;
        QFileInfo info(path);
        out.photo=fileKind(info)=="photo";
        if(out.photo){
            auto image=decode(source(job,33554432,33554432));
            if(!image.isNull()){
                out.sig=visual(image);
                if(ocr&&!language.isEmpty()&&!abort()){
                    QByteArray png;
                    QBuffer dst(&png);dst.open(QIODevice::WriteOnly);
                    if(image.save(&dst,"PNG"))out.body=readScreen(png);
                }
                if(embed.hasImage()&&!abort()){
                    out.vec=embed.image(image);out.retry=out.vec.isEmpty();
                }
                if(embedOcr()&&!out.body.trimmed().isEmpty()&&!abort()){
                    // Only recognized text crosses this boundary. Do not
                    // replace the visual projection with a text embedding.
                    out.ocrVec=embed.text(out.body.left(2048));
                    out.retry|=out.ocrVec.isEmpty();
                }
            }
        }else{
            static const QSet<QString> plain={"txt","md","markdown","rst","csv","tsv","tex","htm","html","xml","qml","cpp","h","c","py","rs","go","css","js"};
            const auto ext=info.suffix().toLower();
            if(ext=="pdf")out.body=subprocess("/usr/bin/pdftotext",{"-q","-enc","UTF-8","-f","1","-l","8","-","-"},source(job,16777216,16777216));
            else if(plain.contains(ext)){
                auto bytes=source(job,8388608,65536);
                if(!bytes.contains('\0')&&bytes.count('\x01')<2)out.body=QString::fromUtf8(bytes);
            }
            if(embed.hasText()&&!out.body.isEmpty()&&!abort()){
                out.vec=embed.text(out.body.left(2048));
                out.retry=out.vec.isEmpty();
            }
        }
        out.body=out.body.left(16384).simplified();
        return out;
    }
    void extractionBatch(){
        QElapsedTimer budget;budget.start();
        QVector<Update> chunk;
        // No active transaction or open source descriptor while decoding
        // documents, recognizing screenshots or invoking a model.
        while(!pending.isEmpty()&&!abort()&&budget.elapsed()<48&&chunk.size()<32)
            chunk.append(extractFile(pending.dequeue()));
        if(abort()||chunk.isEmpty())return;
        Transaction tx(db);
        Statement update(db,"update files set signature=?2,hue=?3,vec=?4,version=?5,body=?6,ocr_vec=?7 where path=?1");
        Statement insert(db,"insert or replace into contents(rowid,body) select id,?2 from files where path=?1");
        Statement target(db,"select dev,ino,size,mtime,ctime from files where path=?1");
        for(auto &row:chunk){
            // An OCR or embedding request can outlive a rename. Check the
            // queued identity against both the row and the live object.
            const auto &path=row.job.path;
            target.bind(1,path);
            const bool match=target.row()&&Stamp::read(target,0)==row.job.stamp;
            target.reset();
            if(!match)continue;
            struct stat st{};
            Fd fd(openIndexed(path,false));
            if(!row.job.stamp.valid(fd.value,false,st))continue;
            update.bind(1,path);update.bind(2,row.sig);update.bind(3,VisualQuery::majorColors(row.sig));update.bind(4,row.vec);
            update.bind(5,row.retry?"retry":vectorVersion(row.photo));update.bind(6,row.body);
            update.bind(7,row.ocrVec);
            update.run();update.reset();
            if(!row.body.isEmpty()){
                insert.bind(1,path);insert.bind(2,terms(row.body));insert.run();insert.reset();
            }
        }
        tx.commit();
    }
    void step(){
        if(abort()||paused||!db)return;
        if(!currentRoot())return;
        if(scan||!dirs.isEmpty())scanBatch();
        else if(!pending.isEmpty())extractionBatch();
        if(abort()||!workActive)return;
        if(scan||!dirs.isEmpty()||!pending.isEmpty()){
            if(!recentUpdate.isValid()||recentUpdate.elapsed()>500)
                publish((scan||!dirs.isEmpty())?QString("正在整理 · %1 项").arg(known):QString("正在提取内容 · 剩余 %1 项").arg(pending.size()),true);
            tick->start(4);
        }else publish(limited?"同步完成 · 部分目录需手动刷新":QString("已索引 %1 项").arg(known),false,true);
    }
    void find(const QString &tag,QString text,QString scope,const QString &reference,const QString &version,bool review){
        auto deliver=[&](QVariantList rows={},QString err={}){
            QMetaObject::invokeMethod(ui,[u=ui,v=epoch,tag,rows,err]{
                if(u->generation==v)emit u->results(tag,rows,err);
            },Qt::QueuedConnection);
        };
        if(!db||root.isEmpty()){deliver({},"请先选择索引目录");return;}
        if(!currentRoot()){deliver({},"索引目录已变更，请重新选择");return;}
        scope=scope.isEmpty()?root:QDir::cleanPath(scope);
        if(!below(scope,root)){deliver({},"此位置不在索引目录内");return;}
        Query q(text);
        if(review && q.kind!="photo"){deliver({},"请指定要查找的图片");return;}
        // A complete basename is an exact request. Date and colour words
        // inside that name are literal, and nearby names must not be checked.
        QString basename;
        if(review && q.original.endsWith("图片")){
            const auto candidate=q.original.left(q.original.size()-2);
            const auto ext=QFileInfo(candidate).suffix();
            if(QStringList{"png","jpg","jpeg","webp","bmp","gif","tif","tiff","heic","avif"}.contains(ext)){
                basename=candidate;
                q=Query("图片");
            }
        }
        QByteArray sample,feature,word,imageWords;
        if(!reference.isEmpty()){
            // A separately chosen reference may legitimately be outside
            // the index. Inside the grant, use the same traversal checks.
            if(QDir::cleanPath(reference)!=reference){deliver({},"参考图路径无效");return;}
            Fd ref(below(reference,root)?openIndexed(reference,false):openSafe(reference,O_RDONLY));
            auto changed=[&]{return !version.isEmpty()&&ReferenceImage::version(ref.value)!=version;};
            if(changed()){deliver({},"参考图已更改，请重新选择");return;}
            auto bytes=readBounded(ref.value,ReferenceImage::limit,ReferenceImage::limit);
            if(changed()){deliver({},"参考图已更改，请重新选择");return;}
            ref.reset(-1);
            auto image=decode(bytes);
            sample=visual(image);
            if(sample.isEmpty()){deliver({},"请选择可读取的 JPEG、PNG 或 WebP 图片");return;}
            if(embed.hasImage()&&!paused)feature=embed.image(image);
        }
        if(!q.key.isEmpty()&&!paused){
            const bool photos=q.kind.isEmpty()||q.kind=="photo";
            const bool docs=sample.isEmpty()&&(q.kind.isEmpty()||q.kind=="doc");
            if(embed.hasText()&&(docs||(photos&&embedOcr())))word=embed.text(q.key,true);
            if(photos&&embed.hasImage())imageWords=embed.imageQuery(q.key);
        }
        if(abort())return;
        const QString query=ftsQuery(q.key);
        const auto downloads=q.inDownloads?QStandardPaths::writableLocation(QStandardPaths::DownloadLocation):QString();
        // Keep only matching row ids in SQLite. Truncating the FTS list
        // before applying type, date and scope can hide the sole screenshot.
        Statement list(db,"select id,path,name,kind,dev,ino,size,mtime,ctime,py,hue,"
            "case when ?2 is not null then id in (select rowid from contents where contents match ?2) else 0 end "
            "from files where substr(path,1,length(?1))=?1 order by mtime desc");
        Statement data(db,"select signature,vec,ocr_vec from files where id=?1");
        list.bind(1,scope+"/");
        if(!query.isEmpty())list.bind(2,query);
        std::priority_queue<Result> best;
        const auto push=[&](Result item){
            if(best.size()>=240&&item.score<=best.top().score)return;
            // A paused index may include arbitrarily many removed files.
            // They must not occupy the limited slots. Verify again on delivery.
            const bool directory=list.text(3)=="folder";
            Fd fd(openIndexed(item.path,directory));
            struct stat st{};
            if(!Stamp::read(list,4).valid(fd.value,directory,st))return;
            best.push(std::move(item));
            if(best.size()>240)best.pop();
        };
        while(!abort()&&list.row()){
            qint64 id=list.number(0),mtime=list.number(7)/1000000;
            auto name=list.text(2).toLower(),kind=list.text(3);
            if(!q.kind.isEmpty()&&q.kind!=kind)continue;
            if(!basename.isEmpty()&&name!=basename)continue;
            if(q.start&&(mtime<q.start||mtime>=q.end))continue;
            if(!q.color.isEmpty()&&!list.text(10).contains(q.color))continue;
            const QString path=list.text(1);
            if(q.inDownloads&&!path.contains("/Downloads/",Qt::CaseInsensitive)&&!path.contains("/下载/")&&
               (downloads.isEmpty()||!below(path,downloads)))continue;
            double visualRank=0;
            if(!sample.isEmpty()||!q.composition.empty()){
                if(kind!="photo")continue;
                data.bind(1,id);if(!data.row()){data.reset();continue;}
                const auto sig=data.bytes(0);
                if(!q.composition.empty()){
                    const double match=q.composition.score(sig);
                    if(match<0||sample.isEmpty()){
                        data.reset();
                        if(match>=0)push({match,id,path,"颜色与构图",{}});
                        continue;
                    }
                }
                visualRank=compareVisual(sig,sample);
                double semantic=feature.isEmpty()?-2.:Embedding::similarity(data.bytes(1),feature);
                data.reset();
                if(visualRank<0)continue;
                if(semantic>=-1)visualRank=.76*semantic+.24*visualRank;
                if(q.key.isEmpty()){
                    push({visualRank,id,path,semantic>=-1?"图片语义相近":"颜色与构图相近",{}});
                    continue;
                }
            }
            double score=0;
            float screenSimilarity=-1,photoSimilarity=-1;
            QString why;
            bool literal=false;
            if(!basename.isEmpty()){score=100;why="文件名";}
            else if(q.key.isEmpty()){
                why=q.original.isEmpty()?"最近修改":"筛选结果";score=5;
            }else if(name.contains(q.key)){score=100;why="文件名";}
            else if(list.text(9).contains(q.key)){score=94;why="拼音";}
            else if(list.number(11)){
                score=90;why=kind=="photo"?"图片文字":"文稿内容";literal=true;
            }else if(fuzzy(name,q.key)){score=75;why="文件名近似";}
            else if(!word.isEmpty()||!imageWords.isEmpty()){
                data.bind(1,id);
                if(data.row()){
                    const float sim=Embedding::similarity(data.bytes(1),kind=="photo"?imageWords:word);
                    // Chinese-CLIP often scores unrelated scenes above 0.30.
                    // Keep a floor even when there is only one indexed image.
                    if(kind=="photo" && sim>.39f){
                        score=55.*sim;why="图文语义";photoSimilarity=sim;
                    }else if(kind!="photo" && sim>.45f){
                        score=55.*sim;why="文稿语义";
                    }
                    if(kind=="photo"&&embedOcr()&&!word.isEmpty()){
                        const float textSim=Embedding::similarity(data.bytes(2),word);
                        if(textSim>.45f && 55.*textSim>score){
                            score=55.*textSim;why="图片文字语义";screenSimilarity=textSim;photoSimilarity=-1;
                        }
                    }
                }
                data.reset();
            }
            // A reference can rank matching images, never introduce a miss
            // or override the priority of literal matches over predictions.
            if(score>0&&!sample.isEmpty()){
                score+=.5*(1.+visualRank);
                why+=" · 按图排序";
            }
            if(score>0)push({score+mtime*1e-14,id,path,why,literal,screenSimilarity,photoSimilarity});
            if(q.key.isEmpty()&&best.size()>=240)break;
        }
        QList<Result> ordered;
        while(!best.empty()){ordered.prepend(best.top());best.pop();}
        QVariantList entries;
        float bestScreen=-1,bestPhoto=-1;
        Statement verify(db,"select kind,dev,ino,size,mtime,ctime,case when ?2 then body else substr(body,1,110) end from files where id=?1");
        for(const auto &hit:ordered){
            if(abort()||entries.size()>=150)break;
            // Compare candidates within each encoder's own vector space.
            // Stale and inaccessible files cannot set the cutoff.
            if(hit.screenSimilarity>=0 && hit.screenSimilarity<bestScreen*.95f)continue;
            if(hit.photoSimilarity>=0 && hit.photoSimilarity<bestPhoto*.95f)continue;
            // Every hit must still refer to a readable, unchanged file.
            struct stat st{};
            verify.bind(1,hit.id);verify.bind(2,hit.literal);
            if(!verify.row()){verify.reset();continue;}
            const bool directory=verify.text(0)=="folder";
            Fd fd(openIndexed(hit.path,directory));
            if(Stamp::read(verify,1).valid(fd.value,directory,st)){
                bestScreen=qMax(bestScreen,hit.screenSimilarity);
                bestPhoto=qMax(bestPhoto,hit.photoSimilarity);
                QString snippet;
                if(hit.literal){
                    const auto body=verify.text(6);
                    const int position=body.indexOf(q.key.section(' ',0,0),0,Qt::CaseInsensitive);
                    const int from=qMax(0,position-25);
                    snippet=QString(from?"…":"")+body.mid(from,110);
                }else if(hit.screenSimilarity>=0 || (review && ocr))snippet=verify.text(6);
                // Bind to the same stat used to validate the row, even if a
                // writer touches the file immediately after validation.
                entries.append(QVariantMap{{"path",hit.path},{"name",QFileInfo(hit.path).fileName()},
                    {"kind",verify.text(0)},{"size",qint64(st.st_size)},{"modified",ns(st.st_mtim)/1000000},
                    {"link",false},{"reason",hit.reason},
                    {"snippet",snippet},
                    {"sourceVersion", verify.text(0)=="photo" ? ReferenceImage::version(st) : QString()}});
            }
            verify.reset();
        }
        if(!currentRoot()){deliver({},"索引目录已变更，请重新选择");return;}
        deliver(entries);
    }
public:
    std::atomic<quint64> wanted{0};
    std::atomic_bool stop{false};
    std::atomic_bool purgeRequested{false};
    IndexWorker(FileIndex *owner,bool temporary):ui(owner),fresh(temporary){
        tick=new QTimer(this);recheck=new QTimer(this);
        tick->setSingleShot(true);recheck->setSingleShot(true);
        connect(tick,&QTimer::timeout,this,[this]{protect([&]{step();});});
        connect(recheck,&QTimer::timeout,this,[this]{protect([&]{processChanges();});});
        config=QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)+"/tandem";
        storage=QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation)+"/tandem/file-index";
        embed.setCancel([this]{return abort();});
    }
    ~IndexWorker() override{
        clearWork();closeDb();
        // Deleting an index immediately before exiting still takes effect.
        if(purgeRequested.load())try{forget();}catch(const SqlError &){}
    }
    bool clearIndex(quint64 current){
        epoch=current;
        clearWork();
        try{forget();purgeRequested=false;return true;}
        catch(const SqlError &){return false;}
    }
    void configure(quint64 current,QString path,QString identity,bool halt,bool recognize,bool reset){
        epoch=current;
        if(abort())return;
        protect([&]{
            clearWork();paused=halt;ocr=recognize;
            language=ocr?ocrLanguage():QString();
            if(purgeRequested.exchange(false)||reset||(!root.isEmpty()&&root!=path))forget();
            if(path.isEmpty()){closeDb();publish("选取一个本机文件夹建立索引",false);return;}
            root=path;rootIdentity=identity;
            if(!currentRoot())return;
            struct stat st{};
            Fd fd(openIndexed(path,true));
            if(fd.value<0||fstat(fd.value,&st)){closeDb();publish("索引目录不可用",false);return;}
            rootDevice=st.st_dev;
            if(!db)initDb(path);
            start();
        });
    }
    void query(quint64 v,const QString &tag,const QString &text,const QString &scope,const QString &reference,const QString &version,bool review){
        if(v!=epoch||abort())return;
        try{find(tag,text,scope,reference,version,review);}
        catch(const SqlError &){
            QMetaObject::invokeMethod(ui,[u=ui,v,tag]{
                if(u->generation==v)emit u->results(tag,{},"搜索暂不可用，请重试");
            },Qt::QueuedConnection);
        }
    }
};

namespace {
bool batteryLow(){
    QDir base("/sys/class/power_supply");
    for(const auto &name:base.entryList({"BAT*"},QDir::Dirs|QDir::NoDotAndDotDot)){
        QFile state(base.filePath(name+"/status")),capacity(base.filePath(name+"/capacity"));
        if(state.open(QIODevice::ReadOnly)&&state.readLine().trimmed()=="Discharging"&&capacity.open(QIODevice::ReadOnly)){
            bool ok=false;
            int amount=capacity.readLine().trimmed().toInt(&ok);
            if(ok&&amount<=15)return true;
        }
    }
    return false;
}
}
FileIndex::FileIndex(QObject *parent):QObject(parent){
    ephemeral=QCoreApplication::arguments().contains("--fresh");
    if(!ephemeral){
        // Keep the lease next to (not in) the cache: a purge may unlink the DB.
        const auto dirPath=QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation)+"/tandem";
        writeLock=std::make_unique<QLockFile>(dirPath+"/file-index.owner");
        writeLock->setStaleLockTime(0);
        if(!QDir().mkpath(dirPath)||!writeLock->tryLock(0)){
            message="索引被占用或缓存目录不可写，请检查索引服务";
            return;
        }
        QSettings cfg(QSettings::IniFormat,QSettings::UserScope,"tandem","file-index");
        purgePending=cfg.value("purgePending",false).toBool();
        identity=cfg.value("rootIdentity").toString();
        grant=cfg.value("grantId").toString();
        // Legacy clients know only "root". If one made a new selection or
        // purged the cache, its choice supersedes our persisted grant.
        const bool legacy=cfg.contains("root");
        if(legacy||QUuid(grant).isNull()||identity.isEmpty()||purgePending||
           !QFileInfo(dirPath+"/file-index/local-v1.sqlite").isFile()){
            identity.clear();grant.clear();
        }
        dir=cfg.value(legacy?"root":"selectedRoot").toString();
        suspended=cfg.value("pause",false).toBool();recognize=cfg.value("ocr",false).toBool()&&ocrAvailable();
    }
    worker=new IndexWorker(this,ephemeral);
    worker->moveToThread(&thread);
    connect(&thread,&QThread::finished,worker,&QObject::deleteLater);
    thread.setObjectName("tandem-index");
    thread.start(QThread::LowPriority);
    power=batteryLow();
    auto *battery=new QTimer(this);
    connect(battery,&QTimer::timeout,this,[this]{if(!dir.isEmpty())setLowBattery(batteryLow());});
    battery->setTimerType(Qt::VeryCoarseTimer);
    battery->start(90000);
    if(purgePending)applySettings({},false);
    else if(!dir.isEmpty())configure();
}
FileIndex::~FileIndex(){
    if(!worker)return;
    worker->stop=true;
    thread.quit();thread.wait();
}
bool FileIndex::ocrAvailable() const{return !ocrLanguage().isEmpty();}
bool FileIndex::persistClear(bool pending){
    if(ephemeral)return true;
    QSettings cfg(QSettings::IniFormat,QSettings::UserScope,"tandem","file-index");
    if(pending)cfg.setValue("purgePending",true);
    else {
        cfg.remove("purgePending");
        cfg.remove("root");
        cfg.remove("selectedRoot");
        cfg.remove("rootIdentity");
        cfg.remove("grantId");
        cfg.remove("ocr");
    }
    cfg.sync();
    return cfg.status()==QSettings::NoError;
}
QString FileIndex::directoryKey(const QString &path){return selectedKey(path);}
bool FileIndex::checkSource(const QVariantMap &source,QByteArray *bytes) {
    const auto root=source.value("root").toString(), path=source.value("path").toString();
    const auto key=source.value("directoryKey").toString(), version=source.value("version").toString();
    if(key.isEmpty() || version.isEmpty() || !allowedRootName(root) ||
       !path.startsWith(root+"/") || path.contains(QChar::Null) || QDir::cleanPath(path)!=path)
        return false;
    const auto relative=path.mid(root.size()+1);
    for(const auto &part: relative.split('/'))if(excluded(part))return false;
    Fd base(openSafe(root,O_DIRECTORY|O_RDONLY));
    if(rootKey(base.value)!=key)return false;
    const auto name=QFile::encodeName(relative);
    for(int i=name.indexOf('/');i>=0;i=name.indexOf('/',i+1)){
        Fd parent(beneath(base.value,name.left(i),O_RDONLY|O_DIRECTORY));
        if(parent.value<0)return false;
    }
    Fd file(beneath(base.value,name,O_RDONLY));
    if(ReferenceImage::version(file.value)!=version)return false;
    if(bytes){
        *bytes=readBounded(file.value,ReferenceImage::limit,ReferenceImage::limit);
        if(bytes->isEmpty() || ReferenceImage::version(file.value)!=version)return false;
    }
    return true;
}
void FileIndex::detach(){
    advanceRevision();
    // Retain the path for a deliberate re-selection or purge, but never
    // let refresh, power transitions or a restart authorize a replacement.
    identity.clear();grant.clear();working=false;total=0;
    if(!ephemeral){
        QSettings cfg(QSettings::IniFormat,QSettings::UserScope,"tandem","file-index");
        cfg.remove("rootIdentity");cfg.remove("grantId");cfg.sync();
    }
    message="目录授权已失效，请重新选择";
    emit changed();emit refreshed();
}
void FileIndex::configure(bool reset){
    if(!worker||purgePending)return;
    if(!ephemeral){
        QSettings cfg(QSettings::IniFormat,QSettings::UserScope,"tandem","file-index");
        // An older worker understands only "root". Do not allow a
        // downgrade to turn an invalidated grant back into a path grant.
        if(cfg.contains("root"))cfg.remove("root");
        if(cfg.value("selectedRoot").toString()!=dir)cfg.setValue("selectedRoot",dir);
        if(cfg.value("rootIdentity").toString()!=identity)cfg.setValue("rootIdentity",identity);
        if(cfg.value("grantId").toString()!=grant)cfg.setValue("grantId",grant);
        if(cfg.value("pause",false).toBool()!=suspended)cfg.setValue("pause",suspended);
        if(cfg.value("ocr",false).toBool()!=recognize)cfg.setValue("ocr",recognize);
    }
    advanceRevision();
    ++generation;
    worker->wanted=generation;
    if(reset)worker->purgeRequested=true;
    working=!dir.isEmpty()&&!suspended&&!power;
    if(reset)total=0;
    message=working?"准备整理文件":(dir.isEmpty()?"选取一个本机文件夹建立索引":"后台索引已暂停");
    QMetaObject::invokeMethod(worker,[w=worker,v=generation,path=dir,key=identity,halt=suspended||power,o=recognize,reset]{
        w->configure(v,path,key,halt,o,reset);
    },Qt::QueuedConnection);
    emit changed();
}
void FileIndex::setRoot(QString path){applySettings(path,!path.isEmpty()&&recognize);}
bool FileIndex::applySettings(QString path,bool enableOcr,std::function<void(bool)> completion,bool selected,const QString &expectedKey){
    auto finish=[&](bool ok){if(completion)completion(ok);return ok;};
    if(!worker||clearing){emit changed();return finish(false);}
    if(!selected&&(path.isEmpty()||dir!=path||identity.isEmpty())){
        message="目录授权已失效，请重新选择";emit changed();return finish(false);
    }
    if(path.isEmpty()){
        // Keep the old path for retry. On restart, finish the purge before
        // opening any cache, even if the previous process died mid-clear.
        if(!persistClear(true)){
            message="无法保存清除请求，请检查配置目录权限";emit changed();return finish(false);
        }
        advanceRevision();
        purgePending=clearing=working=true;grant.clear();identity.clear();
        worker->wanted=++generation;
        worker->purgeRequested=true;
        message="正在清除索引";emit changed();
        QMetaObject::invokeMethod(worker,[this,w=worker,v=generation,completion]{
            const bool removed=w->clearIndex(v);
            QMetaObject::invokeMethod(this,[this,removed,completion]{
                bool ok=removed&&persistClear(false);
                advanceRevision();
                clearing=working=false;
                purgePending=!ok;
                if(ok){
                    dir.clear();recognize=false;total=0;
                    message="选取一个本机文件夹建立索引";
                }else message="索引清除未完成，请检查缓存及配置目录权限后重试";
                emit changed();
                if(completion)completion(ok);
                emit refreshed();
            },Qt::QueuedConnection);
        },Qt::QueuedConnection);
        return true;
    }
    if(purgePending){emit changed();return finish(false);}
    if(enableOcr&&!ocrAvailable()){message="请先安装 Tesseract 与语言包";emit changed();return finish(false);}
    path=QDir::cleanPath(path);
    const auto key=selectedKey(path);
    if(selected&&!expectedKey.isNull()&&(key.isEmpty()||expectedKey!=key)){
        message="所选目录已变化，请重新选择";emit changed();return finish(false);
    }
    if(key.isEmpty()){
        message="请选择可读取的本机目录，不支持隐藏、隐私目录或符号链接";
        emit changed();return finish(false);
    }
    const bool changedRoot=path!=dir||key!=identity||grant.isEmpty();
    if(changedRoot&&!selected){
        message="目录授权已失效，请重新选择";emit changed();return finish(false);
    }
    if(changedRoot){
        grant=QUuid::createUuid().toString(QUuid::WithoutBraces);
        identity=key;
    }
    bool reset=changedRoot||recognize!=enableOcr;
    dir=path;
    recognize=enableOcr;
    configure(reset);
    return finish(true);
}
void FileIndex::refresh(){if(!dir.isEmpty())configure();}
void FileIndex::setPaused(bool on){if(suspended!=on){suspended=on;configure();}}
void FileIndex::setLowBattery(bool on){if(power!=on){power=on;configure();}}
void FileIndex::setOcr(bool on){
    if(on&&!ocrAvailable()){message="请先安装 Tesseract 与语言包";emit changed();return;}
    if(recognize!=on){recognize=on;configure(true);}
}
void FileIndex::search(QString tag,QString query,QString scope,QString imagePath,QString imageVersion,bool review){
    if(!worker||purgePending){emit results(tag,{},message);return;}
    QMetaObject::invokeMethod(worker,[w=worker,v=generation,tag,query,scope,imagePath,imageVersion,review]{
        w->query(v,tag,query,scope,imagePath,imageVersion,review);
    },Qt::QueuedConnection);
}
