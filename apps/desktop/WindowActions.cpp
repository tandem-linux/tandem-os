#include "WindowActions.h"
#include "AlbumGrant.h"
#include "SystemServices.h"
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QQuickItem>
#include <QQuickView>
#include <QScreen>
#ifdef TANDEM_BUILD_OUTPUT_WATCH
#include "WaylandOutputs.h"
#endif
#include <QRegularExpression>
#include <QUuid>
#include <QStandardPaths>
#include <sys/stat.h>
#include <unistd.h>

namespace {
QString nonce(){return QUuid::createUuid().toString(QUuid::Id128);}
const QStringList apps={"files","notes","settings","studio"};
const QStringList modes={"free","max","left","right"};
}

WindowActions::WindowActions(SystemServices &s,bool requested,bool regularSession)
    :system(s),optIn(requested && QGuiApplication::platformName().startsWith("wayland")),
     regular(regularSession && !requested && QGuiApplication::platformName().startsWith("wayland")
             && !qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY")),revision(nonce()) {
    if(regular){
        installed=true;
        for(auto file:{"aci-manager","aci-cli","aci-mcp","tandem-windows","tools/tandem-agent"}){
            const QFileInfo info(QCoreApplication::applicationDirPath()+"/"+file);
            installed=installed && info.isFile() && info.isExecutable();
        }
    }
    countdown.setInterval(250);
    connect(&countdown,&QTimer::timeout,this,[this]{
        if(policyStamp!=currentPolicy())invalidate();
        else {expire();emit tick();}
    });
    connect(this,&WindowActions::changed,this,[this]{
        if(phase().isEmpty())countdown.stop();else if(!countdown.isActive())countdown.start();
        emit tick();
    });
    expiry.setSingleShot(true);
    expiry.setTimerType(Qt::PreciseTimer);
    connect(&expiry,&QTimer::timeout,this,&WindowActions::expire);
}

// Observe permission changes without reading the file or any bearer tokens.
// The manager remains responsible for authorization, including the caller UID.
QByteArray WindowActions::currentPolicy() const{
    struct stat st{};
    if(::lstat(QFile::encodeName(policyPath).constData(),&st) || !S_ISREG(st.st_mode)
            || st.st_uid!=::geteuid() || (st.st_mode & 0077))return {};
    return QByteArray::number(qulonglong(st.st_dev))+":"+QByteArray::number(qulonglong(st.st_ino))
        +":"+QByteArray::number(qlonglong(st.st_ctim.tv_sec))+":"+QByteArray::number(qlonglong(st.st_ctim.tv_nsec));
}

void WindowActions::watchPolicy(){
    if(policyPath.isEmpty())return;
    const auto stamp=currentPolicy();
    if(live && !policyStamp.isEmpty() && policyStamp!=stamp)
        return endHost("授权已变更，连接已关闭");
    if(stamp!=policyStamp){policyStamp=stamp;invalidate();}
    if(!stamp.isEmpty() && !watcher.files().contains(policyPath))watcher.addPath(policyPath);
}

