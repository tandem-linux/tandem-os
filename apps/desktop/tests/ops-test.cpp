#define TANDEM_FILEOPS_TEST
#include "FileOps.h"
#include <QDBusMessage>
#include <QTemporaryDir>
#include <QThread>
#include <iostream>

namespace {
struct FakeDisks {
    std::mutex lock;
    QByteArray current,after;
    std::atomic_int scans{0},actions{0};
    std::atomic_int shareActions{0};
    std::atomic_bool shareSuccess{false};
    QStringList lastShare;
    QStringList shareArgs() {
        std::lock_guard<std::mutex> guard(lock);
        return lastShare;
    }
    void set(const QByteArray &before,const QByteArray &next={}) {
        std::lock_guard<std::mutex> guard(lock);
        current=before;after=next;
    }
} disks;
QByteArray drive(QString sequence,QString uuid,QString mount={},bool removable=true) {
    QJsonObject partition{{"path","/dev/test1"},{"type","part"},{"maj:min","8:1"},{"fstype","vfat"},
                          {"uuid",uuid},{"partuuid","test-part"},{"label","旅行"},{"mountid",mount}};
    if (!mount.isEmpty()) partition["mountpoint"]="/media/test/旅行";
    QJsonObject parent{{"path","/dev/test"},{"type","disk"},{"diskseq",sequence},{"rm",removable},
                       {"children",QJsonArray{partition}}};
    return QJsonDocument(QJsonObject{{"blockdevices",QJsonArray{parent}}}).toJson();
}
QString errorText;
[[noreturn]] void fail(const char *expr,int line) {
    std::cerr<<"FAIL line "<<line<<": "<<expr<<"  "<<errorText.toStdString()<<"\n";
    std::exit(1);
}
#define CHECK(x) do{if(!(x))fail(#x,__LINE__);}while(false)

void put(const QString &path,const QByteArray &contents) {
    QFile file(path);
    CHECK(file.open(QIODevice::WriteOnly|QIODevice::NewOnly));
    CHECK(file.write(contents)==contents.size());
}
QByteArray readAll(const QString &path) {
    QFile file(path);CHECK(file.open(QIODevice::ReadOnly));return file.readAll();
}
int descriptors() {
    return QDir("/proc/self/fd").entryList(QDir::AllEntries|QDir::System|QDir::NoDotAndDotDot).size();
}
void wait(std::function<bool()> check) {
    QElapsedTimer elapsed;elapsed.start();
    while (!check()) {
        CHECK(elapsed.elapsed()<10000);
        QCoreApplication::processEvents(QEventLoop::AllEvents,8);
        QThread::usleep(100);
    }
}

// Simulate only the tracker signals. This bus is created by ops.sh and
// neither the real user bus nor a real GVFS daemon participates.
void testTracker(const QString &root) {
    const QString service="org.gtk.vfs.Daemon";
    const auto point=root+"/sftp:host=observer.invalid";
    auto bus=QDBusConnection::connectToBus(QDBusConnection::SessionBus,"synthetic-tracker");
    FileOps observer;
    auto seen=[&]{
        for (const auto &v:observer.devices()) if (v.toMap()["path"]==point) return true;
        return false;
    };
    auto notify=[&](const char *member) {
        auto message=QDBusMessage::createSignal("/org/gtk/vfs/mounttracker","org.gtk.vfs.MountTracker",member);
        // The payload is not authoritative. Only the FUSE view should be used.
        message<<QString("ignored");
        CHECK(bus.send(message));
    };
    CHECK(QDir().mkpath(point));
    observer.refreshDevices();
    wait(seen);
    CHECK(QDir().rmdir(point)&&bus.registerService(service));
    wait([&]{return !seen();});
    CHECK(QDir().mkdir(point));
    notify("Mounted");
    wait(seen);
    // Removal is visible only after the initial debounced scan.
    const int scans=disks.scans;
    notify("Unmounted");
    wait([&]{return disks.scans>scans;});
    QTimer::singleShot(180,[&]{CHECK(QDir().rmdir(point));});
    wait([&]{return !seen();});
    CHECK(QDir().mkdir(point)&&bus.unregisterService(service));
    wait(seen);
    CHECK(QDir().rmdir(point));
    std::cout<<"PASS private GVFS tracker mount/unmount, delayed FUSE view and daemon owner changes\n";
}
}

