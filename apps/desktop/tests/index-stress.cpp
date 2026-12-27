#include "FileIndex.h"
#include <QtCore>
#include <cstdio>
#include <cstdlib>
#include <time.h>
#include <sys/resource.h>
static qint64 usr(){
    struct rusage s{};getrusage(RUSAGE_SELF,&s);
    return qint64(s.ru_utime.tv_sec+s.ru_stime.tv_sec)*1000000+s.ru_utime.tv_usec+s.ru_stime.tv_usec;
}
static int fds(){return QDir("/proc/self/fd").entryList(QDir::AllEntries|QDir::NoDotAndDotDot).size();}
static qint64 written(QByteArray col="wchar:"){
    QFile f("/proc/self/io");if(!f.open(QIODevice::ReadOnly))return -1;
    for(const auto &l:f.readAll().split('\n'))if(l.startsWith(col))return l.mid(col.size()).trimmed().toLongLong();
    return -1;
}
template<typename F>static bool until(F f,int timeout=20000){
    QElapsedTimer t;t.start();
    while(!f()&&t.elapsed()<timeout){QCoreApplication::processEvents(QEventLoop::AllEvents,10);QThread::msleep(5);}
    return f();
}
int main(int argc,char **argv){
    QTemporaryDir tmp;if(!tmp.isValid())return 1;
    auto path=tmp.path().toUtf8();
    qputenv("HOME",path);qputenv("XDG_CACHE_HOME",path+"/cache");qputenv("XDG_CONFIG_HOME",path+"/config");qputenv("XDG_RUNTIME_DIR",path);
    QCoreApplication app(argc,argv);
    {
        QEventLoop control;
        QTimer::singleShot(360,&control,&QEventLoop::quit);
        auto before=written();
        control.exec();
        printf("Qt timer control before worker, wchar +%lld\n",static_cast<long long>(written()-before));
    }
    QDir root(tmp.filePath("indexed"));
    for(int i=0;i<50;i++){
        if(!root.mkpath(QString::number(i)))return 2;
        for(int j=0;j<100;j++){
            QFile f(root.filePath(QString("%1/旅行计划%2.md").arg(i).arg(j)));
            if(!f.open(QIODevice::WriteOnly))return 3;
            f.write(QString("项目材料与研发记录 会议%1 %2").arg(i).arg(j).toUtf8());
        }
    }
    {
        FileIndex idx;QElapsedTimer t;t.start();
        idx.setRoot(root.path());
        if(!until([&]{return !idx.busy();},60000)||idx.count()!=5050){fprintf(stderr,"count %d %s\n",idx.count(),qPrintable(idx.status()));return 4;}
        printf("Build: %d entries, %lld ms\n",idx.count(),static_cast<long long>(t.elapsed()));
        int baseline=fds();bool refreshed=false;
        QObject::connect(&idx,&FileIndex::refreshed,[&]{refreshed=true;});
        t.restart();
        for(int i=0;i<100;++i){
            QFile f(root.filePath(QString("7/旅行计划%1.md").arg(i)));
            if(!f.open(QIODevice::WriteOnly|QIODevice::Truncate))return 5;
            f.write("银色月光 湖畔日落 讨论新议题");
        }
        if(!until([&]{return refreshed;}))return 6;
        printf("Coalesced 100 edits incl. debounce: %lld ms\n",static_cast<long long>(t.elapsed()));
        int hits=-1;
        QObject::connect(&idx,&FileIndex::results,[&](QString,QVariantList v,QString){hits=v.size();});
        t.restart();idx.search("probe","银色月光","","");
        if(!until([&]{return hits>=0;})||hits!=100)return 7;
        printf("Hits after edit: %d, %lld ms incl. 5 ms event stream polling\n",hits,static_cast<long long>(t.elapsed()));
        QEventLoop e;QTimer::singleShot(5000,&e,&QEventLoop::quit);t.restart();auto w=written(),d=written("write_bytes:"),c=usr();e.exec();
        const auto used=usr()-c,delta=written()-w,disk=written("write_bytes:")-d;
        printf("Idle: %lld ms, %lld us CPU, wchar +%lld, FDs %d -> %d\n",static_cast<long long>(t.elapsed()),static_cast<long long>(used),static_cast<long long>(delta),baseline,fds());
        printf("Filesystem write_bytes: %lld\n",static_cast<long long>(disk));if(disk!=0||fds()!=baseline)return 8;
    }
    printf("PASS stress and cleanup\n");
}