void WindowActions::attach(QQuickView &v,bool waitForWorkspace){
    if(!optIn && !regular)return;
    view=&v;
    // Display changes can relocate the confirmation under the pointer
    // without changing focus or the logical dimensions in windowSignature.
    // Take down the recovery card synchronously. A press on the old card
    // cannot be released on the new one, and a pending review cannot leave
    // the card permanently disabled. Resume only on a new event-loop turn.
    displayBatch.setSingleShot(true);
    connect(&displayBatch,&QTimer::timeout,this,&WindowActions::hostChanged);
    auto displayChanged=[this]{
        cancelRecovery();
        if(regular){
            const bool first=!displayBatch.isActive();
            displayBatch.start(0);
            if(first)emit hostChanged();
        }
        if(live || asking)return endHost("显示器配置已变化，连接已关闭");
        if(optIn)invalidate();
    };
    auto trackScreen=[this,displayChanged](QScreen *screen){
        connect(screen,&QScreen::geometryChanged,this,displayChanged);
        connect(screen,&QScreen::availableGeometryChanged,this,displayChanged);
        connect(screen,&QScreen::physicalDotsPerInchChanged,this,displayChanged);
        connect(screen,&QScreen::logicalDotsPerInchChanged,this,displayChanged);
        connect(screen,&QScreen::orientationChanged,this,displayChanged);
    };
    for(auto *screen:qGuiApp->screens())trackScreen(screen);
    connect(qGuiApp,&QGuiApplication::screenAdded,this,[trackScreen,displayChanged](QScreen *s){
        trackScreen(s);
        displayChanged();
    });
    connect(qGuiApp,&QGuiApplication::screenRemoved,this,displayChanged);
    connect(&v,&QWindow::screenChanged,this,displayChanged);
#ifdef TANDEM_BUILD_OUTPUT_WATCH
    if(!(new WaylandOutputs(this,displayChanged))->watch()){
        outputWatchReady=false;
        qWarning("tandem: native output observer unavailable, live access disabled");
    }
#endif
    connect(&watcher,&QFileSystemWatcher::fileChanged,this,&WindowActions::watchPolicy);
    connect(&watcher,&QFileSystemWatcher::directoryChanged,this,&WindowActions::watchPolicy);
    connect(&system,&SystemServices::windowSessionChanged,this,[this]{
        if(!system.windowSessionActive())cancelRecovery();
        if((live||asking) && !system.windowSessionActive())return endHost("登录状态已变化，连接已关闭");
        if(!system.windowSessionActive())invalidate();
        if(regular)emit hostChanged();
    });
    connect(&v,&QWindow::activeChanged,this,[this]{
        cancelRecovery();
        // An external locker (including Sway's session lock) can take focus
        // without logind publishing LockedHint. Never revive that grant.
        if((live||asking) && (!view || !view->isActive()))return endHost("桌面已失去焦点，连接已关闭");
        invalidate();
    });
    connect(&process,&QProcess::readyReadStandardOutput,this,[this]{
        while(process.canReadLine()){
            auto line=process.readLine(4097);
            if(!line.endsWith('\n')){process.kill();return;}
            receive(QJsonDocument::fromJson(line).object());
        }
        if(process.bytesAvailable()>4096)process.kill();
    });
    connect(&process,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),this,[this]{
        if(live)return endHost("窗口服务已退出");
        if(regular)emit hostChanged();
        if(pending)endPrompt({});
    });
    connect(&process,&QProcess::errorOccurred,this,[this](QProcess::ProcessError){
        if(regular && !live)return; // expected when a grant is explicitly closed
        if(live)endHost("无法启动窗口服务");
        qWarning("tandem: window provider unavailable");
    });
    if(regular){
        initLocal();
        connect(&broker,&QProcess::readyReadStandardOutput,this,[this]{
            while(broker.canReadLine()){
                const auto record=broker.readLine(4097);
                if(!live)continue;
                if(!record.endsWith('\n'))return endHost("窗口服务响应无效");
                brokerMessage(QJsonDocument::fromJson(record).object());
            }
            if(live && broker.bytesAvailable()>4096)endHost("窗口服务响应过长");
        });
        connect(&broker,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),this,
                [this](int code,QProcess::ExitStatus status){
            if(live)endHost(code || status!=QProcess::NormalExit ? "连接失败，已关闭" : "连接已关闭");
            else emit hostChanged();
        });
        connect(&broker,&QProcess::errorOccurred,this,[this](QProcess::ProcessError){
            if(live)endHost("无法启动本机接入服务");
        });
        return;
    }
    policyPath=QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)+"/aci/config.toml";
    const auto directory=QFileInfo(policyPath).absolutePath();
    if(QDir(directory).exists())watcher.addPath(directory);
    watchPolicy();
    auto begin=[this]{
        startProvider(qEnvironmentVariable("XDG_RUNTIME_DIR"));
    };
    if(!waitForWorkspace)return begin();
    // Registration is the launcher's readiness signal. Wait for the first
    // usable context instead of accepting requests during QML initialization.
    auto ready=new QTimer(this);
    connect(ready,&QTimer::timeout,this,[this,ready,begin]{
        if(!available()||previous("files").isEmpty()||previous("notes").isEmpty())return;
        ready->stop();
        ready->deleteLater();
        begin();
    });
    ready->start(50);
    QTimer::singleShot(12000,ready,&QObject::deleteLater);
}

