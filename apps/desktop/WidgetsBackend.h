#pragma once
#include <QApplication>
#include <QClipboard>
#include <QDateTime>
#include <QDir>
#include <QDirIterator>
#include <QElapsedTimer>
#include <QFile>
#include <QFileDialog>
#include <QFileInfo>
#include <QImageReader>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeData>
#include <QPointer>
#include <QProcess>
#include <QProcessEnvironment>
#include <QRegularExpression>
#include <QStorageInfo>
#include <QTimer>
#include <QUrl>
#include <QUrlQuery>
#include <QVariantMap>
#include <QXmlStreamReader>
#include <functional>

// Only data a card displays crosses the QML boundary. No arbitrary command,
// unbounded network response or persisted credential is exposed to a card.
class WidgetsBackend final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap system READ system NOTIFY sampled)
    Q_PROPERTY(QVariantMap home READ home NOTIFY homeChanged)
    Q_PROPERTY(QVariantList articles READ articles NOTIFY feedChanged)
    Q_PROPERTY(QString feedStatus READ feedStatus NOTIFY feedChanged)
    Q_PROPERTY(bool loading READ loading NOTIFY feedChanged)
    Q_PROPERTY(bool recording READ recording NOTIFY clipboardChanged)
    Q_PROPERTY(QStringList history READ history NOTIFY clipboardChanged)
    Q_PROPERTY(QString folder READ folder NOTIFY photosChanged)
    Q_PROPERTY(QStringList photos READ photos NOTIFY photosChanged)
    Q_PROPERTY(bool offline READ offline CONSTANT)

    QTimer sampleTimer;
    quint64 previousIdle=0,previousTotal=0;
    QVariantMap meters;
    QVariantList cpuHistory, gpuHistory, memoryHistory;
    QElapsedTimer nvidiaInterval;
    int nvidiaUsage=-1;
    bool nvidiaPending=false, usingDrm=false;
    static void rememberSample(QVariantList &history,int value) {
        if(value<0){history.clear();return;}
        if(history.size()>=20)history.removeFirst();
        history.append(value);
    }
    void pollNvidia() {
        // Never manufacture extra graph points while waiting for another poll.
        if(nvidiaPending||(nvidiaInterval.isValid()&&nvidiaInterval.elapsed()<12000))return;
        const QString path="/usr/bin/nvidia-smi";
        if(!QFileInfo(path).isExecutable()){nvidiaUsage=-1;gpuHistory.clear();return;}
        nvidiaInterval.start();
        nvidiaPending=true;
        auto *p=new QProcess(this);
        auto complete=[this,p](int result) {
            p->deleteLater();
            nvidiaPending=false;
            if(usingDrm||!sampleTimer.isActive()){nvidiaUsage=-1;return;}
            nvidiaUsage=result;
            rememberSample(gpuHistory,result);
            meters["gpu"]=result;
            meters["gpuSamples"]=gpuHistory;
            meters["device"]="NVIDIA · nvidia-smi";
            emit sampled();
        };
        QProcessEnvironment env;
        env.insert("LANG","C");
        p->setProcessEnvironment(env);
        p->setStandardErrorFile(QProcess::nullDevice());
        connect(p,&QProcess::errorOccurred,this,[complete](QProcess::ProcessError error){
            if(error==QProcess::FailedToStart)complete(-1);
        });
        connect(p,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,
            [p,complete](int code,QProcess::ExitStatus status){
                if(status==QProcess::NormalExit&&code==0){
                    for(auto line:p->readAllStandardOutput().split('\n')){
                        bool ok=false;
                        int v=line.trimmed().toInt(&ok);
                        if(ok&&v>=0&&v<=100){complete(v);return;}
                    }
                }
                complete(-1);
            });
        p->start(path,QStringList{"--query-gpu=utilization.gpu","--format=csv,noheader,nounits"});
        QTimer::singleShot(2500,p,[p]{if(p->state()!=QProcess::NotRunning)p->kill();});
    }
    QString photoFolder;
    QStringList photoList,clipList;
    bool enabled=false, fetching=false;
    QMetaObject::Connection listen;
    const bool localOnly;
    QString status="尚未订阅";
    QVariantList feed;
    QUrl feedSource;
    QPointer<QProcess> feedTransfer;
    quint64 feedRevision=0;
    QString feedTime;
    QString origin,entity,token,haState,description,homeStatus="尚未连接";
    bool loadingHome=false;
    int configVersion=0;
    static QString read(const QString &name) {
        QFile f(name);
        if(!f.open(QIODevice::ReadOnly))return {};
        return QString::fromUtf8(f.read(16384)).trimmed();
    }
    static bool validEndpoint(const QUrl &url){
        if(!url.isValid()||url.host().isEmpty()||!url.userInfo().isEmpty()||url.hasFragment())return false;
        return url.scheme()=="https"||(url.scheme()=="http"&&
               (url.host()=="127.0.0.1"||url.host()=="localhost"||url.host()=="::1"));
    }
    static QString plain(QString s) {
        s.replace(QRegularExpression("<[^>]*>"),"");
        return s.simplified().left(190);
    }
    void rememberCopy(){
        if(!enabled)return;
        const auto *mime=QApplication::clipboard()->mimeData();
        if(!mime||!mime->hasText()||mime->hasUrls())return;
        for(const auto &format:mime->formats()){
            if(format.contains("password",Qt::CaseInsensitive)||format.contains("concealed",Qt::CaseInsensitive)||
               format.contains("sensitive",Qt::CaseInsensitive)||format.contains("secret",Qt::CaseInsensitive))return;
        }
        const auto content=mime->text();
        if(content.size()>2048||content.trimmed().isEmpty())return;
        static const QRegularExpression secret(
            "(?:password|passwd|secret|authorization|token|bearer|api[_ -]?key|private key|密码|口令|验证码|密钥|\\b[0-9]{4,8}\\b|[A-Za-z0-9_+/=-]{30,})",
            QRegularExpression::CaseInsensitiveOption);
        if(secret.match(content).hasMatch())return;
        clipList.removeAll(content);
        clipList.prepend(content);
        while(clipList.size()>8)clipList.removeLast();
        emit clipboardChanged();
    }
    // curl is used consistently on Debian 13 even when Qt 5 was built for
    // OpenSSL 1.1. No shell, .curlrc, redirects, or token in argv/environment.
    using Reply=std::function<void(QByteArray,QString)>;
    void request(const QUrl &url,const QString &bearer,const QByteArray &body,Reply callback,
                 QPointer<QProcess> *transfer=nullptr) {
        if(localOnly){callback({},"离线模式");return;}
        if(!validEndpoint(url)){callback({},"请填写 HTTPS 或本机 HTTP 地址");return;}
        const int maxSize=1024*1024;
        auto *process=new QProcess(this);
        if(transfer)*transfer=process;
        QProcessEnvironment clean;
        clean.insert("LANG","C");
        const auto env=QProcessEnvironment::systemEnvironment();
        if(bearer.isEmpty())for(const auto &k:{"https_proxy","HTTPS_PROXY","no_proxy","NO_PROXY"}){
            if(env.contains(k))clean.insert(k,env.value(k));
        }
        process->setProcessEnvironment(clean);
        process->setStandardErrorFile(QProcess::nullDevice());
        connect(process,&QProcess::readyReadStandardOutput,this,[process]{
            if(process->bytesAvailable()>1024*1024+4)process->kill();
        });
        connect(process,&QProcess::errorOccurred,this,[process,callback](QProcess::ProcessError error){
            if(error==QProcess::FailedToStart){process->deleteLater();callback({},"系统缺少 curl");}
        });
        connect(process,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,
            [process,callback](int code,QProcess::ExitStatus exitStatus){
            process->deleteLater();
            const auto bytes=process->readAllStandardOutput();
            const int http=bytes.right(3).toInt();
            if(exitStatus!=QProcess::NormalExit||code!=0||bytes.size()>1024*1024+4||http<200||http>=300){
                callback({},http>=300?"服务返回 HTTP "+QString::number(http):"连接失败，请检查网络、证书或响应大小");
                return;
            }
            callback(bytes.left(bytes.size()-4),{});
        });
        QStringList args{"--disable","--silent","--globoff","--proto","=https,http","--connect-timeout","4",
                         "--max-time","8","--max-filesize",QString::number(maxSize),"--write-out","\\n%{http_code}"};
        if(!bearer.isEmpty())args<<"--header"<<"@-";
        if(!body.isEmpty())args<<"--header"<<"Content-Type: application/json"<<"--data-binary"<<QString::fromUtf8(body);
        args<<"--url"<<url.toString(QUrl::FullyEncoded);
        process->start("/usr/bin/curl",args);
        if(!bearer.isEmpty())process->write("Authorization: Bearer "+bearer.toUtf8()+"\n");
        process->closeWriteChannel();
    }
    static bool safeFeedUrl(const QUrl &url) {
        if(!url.isValid()||url.host().isEmpty()||url.authority(QUrl::FullyEncoded).contains('@'))return false;
        static const QRegularExpression sensitive(
            "password|passwd|token|secret|api[_-]?key|signature|access[_-]?key|credential|auth|^key$|^sig$",
            QRegularExpression::CaseInsensitiveOption);
        static const QRegularExpression control("[\\x00-\\x1f\\x7f]");
        if(control.match(QUrl::fromPercentEncoding(url.toEncoded())).hasMatch())return false;
        const auto query=url.query(QUrl::FullyDecoded);
        for(const auto &part:query.split(QRegularExpression("[&;]"))){
            const auto name=part.section('=',0,0).trimmed();
            if(sensitive.match(name).hasMatch())return false;
        }
        return true;
    }
    static QString articleLink(const QUrl &base,const QString &link) {
        if(link.isEmpty()||link.size()>4096)return {};
        const QUrl ref(link,QUrl::StrictMode);
        if(!ref.isValid())return {};
        const auto url=base.resolved(ref);
        if((url.scheme()!="https"&&url.scheme()!="http")||!safeFeedUrl(url))return {};
        const auto encoded=url.toString(QUrl::FullyEncoded);
        return encoded.size()<=4096?encoded:QString{};
    }
    static bool parseFeed(const QByteArray &body,const QUrl &source,QVariantList &result) {
        QXmlStreamReader xml(body);
        xml.setEntityExpansionLimit(4096);
        bool collection=false,items=false;
        const auto baseFor=[&xml](const QUrl &parent){
            const auto base=xml.attributes().value("xml:base").toString().trimmed();
            return base.isEmpty()?parent:parent.resolved(QUrl(base,QUrl::StrictMode));
        };
        const auto readItems=[&](const QUrl &base,bool atom){
            collection=true;
            while(xml.readNextStartElement()){
                if(result.size()>=12 || xml.name()!=(atom?u"entry":u"item")){
                    xml.skipCurrentElement();
                    continue;
                }
                items=true;
                const auto entryBase=baseFor(base);
                QString title,link;
                while(xml.readNextStartElement()){
                    if(xml.name()==u"title"){
                        title=plain(xml.readElementText(QXmlStreamReader::IncludeChildElements).left(4096));
                    }else if(xml.name()==u"link"&&link.isEmpty()){
                        const auto addressBase=baseFor(entryBase);
                        const auto attrs=xml.attributes();
                        if(attrs.hasAttribute("href")){
                            const auto rel=attrs.value("rel");
                            if(rel.isEmpty()||rel==u"alternate")
                                link=articleLink(addressBase,attrs.value("href").toString().trimmed());
                            xml.skipCurrentElement();
                        }else link=articleLink(addressBase,xml.readElementText().trimmed());
                    }else xml.skipCurrentElement();
                }
                if(!title.isEmpty())result.append(QVariantMap{{"title",title},{"link",link}});
            }
        };
        // Keep the first twelve titles, but validate the complete document
        // before replacing the last good results for this subscription.
        while(!xml.atEnd()){
            xml.readNext();
            if(xml.isDTD())return false;
            if(!xml.isStartElement())continue;
            const auto base=baseFor(source);
            if(xml.name()==u"rss"){
                while(xml.readNextStartElement()){
                    if(xml.name()==u"channel"&&!collection)readItems(baseFor(base),false);
                    else xml.skipCurrentElement();
                }
            }else if(xml.name()==u"feed")readItems(base,true);
            else if(xml.name()==u"RDF")readItems(base,false);
            else return false;
        }
        return collection&&!xml.hasError()&&(!items||!result.isEmpty());
    }
    void readHome(){
        if(loadingHome||origin.isEmpty()||token.isEmpty())return;
        const auto version=configVersion;
        loadingHome=true;homeStatus="正在读取…";emit homeChanged();
        request(QUrl(origin+"/api/states/"+entity),token,{},[this,version](const QByteArray &data,const QString &error){
            if(version!=configVersion)return;
            loadingHome=false;haState.clear();description.clear();
            const auto obj=QJsonDocument::fromJson(data).object();
            if(!error.isEmpty()){homeStatus=error;}
            else if(obj.value("entity_id").toString()!=entity||!obj.value("state").isString()){
                homeStatus="实体数据不匹配";
            }else{
                const auto attrs=obj.value("attributes").toObject();
                description=plain(attrs.value("friendly_name").toString());
                haState=plain(obj.value("state").toString());
                const auto unit=attrs.value("unit_of_measurement").toString().left(15);
                if(!unit.isEmpty()&&entity.startsWith("sensor."))haState+=" "+unit;
                homeStatus="更新于 "+QTime::currentTime().toString("hh:mm:ss");
            }
            emit homeChanged();
        });
    }
