#pragma once

#include <QNetworkAccessManager>
#include <QNetworkProxy>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QProcess>
#include <QProcessEnvironment>
#include <QSslSocket>
#include <QTimer>
#include <QUrl>
#include <cmath>

// The portable Qt 5 build can lack a compatible OpenSSL. Choose a transport
// before starting, never in response to a TLS, proxy or HTTP failure.
class WeatherNetwork final : public QObject {
    Q_OBJECT
    friend struct WeatherNetworkTest;  // Feed synthetic QNetworkReply objects, no sockets.
    static constexpr int limit = 65536;
    static constexpr int timeoutMs = 5000;
    const bool offline_;
    QNetworkAccessManager *network_ = nullptr;
    QNetworkReply *reply_ = nullptr;
    QProcess *process_ = nullptr;
    QTimer deadline_;
    QByteArray body_;
    int active_ = 0;

    static QUrl endpoint(double latitude, double longitude) {
        return QUrl(QStringLiteral("https://api.open-meteo.com/v1/forecast?latitude=")
            + QString::number(latitude,'f',4) + "&longitude=" + QString::number(longitude,'f',4)
            + "&timezone=Asia%2FShanghai&forecast_days=5&current=temperature_2m,weather_code,is_day"
              "&daily=weather_code,temperature_2m_max,temperature_2m_min");
    }

    static QByteArray option(const char *lower, const char *upper) {
        const auto value = qgetenv(lower);
        return value.isEmpty() ? qgetenv(upper) : value;
    }

    // Qt 5 on Linux doesn't reliably pick up HTTPS_PROXY. Honor HTTP CONNECT
    // and SOCKS5 explicitly. A TLS-to-proxy URL cannot be downgraded to HTTP.
    static bool proxyFor(const QUrl &url, const QByteArray &route, const QByteArray &exceptions,
                         bool curl, QNetworkProxy &proxy) {
        proxy = QNetworkProxy();
        if (route.isEmpty()) return true;
        const auto host = url.host().toLatin1();
        for (auto rule : exceptions.toLower().split(',')) {
            rule = rule.trimmed();
            if (rule.endsWith(":443")) rule.chop(4);
            if (rule.startsWith('.')) rule.remove(0,1);
            if (rule=="*" || host==rule || host.endsWith('.'+rule)) {
                proxy = QNetworkProxy::NoProxy;
                return true;
            }
        }
        const auto address = QUrl::fromEncoded(route, QUrl::StrictMode);
        if (!address.isValid() || address.host().isEmpty() || address.authority().contains('@') ||
            address.hasQuery() || address.hasFragment() || address.port()==0 ||
            !(address.path().isEmpty() || address.path()=="/")) return false;
        const auto scheme = address.scheme();
        if (scheme=="https") return curl;
        if (scheme=="http") {
            proxy = QNetworkProxy(QNetworkProxy::HttpProxy,address.host(),address.port(80));
        } else if (scheme=="socks5" || scheme=="socks5h") {
            proxy = QNetworkProxy(QNetworkProxy::Socks5Proxy,address.host(),address.port(1080));
        } else return false;
        return true;
    }

    void finish(bool success) {
        const int id = active_;
        if (!id) return;
        const auto result = success ? QString::fromUtf8(body_.constData(),body_.size()) : QString();
        cancel();
        emit resultReady(id,result);
    }

    // Both transports share one byte budget. curl appends a four-byte status.
    bool collect(QIODevice *source, int trailer=0) {
        while (source->bytesAvailable()>0) {
            const auto count = source->bytesAvailable();
            if (count > limit + trailer - body_.size()) return false;
            const auto chunk = source->read(count);
            if (chunk.isEmpty()) return false;
            body_ += chunk;
        }
        return true;
    }

    static QNetworkRequest requestFor(const QUrl &url) {
        QNetworkRequest req(url);
        req.setAttribute(QNetworkRequest::RedirectPolicyAttribute,QNetworkRequest::ManualRedirectPolicy);
        req.setAttribute(QNetworkRequest::CookieLoadControlAttribute,QNetworkRequest::Manual);
        req.setAttribute(QNetworkRequest::CookieSaveControlAttribute,QNetworkRequest::Manual);
        req.setAttribute(QNetworkRequest::AuthenticationReuseAttribute,QNetworkRequest::Manual);
        req.setAttribute(QNetworkRequest::CacheLoadControlAttribute,QNetworkRequest::AlwaysNetwork);
        req.setAttribute(QNetworkRequest::CacheSaveControlAttribute,false);
        req.setRawHeader("Accept-Encoding","identity");
        req.setTransferTimeout(timeoutMs);
        return req;
    }