void WindowActions::startProvider(const QString &runtime){
    // The provider needs only the private runtime path, never an MCP token.
    QProcessEnvironment env;
    env.insert("XDG_RUNTIME_DIR",runtime);
    env.insert("ACI_TRANSPORT","uds");
    process.setProcessEnvironment(env);
    process.setStandardErrorFile(QProcess::nullDevice());
    const auto app=QCoreApplication::applicationDirPath();
    // Limit the manifest itself for external read-only connections. Filtering
    // writes at the bridge alone would leave misleading instructions in context.
    QString profile=QStringLiteral("standard");
    if(asking)profile="local-"+intent;
    else if((live && !allowProposals) ||
            (optIn && QCoreApplication::arguments().contains("--agent-workspace") &&
             !QCoreApplication::arguments().contains("--workspace-layout")))
        profile=QStringLiteral("local-status");
    else if(photoMode())profile=QStringLiteral("photo-card");
    else if(live)profile=QStringLiteral("live-layout");
    if(live && sandboxSession){
        process.start(app+"/tools/tandem-agent",{"--sandbox-provider",profile});
    }else{
        QStringList args{"--desktop-pipe"};
        if(profile!="standard")args << ("--"+profile);
        process.start(app+"/tandem-windows",args);
    }
}

bool WindowActions::recoveryAvailable() const {
    return regular && !live && !asking && !displayBatch.isActive() && system.windowSessionActive();
}

// Local-only decision, independent of every Agent revision or bearer token.
void WindowActions::reviewRecovery(bool restore){
    if(!recoveryAvailable() || !view || !view->isActive() || !view->isVisible())
        return emit recoveryDecision(false,restore);
    const auto ticket=++reviewGeneration;
    QPointer<WindowActions> self(this);
    system.checkWindowSession([self,ticket,restore](bool ok){
        if(!self || ticket!=self->reviewGeneration)return;
        emit self->recoveryDecision(ok && self->recoveryAvailable() && self->view
              && self->view->isActive() && self->view->isVisible(),restore);
    });
}

bool WindowActions::canHost() const {
    return brokerReady() && !asking && localHost.state()==QProcess::NotRunning;
}

bool WindowActions::brokerReady() const {
    return regular && installed && outputWatchReady && !displayBatch.isActive() && !live && system.windowSessionActive()
        && process.state()==QProcess::NotRunning && broker.state()==QProcess::NotRunning;
}

QString WindowActions::hostStatus() const {
    if(!regular)return "请在日常 Wayland 桌面中使用";
    if(!installed)return "未安装 Agent 组件";
    if(!outputWatchReady)return "无法确认显示器状态，连接已关闭";
    if(displayBatch.isActive())return "显示器配置正在更新";
    if(!system.windowSessionActive())return system.windowSessionStatus();
    if(live)return (allowPhotos?"临时相册 · ":allowProposals?"逐次确认 · ":"只读 · ")+liveStatus;
    if(!canHost())return "正在断开";
    return liveStatus.isEmpty()?QStringLiteral("未开启"):liveStatus;
}

