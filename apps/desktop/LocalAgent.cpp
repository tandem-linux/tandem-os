#include "WindowActions.h"
#include "AlbumGrant.h"
#include <QJsonArray>
#include <QQuickItem>
#include <QCoreApplication>
#include <QFileInfo>
#include <QJsonDocument>
#include <QQuickView>
#include <QRegularExpression>

// Trusted, explicitly configured runtimes only. The ordinary desktop never
// searches PATH for executables or downloads model weights.
namespace {
QString tools(){return QCoreApplication::applicationDirPath()+"/tools/";}
QString setting(const char *name){return qEnvironmentVariable(name);}
bool executable(const QString &path){
    const QFileInfo info(path);
    return info.isAbsolute() && info.isFile() && info.isExecutable();
}
QStringList photoVersions(QObject *root){
    const auto paths=QJsonDocument::fromJson(root->property("requestPhotos").toString().toUtf8()).array();
    QStringList versions;
    AlbumGrant::selectedPaths(paths,&versions);
    return versions;
}
}

bool WindowActions::localAvailable() const{
    const QString dir=setting("TANDEM_AGENT_MODEL_DIR");
    return regular && installed && QFileInfo(dir).isAbsolute()
        && QFileInfo(dir+"/Qwen3-0.6B-Q4_K_M.gguf").isFile()
        && QFileInfo(dir+"/node_modules/node-llama-cpp").isDir()
        && executable(setting("TANDEM_AGENT_NODE")) && executable(setting("TANDEM_AGENT_PYTHON"))
        && executable("/usr/bin/bwrap") && executable("/usr/bin/prlimit")
        && QFileInfo(tools()+"tandem_host.py").isFile()
        && QFileInfo(tools()+"local_plan.py").isFile() && QFileInfo(tools()+"intent.mjs").isFile();
}

void WindowActions::initLocal(){
    connect(&localHost,&QProcess::readyReadStandardOutput,this,[this]{
        while(localHost.canReadLine()){
            const auto line=localHost.readLine(2049);
            if(!asking)continue;
            if(!line.endsWith('\n'))return endHost("助手响应无效");
            localMessage(QJsonDocument::fromJson(line).object());
        }
        if(asking && localHost.bytesAvailable()>2048)endHost("助手响应过长");
    });
    connect(&localHost,&QProcess::errorOccurred,this,[this](QProcess::ProcessError error){
        if(error==QProcess::FailedToStart)planningLease.release();
        if(asking)endHost("本机助手不可用");
    });
    connect(&localHost,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),this,[this]{
        planningLease.release();
        if(asking)endHost("本次会话已结束");
        else emit hostChanged();
    });
}

void WindowActions::askLocal(const QString &prompt){
    if(prompt.trimmed().isEmpty() || prompt.size()>160 || prompt.contains('\n') || prompt.contains('\r'))return;
    startRequest(prompt,{});
}

// This button has already shown a specific fixed plan. Do not synthesize
// a second natural-language request for the classifier to interpret.
void WindowActions::askPreparedPair(bool photos){
    startRequest({},photos?"split-album":"split");
}

void WindowActions::startRequest(const QString &prompt,const QString &prepared){
    if(!canHost() || !view || !view->isVisible() || !view->isActive() || !localAvailable())return;
    const auto root=view->rootObject();
    if(!root || !root->property("trackingRequest").toBool() || root->property("requestWindows").toString().isEmpty())
        return emit localNotice("请先返回要操作的窗口");
    if(prepared.isEmpty()){
        const auto error=planningLease.acquire();
        if(!error.isEmpty())return emit localNotice(error);
    }
    submittedWindows=root->property("requestWindowEpoch").toULongLong();
    submittedSelection=root->property("requestPhotoEpoch").toULongLong();
    submittedPhotoIds=photoVersions(root);
    const auto ticket=++generation;
    asking=true;
    proposed=false;
    intent=prepared;
    QProcessEnvironment env;
    env.insert("LANG","C.UTF-8");
    env.insert("PATH","/usr/bin:/bin");
    for(auto name:{"XDG_RUNTIME_DIR","WAYLAND_DISPLAY"})env.insert(name,setting(name));
    localHost.setProcessEnvironment(env);
    localHost.setStandardErrorFile(QProcess::nullDevice());
    localHost.setWorkingDirectory("/");
    QStringList args={"-IB",tools()+"tandem_host.py","ask"};
    if(prepared.isEmpty())
        args<<"--runtime"<<setting("TANDEM_AGENT_MODEL_DIR")<<"--node"<<setting("TANDEM_AGENT_NODE");
    else args<<"--prepared"<<prepared;
    localHost.start(setting("TANDEM_AGENT_PYTHON"),args);
    if(prepared.isEmpty()){
        const auto line=prompt.toUtf8()+'\n';
        if(localHost.write(line)!=line.size())return endHost("无法发送请求");
    }
    emit hostChanged();
    QTimer::singleShot(35000,this,[this,ticket]{
        if(asking && generation==ticket)endHost("本机分析超时");
    });
}

