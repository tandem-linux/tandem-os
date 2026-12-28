#pragma once
#include "InferenceLease.h"
#include "InferenceProcess.h"
#include <memory>

#include <QCoreApplication>
#include <QFileInfo>
#include <QTimer>
#include <QHostAddress>
#include <sys/stat.h>
#include <unistd.h>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QPointer>
#include <QProcess>
#include <QSslSocket>
#include <QStandardPaths>
#include <QRegularExpression>
#include <QUrl>
#include <QVariantMap>

// Opt-in client for the developer A2UI gateway. No URLs or executable content
// are read from the prompt, the document, or a stream response.
class WishStream final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool onDevice READ onDevice CONSTANT)
    Q_PROPERTY(bool configured READ configured CONSTANT)

public:
    explicit WishStream(bool offline, QObject *parent = nullptr)
        : QObject(parent), endpoint_(offline ? QString() : qEnvironmentVariable("TANDEM_WISH_URL").trimmed()) {}
    ~WishStream() override { release(); }

    bool onDevice() const { return endpoint_=="local-model"; }
    bool configured() const { return !endpoint_.isEmpty(); }

    Q_INVOKABLE QString start(const QString &surface, QVariantMap request) {
        if (!configured()) return QStringLiteral("未配置许愿网关。");
        if (reply_ || worker_) return QStringLiteral("另一个窗口正在生成。");
        const bool service=endpoint_=="unix";
        // Local service activation must be an explicit choice, independent of
        // the model endpoint and credentials owned by the gateway process.
        QString path;
        if(service){
            const auto base=qEnvironmentVariable("XDG_RUNTIME_DIR");
            path=base+"/tandem/wishes.sock";
            struct stat st{};
            if(!base.startsWith('/') || ::lstat(QFile::encodeName(path).constData(),&st) ||
               !S_ISSOCK(st.st_mode) || st.st_uid!=::getuid() || (st.st_mode&0077))
                return QStringLiteral("许愿服务尚未启动或套接字权限不正确。");
        }
        const QUrl endpoint(service?QStringLiteral("http://localhost/api/wishes"):endpoint_, QUrl::StrictMode);
        const bool local = endpoint.host().compare("localhost", Qt::CaseInsensitive) == 0
                           || QHostAddress(endpoint.host()).isLoopback();
        if (!onDevice() && (!endpoint.isValid() || endpoint.host().isEmpty() || !endpoint.userInfo().isEmpty()
            || endpoint.hasFragment() || !(endpoint.scheme() == "https" || (endpoint.scheme() == "http" && local))))
            return QStringLiteral("网关地址须为本机 HTTP 或 HTTPS 地址。");
        static const QRegularExpression validTarget(QStringLiteral("^(?:files|notes|generated:[A-Za-z0-9_-]{1,54})$"));
        if (!validTarget.match(surface).hasMatch()) return QStringLiteral("目标窗口未开放许愿。");
        request.insert("surfaceId", QStringLiteral("wish-") + QString(surface).replace(':','-'));
        const auto prompt = request.value("prompt").toString().trimmed();
        if (prompt.isEmpty() || prompt.size() > 800 || request.value("components").toList().size() > 160)
            return QStringLiteral("请求超出窗口限制。");
        if (onDevice()) {
            if (!surface.startsWith("generated:")) return QStringLiteral("本机生成只支持自建清单窗口。");
            // A hot edit needs IDs, ordering, layout and the presence of a timer.
            // Keep all labels, user-entered fields and checked states in Qt.
            QVariantList outline;
            for (const auto &item:request.value("components").toList()) {
                const auto row=item.toMap(), parts=row.value("component").toMap();
                const QString id=row.value("id").toString();
                QVariantMap projected;
                if (id=="root") {
                    const auto root=parts.value("Column").toMap();
                    const auto ids=root.value("children").toMap().value("explicitList").toStringList();
                    projected.insert("Column",QVariantMap{{"children",QVariantMap{{"explicitList",ids}}},
                        {"tandemLayout",root.value("tandemLayout","list").toString()}});
                } else if(parts.contains("TandemTimer")) projected.insert("TandemTimer",true);
                outline.append(QVariantMap{{"id",id},{"component",projected}});
            }
            request={{"surfaceId",request.value("surfaceId")},{"prompt",prompt},{"components",outline}};
        }
        const auto body = QJsonDocument(QJsonObject::fromVariantMap(request)).toJson(QJsonDocument::Compact);
        if (body.size() > 262144) return QStringLiteral("窗口内容过长。");
        QNetworkRequest http(endpoint);
        http.setHeader(QNetworkRequest::ContentTypeHeader,"application/json");
        http.setRawHeader("Accept","application/x-ndjson");
        http.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::ManualRedirectPolicy);
        http.setTransferTimeout(45000);
        target_ = surface;
        wireId_ = request.value("surfaceId").toString();
        buffer_.clear();
        readBytes_ = 0;
        sawPatch_ = false;
        sawDone_ = false;
        if (onDevice()) return startLocal(body);
        if (service || (endpoint.scheme()=="https" && !QSslSocket::supportsSsl())) {
            return startCurl(endpoint,body,path);
        }
        auto *r = network_.post(http,body);
        reply_ = r;
        r->setReadBufferSize(131072);
        connect(r,&QNetworkReply::readyRead,this,[this,r]{ if (reply_ == r) pull(r); });
        connect(r,&QNetworkReply::finished,this,[this,r] {
            if (reply_ != r || !pull(r)) return;
            const int status = r->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
            if (status != 200) {
                const auto message = QJsonDocument::fromJson(buffer_).object().value("error").toString().left(220);
                reject(message.isEmpty() ? QStringLiteral("许愿网关连接失败或返回了错误。") : message);
                return;
            }
            finish(r->error()==QNetworkReply::NoError);
        });
        return {};
    }

    Q_INVOKABLE void cancel() { release(); }