void WindowActions::startHost(bool write){beginHost(write,false);}
void WindowActions::startPhotoHost(){beginHost(true,true);}
void WindowActions::beginHost(bool write,bool photos,bool local){
    if(!(local ? asking && brokerReady() : canHost()) || !view || !view->isActive() || !view->isVisible()){
        if(local)endHost("无法启动本机接入服务");
        return;
    }
    const auto ticket=++generation;
    live=true;
    // A single immutable decision for the broker and the provider. A failed
    // isolated launch ends the grant, never retries with desktop privileges.
    sandboxSession=local || qEnvironmentVariableIntValue("TANDEM_MCP_SANDBOX")==1;
    connection=Connection::Starting;
    allowProposals=write;
    allowPhotos=photos;
    liveStatus="正在验证会话";
    emit hostChanged();
    QPointer<WindowActions> self(this);
    system.checkWindowSession([self,ticket](bool ok){
        if(!self || !self->live || ticket!=self->generation)return;
        if(!ok || !self->view || !self->view->isActive())return self->endHost("会话不可用");
        // No model keys, custom policy path, shell configuration or credentials.
        QProcessEnvironment env;
        env.insert("PATH","/usr/bin:/bin");
        env.insert("LANG","C.UTF-8");
        for(auto key:{"XDG_RUNTIME_DIR","WAYLAND_DISPLAY"})env.insert(key,qEnvironmentVariable(key));
        self->broker.setProcessEnvironment(env);
        self->broker.setStandardErrorFile(QProcess::nullDevice());
        QStringList args{"--desktop-broker"};
        if(self->sandboxSession)args << "--sandbox-mcp";
        if(self->allowProposals)args << "--allow-layout";
        self->broker.start(QCoreApplication::applicationDirPath()+"/tools/tandem-agent",args);
    });
}

void WindowActions::brokerMessage(const QJsonObject &record){
    if(!system.windowSessionActive())return endHost("会话不可用");
    const auto phase=record["phase"].toString();
    const auto path=record["root"].toString();
    if(!path.isEmpty() && policyPath.isEmpty() && connection==Connection::Starting){
        const QFileInfo root(path);
        const auto runtime=QDir(qEnvironmentVariable("XDG_RUNTIME_DIR")).canonicalPath();
        if(runtime.isEmpty() || root.canonicalFilePath()!=runtime+"/"+root.fileName()
            || !QRegularExpression("^ta-[a-z0-9_]{8}$").match(root.fileName()).hasMatch()
            || root.ownerId()!=::geteuid() || !root.isDir() || root.isSymLink())
            return endHost("授权目录不可用");
        policyPath=path+"/manager/XDG_CONFIG_HOME/aci/config.toml";
        const auto directory=QFileInfo(policyPath).absolutePath();
        policyStamp=currentPolicy();
        if(policyStamp.isEmpty() || !watcher.addPath(directory) || !watcher.addPath(policyPath))
            return endHost("无法监视本次授权");
        startProvider(path);
        liveStatus="正在连接";
    }else if(phase=="waiting" && !policyStamp.isEmpty() && connection==Connection::Starting){
        connection=Connection::Waiting;
        liveStatus="等待接入（60 秒）";
        if(asking){
            if(localHost.write("start\n")!=6)return endHost("本机助手已退出");
            localHost.closeWriteChannel();
        }
    }else if(phase=="pair" && connection==Connection::Waiting){
        if(!checkSubmission())return;
        peerPid=record["pid"].toInt();
        if(peerPid<=0 || (asking && !localPeer()))return endHost("无法核对接入进程");
        connection=Connection::Pairing;
        liveStatus="等待本机确认";
    }else if(phase=="connected" && connection==Connection::Approved){
        connection=Connection::Connected;
        liveStatus="已连接";
    }else if(phase=="closed")return endHost("连接已关闭");
    else return endHost("接入响应无效");
    emit hostChanged();
}

void WindowActions::approvePeer(int expectedPid){
    if(!live || connection!=Connection::Pairing || expectedPid!=peerPid || peerPid<=0)return;
    if(!checkSubmission())return;
    if(!system.windowSessionActive() || !view || !view->isActive() || !view->isVisible()
            || policyStamp.isEmpty() || policyStamp!=currentPolicy() || (asking && !localPeer()))
        return endHost("会话状态已变化");
    const auto ack="allow "+QByteArray::number(peerPid)+'\n';
    connection=Connection::Approved;
    peerPid=0;
    if(broker.write(ack)!=ack.size())return endHost("无法确认接入");
    liveStatus="正在接入";
    emit hostChanged();
}

