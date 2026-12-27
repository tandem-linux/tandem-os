// Isolated clipboard and loopback HTTP only. Never contacts external services.
#include "WidgetsBackend.h"
#include <QElapsedTimer>
#include <QTemporaryDir>
#include <QTcpServer>
#include <QTcpSocket>
#include <QThread>
#include "moc_widgets.cpp"

static void waitUntil(const std::function<bool()> &done){
    QElapsedTimer t;
    t.start();
    while(!done()&&t.elapsed()<3000){
        QApplication::processEvents();
        QThread::msleep(5);
    }
    Q_ASSERT(done());
}
int main(int argc,char**argv){
    QApplication app(argc,argv);
    WidgetsBackend backend;
    auto *clipboard=app.clipboard();
    clipboard->setText("before consent");
    Q_ASSERT(backend.history().isEmpty());
    backend.record(true);
    Q_ASSERT(backend.history().isEmpty());
    clipboard->setText("hello");
    clipboard->setText("password: do not store");
    clipboard->setText("验证码 049385");
    auto *mime=new QMimeData;
    mime->setText("hide");
    mime->setData("application/x-sensitive","true");
    clipboard->setMimeData(mime);
    Q_ASSERT(backend.history()==QStringList{"hello"});
    clipboard->setText("world");
    backend.copyHistory(1);
    Q_ASSERT(clipboard->text()=="hello");
    backend.record(false);
    Q_ASSERT(backend.history().isEmpty());
    QTemporaryDir dir;
    QImage photo(30,40,QImage::Format_RGB32);
    photo.fill(Qt::blue);
    const auto image=dir.filePath("one.png");
    Q_ASSERT(photo.save(image));
    QFile::link(image,dir.filePath("link.png"));
    QFile invalid(dir.filePath("broken.jpg"));
    invalid.open(QFile::WriteOnly);invalid.write("bad");invalid.close();
    backend.loadPhotos(dir.path());
    Q_ASSERT(backend.photos().size()==1);
    backend.monitor(true);
    QThread::msleep(150);
    backend.sample();
    Q_ASSERT(backend.system().value("disk").toInt()>=0);
    Q_ASSERT(backend.system().value("cpu").toInt()>=0);
    Q_ASSERT(backend.system()["memory"].toInt()>=0&&backend.system()["memory"].toInt()<=100);
    Q_ASSERT(backend.system()["memoryTotal"].toDouble()>0);
    Q_ASSERT(backend.system()["memorySamples"].toList().size()==2);
    Q_ASSERT(backend.system()["cpuSamples"].toList().size()==1);
    if(backend.system()["gpu"].toInt()<0)Q_ASSERT(backend.system()["gpuSamples"].toList().isEmpty());
    for(int i=0;i<22;++i)backend.sample();
    Q_ASSERT(backend.system()["memorySamples"].toList().size()==20);
    qInfo()<<"System samples"<<backend.system();
    backend.monitor(false);
    Q_ASSERT(!backend.publicFeed("https://user:pass@example.invalid/rss"));
    Q_ASSERT(!backend.publicFeed("https://example.invalid/rss?access_token=abc"));
    Q_ASSERT(!backend.publicFeed("https://example.invalid/rss?%61pi_key=abc"));
    Q_ASSERT(backend.publicFeed("https://example.invalid/rss?lang=zh"));
    backend.subscribe("file:///tmp/foo");
    Q_ASSERT(!backend.loading()&&backend.articles().isEmpty());
    backend.configureHome("http://192.168.1.1","switch.home","abcdef");
    Q_ASSERT(!backend.home()["configured"].toBool());
    QTcpServer local;
    Q_ASSERT(local.listen(QHostAddress::LocalHost,0));
    bool on=false;
    int updates=0;
    auto url=QString("http://127.0.0.1:%1").arg(local.serverPort());
    QObject::connect(&local,&QTcpServer::newConnection,[&]{
        auto *client=local.nextPendingConnection();
        QObject::connect(client,&QTcpSocket::readyRead,[client,&on,&updates]{
            auto bytes=client->peek(65536);
            if(!bytes.contains("\r\n\r\n"))return;
            if(bytes.startsWith("POST")&&!bytes.endsWith("}"))return;
            client->readAll();
            QByteArray body;
            if(bytes.startsWith("GET /rss ")){
                body="<rss><channel><item><title>Local test</title><link>https://example.invalid/test</link></item></channel></rss>";
            }else if(bytes.startsWith("GET /atom ")){
                body="<feed><entry><title>Atom</title><link href='file:///etc/passwd'/></entry></feed>";
            }else if(bytes.startsWith("GET /malformed ")){
                body="<rss><channel><item><title>Broken";
            }else{
                Q_ASSERT(bytes.contains("Authorization: Bearer test-value"));
                if(bytes.startsWith("GET /api/states/switch.home ")){
                    body=QByteArray("{\"entity_id\":\"switch.home\",\"state\":\"")+(on?"on":"off")+"\",\"attributes\":{\"friendly_name\":\"Office\"}}";
                }else{
                    Q_ASSERT(bytes.startsWith("POST /api/services/switch/turn_on "));
                    Q_ASSERT(bytes.endsWith("{\"entity_id\":\"switch.home\"}"));
                    on=true;updates++;body="[]";
                }
            }
            client->write("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: "+QByteArray::number(body.size())+"\r\n\r\n"+body);
            client->disconnectFromHost();
        });
    });
    const auto settled=[&]{return !backend.loading();};
    backend.subscribe(url+"/rss");
    waitUntil(settled);
    qInfo()<<"RSS"<<backend.feedStatus()<<backend.articles();
    Q_ASSERT(backend.articles().size()==1&&backend.articles()[0].toMap()["title"]=="Local test");
    backend.subscribe(url+"/atom");
    waitUntil(settled);
    Q_ASSERT(backend.articles().size()==1&&backend.articles()[0].toMap()["link"].toString().isEmpty());
    backend.subscribe(url+"/malformed");
    waitUntil(settled);
    Q_ASSERT(backend.articles().isEmpty());
    const auto live=[&]{return !backend.home()["busy"].toBool();};
    backend.configureHome(url,"switch.home","test-value");
    waitUntil(live);
    Q_ASSERT(backend.home()["state"]=="off"&&backend.home()["switchable"].toBool());
    backend.toggleHome();
    waitUntil(live);
    Q_ASSERT(on&&updates==1&&backend.home()["state"]=="on");
    backend.disconnectHome();
    Q_ASSERT(!backend.home()["configured"].toBool());
    qInfo()<<"PASS: clipboard consent + filters, photo validation, system samples, RSS, Atom, Home Assistant state and control via loopback.";
}