signals:
    // In Qt 6 QVariantList crosses a signal as an array-like sequence. Send
    // canonical JSON so QML can keep strict Array.isArray checks at every depth.
    void patchReceived(QString surface, QString operationJson);
    void completed(QString surface);
    void failed(QString surface, QString reason);

private:
    QProcess *watchWorker(std::shared_ptr<InferenceLease> lease={}) {
        auto *p=lease ? new InferenceProcess(this) : new QProcess(this);
        if(lease){
            // release() may detach this worker before SIGKILL takes effect.
            // Keep its own lease until the exact process has actually exited.
            connect(p,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),p,
                [lease]{lease->release();});
            connect(p,&QProcess::errorOccurred,p,[lease](QProcess::ProcessError error){
                if(error==QProcess::FailedToStart)lease->release();
            });
        }
        worker_=p;
        headers_.clear();headersReady_=onDevice();
        connect(p,&QProcess::readyReadStandardOutput,this,[this,p]{if(worker_==p) pullProcess(p);});
        connect(p,&QProcess::errorOccurred,this,[this,p](QProcess::ProcessError error){
            if(worker_==p && error==QProcess::FailedToStart)reject(onDevice()?QStringLiteral("无法启动本机生成。"):QStringLiteral("无法启动系统 curl 客户端。"));
        });
        connect(p,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),this,[this,p](int code,QProcess::ExitStatus status){
            if(worker_!=p || !pullProcess(p))return;
            if(onDevice() && status==QProcess::NormalExit && code==75){
                reject(QStringLiteral("本机模型正在使用中，请稍后重试"));
                return;
            }
            if(code!=0 || status!=QProcess::NormalExit || !headersReady_){
                reject(onDevice()?QStringLiteral("未能完成本机生成。请检查模型环境，或试试下方的清单示例。"):QStringLiteral("许愿网关连接失败，请检查服务和证书。"));return;
            }
            finish(true);
        });
        return p;
    }
    QString startLocal(const QByteArray &body) {
        const auto python=qEnvironmentVariable("TANDEM_AGENT_PYTHON");
        const auto node=qEnvironmentVariable("TANDEM_AGENT_NODE");
        const auto runtime=qEnvironmentVariable("TANDEM_AGENT_MODEL_DIR");
        const auto script=QCoreApplication::applicationDirPath()+"/tools/local_wish.py";
        if(!QFileInfo(python).isAbsolute() || !QFileInfo(node).isAbsolute() ||
           !QFileInfo(runtime).isAbsolute() || !QFileInfo(script).isFile()){
            release();
            return QStringLiteral("请通过 local-assistant --studio 启用本机生成。");
        }
        auto lease=std::make_shared<InferenceLease>();
        const auto error=lease->acquire();
        if(!error.isEmpty()){
            release();
            return error;
        }
        auto *p=watchWorker(lease);
        QProcessEnvironment env;
        env.insert("LANG","C.UTF-8");
        env.insert("PATH","/usr/bin:/bin");
        p->setProcessEnvironment(env);
        p->setWorkingDirectory("/");
        p->setStandardErrorFile(QProcess::nullDevice());
        QTimer::singleShot(45000,p,[this,p]{
            if(worker_==p)reject(QStringLiteral("本机生成超时，已撤回更新。"));
        });
        p->start(python,{"-IB",script,runtime,node});
        p->write(body);
        p->closeWriteChannel();
        return {};
    }
    // PyQt's distributable Qt 5 binaries target OpenSSL 1.1. Debian 13
    // supplies OpenSSL 3. Use the system TLS client only for this ABI mismatch.
    QString startCurl(const QUrl &endpoint, const QByteArray &body, const QString &path) {
        const auto program=QStandardPaths::findExecutable("curl",{"/usr/bin","/bin"});
        if(program.isEmpty())return QStringLiteral("请安装系统 curl 以连接本机或 HTTPS 许愿网关。");
        auto *p=watchWorker();
        // No shell, user curl config, redirect, or insecure certificate option.
        QStringList args{"--disable","--silent","--show-error","--no-buffer","--include","--suppress-connect-headers",
            "--proto",path.isEmpty()?"=https":"=http","--connect-timeout","10","--max-time","90","--header","Expect:",
            "--header","Content-Type: application/json","--header","Accept: application/x-ndjson",
            "--data-binary","@-"};
        if(!path.isEmpty()){
            args<<"--noproxy"<<"*"<<"--unix-socket"<<path;
            QProcessEnvironment env;env.insert("PATH","/usr/bin:/bin");
            p->setProcessEnvironment(env);
        }
        args<<"--"<<endpoint.toString(QUrl::FullyEncoded);
        p->start(program,args);
        p->write(body);p->closeWriteChannel();
        return {};
    }
    bool pullProcess(QProcess *p) {
        auto chunk=p->readAllStandardOutput();
        if(!headersReady_){
            headers_+=chunk;
            int end=headers_.indexOf("\r\n\r\n");
            if(end<0){
                if(headers_.size()>32768){reject(QStringLiteral("许愿响应头过长。"));return false;}
                return true;
            }
            if(end>32768){reject(QStringLiteral("许愿响应头过长。"));return false;}
            const auto lines=headers_.left(end).split('\n');
            const auto status=lines.value(0).simplified().split(' ').value(1).toInt();
            QByteArray type;
            for(const auto &header:lines)if(header.toLower().startsWith("content-type:"))
                type=header.mid(13).split(';').value(0).trimmed().toLower();
            if(status!=200 || type!="application/x-ndjson"){
                reject(QStringLiteral("许愿网关返回错误或数据流类型不正确。"));return false;
            }
            chunk=headers_.mid(end+4);headers_.clear();headersReady_=true;
        }
        return feed(p,chunk);
    }
    void finish(bool success) {
        if(!success || !buffer_.trimmed().isEmpty() || !sawDone_ || !sawPatch_){
            reject(QStringLiteral("生成流不完整，已撤回未完成的更新。"));return;
        }
        const auto id=target_;
        release();emit completed(id);
    }
    void release() {
        auto *r = reply_.data();
        reply_ = nullptr;
        if (r) {
            disconnect(r,nullptr,this,nullptr);
            if (!r->isFinished()) r->abort();
            r->deleteLater();
        }
        auto *p=worker_.data();worker_=nullptr;
        if(p){
            disconnect(p,nullptr,this,nullptr);
            if(p->state()==QProcess::NotRunning)p->deleteLater();
            else {
                // kill() is asynchronous. Let Qt reap the child before
                // deletion rather than blocking the UI in ~QProcess.
                connect(p,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),p,&QObject::deleteLater);
                connect(p,&QProcess::errorOccurred,p,[p](QProcess::ProcessError error){
                    if(error==QProcess::FailedToStart)p->deleteLater();
                });
                p->kill();
            }
        }
        target_.clear();wireId_.clear();buffer_.clear();headers_.clear();
    }
    void reject(const QString &reason) {
        const auto id=target_;
        release();emit failed(id,reason);
    }
    bool pull(QNetworkReply *r) {
        const auto chunk=r->readAll();
        const int status=r->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        if(status!=200){
            if(buffer_.size()+chunk.size()>8192){reject(QStringLiteral("网关请求失败。"));return false;}
            buffer_.append(chunk);return true;
        }
        const auto type=r->header(QNetworkRequest::ContentTypeHeader).toString().section(';',0,0).trimmed();
        if(type.compare("application/x-ndjson",Qt::CaseInsensitive)!=0){reject(QStringLiteral("网关未返回 NDJSON 数据流。"));return false;}
        return feed(r,chunk);
    }
    bool feed(QObject *source,const QByteArray &chunk){
        readBytes_+=chunk.size();
        if(readBytes_>1048576){reject(QStringLiteral("生成流超过 1 MiB。"));return false;}
        buffer_.append(chunk);
        int pos;
        while((pos=buffer_.indexOf('\n'))>=0) {
            const auto line=buffer_.left(pos).trimmed();buffer_.remove(0,pos+1);
            if(line.isEmpty())continue;
            const auto frame=QJsonDocument::fromJson(line).object();
            if(pos>131072 || frame.size()!=1 || sawDone_){reject(QStringLiteral("网关消息格式无效。"));return false;}
            if(frame.value("done").isBool()&&frame.value("done").toBool()){sawDone_=true;continue;}
            if(frame.contains("error")){reject(frame.value("error").toString(QStringLiteral("生成失败。")).left(220));return false;}
            const auto op=frame.keys().first();auto payload=frame.value(op).toObject();
            if ((op!="surfaceUpdate"&&op!="beginRendering"&&op!="dataModelUpdate") || payload.value("surfaceId")!=wireId_){
                reject(QStringLiteral("收到不支持的操作或错误的窗口标识。"));return false;
            }
            payload.insert("surfaceId",target_);
            sawPatch_=true;
            const auto patch = QJsonDocument(QJsonObject{{op,payload}}).toJson(QJsonDocument::Compact);
            emit patchReceived(target_,QString::fromUtf8(patch));
            if (reply_.data()!=source && worker_.data()!=source) return false; // QML rejected the catalog or the user cancelled.
        }
        if(buffer_.size()>131072){reject(QStringLiteral("单条组件消息过长。"));return false;}
        return true;
    }
    QString endpoint_,target_,wireId_;
    QNetworkAccessManager network_;
    QPointer<QNetworkReply> reply_;
    QPointer<QProcess> worker_;
    QByteArray buffer_,headers_;
    bool headersReady_=false;
    int readBytes_ = 0;
    bool sawPatch_ = false, sawDone_ = false;
};