void WindowActions::stopHost(){endHost("已停止");}

void WindowActions::leaveSpace(){
    // A private desktop switch does not send QWindow::activeChanged. A
    // revision change alone leaves the client connected and the card alive.
    cancelRecovery();
    if(live || asking)endHost("桌面已切换，连接已关闭");
    else if(optIn)invalidate();
}

void WindowActions::endHost(const QString &message){
    if(!live && !asking)return;
    // Invalidate synchronously, BEFORE waiting for any child exit. Late
    // confirmation callbacks and commits can no longer alter window state.
    live=false;
    sandboxSession=false;
    asking=proposed=false;
    submittedPhotoIds.clear();
    submittedWindows=submittedSelection=0;
    intent.clear();
    if(localHost.state()!=QProcess::NotRunning)localHost.kill();
    connection=Connection::Idle;
    peerPid=0;
    ++generation;
    allowProposals=false;
    allowPhotos=false;
    activeAlbum.clear();cardGrant.clear();
    liveStatus=message;
    reset();
    if(!watcher.files().isEmpty())watcher.removePaths(watcher.files());
    if(!watcher.directories().isEmpty())watcher.removePaths(watcher.directories());
    policyPath.clear();
    policyStamp.clear();
    if(broker.state()!=QProcess::NotRunning)broker.closeWriteChannel();
    if(process.state()!=QProcess::NotRunning)process.kill();
    emit hostChanged();
}

WindowActions::~WindowActions(){
    stopHost();
    if(localHost.state()!=QProcess::NotRunning)localHost.waitForFinished(1000);
    photoPool.waitForDone();
    if(broker.state()!=QProcess::NotRunning && !broker.waitForFinished(2500)){
        broker.terminate();
        broker.waitForFinished(500);
    }
    if(process.state()!=QProcess::NotRunning){
        process.closeWriteChannel();
        if(!process.waitForFinished(500)){process.kill();process.waitForFinished(500);}
    }
}

bool WindowActions::available() const {
    return enabled() && (!live || connection==Connection::Connected)
        && view && view->isActive() && view->isVisible() && view->rootObject()
        && !policyStamp.isEmpty() && currentPolicy()==policyStamp && system.windowSessionActive() && !view->rootObject()->property("windowSignature").toString().isEmpty();
}

void WindowActions::indexScopeChanged(const QString &grant){
    if(indexGrant==grant)return;
    indexGrant=grant;
    if(!photoMode())return;
    // The card may outlive its undo receipt, selection and the file window.
    // Releasing its source must also stop a decode or confirmation in flight.
    if((!cardGrant.isEmpty()&&cardGrant!=grant)||
       (pending&&target=="album"&&!selectionGrant.isEmpty()&&selectionGrant!=grant)){
        endHost("索引授权已变化，临时相册已关闭");
    }else if(!selectionGrant.isEmpty()&&selectionGrant!=grant&&!pending&&receipt.isEmpty()){
        invalidate();
    }
}

QString WindowActions::selectedSource() const{
    if(!photoMode()||!view||!view->rootObject())return {};
    return view->rootObject()->property("requestPhotoSource").toString();
}

QStringList WindowActions::selectedPaths(QStringList *ids) const{
    if(ids)ids->clear();
    if(!photoMode() || !view || !view->rootObject())return {};
    const auto source=selectedSource();
    if(!source.isEmpty()&&source!=indexGrant)return {};
    const auto raw=view->rootObject()->property("photoInput").toString();
    const auto files=QJsonDocument::fromJson(raw.toUtf8()).array();
    return AlbumGrant::selectedPaths(files,ids);
}

QStringList WindowActions::selectedVersions() const{
    QStringList ids;
    selectedPaths(&ids);
    return ids;
}