public:
    explicit WidgetsBackend(QObject *parent=nullptr):QObject(parent),localOnly(QCoreApplication::arguments().contains("--offline")){
        sampleTimer.setInterval(1800);
        connect(&sampleTimer,&QTimer::timeout,this,&WidgetsBackend::sample);
    }
    ~WidgetsBackend() override {
        for(auto *p:findChildren<QProcess*>()){
            p->disconnect(this);
            if(p->state()!=QProcess::NotRunning){p->kill();p->waitForFinished(1000);}
        }
    }
    bool offline()const{return localOnly;}
    QVariantMap system()const{return meters;}
    QString folder()const{return photoFolder;}
    QStringList photos()const{return photoList;}
    QStringList history()const{return clipList;}
    bool recording()const{return enabled;}
    QString feedStatus()const{return status;}
    QVariantList articles()const{return feed;}
    bool loading()const{return fetching;}
    QVariantMap home()const {
        return {{"entity",entity},{"url",origin},{"title",description},{"state",haState},{"status",homeStatus},
                {"busy",loadingHome},{"configured",!origin.isEmpty()&&!token.isEmpty()},
                {"switchable",(entity.startsWith("switch.")||entity.startsWith("light."))&&(haState=="on"||haState=="off")}};
    }
    Q_INVOKABLE void monitor(bool on){
        if(on==sampleTimer.isActive())return;
        if(on){sample();sampleTimer.start();}
        else {
            sampleTimer.stop();previousIdle=previousTotal=0;
            cpuHistory.clear();gpuHistory.clear();memoryHistory.clear();nvidiaUsage=-1;
        }
    }
    Q_INVOKABLE void sample(){
        const auto cpu=read("/proc/stat").section('\n',0,0).simplified().split(' ');
        int usage=-1;
        bool sameTick=false;
        if(cpu.size()>=5&&cpu.first()=="cpu"){
            quint64 total=0;
            for(int i=1;i<cpu.size()&&i<=8;i++)total+=cpu[i].toULongLong();
            const quint64 idle=cpu[4].toULongLong()+cpu.value(5).toULongLong();
            if(previousTotal&&total>previousTotal&&idle>=previousIdle){
                usage=qBound(0,qRound(100.0*(1.-double(idle-previousIdle)/double(total-previousTotal))),100);
            }
            if(previousTotal&&total==previousTotal&&!cpuHistory.isEmpty()){
                usage=cpuHistory.last().toInt();sameTick=true;
            }
            previousTotal=total;previousIdle=idle;
        }
        quint64 totalKiB=0,availableKiB=0;
        bool validAvailable=false;
        for(const auto &row:read("/proc/meminfo").split('\n')){
            if(row.startsWith("MemTotal:"))totalKiB=row.simplified().section(' ',1,1).toULongLong();
            if(row.startsWith("MemAvailable:"))availableKiB=row.simplified().section(' ',1,1).toULongLong(&validAvailable);
        }
        const bool validMemory=totalKiB&&validAvailable&&availableKiB<=totalKiB;
        const int memory=validMemory?qRound(100.*(totalKiB-availableKiB)/totalKiB):-1;
        if(!sameTick)rememberSample(cpuHistory,usage);
        rememberSample(memoryHistory,memory);
        QString gpuDevice;
        int gpu=-1;
        QDir drm("/sys/class/drm");
        for(const auto &card:drm.entryList({"card[0-9]","card[0-9][0-9]"},QDir::Dirs|QDir::NoDotAndDotDot)){
            auto path=drm.filePath(card+"/device/");
            const auto vendor=read(path+"vendor");
            const auto name=vendor=="0x1002"?"AMD":vendor=="0x10de"?"NVIDIA":vendor=="0x8086"?"Intel":"DRM";
            gpuDevice=QString(name)+" · "+card;
            bool ok=false;const auto value=read(path+"gpu_busy_percent").toInt(&ok);
            if(ok&&value>=0&&value<=100){gpu=value;break;}
        }
        if(gpu>=0){
            if(!usingDrm)gpuHistory.clear();
            usingDrm=true;
            nvidiaUsage=-1;
            rememberSample(gpuHistory,gpu);
        }else{
            if(usingDrm)gpuHistory.clear();
            usingDrm=false;
            pollNvidia();
            if(nvidiaUsage>=0){gpu=nvidiaUsage;gpuDevice="NVIDIA · nvidia-smi";}
        }
        const QStorageInfo info(QDir::homePath());
        const bool mounted=info.isValid()&&info.isReady()&&info.bytesTotal()>0;
        const double gib=1024.*1024.*1024.;
        meters={{"cpu",usage},{"gpu",gpu},{"device",gpuDevice},{"memory",memory},
                {"memoryAvailable",availableKiB*1024./gib},{"memoryTotal",totalKiB*1024./gib},
                {"cpuSamples",cpuHistory},{"gpuSamples",gpuHistory},{"memorySamples",memoryHistory},
                {"disk",mounted?100-qRound(100.*double(info.bytesAvailable())/info.bytesTotal()):-1},
                {"volume",mounted?info.rootPath():""},{"capacity",mounted?info.bytesTotal()/gib:0.},
                {"available",mounted?info.bytesAvailable()/gib:0.}};
        emit sampled();
    }
    Q_INVOKABLE void choosePhotos(){
        const auto path=QFileDialog::getExistingDirectory(nullptr,"选择本地相册",photoFolder.isEmpty()?QDir::homePath():photoFolder);
        if(!path.isEmpty())loadPhotos(path);
    }
    Q_INVOKABLE void loadPhotos(const QString &path){
        photoList.clear();photoFolder=path;
        if(!path.isEmpty()&&QDir::isAbsolutePath(path)){
            QDirIterator it(path,{"*.jpg","*.jpeg","*.png","*.webp","*.JPG","*.JPEG","*.PNG","*.WEBP"},QDir::Files|QDir::Readable|QDir::NoSymLinks);
            int tried=0;
            while(it.hasNext()&&photoList.size()<200&&++tried<=500){
                const auto name=it.next();
                if(QFileInfo(name).size()>32*1024*1024)continue;
                QImageReader reader(name);
                const auto size=reader.size();
                if(size.isValid()&&qint64(size.width())*size.height()<=60000000&&reader.canRead()){
                    photoList.append(QUrl::fromLocalFile(name).toString(QUrl::FullyEncoded));
                }
            }
            photoList.sort(Qt::CaseInsensitive);
        }
        emit photosChanged();
    }
    Q_INVOKABLE void record(bool on){
        if(on==enabled)return;
        enabled=on;
        if(enabled)listen=connect(QApplication::clipboard(),&QClipboard::dataChanged,this,&WidgetsBackend::rememberCopy);
        else {disconnect(listen);clipList.clear();}
        emit clipboardChanged();
    }
    Q_INVOKABLE void eraseHistory(){
        clipList.clear();emit clipboardChanged();
    }
    Q_INVOKABLE void copyHistory(int index){
        if(index>=0&&index<clipList.size())QApplication::clipboard()->setText(clipList.at(index));
    }
    // Only public feeds may be saved. In particular, reject embedded login
    // details and URLs that appear to contain a token or presigned query.
    Q_INVOKABLE bool publicFeed(const QString &endpoint)const {
        if(endpoint.size()>2048)return false;
        const QUrl url(endpoint.trimmed(),QUrl::StrictMode);
        return validEndpoint(url)&&safeFeedUrl(url);
    }
    Q_INVOKABLE void subscribe(const QString &endpoint){
        const auto address=endpoint.trimmed();
        if(!address.isEmpty()&&!publicFeed(address)){
            if(!fetching){status="请填写不含凭据的公开 HTTPS 订阅地址";emit feedChanged();}
            return;
        }
        const QUrl source(address,QUrl::StrictMode);
        if(fetching&&source==feedSource)return;
        const auto revision=++feedRevision;
        if(feedTransfer){
            feedTransfer->kill();
            feedTransfer.clear();
        }
        fetching=false;
        if(source!=feedSource||address.isEmpty()){
            feed.clear();feedTime.clear();feedSource=source;
        }
        if(address.isEmpty()){status="尚未订阅";emit feedChanged();return;}
        status="正在获取…";fetching=true;emit feedChanged();
        if(revision!=feedRevision)return;
        request(source,{},{},[this,revision](const QByteArray &xml,const QString &error){
            if(revision!=feedRevision)return;
            feedTransfer.clear();
            fetching=false;
            QVariantList next;
            if(error.isEmpty()&&parseFeed(xml,feedSource,next)){
                feed=next;
                feedTime=QTime::currentTime().toString("hh:mm");
                status=feed.isEmpty()?"暂无文章":"更新于 "+feedTime;
            }else{
                status=error.isEmpty()?"无法读取 RSS 或 Atom":error;
                if(!feed.isEmpty())status+=" · 显示 "+feedTime+" 的缓存";
            }
            emit feedChanged();
        },&feedTransfer);
    }
    Q_INVOKABLE void disconnectHome(){
        ++configVersion;origin.clear();entity.clear();description.clear();haState.clear();
        token.fill(QChar(0));token.clear();homeStatus="尚未连接";loadingHome=false;emit homeChanged();
    }
    Q_INVOKABLE void configureHome(QString base,QString item,QString credential){
        disconnectHome();
        const QUrl url(base.trimmed(),QUrl::StrictMode);
        static const QRegularExpression entityPattern("^(switch|light|sensor|binary_sensor|climate|fan|cover|input_boolean|media_player)\\.[a-z0-9_]{1,90}$");
        static const QRegularExpression tokenPattern("^[A-Za-z0-9_.~+/=-]{1,4096}$");
        if(localOnly)homeStatus="离线模式";
        else if(!validEndpoint(url)||url.hasQuery()||(!url.path().isEmpty()&&url.path()!="/"))homeStatus="请填写 HTTPS 或本机 HTTP 的服务根地址";
        else if(!entityPattern.match(item.trimmed()).hasMatch())homeStatus="请输入有效实体 ID";
        else if(!tokenPattern.match(credential.trimmed()).hasMatch())homeStatus="请输入访问令牌";
        else {
            origin=url.adjusted(QUrl::RemovePath).toString(QUrl::FullyEncoded);
            entity=item.trimmed();token=credential.trimmed();readHome();return;
        }
        emit homeChanged();
    }
    Q_INVOKABLE void refreshHome(){readHome();}
    Q_INVOKABLE void toggleHome(){
        if(loadingHome||!home().value("switchable").toBool())return;
        const auto version=configVersion;
        loadingHome=true;homeStatus="正在执行…";emit homeChanged();
        const auto path=origin+"/api/services/"+entity.section('.',0,0)+(haState=="on"?"/turn_off":"/turn_on");
        const auto payload=QJsonDocument(QJsonObject{{"entity_id",entity}}).toJson(QJsonDocument::Compact);
        request(QUrl(path),token,payload,[this,version](const QByteArray &,const QString &error){
            if(version!=configVersion)return;
            loadingHome=false;
            if(!error.isEmpty()){homeStatus=error;emit homeChanged();}
            else readHome();
        });
    }
signals:
    void clipboardChanged();
    void photosChanged();
    void sampled();
    void feedChanged();
    void homeChanged();
};
