#include "WidgetsBackend.h"
#include "moc_widgets.cpp"
#include <QCoreApplication>
#include <QTcpServer>
#include <QTcpSocket>

static void check(bool value,const char *message) {
    if(!value)qFatal("FAIL: %s",message);
}

static void waitFor(const std::function<bool()> &done) {
    QElapsedTimer timer;
    timer.start();
    while(!done()&&timer.elapsed()<3000)
        QCoreApplication::processEvents(QEventLoop::WaitForMoreEvents,20);
    check(done(),"timeout waiting for a local reply or cancellation");
}

int main(int argc,char **argv) {
    QCoreApplication app(argc,argv);
    WidgetsBackend backend;
    const auto noProcess=[&]{
        for(auto *p:backend.findChildren<QProcess*>())
            if(p->state()!=QProcess::NotRunning)return false;
        return true;
    };
    if(backend.offline()){
        backend.subscribe("https://example.invalid/rss");
        check(!backend.loading()&&backend.articles().isEmpty()&&backend.feedStatus()=="离线模式"
              &&backend.findChildren<QProcess*>().isEmpty(),"offline must not start curl");
        qInfo()<<"PASS offline, no network process";
        return 0;
    }
    for(auto url:{"file:///tmp/f","http://example.invalid/f","https://name:pass@example.invalid/f",
                  "https://example.invalid/f?access_token=abc","https://example.invalid/f?%61pi_key=abc",
                  "https://example.invalid/f?lang=x;sig=secret","https://example.invalid/f%0A",
                  "https://example.invalid/f#fragment"})
        check(!backend.publicFeed(url),"sensitive or unsafe subscription");
    check(backend.publicFeed("https://example.invalid/f?lang=zh"),"public HTTPS feed");

    QTcpServer server;
    check(server.listen(QHostAddress::LocalHost,0),"private loopback");
    const auto host=QString("http://127.0.0.1:%1").arg(server.serverPort());
    const auto source=host+"/feeds/news";
    QByteArray body,code="200 OK";
    int gets=0,held=0;
    QObject::connect(&server,&QTcpServer::newConnection,[&]{
        auto *s=server.nextPendingConnection();
        QObject::connect(s,&QTcpSocket::readyRead,[&,s]{
            if(!s->peek(65536).contains("\r\n\r\n"))return;
            const auto headers=s->readAll();
            check(headers.startsWith("GET /")&&!headers.startsWith("GET /redirected ")
                  &&!headers.toLower().contains("authorization:")&&!headers.toLower().contains("cookie:"),
                  "GET only, no redirects, auth or cookies");
            ++gets;
            if(headers.startsWith("GET /hold ")){++held;return;}
            QByteArray reply="HTTP/1.1 "+code+"\r\nConnection: close\r\n";
            if(code.startsWith("302"))reply+="Location: /redirected\r\n";
            s->write(reply+"Content-Length: "+QByteArray::number(body.size())+"\r\n\r\n"+body);
            s->disconnectFromHost();
        });
    });
    const auto idle=[&]{return !backend.loading()&&noProcess();};
    const auto get=[&](const QString &endpoint){
        const auto before=gets;
        backend.subscribe(endpoint);
        waitFor(idle);
        check(gets==before+1,"single HTTP request");
    };
    body="<rss><channel><item><title><![CDATA[<b>Latest</b>]]></title>"
         "<link>../article/1</link></item></channel></rss>";
    get(source);
    auto first=backend.articles();
    check(first.size()==1&&first[0].toMap()["title"]=="Latest"
          &&first[0].toMap()["link"]==host+"/article/1","RSS title and relative URL");
    QByteArray entries;
    for(int i=0;i<14;++i)
        entries+="<item><title>"+QByteArray::number(i)+"</title></item>";
    const auto preserve=[&](const QByteArray &data,const QByteArray &http="200 OK"){
        code=http;body=data;
        backend.subscribe(source);
        check(backend.loading()&&backend.articles()==first,"refresh does not erase titles");
        waitFor(idle);
        check(backend.articles()==first&&backend.feedStatus().contains("缓存"),"preserve same-source cache");
        code="200 OK";
    };
    preserve("<rss><channel>"+entries+"<item>");
    preserve("<!DOCTYPE feed><feed><entry><title>bad</title></entry></feed>");
    preserve("<html><item><title>unrelated</title></item></html>");
    preserve("<feed><entry><title>bad</title></entry></feed>","503 Unavailable");
    preserve("","302 Found");
    preserve(QByteArray(1024*1024+1,'x'));
    body="<rss><channel>"+entries+"</channel></rss>";
    get(source);
    check(backend.articles().size()==12&&backend.articles().last().toMap()["title"]=="11","cap at 12");
    body="<rss><channel/></rss>";
    get(source);
    check(backend.articles().isEmpty()&&backend.feedStatus()=="暂无文章","valid empty feed clears cache");

    body="<feed xmlns='http://www.w3.org/2005/Atom' xml:base='https://example.invalid/'>"
         "<entry xml:base='stories/'><title>Atom</title><link href='source' rel='self'/>"
         "<link href='post' rel='alternate'/></entry>";
    for(const auto &link:QList<QByteArray>{"file:///etc/passwd","javascript:alert(1)",
            "https://user:pass@example.invalid/","https://example.invalid/?token=secret","%00",
            "https://example.invalid/"+QByteArray(4100,'a')})
        body+="<entry><title>Safe title</title><link href='"+link+"'/></entry>";
    body+="</feed>";
    get(host+"/atom");
    const auto articles=backend.articles();
    check(articles.size()==7&&articles[0].toMap()["link"]=="https://example.invalid/stories/post",
          "Atom alternate link inherits xml:base");
    for(int i=1;i<articles.size();++i)
        check(articles[i].toMap()["link"].toString().isEmpty(),"inert unsafe link");
    body="<rss>";
    get(host+"/other");
    check(backend.articles().isEmpty()&&!backend.feedStatus().contains("缓存"),"no cross-source cache");

    backend.subscribe(host+"/hold");
    waitFor([&]{return held==1;});
    backend.subscribe(host+"/hold");
    body="<feed><entry><title>Replacement</title></entry></feed>";
    get(source);
    check(held==1&&backend.articles().size()==1&&backend.articles()[0].toMap()["title"]=="Replacement",
          "replacement wins, duplicate requests coalesced");
    backend.subscribe(host+"/hold");
    waitFor([&]{return held==2;});
    backend.subscribe("");
    check(!backend.loading()&&backend.articles().isEmpty(),"unsubscribe immediately clears");
    waitFor(noProcess);
    check(backend.feedStatus()=="尚未订阅"&&backend.articles().isEmpty(),"stale callback ignored");
    qInfo()<<"PASS RSS/Atom, safe links, 6 cache fallback cases, switch, cancellation, no active curl";
}