bool WindowActions::selectionMatches() const{
    return !photoIds.isEmpty() && selectionGrant==selectedSource() && photoIds==selectedVersions();
}

void WindowActions::albumDragged(){
    // A card can outlive its receipt. Moving it must not cancel an
    // independent layout proposal, confirmation, or undo.
    if(activeAlbum.isEmpty() || target!="album" || receipt.isEmpty())return;
    if(!asking && !localUndoOnly)return invalidate();
    // Local assistants never have a remote undo action. Keep the locally
    // owned undo and its deadline, but cancel a check already in flight.
    // Changing the local assistant's revision would end its album session.
    ++undoGeneration;
    confirming=false;
}

void WindowActions::removeAlbum(){
    if(activeAlbum.isEmpty())return;
    activeAlbum.clear();cardGrant.clear();
    invalidate();
}

QJsonObject WindowActions::state() const{
    if(!available())return {};
    auto input=QJsonDocument::fromJson(view->rootObject()->property("windowSignature").toString().toUtf8()).object();
    QJsonArray rows;
    for(const auto &value:input["rows"].toArray()){
        auto row=value.toArray();
        if(row.size()<2 || !apps.contains(row[0].toString()) || !modes.contains(row[1].toString()))continue;
        rows.append(QJsonObject{{"app",row[0]},{"layout",row[1]}});
    }
    QJsonObject result{{"revision",revision},{"active",input["active"]},{"windows",rows},{"undo_available",!receipt.isEmpty()}};
    // Only the private pipe sees the flags. A state snapshot is advisory.
    // Validate the revision, selection and local confirmation again on write.
    result["managed"]=live;
    result["busy"]=bool(pending||confirming);
    result["can_propose"]=live && allowProposals && !localUndoOnly && !(asking && proposed);
    if(photoMode()){
        result["photo_count"]=input["active"]=="files" ? photoIds.size() : 0;
        result["album_visible"]=!activeAlbum.isEmpty();
    }
    return result;
}

QString WindowActions::previous(const QString &id) const {
    for(const auto &row:state()["windows"].toArray())
        if(row.toObject()["app"].toString()==id)return row.toObject()["layout"].toString();
    return {};
}

void WindowActions::send(int seq,QJsonObject obj){
    if(process.state()==QProcess::NotRunning)return;
    obj["seq"]=seq;
    process.write(QJsonDocument(obj).toJson(QJsonDocument::Compact)+'\n');
}

void WindowActions::fail(int seq,QString error){send(seq,{{"error",error}});}

