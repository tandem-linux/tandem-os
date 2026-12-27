#include "IndexClient.h"
#include <QCoreApplication>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QSettings>
#include <QStandardPaths>
#include <sys/stat.h>
#include <sys/socket.h>
#include <unistd.h>

namespace {
constexpr int maxFrame=1024*1024;
QString location(QStandardPaths::StandardLocation kind) {
    return QStandardPaths::writableLocation(kind);
}
}
IndexClient::IndexClient() {
    const QString runtime=qEnvironmentVariable("XDG_RUNTIME_DIR");
    path=runtime+"/tandem/index.sock";
    const auto args=QCoreApplication::arguments();
    const auto mode=qEnvironmentVariable("TANDEM_INDEX_MODE","auto");
    // Test profiles and fresh sessions must never reach the main user's store.
    if (args.contains("--fresh") || mode=="embedded" ||
        (mode!="service" && (args.contains("--inspect") || runtime.isEmpty() || !QFileInfo::exists(path)))) {
        local.reset(new FileIndex);
        connect(local.get(),&FileIndex::changed,this,&IndexClient::notifyState);
        connect(local.get(),&FileIndex::results,this,&IndexClient::results);
        connect(local.get(),&FileIndex::refreshed,this,&IndexClient::refreshed);
        return;
    }
    // Preserve the album scope during asynchronous handshake. No search can run before hello.
    QSettings cfg(QSettings::IniFormat,QSettings::UserScope,"tandem","file-index");
    state={{"root",cfg.value("root",cfg.value("selectedRoot")).toString()},{"status","正在连接索引服务"}};
    if(!cfg.contains("root")&&!cfg.value("purgePending",false).toBool()&&
       !cfg.value("rootIdentity").toString().isEmpty()&&
       QFileInfo(location(QStandardPaths::GenericCacheLocation)+"/tandem/file-index/local-v1.sqlite").isFile())
        state["grantId"]=cfg.value("grantId").toString();
    if (!runtime.startsWith('/')) {state["status"]="当前会话没有用户运行目录";return;}
    for (auto timer : {&retry,&deadline,&applyTimeout}) timer->setSingleShot(true);
    connect(&retry,&QTimer::timeout,this,&IndexClient::dial);
    connect(&deadline,&QTimer::timeout,this,&IndexClient::offline);
    connect(&applyTimeout,&QTimer::timeout,this,&IndexClient::offline);
    socket.setReadBufferSize(maxFrame+1);
    connect(&socket,&QLocalSocket::connected,this,[this] {
        struct ucred peer{}; socklen_t len=sizeof(peer);
        if (::getsockopt(socket.socketDescriptor(),SOL_SOCKET,SO_PEERCRED,&peer,&len) ||
            peer.uid!=::getuid() || !send({{"op","hello"},{"version",FileIndex::protocolVersion},
                {"store",location(QStandardPaths::GenericCacheLocation)},
                {"config",location(QStandardPaths::GenericConfigLocation)}})) offline();
    });
    connect(&socket,&QLocalSocket::readyRead,this,&IndexClient::receive);
    connect(&socket,&QLocalSocket::disconnected,this,&IndexClient::offline);
    connect(&socket,&QLocalSocket::errorOccurred,this,[this](auto){offline();});
    dial();
}
IndexClient::~IndexClient(){
    socket.disconnect(this);
    socket.abort();
}
void IndexClient::notifyState(){
    emit scopeChanged(online()?grantId():QString());
    emit changed();
}
void IndexClient::dial() {
    struct stat st{};
    if (::lstat(QFile::encodeName(path).constData(),&st) || !S_ISSOCK(st.st_mode) ||
        st.st_uid!=::getuid() || (st.st_mode&0077)) {offline();return;}
    deadline.start(5000);
    socket.connectToServer(path);
}
void IndexClient::offline() {
    if (retry.isActive()) return;
    retry.start(backoff);
    backoff=qMin(30000,backoff*2);
    deadline.stop();applyTimeout.stop();ready=false;
    socket.abort();
    const int ticket=applying;applying=0;
    state["busy"]=false;
    state["status"]="索引服务未连接，正在重试";
    const auto old=queries;queries.clear();
    notifyState();
    if (ticket) emit applied(ticket,false);
    for (const auto &query:old) emit results(query.tag,{},status());
}
bool IndexClient::send(const QJsonObject &request) {
    auto message=request;
    if(message["op"]!="hello")message["revision"]=revision();
    const auto frame=QJsonDocument(message).toJson(QJsonDocument::Compact)+'\n';
    return frame.size()<=65536 && socket.bytesToWrite()<262144 &&
           socket.state()==QLocalSocket::ConnectedState && socket.write(frame)==frame.size();
}
void IndexClient::receive() {
    while (socket.canReadLine()) {
        const auto frame=socket.readLine();
        const auto obj=QJsonDocument::fromJson(frame).object();
        const QString op=obj["op"].toString();
        if (frame.size()>maxFrame || (!ready && op!="state")) {offline();return;}
        if (op=="state" && obj["version"].toInt()==FileIndex::protocolVersion &&
            !QUuid(obj["revision"].toString()).isNull() && obj["grantId"].isString() && obj["root"].isString() && obj["status"].isString()) {
            const bool first=!ready;
            ready=true;backoff=250;deadline.stop();
            state=obj;
            notifyState();
            if (first) emit refreshed();
        } else if (op=="refreshed") {
            if(obj["revision"]==revision())emit refreshed();
        } else if (op=="results") {
            const auto tag=obj["tag"].toString();
            if(!queries.contains(tag))continue;
            const auto query=queries.take(tag);
            if(obj["revision"]!=query.revision||query.revision!=revision())
                emit results(query.tag,{},"索引设置已更新，请重试");
            else emit results(query.tag,obj["entries"].toArray().toVariantList(),obj["error"].toString());
        } else if (op=="applied") {
            if (applying && obj["id"].toInt()==applying) {
                const int ticket=applying;applying=0;applyTimeout.stop();
                emit applied(ticket,obj["ok"].toBool()&&obj["basis"]==applyBasis&&obj["revision"]==revision());
            }
        } else {offline();return;}
    }
    if(socket.bytesAvailable()>maxFrame)offline();
}
int IndexClient::submitSettings(QString dir,bool enableOcr,bool selected,QString selection) {
    if (!online() || applying || (selected&&!dir.isEmpty()&&selection.isEmpty())) return 0;
    last=last==2147483647 ? 1 : last+1;
    const int ticket=last;
    if (local) {
        local->applySettings(dir,enableOcr,[this,ticket](bool ok){
            QTimer::singleShot(0,this,[this,ticket,ok]{emit applied(ticket,ok);});
        },selected||dir.isEmpty(),selection);
    } else {
        QJsonObject request{{"op","apply"},{"id",ticket},{"path",dir},{"ocr",enableOcr}};
        if(selected&&!dir.isEmpty())request["selection"]=selection;
        if(!selected&&!dir.isEmpty()){
            request["op"]="options";
            request["grantId"]=grantId();
        }
        if(!send(request))return 0;
        applyBasis=revision();
        applying=ticket;
        applyTimeout.start(8000);
    }
    return ticket;
}
void IndexClient::refresh(){
    if (local) local->refresh();
    else if(ready)send({{"op","refresh"}});
}
void IndexClient::setPaused(bool on){
    if (local) local->setPaused(on);
    else if(ready)send({{"op","pause"},{"value",on}});
}
void IndexClient::search(QString tag,QString query,QString scope,QString imagePath,QString imageVersion,bool review){
    if(local){local->search(tag,query,scope,imagePath,imageVersion,review);return;}
    if(ready && review && !state["reviewSearch"].toBool()){
        emit results(tag,{},"任务中心需要同版索引服务，请更新并重启索引服务");
        return;
    }
    if(ready&&!imagePath.isEmpty()&&(!state["referenceSearch"].toBool()||imageVersion.isEmpty())){
        emit results(tag,{},"请更新并重启索引服务，重新选择参考图");
        return;
    }
    const auto key=QString::number(++sequence);
    QJsonObject request{{"op","search"},{"tag",key},{"query",query},{"scope",scope},{"image",imagePath}};
    if(review)request["review"]=true;
    if(!imageVersion.isEmpty())request["imageVersion"]=imageVersion;
    if(!ready || queries.size()>=32 || !send(request)){
        emit results(tag,{},"索引服务未就绪或查询繁忙，请重试");
        return;
    }
    queries.insert(key,{tag,revision()});
    // A connected worker can stall on one request. End just that search
    // before the task centre's deadline. Keys are never reused on reconnect,
    // so neither a late reply nor this timer can finish another request.
    QTimer::singleShot(25000,Qt::PreciseTimer,this,[this,key]{
        if(!queries.contains(key))return;
        const auto expired=queries.take(key);
        emit results(expired.tag,{},"索引查询超时，请重试");
    });
}
