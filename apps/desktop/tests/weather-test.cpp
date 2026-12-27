#include <QEventLoop>
#include <QGuiApplication>
#include <cstring>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QTimer>
#include "WeatherNetwork.h"
#include "moc_weather.cpp"

// A sequential reply exercising the production reader, with no host or socket.
class ReplayReply final : public QNetworkReply {
    QByteArray pending_;
    qint64 readData(char *out, qint64 maximum) override {
        const auto size = qMin<qint64>(maximum,pending_.size());
        if (!size) return -1;
        std::memcpy(out,pending_.constData(),size);
        pending_.remove(0,int(size));
        return size;
    }
public:
    explicit ReplayReply(const QNetworkRequest &request, QObject *parent) {
        setParent(parent);
        setRequest(request);
        setUrl(request.url());
        open(ReadOnly | Unbuffered);
    }
    qint64 bytesAvailable() const override { return pending_.size()+QNetworkReply::bytesAvailable(); }
    void abort() override { done(OperationCanceledError); }
    void headers(int status, int length=-1, bool redirect=false) {
        setAttribute(QNetworkRequest::HttpStatusCodeAttribute,status);
        if (length>=0) setHeader(QNetworkRequest::ContentLengthHeader,length);
        if (redirect) setAttribute(QNetworkRequest::RedirectionTargetAttribute,QUrl("/another"));
        emit metaDataChanged();
    }
    void push(const QByteArray &bytes) { pending_+=bytes; emit readyRead(); }
    void done(NetworkError error=NoError) {
        if (error!=NoError) setError(error,"synthetic failure");
        setFinished(true);
        emit finished();
    }
};