void WindowActions::receive(const QJsonObject &msg){
    watchPolicy();
    expire();
    if(!pending && receipt.isEmpty() && contextUntil.hasExpired()){
        revision=nonce();
        contextUntil=QDeadlineTimer(30000,Qt::PreciseTimer);
    }
    int seq=msg["seq"].toInt();if(seq<=0)return;
    auto op=msg["op"].toString();
    if(op=="cancel"){if(seq==pending)endPrompt({});return;}
    if(!available())return fail(seq,"unavailable");
    if(!checkSubmission())return;
    if(op=="state"){
        if(photoMode() && !pending && receipt.isEmpty()){
            const auto next=selectedVersions();
            if(asking && !proposed && next!=submittedPhotoIds)return endHost("选图已变化，请重新提交");
            const auto source=next.isEmpty()?QString():selectedSource();
            if(next!=photoIds||source!=selectionGrant){reset();photoIds=next;selectionGrant=source;}
        }
        return send(seq,state());
    }
    if(localUndoOnly || (live && !allowProposals))return fail(seq,"denied");
    if(msg["revision"].toString()!=revision)return fail(seq,"stale");
    if(op=="commit"){
        if(pending!=seq||!approved||previewUntil.hasExpired())return fail(seq,"denied");
        return apply(reverse);
    }
    if(pending||confirming)return fail(seq,"busy");
    if(asking){
        if(proposed || !localProposal(msg))return fail(seq,"denied");
        proposed=true;
    }
    if(op=="reverse"){
        if(receipt.isEmpty()||msg["receipt"].toString()!=receipt||undoUntil.hasExpired())return fail(seq,"undo");
        reverse=true;
    }else if(op=="album"){
        if(!photoMode() || !activeAlbum.isEmpty() || !receipt.isEmpty() ||
           state()["active"]!="files" || !selectionMatches())return fail(seq,"stale");
        const bool split=msg["split_notes"].toBool();
        if(split && previous("notes").isEmpty())return fail(seq,"stale");
        if(photoPool.activeThreadCount())return fail(seq,"busy");
        first="files";second=split?"notes":"";target="album";reverse=false;
        oldFirst=previous(first);oldSecond=previous(second);
    }else if(op=="preview"){
        if(!receipt.isEmpty())return fail(seq,"busy");
        auto a=msg["app"].toString(),b=msg["pair"].toString(),mode=msg["layout"].toString();
        QString active=state()["active"].toString();
        if(!modes.contains(mode)||previous(a).isEmpty()||(active!=a && active!=b)||
           (!b.isEmpty()&&(mode!="left"||a==b||previous(b).isEmpty())))return fail(seq,"stale");
        first=a;second=b;target=mode;oldFirst=previous(a);oldSecond=previous(b);
        reverse=false;
    }else return fail(seq,"denied");
    pending=seq;
    int ms=qBound(1,msg["ms"].toInt(),11000);
    if(reverse)ms=qMin(ms,int(undoUntil.remainingTime()));
    previewUntil=QDeadlineTimer(ms,Qt::PreciseTimer);
    expiry.start(ms);
    if(op=="album")return preparePhotos(seq);
    emit changed();
}

void WindowActions::preparePhotos(int seq){
    // The UI thread must be able to revoke access during a slow decode.
    // Only one request runs, with no queued work after cancellation.
    decode=std::make_shared<std::atomic_bool>(false);
    const auto files=selectedPaths(), expected=photoIds;
    const auto session=generation;
    const auto version=revision;
    photoPool.start(QRunnable::create([this,seq,files,expected,session,version,cancel=decode]{
        const auto pictures=AlbumGrant::thumbnails(files,expected,cancel.get());
        if(cancel->load())return;
        QMetaObject::invokeMethod(this,[this,seq,session,version,cancel,pictures]{
            if(decode!=cancel || pending!=seq || session!=generation || version!=revision)return;
            decode.reset();
            if(!photoMode() || !available() || previewUntil.hasExpired() || pictures.isEmpty() ||
               !selectionMatches())return endPrompt("stale");
            proposedAlbum=pictures;
            emit changed();
        },Qt::QueuedConnection);
    }));
}

void WindowActions::reset(){
    if(decode){decode->store(true);decode.reset();}
    ++undoGeneration;
    localUndoOnly=false;
    expiry.stop(); pending=0;reverse=approved=confirming=false;
    receipt.clear(); first.clear();second.clear();target.clear();oldFirst.clear();oldSecond.clear();
    photoIds.clear();selectionGrant.clear();proposedAlbum.clear();
    revision=nonce();contextUntil=QDeadlineTimer(30000,Qt::PreciseTimer);
    emit changed();
}

void WindowActions::invalidate(){
    if(!enabled()||applying)return;
    if(pending)fail(pending,"stale");
    reset();
}

void WindowActions::endPrompt(QString error){
    if(!pending)return;
    if(!error.isEmpty())fail(pending,error);
    if(!reverse || undoUntil.hasExpired())return reset();
    if(error=="denied"){
        // Rejecting a remote undo consumes both public credentials. The
        // replacement receipt stays inside Qt and is never sent to the host.
        // The original deadline and local undo button remain unchanged.
        localUndoOnly=true;
        receipt=nonce();
        revision=nonce();
    }
    pending=0;reverse=approved=confirming=false;
    expiry.start(int(undoUntil.remainingTime()));emit changed();
}

