#pragma once

#include <QObject>
#include <QProcess>
#include <QProcessEnvironment>
#include <QSslSocket>
#include <QStringList>
#include <cmath>

// The portable Qt 5 release uses OpenSSL 1.1. When the host provides only
// version 3, let Debian's curl verify the fixed forecast endpoint with the
// system trust store. A failed Qt request never retries through another client.
class WeatherNetwork final : public QObject {
    Q_OBJECT
    bool offline_;
    QProcess *active_ = nullptr;
    static constexpr int limit = 65536;

public:
    explicit WeatherNetwork(bool offline, QObject *parent = nullptr)
        : QObject(parent), offline_(offline) {}
    ~WeatherNetwork() override {
        cancel();
        // The event loop may have stopped before a cancelled transfer exited.
        for (auto *process : findChildren<QProcess *>()) {
            if (process->state() != QProcess::NotRunning) process->waitForFinished(500);
        }
    }

    Q_INVOKABLE bool useSystemTls() const {
        return !offline_ && !QSslSocket::supportsSsl();
    }

    Q_INVOKABLE void cancel() {
        auto *process = active_;
        active_ = nullptr;
        if (!process) return;
        disconnect(process, nullptr, this, nullptr);
        if (process->state() == QProcess::NotRunning) {
            process->deleteLater();
        } else {
            connect(process, qOverload<int,QProcess::ExitStatus>(&QProcess::finished),
                    process, &QProcess::deleteLater);
            process->kill();
        }
    }

    Q_INVOKABLE bool start(int id, double latitude, double longitude) {
        if (!useSystemTls() || id <= 0 ||
            !std::isfinite(latitude) || std::abs(latitude) > 90 ||
            !std::isfinite(longitude) || std::abs(longitude) > 180) return false;
        cancel();
        const QString url =
            QStringLiteral("https://api.open-meteo.com/v1/forecast?latitude=")
            + QString::number(latitude,'f',4) + "&longitude=" + QString::number(longitude,'f',4)
            + "&timezone=Asia%2FShanghai&forecast_days=5&current=temperature_2m,weather_code,is_day"
              "&daily=weather_code,temperature_2m_max,temperature_2m_min";

        auto *process = new QProcess(this);
        active_ = process;
        // Preserve proxy routing without passing app credentials, library paths
        // or curl configuration overrides to the external process.
        const auto env = QProcessEnvironment::systemEnvironment();
        QProcessEnvironment clean;
        clean.insert("LANG", "C");  // Qt 5 inherits the parent when the environment is empty.
        for (const auto &key : {"https_proxy","HTTPS_PROXY","all_proxy","ALL_PROXY","no_proxy","NO_PROXY"}) {
            if (env.contains(key)) clean.insert(key,env.value(key));
        }
        process->setProcessEnvironment(clean);
        process->setStandardInputFile(QProcess::nullDevice());
        process->setStandardErrorFile(QProcess::nullDevice());
        const auto finish = [this,process,id](const QString &body) {
            if (active_ != process) return;
            cancel();
            emit resultReady(id,body);
        };
        connect(process,&QProcess::readyReadStandardOutput,this,[process,finish] {
            if (process->bytesAvailable() > limit+4) finish({});
        });
        connect(process,&QProcess::errorOccurred,this,[finish](QProcess::ProcessError){finish({});});
        connect(process,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,
                [process,finish](int code,QProcess::ExitStatus status) {
            const auto body = process->readAllStandardOutput();
            if (code != 0 || status != QProcess::NormalExit ||
                body.size() > limit+4 || !body.endsWith("\n200")) {
                finish({});
                return;
            }
            finish(QString::fromUtf8(body.constData(), body.size()-4));
        });
        // --disable must be argv[1] to skip .curlrc. No redirects or shell.
        process->start(QStringLiteral("/usr/bin/curl"),{
            "--disable","--silent","--fail","--proto","=https",
            "--connect-timeout","3","--max-time","5","--max-filesize",QString::number(limit),
            "--write-out","\\n%{http_code}","--url",url
        });
        return true;
    }

signals:
    void resultReady(int requestId, QString body);
};
