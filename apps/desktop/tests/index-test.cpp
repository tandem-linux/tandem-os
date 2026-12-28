#include "FileIndex.h"
#include "ScreenText.h"
#include <QtCore>
#include <QGuiApplication>
#include <QPainter>
#include <QPdfWriter>
#include <QImage>
#include <cstdio>
#include <cstdlib>

static int fds(){return QDir("/proc/self/fd").entryList(QDir::AllEntries|QDir::NoDotAndDotDot).size();}
static int pooledThreads(){
    int count=0;
    for(const auto &tid:QDir("/proc/self/task").entryList(QDir::Dirs|QDir::NoDotAndDotDot)){
        QFile f("/proc/self/task/"+tid+"/comm");
        if(f.open(QIODevice::ReadOnly)&&f.readAll().trimmed()=="Thread (pooled)")++count;
    }
    return count;
}
static qint64 written(){
    QFile file("/proc/self/io");if(!file.open(QIODevice::ReadOnly))return -1;
    for(auto row:file.readAll().split('\n'))if(row.startsWith("wchar:"))return row.mid(6).trimmed().toLongLong();
    return -1;
}
static void ensure(bool test,const char *s){
    if(!test){fprintf(stderr,"FAILED %s\n",s);std::exit(2);}
}
static void spin(int ms){
    QElapsedTimer t;t.start();
    while(t.elapsed()<ms){QCoreApplication::processEvents(QEventLoop::AllEvents,10);QThread::msleep(4);}
}
template<typename F>static void until(F f,int timeout=8000){
    QElapsedTimer t;t.start();
    while(!f()&&t.elapsed()<timeout)spin(12);
    ensure(f(),"waiting for worker");
}
static void writeText(QString path,QByteArray content){
    QFile f(path);ensure(f.open(QIODevice::WriteOnly|QIODevice::Truncate),"open text");
    ensure(f.write(content)==content.size(),"write text");f.close();
}
static QVariantList run(FileIndex &idx,QString query,QString scope={},QString image={}){
    bool done=false;
    QVariantList results;
    auto c=QObject::connect(&idx,&FileIndex::results,[&](QString t,QVariantList r,QString error){
        if(t=="case"){ensure(error.isEmpty(),qPrintable(error));results=r;done=true;}
    });
    idx.search("case",query,scope,image);
    until([&]{return done;});
    QObject::disconnect(c);
    return results;
}
static bool found(const QVariantList &items,const QString &name,const QString &why={}){
    for(auto item:items){
        auto row=item.toMap();
        if(row["name"].toString()==name&&(why.isEmpty()||row["reason"].toString()==why))return true;
    }
    return false;
}
int main(int argc,char **argv){
    const auto tsv=[](QString word,QString confidence="96.5"){
        return "5\t1\t1\t1\t1\t1\t0\t0\t50\t30\t"+confidence+"\t"+word+"\n";
    };
    auto card=ScreenText::parse("level\tpage\n"+tsv("出差")+tsv("报销")+tsv("Flight")+tsv("ticket"));
    ensure(card.body=="出差报销 Flight ticket" && !card.retryAsBlock(),"TSV words and spaces");
    auto fallback=ScreenText::parse(tsv("明细表格","42"));
    ensure(fallback.retryAsBlock() && fallback.prefer(card),"retry uncertain text");
    ensure(!card.prefer(fallback) && !fallback.prefer(ScreenText::parse(tsv("a"))),"reject weak and short fallback");
    ensure(ScreenText::parse(tsv("a","nan")+tsv("b","-1")+tsv("c","101")+
                            tsv("d","invalid")+tsv("e\tf")+tsv("...")).body.isEmpty(),"reject malformed TSV");
    puts("PASS OCR confidence, mixed languages, short fallback, malformed TSV");
    auto word=[](QString s,int x,int y,int score=94){
        return QString("5\t1\t1\t1\t1\t1\t%1\t%2\t52\t30\t%3\t%4\n")
            .arg(x).arg(y).arg(score).arg(s);
    };
    auto head=word("通知",20,20)+word("请带",100,20);
    auto mainLine=ScreenText::parse(head);
    auto line=word("雨衣",21,64)+word("。",82,64);
    ensure(mainLine.continuation(ScreenText::parse(head+line))=="雨衣。","preserve wrapped Han line");
    auto columns=word("通知",20,20)+word("请带",500,20);
    ensure(mainLine.continuation(ScreenText::parse(head+word("雨衣",21,64)+word("登机",500,64))).isEmpty()&&
           mainLine.continuation(ScreenText::parse(head+word("雨衣",21,64)+word("。",500,64))).isEmpty()&&
           mainLine.continuation(ScreenText::parse(head+word("雨衣",21,64)+word("登机",71,90))).isEmpty()&&
           ScreenText::parse(columns).continuation(ScreenText::parse(columns+line)).isEmpty(),
           "do not concatenate columns, lines or detached punctuation");
    ensure(mainLine.continuation(ScreenText::parse(head+word("雨衣",21,220))).isEmpty() &&
           mainLine.continuation(ScreenText::parse(head+word("雨衣",200,64))).isEmpty() &&
           mainLine.continuation(ScreenText::parse(head+word("雨衣",21,64,10))).isEmpty() &&
           mainLine.continuation(ScreenText::parse(word("领取",100,20)+line)).isEmpty() &&
           mainLine.continuation(ScreenText::parse(head)).isEmpty(),"unrelated or uncertain lines");
    auto partial=ScreenText::parse(head+word("好",150,20,32));
    ensure(partial.weakEnd()&&partial.continuation(ScreenText::parse(head+word("好",150,20,70)+line))=="雨衣。" &&
           partial.continuation(ScreenText::parse(head+word("好",150,20,70)+word("雨衣",21,64))).isEmpty(),
           "weak ending needs a matching longer anchor and punctuation");
    puts("PASS wrapped Han text, suffix alignment, page geometry and confidence");
    QTemporaryDir tmp;
    ensure(tmp.isValid(),"temporary directory");
    auto location=tmp.path().toUtf8();
    qputenv("XDG_RUNTIME_DIR",location);qputenv("HOME",location);
    qputenv("XDG_CONFIG_HOME",location+"/preferences");qputenv("XDG_CACHE_HOME",location+"/cache");
    QGuiApplication app(argc,argv);
    QDir folder(tmp.path()+"/approved");
    ensure(folder.mkpath("nested"),"mkpath");
    QString a=folder.absoluteFilePath("白崖海岸.md"),b=folder.absoluteFilePath("nested/poster.png");
    writeText(a,"笔记内容\n沿河记录雾中归途 夏日午后");
    writeText(folder.filePath("nested/meeting.txt"),"年度会议及预算备忘");
    writeText(folder.filePath(".secret"),"hidden");
    writeText(folder.filePath("token.pem"),"private");
    writeText(tmp.filePath("outside.txt"),"disallowed");
    ensure(QFile::link(tmp.filePath("outside.txt"),folder.filePath("linked.txt")),"symlink");
    QImage img(950,220,QImage::Format_RGB32);img.fill(Qt::white);
    {QPainter p(&img);p.setFont(QFont("DejaVu Sans",66));p.drawText(35,140,"Dawn Morning");}
    const bool chinese=qEnvironmentVariableIsSet("TANDEM_TEST_CHINESE");
    if(chinese){
        QImage bilingual(950,390,QImage::Format_RGB32);bilingual.fill(Qt::white);
        {QPainter p(&bilingual);p.drawImage(0,0,img);p.setFont(QFont("Noto Sans CJK SC",58));p.drawText(45,327,"会议记录");}
        img=bilingual;
    }
    ensure(img.save(b),"poster");
    img.fill(QColor("#367df2"));
    ensure(img.save(folder.filePath("ocean.png")),"blue photo");
    {QPdfWriter pdf(folder.filePath("handout.pdf"));QPainter p(&pdf);p.setFont(QFont("DejaVu Sans",16));p.drawText(200,500,"Harbor Budget");}
    const bool semantic=qEnvironmentVariableIsSet("TANDEM_SEMANTIC_DIR");
    int idleFds=0;
    int initialFds=fds();
    {
        FileIndex idx;
        ensure(idx.root().isEmpty(),"no automatic index");
        idx.setOcr(idx.ocrAvailable());idx.setRoot(folder.path());
        until([&]{return !idx.busy()&&idx.count()>=6;},16000);
        ensure(idx.count()==6,"hidden, secret and symlink are skipped");
        ensure(found(run(idx,"白岸"),"白崖海岸.md","文件名近似"),"subsequence");
        ensure(found(run(idx,"白崖海按"),"白崖海岸.md","文件名近似"),"typo");
        ensure(found(run(idx,"雾中归途"),"白崖海岸.md","文稿内容"),"FTS5 CJK");
        ensure(found(run(idx,"byha"),"白崖海岸.md","拼音"),"ICU pinyin");
        ensure(found(run(idx,"年度",folder.filePath("nested")),"meeting.txt"),"folder search");
        ensure(!found(run(idx,"",folder.filePath("nested")),"白崖海岸.md"),"scope");
        if(QFileInfo("/usr/bin/pdftotext").isExecutable())ensure(found(run(idx,"Harbor"),"handout.pdf","文稿内容"),"PDF");
        if(idx.ocrAvailable())ensure(found(run(idx,"Morning"),"poster.png","图片文字"),"Tesseract");
        if(chinese){
            ensure(found(run(idx,"会议记录"),"poster.png","图片文字"),"Tesseract Chinese");
            puts("PASS CJK OCR image to search result");
        }
        const auto colors=run(idx,"今天的蓝色图片");
        ensure(colors.size()==1&&found(colors,"ocean.png"),"time + color + type");
        const auto list=run(idx,"",{},b);
        ensure(!list.isEmpty()&&list.first().toMap()["path"].toString()==b,"image similarity");
        if(semantic)ensure(found(list,"poster.png","图片语义相近"),"local image embedding");
        puts("PASS filename typo, pinyin, CJK phrase, folder scope, image descriptors, date, color and installed extractors");
        auto before=fds();auto bytes=written();
        spin(1600);
        auto delta=written()-bytes;auto after=fds();
        ensure(delta==0,"idle writes");ensure(after==before,"idle descriptor drift");
        printf("Idle window 1600ms: /proc/self/io wchar delta %lld, open descriptors %d -> %d\n",static_cast<long long>(delta),before,after);
        bool synchronized=false;
        QObject::connect(&idx,&FileIndex::refreshed,[&]{synchronized=true;});
        writeText(a,"重写正文 月光 海面");
        until([&]{return synchronized;});
        ensure(found(run(idx,"月光"),"白崖海岸.md","文稿内容"),"in-place reindex");
        ensure(!found(run(idx,"雾中归途"),"白崖海岸.md","文稿内容"),"old text gone");
        synchronized=false;
        ensure(folder.rename("nested","renamed"),"rename directory");
        until([&]{return synchronized&&!idx.busy();});
        ensure(found(run(idx,"年度",folder.filePath("renamed")),"meeting.txt"),"subtree moved");
        synchronized=false;
        ensure(QFile::remove(folder.filePath("renamed/meeting.txt")),"delete test file");
        until([&]{return synchronized&&!idx.busy();});
        ensure(idx.count()==5&&!found(run(idx,"年度"),"meeting.txt"),"deleted text gone");
        idx.setPaused(true);spin(120);
        writeText(folder.filePath("pending.md"),"暂停后写入");
        spin(600);ensure(idx.count()==5,"pause");
        idx.setPaused(false);until([&]{return !idx.busy()&&idx.count()==6;});
        idx.setLowBattery(true);spin(120);
        writeText(folder.filePath("power.md"),"电源节省");
        spin(550);ensure(idx.count()==6,"low power pause");
        idx.setLowBattery(false);until([&]{return !idx.busy()&&idx.count()==7;});
        idleFds=fds();
        for(int i=0;i<18;++i){
            idx.refresh();until([&]{return !idx.busy();});
            ensure(found(run(idx,"重写"),"白崖海岸.md","文稿内容"),"query after refresh");
            run(idx,"",{},folder.filePath("renamed/poster.png"));
        }
        printf("18 refresh cycles + 36 searches: descriptors %d -> %d\n",idleFds,fds());
        ensure(fds()<=idleFds+1,"no growing handles");
        puts("PASS inotify edits, subtree moves, removal, pause/resume, power state and refresh cycles");
    }
    {
        FileIndex idx;
        until([&]{return !idx.busy()&&idx.count()==7;});
        ensure(found(run(idx,"月光"),"白崖海岸.md"),"reopen cache");
        bool acknowledged=false;
        ensure(idx.applySettings("",false,[&](bool ok){
            ensure(ok&&!QFileInfo(tmp.filePath("cache/tandem/file-index/local-v1.sqlite")).exists(),
                   "only acknowledge a successful purge after unlink");
            ensure(idx.count()==0&&idx.root().isEmpty()&&!idx.busy(),"forget");
            acknowledged=true;
        }),"purge accepted");
        until([&]{return acknowledged;});
    }
    // Qt 6 keeps its internal smooth-image thread pool (1 eventfd per pooled
    // worker) alive until process exit. Join the global pool and discount only
    // those pooled workers so any FileIndex descriptor leak still fails.
    QThreadPool::globalInstance()->waitForDone(3000);
    const int pooled=pooledThreads();
    printf("Session shutdown: initial descriptors %d, final %d (pooled threads %d)\n",initialFds,fds(),pooled);
    ensure(fds()<=initialFds+1+pooled,"shutdown cleanup");
    puts("PASS cache restore, explicit purge and shutdown");
    return 0;
}