void WindowActions::expire(){
    if(pending && previewUntil.hasExpired())endPrompt("expired");
    if(!receipt.isEmpty() && undoUntil.hasExpired()){
        if(pending)fail(pending,"expired");
        reset();
    }
}

void WindowActions::accept(){
    expire();
    if(!pending||decode||confirming||approved||!available())return;
    confirming=true;
    const int seq=pending;
    const auto expected=revision;
    QPointer<WindowActions> self(this);
    system.checkWindowSession([self,seq,expected](bool ok){
        if(!self||self->pending!=seq||expected!=self->revision)return;
        if(!ok||!self->available()||self->previewUntil.hasExpired())return self->invalidate();
        self->approved=true;
        self->send(seq,{{"status","confirmed"},{"revision",expected}});
    });
}

void WindowActions::decline(){endPrompt("denied");}
void WindowActions::undo(){
    expire();
    if(pending||receipt.isEmpty()||confirming||!available())return;
    confirming=true;
    const auto saved=receipt;
    const auto ticket=++undoGeneration;
    QPointer<WindowActions> self(this);
    system.checkWindowSession([self,saved,ticket](bool ok){
        if(!self||ticket!=self->undoGeneration||self->pending||self->receipt!=saved)return;
        if(!ok||!self->available()||self->undoUntil.hasExpired())return self->invalidate();
        self->apply(true);
    });
}

void WindowActions::dismissUndo(){if(!pending&&!receipt.isEmpty())reset();}

void WindowActions::apply(bool back){
    if(!available()||(back&&(receipt.isEmpty()||undoUntil.hasExpired())))return invalidate();
    const bool albumChange=target=="album";
    if(albumChange){
        if(!photoMode() || proposedAlbum.isEmpty())return invalidate();
        if(back){
            if(activeAlbum!=proposedAlbum)return invalidate();
        }else{
            if(!activeAlbum.isEmpty()||!selectionMatches())return invalidate();
        }
        if(second.isEmpty()){
            finishApply(back);
            return;
        }
    }
    const QString primaryMode=albumChange?QStringLiteral("left"):target;
    const QString a=back?oldFirst:primaryMode, b=back?oldSecond:QStringLiteral("right");
    if(previous(first)!=(back?primaryMode:oldFirst)||
       (!second.isEmpty()&&previous(second)!=(back?"right":oldSecond)))return invalidate();
    QVariant done;
    applying=true;
    bool invoked=QMetaObject::invokeMethod(view->rootObject(),"applyWindowLayout",Qt::DirectConnection,
        Q_RETURN_ARG(QVariant,done),Q_ARG(QVariant,first),Q_ARG(QVariant,a),
        Q_ARG(QVariant,second),Q_ARG(QVariant,b),Q_ARG(QVariant,back));
    applying=false;
    if(!invoked||!done.toBool()||previous(first)!=a||(!second.isEmpty()&&previous(second)!=b))return invalidate();
    finishApply(back);
}

void WindowActions::finishApply(bool back){
    // The snapshots have already been decoded and validated. Publish the card
    // only after both window presets have been set and read back in this turn.
    if(target=="album"){
        activeAlbum=back ? QStringList{} : proposedAlbum;
        cardGrant=back ? QString() : selectionGrant;
    }
    const int seq=pending;
    if(back){
        reset();
        // Re-establish the current projection before returning the undo version.
        // Otherwise the first read of an unchanged selection invalidates it.
        if(photoMode()){
            photoIds=selectedVersions();
            if(!photoIds.isEmpty())selectionGrant=selectedSource();
        }
    }
    else {
        pending=0;approved=confirming=reverse=false;
        receipt=nonce();revision=nonce();
        undoUntil=QDeadlineTimer(60000,Qt::PreciseTimer);expiry.start(60000);
        emit changed();
    }
    if(seq)send(seq,{{"status",back?"undone":"applied"},{"revision",revision},{"receipt",receipt}});
}