    static bool acceptable(QNetworkReply *reply) {
        const auto code = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute);
        const auto length = reply->header(QNetworkRequest::ContentLengthHeader);
        return (!code.isValid() || code.toInt()==200)
            && !reply->attribute(QNetworkRequest::RedirectionTargetAttribute).isValid()
            && (!length.isValid() || length.toLongLong()<=limit);
    }

    void watch(QNetworkReply *reply) {
        reply_ = reply;
        reply->setReadBufferSize(limit+1);
        connect(reply,&QNetworkReply::metaDataChanged,this,[this,reply] {
            if (reply_==reply && !acceptable(reply)) finish(false);
        });
        connect(reply,&QNetworkReply::readyRead,this,[this,reply] {
            if (reply_==reply && !collect(reply)) finish(false);
        });
        connect(reply,&QNetworkReply::finished,this,[this,reply] {
            if (reply_!=reply) return;
            const auto length = reply->header(QNetworkRequest::ContentLengthHeader);
            finish(reply->error()==QNetworkReply::NoError && acceptable(reply) &&
                   reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt()==200 &&
                   collect(reply) && (!length.isValid() || length.toLongLong()==body_.size()));
        });
    }

    void startCurl(const QUrl &url, const QByteArray &route) {
        auto *process = new QProcess(this);
        process_ = process;
        QProcessEnvironment clean;
        clean.insert("LANG","C");  // An empty environment would inherit the caller's configuration.
        if (!route.isEmpty()) clean.insert("https_proxy",QString::fromUtf8(route));
        process->setProcessEnvironment(clean);
        process->setStandardInputFile(QProcess::nullDevice());
        process->setStandardErrorFile(QProcess::nullDevice());
        connect(process,&QProcess::readyReadStandardOutput,this,[this,process] {
            if (process_==process && !collect(process,4)) finish(false);
        });
        connect(process,&QProcess::errorOccurred,this,[this,process](QProcess::ProcessError) {
            if (process_==process) finish(false);
        });
        connect(process,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,
                [this,process](int code,QProcess::ExitStatus status) {
            if (process_!=process) return;
            if (code!=0 || status!=QProcess::NormalExit || !collect(process,4) || !body_.endsWith("\n200"))
                return finish(false);
            body_.chop(4);
            finish(true);
        });
        // --disable must be argv[1] to skip .curlrc. No redirects or shell.
        process->start(QStringLiteral("/usr/bin/curl"),{
            "--disable","--silent","--fail","--proto","=https",
            "--connect-timeout","3","--max-time","5","--max-filesize",QString::number(limit),
            "--write-out","\\n%{http_code}","--url",url.toString(QUrl::FullyEncoded)
        });
    }

public:
    explicit WeatherNetwork(bool offline, QObject *parent = nullptr)
        : QObject(parent), offline_(offline) {
        deadline_.setSingleShot(true);
        deadline_.setTimerType(Qt::PreciseTimer);
        connect(&deadline_,&QTimer::timeout,this,[this]{finish(false);});
    }
    ~WeatherNetwork() override {
        cancel();
        for (auto *process : findChildren<QProcess *>()) {
            if (process->state()!=QProcess::NotRunning) process->waitForFinished(500);
        }
    }

    bool useSystemTls() const { return !offline_ && !QSslSocket::supportsSsl(); }

    Q_INVOKABLE void cancel() {
        deadline_.stop();
        active_ = 0;
        body_.clear();
        if (auto *reply = reply_) {
            reply_ = nullptr;
            disconnect(reply,nullptr,this,nullptr);
            if (reply->isRunning()) reply->abort();
            reply->deleteLater();
        }
        auto *process = process_;
        process_ = nullptr;
        if (!process) return;
        disconnect(process,nullptr,this,nullptr);
        if (process->state()==QProcess::NotRunning) {
            process->deleteLater();
        } else {
            connect(process,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),
                    process,&QProcess::deleteLater);
            process->kill();
        }
    }

    Q_INVOKABLE bool start(int id, double latitude, double longitude) {
        if (offline_ || id<=0 || !std::isfinite(latitude) || std::abs(latitude)>90 ||
            !std::isfinite(longitude) || std::abs(longitude)>180) return false;
        cancel();
        const auto url = endpoint(latitude,longitude);
        const bool curl = useSystemTls();
        auto route = option("https_proxy","HTTPS_PROXY");
        if (route.isEmpty()) route = option("all_proxy","ALL_PROXY");
        QNetworkProxy proxy;
        if (!proxyFor(url,route,option("no_proxy","NO_PROXY"),curl,proxy)) return false;
        active_ = id;
        deadline_.start(timeoutMs);
        if (curl) {
            startCurl(url,proxy.type()==QNetworkProxy::NoProxy ? QByteArray() : route);
        } else {
            if (!network_) network_ = new QNetworkAccessManager(this);
            network_->setProxy(proxy);
            watch(network_->get(requestFor(url)));
        }
        return true;
    }

signals:
    void resultReady(int requestId, QString body);
};