bool WindowActions::checkSubmission(){
    if(!asking || proposed)return true;
    auto *root=view ? view->rootObject() : nullptr;
    const bool album=intent=="album" || intent=="split-album";
    // Epochs catch A -> B -> A. Reopening the selection also catches a
    // same-name replacement that caused no selection or model notification.
    if(root && !root->property("requestWindows").toString().isEmpty()
       && submittedWindows==root->property("requestWindowEpoch").toULongLong()
       && (!album || (submittedSelection==root->property("requestPhotoEpoch").toULongLong()
                      && submittedPhotoIds==photoVersions(root))))return true;
    const QString message="窗口或选图已变化，请重新提交";
    emit localNotice(message);
    endHost(message);
    return false;
}

void WindowActions::localMessage(const QJsonObject &msg){
    const QString stage=msg["stage"].toString();
    if(stage=="stopped"){
        emit localNotice(live ? "操作已停止，助手不会重试" : msg["reason"]=="model-busy"
            ? "本机模型正在使用中，请稍后重试" : msg["reason"]=="inference-timeout"
            ? "本机分析超时，未执行操作。请稍后重试" : "无法使用本机模型，请检查依赖和隔离环境");
        return endHost("已停止");
    }
    if(!live){
        const auto task=msg["task"].toString();
        if(stage!="planned" || (!intent.isEmpty() && task!=intent) ||
           !QStringList{"split","album","split-album","status"}.contains(task)){
            emit localNotice("暂不支持这条指令，未申请连接。可以试试上面的例句。");
            return endHost("未请求授权");
        }
        // The trusted host reports planned only after reaping its sandbox.
        // No model is needed while the user considers the MCP pairing.
        planningLease.release();
        intent=task;
        if(!checkSubmission())return;
        if(task!="album" && task!="split-album")submittedPhotoIds.clear();
        return beginHost(task!="status",task=="album" || task=="split-album",true);
    }
    if(stage=="unchanged" && intent=="split"){
        emit localNotice("文件和手记已经分屏，布局保持不变");
    }else if(stage=="missing-input"){
        emit localNotice(intent=="split" ? "请先打开文件和手记" :
            intent=="album" ? "请先在文件中选中 1 至 4 张本机照片" : "请先打开手记，再在文件中选中 1 至 4 张照片");
    }else if(stage=="verified" && intent=="status"){
        const QMap<QString,QString> names{{"files","文件"},{"notes","手记"},{"studio","许愿画室"},{"settings","设置"}};
        const QMap<QString,QString> layouts{{"left","左侧"},{"right","右侧"},{"max","最大化"},{"free","浮窗"}};
        const auto active=msg["active"].toString();
        const auto windows=msg["windows"].toObject();
        if(!windows.contains(active) || windows.size()>names.size())return;
        QStringList summary;
        for(auto it=windows.begin();it!=windows.end();++it){
            const auto name=names.value(it.key());
            const auto layout=layouts.value(it.value().toString());
            if(name.isEmpty() || layout.isEmpty())return;
            const auto label=name+"（"+layout+"）";
            if(it.key()==active)summary.prepend("当前 · "+label);
            else summary.append(label);
        }
        emit localNotice(summary.join("    "));
    }
}

bool WindowActions::localPeer() const{
    // The broker pins the SO_PEERCRED peer with a pidfd. In local mode
    // require it to be a direct child of this particular MCP host as well.
    if(peerPid<=0 || localHost.state()!=QProcess::Running || localHost.processId()<=0)return false;
    QFile status(QString("/proc/%1/status").arg(peerPid));
    if(!status.open(QIODevice::ReadOnly))return false;
    const auto match=QRegularExpression("\\nPPid:\\s*(\\d+)\\n").match(QString::fromLatin1(status.read(8192)));
    return match.hasMatch() && match.captured(1).toLongLong()==localHost.processId();
}

bool WindowActions::localProposal(const QJsonObject &msg) const{
    if(intent=="split")return msg["op"]=="preview" && msg["app"]=="files"
        && msg["pair"]=="notes" && msg["layout"]=="left";
    if(intent=="album" || intent=="split-album")return msg["op"]=="album"
        && msg["split_notes"].isBool() && msg["split_notes"].toBool()==(intent=="split-album");
    return false;
}