// Worker reads and writes share one synthetic inventory. This test never
// calls lsblk, udisksctl or gio mount and never opens a real device node.
FileOps::Result FileOps::testVolumeCommand(const QString &program,const QStringList &args,QByteArray *out) {
    std::lock_guard<std::mutex> guard(disks.lock);
    if (program=="/usr/bin/lsblk"&&out) {
        ++disks.scans;
        *out=disks.current;
        return Result::done("ok");
    }
    if (program=="/usr/bin/gio"&&args.value(0)=="mount"&&
        (args.last().startsWith("sftp://")||args.last().startsWith("smb://"))) {
        disks.lastShare=args;
        ++disks.shareActions;
        return disks.shareSuccess?Result::done("ok"):Result::fail("synthetic gio error");
    }
    if ((program=="/usr/bin/udisksctl"||program=="/usr/bin/gio")&&
        (args.first()=="mount"||args.first()=="unmount")) {
        ++disks.actions;
        if (disks.after.isEmpty()) return Result::fail("test command failed");
        disks.current=disks.after;
        return Result::done("ok");
    }
    return Result::fail("unexpected external command");
}

int main(int argc,char **argv) {
    CHECK(!qgetenv("TANDEM_TEST_BUS").isEmpty()&&qgetenv("TANDEM_TEST_BUS")==qgetenv("DBUS_SESSION_BUS_ADDRESS"));
    QTemporaryDir profile;
    const auto home=profile.path(),in=home+"/源",out=home+"/目标",data=home+"/data";
    CHECK(profile.isValid()&&QDir().mkpath(in)&&QDir().mkpath(out));
    qputenv("HOME",home.toUtf8());qputenv("XDG_DATA_HOME",data.toUtf8());
    qputenv("XDG_CONFIG_HOME",(home+"/config").toUtf8());
    qputenv("XDG_CACHE_HOME",(home+"/cache").toUtf8());
    QGuiApplication app(argc,argv);
    FileOps ops;
    CHECK(ops.home()==home);
    CHECK(QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation)==data);
    CHECK(ops.special("trash")=="trash:///");
    bool done=false,ok=false;QString output;
    QObject::connect(&ops,&FileOps::finished,[&](bool success,QString message,QString path){
        done=true;ok=success;output=path;errorText=message;
    });
    auto check=[&](bool expected=true){
        wait([&]{return done;});done=false;CHECK(ok==expected);CHECK(!ops.busy());CHECK(ops.progress().isEmpty());
    };
    QVariantList list;
    QString lastTag;
    QObject::connect(&ops,&FileOps::listed,[&](QString tag,QString,QVariantList entries,QString error){
        lastTag=tag;list=entries;errorText=error;
    });
    auto scan=[&](const QString &path,bool hidden=false,bool success=true){
        lastTag.clear();ops.list("view",path,hidden);
        wait([&]{return lastTag=="view";});CHECK(errorText.isEmpty()==success);
    };
    const auto src=in+"/new # 文稿.txt",dst=out+"/new # 文稿.txt";
    put(src,"hello");put(in+"/.index","hidden");
    scan(in);CHECK(list.size()==1&&list[0].toMap()["kind"]=="doc");
    scan(in,true);CHECK(list.size()==2);
    scan(in+"/");CHECK(list.size()==1);scan(in+"/../源");CHECK(list.size()==1);
    scan(src,false,false);scan("../relative",false,false);
    CHECK(ops.info(src)["size"]==5);
    CHECK(ops.localPaths({QUrl(ops.url(src)),QUrl("https://example.invalid/")})==QStringList{src});
    ops.favorite(in,true);CHECK(FileOps().favorites().contains(in));
    ops.favorite(in,false);CHECK(!FileOps().favorites().contains(in));
    ops.mkdir(out,"../escape");check(false);CHECK(!QFileInfo(home+"/escape").exists());
    ops.mkdir(out,"目录");check();CHECK(output==out+"/目录");
    ops.mkdir(out,"目录");check(false);
    ops.copy({src},false);check();ops.paste(out);check();
    CHECK(output==dst&&readAll(dst)=="hello"&&readAll(src)=="hello");
    ops.paste(out);check(false);
    const auto renamed=out+"/renamed.txt";
    ops.rename(dst,"renamed.txt");check();CHECK(output==renamed);
    ops.copy({renamed},true);check();ops.paste(in);check();
    CHECK(!QFileInfo(renamed).exists()&&readAll(in+"/renamed.txt")=="hello");
    ops.paste(out);check(false);
    ops.chmod(src,0600);check();CHECK(ops.info(src)["mode"]==0600);
    const auto link=in+"/link",broken=in+"/broken";
    CHECK(QFile::link(src,link)&&QFile::link(in+"/missing",broken));
    ops.chmod(link,0777);check(false);CHECK(ops.info(src)["mode"]==0600);
    ops.transfer({in},out,false);check();
    CHECK(readAll(out+"/源/.index")=="hidden");
    CHECK(QFileInfo(out+"/源/link").isSymLink()&&QFileInfo(out+"/源/broken").isSymLink());
    ops.transfer({in},in,false);check(false);
    ops.transfer({in},in,true);check(false);
    ops.rename(link,"renamed.txt");check(false);
    ops.transfer({broken},out,true);check();
    CHECK(QFileInfo(out+"/broken").isSymLink());
    ops.transfer({in+"/renamed.txt"},out,true);check();
    CHECK(readAll(renamed)=="hello");
    CHECK(::mkfifo(QFile::encodeName(in+"/pipe").constData(),0600)==0);
    ops.transfer({in+"/pipe"},out,false);check(false);
    CHECK(!QFileInfo(out+"/pipe").exists());
    auto stop=QObject::connect(&ops,&FileOps::statusChanged,[&]{if (ops.busy()) ops.cancel();});
    ops.transfer({src},out,false);check(false);
    QObject::disconnect(stop);
    CHECK(!QFileInfo(dst).exists());
    CHECK(QDir(out).entryList({".tandem-copy-*"},QDir::Dirs|QDir::Hidden).isEmpty());
    std::cout<<"PASS listing, bookmarks, creation, clipboard copy/cut, no-clobber moves, symlink safety, permissions, cancellation\n";
    const auto previousMask=::umask(0002);
    ops.trash({src});check();
    CHECK(::umask(previousMask)==0002);
    CHECK(!QFileInfo(src).exists());scan("trash:///");
    CHECK(list.size()==1&&list[0].toMap()["original"]==src);
    auto bin=list[0].toMap()["path"].toString();
    const auto meta=QFile::encodeName(data+"/Trash/info/"+QFileInfo(bin).fileName()+".trashinfo");
    struct stat record{};
    CHECK(!::stat(meta.constData(),&record)&&!(record.st_mode&0077));
    CHECK(!::chmod(meta.constData(),0664));
    ops.restore({bin});check(false);CHECK(!QFileInfo(src).exists()&&readAll(bin)=="hello");
    CHECK(!::chmod(meta.constData(),0600));
    put(src,"replacement");
    ops.restore({bin});check(false);CHECK(readAll(src)=="replacement"&&readAll(bin)=="hello");
    ops.rename(src,"replacement.txt");check();
    ops.restore({bin});check();CHECK(readAll(src)=="hello");
    ops.trash({link});check();CHECK(readAll(src)=="hello");
    scan("trash:///");CHECK(list.size()==1);ops.restore({list[0].toMap()["path"].toString()});check();
    CHECK(QFileInfo(link).isSymLink());scan("trash:///");CHECK(list.isEmpty());
    ops.restore({src});check(false);CHECK(readAll(src)=="hello");
    std::cout<<"PASS real gio trash + restore in temporary XDG data, link handling, no overwrite\n";
    // Never mount or unmount a host volume. Reject unsupported schemes,
    // credentials and unsafe paths before invoking any external command.
    ops.connectShare("file:///etc");check(false);ops.connectShare("smb://a:bad@host.invalid/x");check(false);
    ops.connectShare("sftp://host.invalid/../escape");check(false);
    ops.connectShare("sftp://host.invalid/%2e%2e/escape");check(false);
    ops.connectShare("sftp://host.invalid:0/");check(false);
    ops.connectShare("sftp://host.invalid/",true);check(false);
    ops.connectShare("smb://user@host.invalid/test",true);check(false);
    CHECK(disks.shareActions==0);
    ops.connectShare("smb://offline.invalid/test",true);check(false);
    CHECK(disks.shareArgs()==QStringList({"mount","--anonymous","--","smb://offline.invalid/test"}));
    ops.connectShare("smb://offline.invalid/test");check(false);
    CHECK(disks.shareArgs()==QStringList({"mount","--","smb://offline.invalid/test"}));
    disks.shareActions=0;
    ops.unmount("relative","");check(false);ops.mount("relative","");check(false);
    const auto runtime=qEnvironmentVariable("XDG_RUNTIME_DIR");
    CHECK(runtime.startsWith(QDir::tempPath()+"/")&&QFileInfo(runtime).ownerId()==::geteuid());
    QTemporaryDir privateRun;
    CHECK(privateRun.isValid());
    qputenv("XDG_RUNTIME_DIR",privateRun.path().toUtf8());
    const auto root=privateRun.path()+"/gvfs";
    testTracker(root);
    const auto smb=privateRun.path()+"/gvfs/smb-share:server=offline.invalid,share=test";
    const auto sftp=privateRun.path()+"/gvfs/sftp:host=offline.invalid,user=demo";
    CHECK(QDir().mkpath(smb)&&QDir().mkpath(sftp+"/docs"));
    ops.refreshDevices();
    wait([&]{for (auto d:ops.devices()) if (d.toMap().value("path")==smb) return true;return false;});
    for (auto d:ops.devices()) CHECK(d.toMap().value("identity").toString().isEmpty());
    ops.connectShare("smb://offline.invalid/test");check();CHECK(output==smb);
    ops.connectShare("sftp://demo@offline.invalid/docs");check();CHECK(output==sftp+"/docs");
    ops.connectShare("smb://offline.invalid/test",true);check(false);
    CHECK(errorText.contains("先卸载")&&disks.shareActions==0);
    // Names generated by Debian 13's g_mount_spec_to_string. A scoped
    // mapping must not resolve sibling directories or other identities.
    const auto scoped=root+"/sftp:host=offline.invalid,port=22222,user=demo,prefix=%2Fdata%20files";
    const auto domain=root+"/smb-share:domain=DOMAIN,server=demo.invalid,share=A%2C%20B%3Dc,user=username";
    CHECK(QDir().mkpath(scoped+"/sub")&&QDir().mkpath(domain+"/sub"));
    CHECK(QDir().mkpath(root+"/sftp:host=offline.invalid"));
    CHECK(QDir().mkpath(root+"/sftp:host=offline.invalid,port=invalid,user=other"));
    CHECK(QFile::link(out,scoped+"/outside"));
    ops.connectShare("sftp://demo@offline.invalid:22222/data%20files/sub");check();CHECK(output==scoped+"/sub");
    ops.connectShare("smb://DOMAIN;username@demo.invalid/A%2C%20B%3Dc/sub");check();CHECK(output==domain+"/sub");
    ops.connectShare("sftp://demo@offline.invalid:22/docs");check();CHECK(output==sftp+"/docs");
    CHECK(disks.shareActions==0);
    for (const auto *address:{"sftp://other@offline.invalid/","sftp://demo@offline.invalid:22223/",
                              "sftp://demo@offline.invalid:22222/data%20files2",
                              "sftp://demo@offline.invalid:22222/data%20files/outside",
                              "smb://user@offline.invalid/test","smb://offline.invalid/other",
                              "smb://demo.invalid/A%2C%20B%3Dc/sub"}) {
        const int n=disks.shareActions;
        ops.connectShare(address);check(false);CHECK(output.isEmpty()&&disks.shareActions==n+1);
    }
    const auto delayed=root+"/sftp:host=127.0.0.1,port=22222,user=tdshare";
    const QString endpoint="sftp://tdshare@127.0.0.1:22222/";
    disks.shareSuccess=true;
    int n=disks.shareActions;
    ops.connectShare(endpoint);wait([&]{return disks.shareActions==n+1;});
    QTimer::singleShot(140,[&]{CHECK(QDir().mkdir(delayed));});
    check();CHECK(output==delayed);
    CHECK(disks.shareArgs()==QStringList({"mount","--",endpoint}));
    ops.unmount(delayed,"");check(false);CHECK(errorText.contains("未能确认"));
    CHECK(disks.shareArgs()==QStringList({"mount","-u","--",endpoint.chopped(1)}));
    n=disks.shareActions;
    ops.unmount(delayed,"");wait([&]{return disks.shareActions==n+1;});
    QTimer::singleShot(140,[&]{CHECK(QDir().rmdir(delayed));});
    check();
    ops.connectShare(endpoint);check(false);CHECK(errorText.contains("挂载目录"));
    for (bool unmount:{false,true}) {
        n=disks.shareActions;
        if (unmount) {CHECK(QDir().mkdir(delayed));ops.unmount(delayed,"");}
        else ops.connectShare(endpoint);
        wait([&]{return disks.shareActions==n+1;});
        QTimer::singleShot(100,&ops,&FileOps::cancel);
        check(false);CHECK(errorText.contains("取消"));
    }
    CHECK(QDir().rmdir(delayed));
    disks.shareSuccess=false;
    qputenv("XDG_RUNTIME_DIR",runtime.toUtf8());
    std::cout<<"PASS GVFS endpoint and prefix boundaries, delayed mount/unmount, timeout and cancellation\n";
    const QString dev="/dev/test1",mountpoint="/media/test/旅行";
    const auto unplugged=drive("41","VOL"),mounted=drive("41","VOL","112");
    auto card=[&](){
        for (auto d:ops.devices()) if (d.toMap()["device"]==dev) return d.toMap();
        return QVariantMap{};
    };
    auto identity=[&](){return card()["identity"].toString();};
    scan(in,true);
    disks.set(unplugged,mounted);
    const int scans=disks.scans;
    for (int i=0;i<12;i++) CHECK(QMetaObject::invokeMethod(&ops,"scheduleDevices"));
    wait([&]{return !identity().isEmpty();});
    CHECK(disks.scans==scans+1&&card()["removable"].toBool());
    const auto initial=identity();
    disks.set(drive("42","VOL"));
    ops.mount(dev,initial);check(false);
    disks.set(drive("41","OTHER"));
    ops.mount(dev,initial);check(false);
    disks.set(unplugged,mounted);
    ops.mount(dev,"");check(false);
    CHECK(disks.actions==0);
    ops.mount(dev,initial);check();
    CHECK(output==mountpoint&&disks.actions==1);
    wait([&]{return card()["mounted"].toBool();});
    const auto attached=identity();
    CHECK(!attached.isEmpty()&&attached!=initial);
    ops.mount(dev,initial);check(false);
    ops.unmount(mountpoint,"");check(false);
    disks.set(drive("41","VOL","119"));
    ops.unmount(mountpoint,attached);check(false);
    CHECK(disks.actions==1);
    disks.set(mounted,mounted);
    ops.unmount(mountpoint,attached);check(false);
    CHECK(errorText.contains("未能确认"));
    disks.set(mounted,drive("45","VOL"));
    ops.unmount(mountpoint,attached);check(false);
    disks.set(mounted,"invalid JSON");
    ops.unmount(mountpoint,attached);check(false);
    disks.set(mounted);
    ops.unmount(mountpoint,attached);check(false);
    CHECK(errorText.contains("卸载失败"));
    disks.set(mounted,unplugged);
    ops.unmount(mountpoint,attached);check();
    CHECK(disks.actions==6);
    disks.set(drive("41","VOL","112",false),drive("41","VOL","",false));
    ops.unmount(mountpoint,attached);check();
    wait([&]{return card().isEmpty();});
    std::cout<<"PASS event debounce, replacement and remount rejection, verified mount/unmount state\n";
    scan(in,true);
    // Finish outstanding device refreshes before sampling open descriptors.
    QThread::msleep(80);QCoreApplication::processEvents();scan(in,true);
    auto base=descriptors();
    QElapsedTimer elapsed;elapsed.start();
    for (int i=0;i<500;i++) {
        scan(in,true);
        CHECK(ops.info(src)["mode"]==0600);
        ops.chmod(src,0600);check();
        if (!(i%25)) {ops.trash({src});check();scan("trash:///");CHECK(list.size()==1);
            ops.restore({list[0].toMap()["path"].toString()});check();}
    }
    auto ending=descriptors();CHECK(ending==base);
    std::cout<<"PASS 500 scans + 500 stat/chmod + 20 trash/restore cycles in "<<elapsed.elapsed()<<" ms. File descriptors "<<base<<" -> "<<ending<<"\n";
    QThread::msleep(200);
    const auto before=readAll("/proc/self/io");
    QThread::sleep(2);
    const auto after=readAll("/proc/self/io");
    auto count=[&](const QByteArray &data,const QByteArray &key)->qint64{
        for(auto line:data.split('\n'))if(line.startsWith(key+": "))return line.split(' ').at(1).toLongLong();
        return -1;
    };
    CHECK(count(after,"syscw")>=0&&count(after,"syscw")==count(before,"syscw"));
    CHECK(count(after,"wchar")==count(before,"wchar"));
    CHECK(descriptors()==ending);
    std::cout<<"PASS idle 2 s, syscw delta 0, bytes written 0, unchanged FD count\n";
    {
        FileOps transient;
        for (int i=0;i<500;i++) transient.list("x#"+QString::number(i),in,true);
    }
    std::cout<<"PASS pending queue shutdown\n";
    return 0;
}
#include "moc_ops.cpp"