#define CHECK(condition) do { if (!(condition)) { qCritical()<<"Weather test failed at"<<__LINE__<<#condition; return false; } } while (false)
struct WeatherNetworkTest {
    static bool check() {
        WeatherNetwork n(true);
        CHECK(!n.start(1,31.2304,121.4737) && !n.network_ && !n.process_);
        WeatherNetwork online(false);
        CHECK(!online.start(0,0,0) && !online.start(1,91,0) && !online.start(1,0,-181));
        CHECK(!online.start(1,NAN,0) && !online.start(1,0,INFINITY));
        CHECK(!online.network_ && !online.process_);
        const auto url = n.endpoint(31.2304,121.4737);
        CHECK(url.toEncoded()=="https://api.open-meteo.com/v1/forecast?latitude=31.2304&longitude=121.4737"
              "&timezone=Asia%2FShanghai&forecast_days=5&current=temperature_2m,weather_code,is_day"
              "&daily=weather_code,temperature_2m_max,temperature_2m_min");
        const auto req = n.requestFor(url);
        CHECK(req.attribute(QNetworkRequest::RedirectPolicyAttribute,-1).toInt()==QNetworkRequest::ManualRedirectPolicy);
        CHECK(req.attribute(QNetworkRequest::CookieLoadControlAttribute)==QNetworkRequest::Manual);
        CHECK(req.attribute(QNetworkRequest::CookieSaveControlAttribute)==QNetworkRequest::Manual);
        CHECK(req.transferTimeout()==5000);
        QNetworkProxy proxy;
        CHECK(n.proxyFor(url,"http://example.invalid:3128",{},false,proxy));
        CHECK(proxy.type()==QNetworkProxy::HttpProxy && proxy.port()==3128);
        CHECK(!n.proxyFor(url,"https://example.invalid",{},false,proxy));
        CHECK(n.proxyFor(url,"https://example.invalid",{},true,proxy));
        CHECK(!n.proxyFor(url,"http://user@example.invalid",{},false,proxy));
        CHECK(!n.proxyFor(url,"http://example.invalid/path",{},true,proxy));
        CHECK(n.proxyFor(url,"http://example.invalid","localhost,.OPEN-METEO.com",false,proxy));
        CHECK(proxy.type()==QNetworkProxy::NoProxy);
        CHECK(n.proxyFor(url,"socks5h://proxy.invalid","meteo.com",false,proxy));
        CHECK(proxy.type()==QNetworkProxy::Socks5Proxy);
        CHECK(n.proxyFor(url,"http://proxy.invalid","api.open-meteo.com:443",false,proxy));
        CHECK(proxy.type()==QNetworkProxy::NoProxy);

        int step=0, replies=0, last=0;
        QString result;
        QObject::connect(&n,&WeatherNetwork::resultReady,[&](int id, const QString &body){
            ++replies;
            last=id;
            result=body;
        });
        auto begin=[&](int ms=5000){
            n.cancel();
            n.active_=++step;
            n.deadline_.start(ms);
            auto *reply=new ReplayReply(req,&n);
            n.watch(reply);
            return reply;
        };
        auto *reply=begin();
        reply->headers(200,65536);
        reply->push(QByteArray(65535,'a'));
        reply->push("z");
        reply->done();
        CHECK(replies==1 && last==step && result.size()==65536 && result.endsWith('z'));
        for (int i=0;i<8;++i) {
            reply=begin();
            switch (i) {
            case 0: reply->headers(302); break;
            case 1: reply->headers(200,0,true); break;
            case 2: reply->headers(404); break;
            case 3: reply->headers(200,65537); break;
            case 4: reply->headers(200); reply->push(QByteArray(65536,'a')); reply->push("z"); break;
            case 5: reply->headers(200,10); reply->push("short"); reply->done(); break;
            case 6: reply->headers(200); reply->push("data"); reply->done(QNetworkReply::SslHandshakeFailedError); break;
            case 7: reply->push("no status"); reply->done(); break;
            }
            CHECK(reply->isFinished() && !n.deadline_.isActive() && !n.reply_);
            reply->done();  // a late signal can't complete the same request twice
            CHECK(replies==step && last==step && result.isEmpty() && !n.process_ && !n.network_);
        }
        reply=begin();
        reply->headers(200);
        reply->push("partial");
        n.cancel();
        n.cancel();
        CHECK(reply->error()==QNetworkReply::OperationCanceledError && replies==step-1);
        auto *replacement=begin();
        reply->done();
        replacement->headers(200);
        replacement->push("new");
        replacement->done();
        CHECK(replies==step-1 && last==step && result=="new");

        QEventLoop loop;
        QObject::connect(&n,&WeatherNetwork::resultReady,&loop,&QEventLoop::quit);
        begin(5)->headers(200);
        QTimer::singleShot(500,&loop,&QEventLoop::quit);
        loop.exec();
        CHECK(replies==step-1 && last==step && result.isEmpty() && !n.reply_ && !n.process_ && !n.network_);
        qInfo()<<"PASS weather endpoint, proxy rules, redirects, size, TLS error, cancellation and deadline";
        return true;
    }
};
#undef CHECK

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    const bool live = app.arguments().contains("--live");
    WeatherNetwork network(!live);
    if (!live && !WeatherNetworkTest::check()) return 1;
    const QString transport = !live ? "replay" : network.useSystemTls() ? "system curl" : "Qt TLS";
    if (live) qInfo().noquote() << "Weather transport:" << transport;
    QQmlEngine engine;
    engine.rootContext()->setContextProperty("transportName",transport);
    engine.rootContext()->setContextProperty("liveTest",live);
    engine.rootContext()->setContextProperty("productionNetwork",&network);
    bool warnings = false;
    QObject::connect(&engine,&QQmlEngine::warnings,[&warnings]{ warnings=true; });
    QObject::connect(&engine,&QQmlEngine::quit,&app,&QCoreApplication::quit);
    QQmlComponent component(&engine,QUrl::fromLocalFile(app.applicationDirPath()+"/weather-test.qml"));
    QScopedPointer<QObject> root(component.create());
    if (!root) {
        qCritical() << component.errors();
        return 1;
    }
    QTimer::singleShot(9000,&app,&QCoreApplication::quit);
    app.exec();
    if (warnings || !root->property("passed").toBool()) {
        qCritical() << "FAIL" << root->property("stage").toString();
        return 1;
    }
    qInfo().noquote() << "PASS" << root->property("stage").toString();
}
