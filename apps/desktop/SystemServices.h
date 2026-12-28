#pragma once

#include "BluezPrompt.h"
#include <QtCore/QCoreApplication>
#include <QtCore/QDir>
#include <QtCore/QElapsedTimer>
#include <QtCore/QFile>
#include <QtCore/QJsonArray>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QPointer>
#include <QtCore/QProcess>
#include <QtCore/QRegularExpression>
#include <QtCore/QStandardPaths>
#include <QtCore/QTimer>
#include <QtCore/QUrl>
#include <QtDBus/QDBusConnection>
#include <QtDBus/QDBusMessage>
#include <QtDBus/QDBusMetaType>
#include <QtDBus/QDBusPendingCallWatcher>
#include <functional>
#include <memory>
#include <algorithm>
#include <pwd.h>
#include <unistd.h>

using TandemInterfaces = QMap<QString,QVariantMap>;
using TandemDevices = QMap<QDBusObjectPath,TandemInterfaces>;
Q_DECLARE_METATYPE(TandemInterfaces)
Q_DECLARE_METATYPE(TandemDevices)

// All device values come from the hardware/service, never the most recent request.
// DBus calls and external tools are asynchronous on the GUI thread.
class SystemServices : public QObject {
    Q_OBJECT
    friend class VolumeSession;
public:
#define TD_BOOL(key) Q_PROPERTY(bool key READ key NOTIFY changed) bool key() const { return state.value(#key).toBool(); }
#define TD_INT(key) Q_PROPERTY(int key READ key NOTIFY changed) int key() const { return state.value(#key,-1).toInt(); }
#define TD_TEXT(key) Q_PROPERTY(QString key READ key NOTIFY changed) QString key() const { return state.value(#key).toString(); }
    TD_BOOL(wifiAvailable)
    TD_BOOL(wifi)
    TD_TEXT(wifiStatus)
    TD_TEXT(wiredStatus)
    TD_BOOL(bluetoothAvailable)
    TD_BOOL(bluetooth)
    TD_TEXT(bluetoothStatus)
    Q_PROPERTY(QVariantMap pairingRequest READ pairingRequest NOTIFY pairingRequestChanged)
    QVariantMap pairingRequest() const {return pairing;}
    void setPairingView(std::function<bool()> active){
        pairingForeground=std::move(active);
    }
    void pairingFocusChanged(){
        if(comparing && !canCompare())abandonComparison();
    }
    Q_INVOKABLE void answerPairing(const QString &id,bool accept){replyToNumber(id,accept);}
    TD_BOOL(deviceBusy)
    TD_TEXT(deviceStatus)
    TD_TEXT(devicePage)
    Q_PROPERTY(QVariantList deviceRows READ deviceRows NOTIFY changed)
    QVariantList deviceRows() const {return state.value("deviceRows").toList();}
    TD_BOOL(volumeAvailable)
    TD_BOOL(volumeReviewAvailable)
    TD_INT(volume)
    TD_BOOL(muted)
    TD_TEXT(volumeStatus)
    TD_TEXT(outputName)
    TD_BOOL(brightnessAvailable)
    TD_INT(brightness)
    TD_TEXT(brightnessStatus)
    TD_BOOL(batteryAvailable)
    TD_INT(batteryPercent)
    TD_BOOL(charging)
    TD_TEXT(batteryStatus)
    TD_BOOL(timeBusy)
    Q_PROPERTY(QVariantMap timeInfo READ timeInfo NOTIFY changed)
    QVariantMap timeInfo() const { return state.value("timeInfo").toMap(); }
    TD_BOOL(mediaAvailable)
    TD_BOOL(mediaPlaying)
    TD_BOOL(mediaCanPlay)
    TD_BOOL(mediaCanPause)
    TD_BOOL(mediaCanNext)
    TD_BOOL(mediaCanPrevious)
    TD_TEXT(mediaPlayer)
    TD_TEXT(mediaTitle)
    TD_TEXT(mediaArtist)
    TD_TEXT(mediaAlbum)
    TD_TEXT(mediaArtUrl)
    TD_BOOL(lockAvailable)
    TD_TEXT(lockStatus)
    Q_PROPERTY(bool locked READ locked NOTIFY lockedChanged)
    bool locked() const { return verifiedLock; }
    // logind may have withdrawn the session while the compositor's own
    // locker has not sent ready yet. A hint can veto input but must never
    // be presented as proof that swaylock acquired the display.
    bool blockPointerPress() const { return sleepRequest || lockPending || verifiedLock || lockedHint; }
    Q_PROPERTY(bool lockBeforeSleep READ lockBeforeSleep CONSTANT)
    bool lockBeforeSleep() const { return useSway(); }
    Q_PROPERTY(bool vmPause READ vmPause CONSTANT)
    bool vmPause() const { return useSway() && qgetenv("TANDEM_VM_PAUSE")=="1"; }
    TD_BOOL(canPowerOff)
    TD_BOOL(canReboot)
    TD_BOOL(canSuspend)
#undef TD_BOOL
#undef TD_INT
#undef TD_TEXT

    explicit SystemServices(QObject *parent=nullptr) : QObject(parent) {
        qDBusRegisterMetaType<TandemInterfaces>();
        qDBusRegisterMetaType<TandemDevices>();
        for (QString key : {"wifi","bluetooth","volume","brightness","battery","lock"})
            put(key+"Status","正在检测");
        connect(&notify,&QTimer::timeout,this,&SystemServices::changed);
        notify.setSingleShot(true);
        connect(&poll,&QTimer::timeout,this,&SystemServices::refresh);
        connect(this,&SystemServices::lockedChanged,this,[this]{ if (locked()) releaseDevices(); });
        connect(this,&SystemServices::windowSessionChanged,this,&SystemServices::pairingFocusChanged);
        poll.start(6000);
        debounce(volumeDelay,[this]{ writeVolume(); },80);
        debounce(lightDelay,[this]{ writeLight(); },75);
        debounce(mediaDelay,[this]{ readPlayers(); },100);
        debounce(radioDelay,[this]{ readWifi(); readBluetooth(); },180);
        debounce(batteryDelay,[this]{ readBattery(); },200);
        debounce(sessionDelay,[this]{ readSession(); readLocker(); },180);
        system.connect(timedate,timedatePath,properties,"PropertiesChanged",this,
                       SLOT(timePropertiesChanged(QString,QVariantMap,QStringList)));
        for (auto bus : {session,system}) {
            bus.connect("","",properties,"PropertiesChanged",this,
                        SLOT(changedProperties(QString,QVariantMap,QStringList)));
            bus.connect("org.freedesktop.DBus","/org/freedesktop/DBus",
                        "org.freedesktop.DBus","NameOwnerChanged",this,
                        SLOT(changedOwner(QString,QString,QString)));
        }
        // Only login1 on the system bus can end a power transition. Session
        // bus names and screen savers can invalidate access, never restore it.
        const bool sleep=system.connect(login,loginPath,manager,"PrepareForSleep",
                                        this,SLOT(prepareSleep(bool)));
        const bool shutdown=system.connect(login,loginPath,manager,"PrepareForShutdown",
                                           this,SLOT(prepareShutdown(bool)));
        const bool owners=system.connect("org.freedesktop.DBus","/org/freedesktop/DBus",
                                         "org.freedesktop.DBus","NameOwnerChanged",this,
                                         SLOT(loginOwnerChanged(QString,QString,QString)));
        powerWatch=sleep && shutdown && owners;
        if (useSway() && qgetenv("TANDEM_SDDM_SESSION")=="1")
            session.connect("","/org/tandem/Session","org.tandem.Session","PreparingLock",
                            this,SLOT(discardPendingUi()));
        system.connect("","/org/freedesktop/DBus/Local","org.freedesktop.DBus.Local",
                       "Disconnected",this,SLOT(invalidateSession()));
        for (QString name : {"org.freedesktop.ScreenSaver","org.gnome.ScreenSaver","org.mate.ScreenSaver","org.cinnamon.ScreenSaver","org.xfce.ScreenSaver"})
            session.connect(name,"",name,"ActiveChanged",this,SLOT(activeChanged(bool)));
        QTimer::singleShot(0,this,&SystemServices::refresh);
    }
    ~SystemServices() override {
        pairAgent.close(system,true);
        // Transient audio and display probes can outlive a quick desktop exit.
        // Never run their callbacks during teardown. The session locker has
        // independent ownership and must remain running.
        for (auto *p:findChildren<QProcess*>(QString(),Qt::FindDirectChildrenOnly)) {
            if (p->state()==QProcess::NotRunning) continue;
            disconnect(p,nullptr,this,nullptr);
            p->kill();
            p->waitForFinished(1000);
        }
    }
    Q_INVOKABLE void refresh() {
        readBattery(); readLight(); readAudio(); readWifi(); readBluetooth();
        readPlayers(); readSession(); readLocker(); readPower();
    }
    // timedated exits when idle. Only the open date and time view requests
    // this snapshot. Missing or wrongly typed properties must stay unknown.
    Q_INVOKABLE void refreshTime() {
        if (timeBusy()) return;
        put("timeBusy",true);
        call(system,timedate,timedatePath,properties,"GetAll",{timedate},[this](Reply reply){
            const auto values=map(reply);
            QVariantMap info{{"available",ok(reply)}};
            const auto zone=values.value("Timezone");
            if (zone.typeId()==QMetaType::QString && !zone.toString().isEmpty())
                info.insert("Timezone",zone);
            for (QString key : {"CanNTP","NTP","NTPSynchronized"})
                if (values.value(key).typeId()==QMetaType::Bool) info.insert(key,values.value(key));
            put("timeInfo",info);
            put("timeBusy",false);
        },3500,false,true);
    }
    Q_INVOKABLE void setWifi(bool enabled) {
        if (!wifiAvailable()) return fail(wifiStatus());
        if (devicePage()=="wifi") releaseDevices();
        setRadio(nm,nmPath,nm,"WirelessEnabled",enabled);
    }
    Q_INVOKABLE void setBluetooth(bool enabled) {
        if(comparing)releaseDevices();
        if (!bluetoothAvailable()) return fail(bluetoothStatus());
        setRadio("org.bluez",adapter,"org.bluez.Adapter1","Powered",enabled);
    }
    void setWifiPrompt(std::function<bool()> prompt) { wifiPrompt=std::move(prompt); }
    Q_INVOKABLE void releaseDevices() {
        ++discovery;
        finishComparison(true);
        stopDiscovery();
        targets.clear();
        put("deviceRows",QVariantList{});
        put("devicePage","");
        put("deviceStatus","");
        put("deviceBusy",false);
    }
    Q_INVOKABLE void browseDevices(const QString &page) {
        if (deviceBusy()||locked()||lockPending) return;
        if (page!="wifi"&&page!="bluetooth"&&page!="external"&&page!="audio") return;
        releaseDevices();
        put("devicePage",page);
        put("deviceBusy",true);
        put("deviceStatus","正在查找…");
        if (page=="wifi") scanNetworks(discovery);
        else if (page=="bluetooth") scanBluetooth(discovery);
        else if (page=="audio") scanOutputs(discovery);
        else scanDisplays(discovery);
    }
    Q_INVOKABLE void chooseDevice(int generation,int index,int level) {
        if (generation!=discovery||locked()||lockPending||deviceBusy()||index<0||index>=targets.size()) return;
        const auto target=targets.at(index);
        if (target.action.isEmpty()) return;
        put("deviceBusy",true);
        put("deviceStatus","正在核对设备…");
        if (devicePage()=="wifi" && !target.connection.isEmpty()) disconnectNetwork(generation,target);
        else if (devicePage()=="wifi" && wifiPrompt && requiresPassword(target)) {
            checkWindowSession([this,generation,target](bool allowed){
                if (generation!=discovery) return;
                if (!allowed) return showDevices("请在已解锁的本机登录会话中操作");
                connectNetwork(generation,target);
            });
        }
        else if (devicePage()=="wifi") connectNetwork(generation,target);
        else if (devicePage()=="bluetooth" && target.action=="断开") disconnectBluetooth(generation,target);
        else if (devicePage()=="bluetooth") pairDevice(generation,target);
        else if (devicePage()=="audio") selectOutput(generation,target);
        else setDisplay(generation,target,level);
    }
    Q_INVOKABLE void setVolume(int percent) {
        if (routing) return;
        if (!volumeAvailable()) return fail(volumeStatus());
        emit manualAudioChange();
        desiredVolume=qBound(0,percent,100);
        volumeDelay.start(80);
    }
    Q_INVOKABLE void refreshAudio() { if (!locked()) readAudio(); }
    Q_INVOKABLE void setMuted(bool mute) {
        if (routing) return;
        if (!volumeAvailable()) return fail(volumeStatus());
        emit manualAudioChange();
        desiredMute=mute?1:0;
        volumeDelay.start(1);
    }
    Q_INVOKABLE void setBrightness(int percent) {
        if (!brightnessAvailable()) return fail(brightnessStatus());
        desiredLight=qBound(1,percent,100);
        lightDelay.start();
    }
    Q_INVOKABLE void media(QString action) {
        QString method;
        if (action=="playPause" && (mediaPlaying()?mediaCanPause():mediaCanPlay())) method="PlayPause";
        if (action=="previous" && mediaCanPrevious()) method="Previous";
        if (action=="next" && mediaCanNext()) method="Next";
        if (!mediaAvailable() || method.isEmpty()) return fail("播放器不支持此操作");
        call(session,player,playerPath,playerIface,method,{},[this](Reply r){
            if (!ok(r)) fail("播放器操作失败",r);
            mediaDelay.start();
        });
    }
    Q_INVOKABLE void power(QString action,bool dark=false) {
        if (powerPending || sleepRequest) return;
        QString method;
        if (action=="suspend" && canSuspend()) method="Suspend";
        if (action=="reboot" && canReboot()) method="Reboot";
        if (action=="poweroff" && canPowerOff()) method="PowerOff";
        if (method.isEmpty()) return fail("此会话不允许该电源操作");
        if (method=="Suspend" && useSway()) return lockForSleep(dark);
        requestPower(method,true);
    }
private:
    void requestPower(const QString &method,bool interactive) {
        const unsigned transition=method=="Suspend" ? Sleep : Shutdown;
        const auto owner=loginGeneration;
        const bool alreadyWaiting=awaitingPower & transition;
        awaitingPower|=transition;
        powerPending=true;
        invalidateSession(); // Revoke before even requesting interactive authorization.
        call(system,login,loginPath,manager,method,{interactive},[this,owner,transition,alreadyWaiting,interactive](Reply r){
            if (owner!=loginGeneration) return;
            powerPending=false;
            // Success may precede PrepareFor*(true). A lost reply also does
            // not prove cancellation. Only an explicit refusal can release
            // this request without seeing its matching transition.
            if (!alreadyWaiting && refusedPower(r)) awaitingPower&=~transition;
            invalidateSession();
            if (!ok(r)) {
                if (interactive) fail("电源操作失败",r);
                else if (vmPause()) sleepNotice(refusedPower(r) ? "系统未允许暂停虚拟机。" : "未能确认虚拟机是否已暂停，请检查查看器状态。");
                else sleepNotice(refusedPower(r) ? "系统未允许本次睡眠。" : "未能确认睡眠结果，请检查系统电源状态。");
            }
        },90000,interactive);
    }
public:
    // Revalidate login1 at the moment the local user accepts a request.
    bool windowSessionActive() const {
        return powerWatch && observedIdle && !powerPending && !sleepRequest && !awaitingPower && !preparingPower
               && observedUnlocked && activeSession && hintKnown && !lockedHint && !lockPending && !locked()
               && !locker && !saverActive && !sessionPath.isEmpty() && system.isConnected();
    }
    QString windowSessionStatus() const {
        if (preparingPower & Shutdown) return "准备关机或重启，已暂停访问";
        if (preparingPower & Sleep) return vmPause() ? "虚拟机准备暂停，已停止访问" : "准备睡眠，已暂停访问";
        if (sleepRequest) return vmPause() ? "正在锁定屏幕，准备暂停虚拟机" : "正在锁定屏幕，准备睡眠";
        if (powerPending || awaitingPower) return "等待系统确认电源状态";
        if (!powerWatch || !observedIdle) return "尚未确认系统电源状态";
        return "需要已解锁的本机登录会话";
    }
    void checkWindowSession(std::function<void(bool)> done) {
        if (!windowSessionActive()) {done(false);return;}
        const auto current=[this,path=sessionPath,epoch=reviewEpoch]{
            return epoch==reviewEpoch && path==sessionPath && windowSessionActive();
        };
        all(system,login,sessionPath,loginSession,[this,current,done](Reply r){
            if (!current()) return done(false);
            if (!localUnlocked(map(r))) {invalidateSession();return done(false);}
            all(system,login,loginPath,manager,[this,current,done](Reply power){
                if (!current()) return done(false);
                if (!idlePower(power)) {invalidateSession();return done(false);}
                done(true);
            });
        });
    }
    Q_INVOKABLE void lock() { lock(false); }
    Q_INVOKABLE void lock(bool isDark) {
        if (lockPending || locker || sleepRequest) return;
        if (locked()) { emit lockResult(true,"会话已锁定"); return; }
        lockPending=true;emit windowSessionChanged();
        if (!lockAvailable()) return finishLock(false,lockStatus());
        if (useSway()) return startSway(isDark);
        const bool saver=!saverName.isEmpty();
        call(saver?session:system,saver?saverName:login,saver?saverPath:sessionPath,
             saver?saverName:loginSession,"Lock",{},[this](Reply r){
            if (!ok(r)) return finishLock(false,"锁定请求被拒绝 · "+error(r));
            checkLock(12);
        },5000);
    }
signals:
    void changed();
    void timeSettingsChanged();
    void pairingRequestChanged();
    void lockedChanged();
    void windowSessionChanged();
    void manualAudioChange();
    void taskSessionInvalidated();
    void feedback(QString message);
    void lockResult(bool success,QString message);

private slots:
    // A user-bus notification may only dismiss UI and withdraw permission.
    // It can neither prove the compositor locked nor authorize a request.
    void discardPendingUi() {
        releaseDevices();
        if (!sleepRequest && !lockPending && !locked()) invalidateSession();
    }
    void timePropertiesChanged(const QString &iface,const QVariantMap &,const QStringList &) {
        if (iface==timedate) emit timeSettingsChanged();
    }
    void changedProperties(const QString &iface,const QVariantMap &fields,const QStringList &invalidated) {
        if (iface==playerIface && (fields.isEmpty() || fields.size()!=1 || !fields.contains("Position")))
            queue(mediaDelay);
        else if (iface.startsWith(nm) || iface.startsWith("org.bluez.")) queue(radioDelay);
        else if (iface==upower || iface==upower+".Device") queue(batteryDelay);
        else if (iface==loginSession || (iface==manager &&
                 (fields.contains("PreparingForSleep") || fields.contains("PreparingForShutdown") ||
                  invalidated.contains("PreparingForSleep") || invalidated.contains("PreparingForShutdown"))))
            invalidateSession();
    }
    void activeChanged(bool) { invalidateSession(); }
    void changedOwner(const QString &name,const QString &,const QString &) {
        if ((name==nm&&devicePage()=="wifi") || (name=="org.bluez"&&devicePage()=="bluetooth"))
            releaseDevices();
        if (name.startsWith(playerPrefix)) queue(mediaDelay);
        else if (name==nm || name=="org.bluez") queue(radioDelay);
        else if (name==upower) queue(batteryDelay);
        else if (name.endsWith("ScreenSaver")) invalidateSession();
    }
    void prepareSleep(bool active) { transitionPower(Sleep,active); }
    void prepareShutdown(bool active) { transitionPower(Shutdown,active); }
    void loginOwnerChanged(const QString &name,const QString &,const QString &) {
        if (name!=login) return;
        ++loginGeneration;
        powerPending=false;
        preparingPower=awaitingPower=0;
        invalidateSession();
    }
    void invalidateSession() {
        const bool cancelSleep=sleepRequest!=0;
        sleepRequest=0;
        ++sessionGeneration;
        ++reviewEpoch;
        observedIdle=false;
        hintKnown=false;
        emit taskSessionInvalidated();
        emit windowSessionChanged();
        queue(sessionDelay);
        if (cancelSleep) sleepNotice("登录或电源状态已变化，"+cancelledSleep());
    }

private:
    using Reply = const QDBusMessage &;
    using Handler = std::function<void(Reply)>;
    using Bus = QDBusConnection;
    Bus session=Bus::sessionBus(),system=Bus::systemBus();
    const QString properties="org.freedesktop.DBus.Properties";
    const QString timedate="org.freedesktop.timedate1",timedatePath="/org/freedesktop/timedate1";
    const QString upower="org.freedesktop.UPower",powerPath="/org/freedesktop/UPower";
    const QString nm="org.freedesktop.NetworkManager",nmPath="/org/freedesktop/NetworkManager";
    const QString playerPrefix="org.mpris.MediaPlayer2.",playerPath="/org/mpris/MediaPlayer2",
                  playerIface="org.mpris.MediaPlayer2.Player";
    const QString login="org.freedesktop.login1",loginPath="/org/freedesktop/login1",
                  manager="org.freedesktop.login1.Manager",loginSession="org.freedesktop.login1.Session";
    QVariantMap state;
    QTimer poll,notify,volumeDelay,lightDelay,mediaDelay,radioDelay,sessionDelay,batteryDelay;
    void put(const QString &key,const QVariant &v) {
        if (!state.contains(key) || state.value(key)!=v) { state[key]=v; queue(notify); }
    }
    static void queue(QTimer &timer) { if (!timer.isActive()) timer.start(); }
    void debounce(QTimer &timer,std::function<void()> handler,int ms) {
        timer.setSingleShot(true); timer.setInterval(ms);
        connect(&timer,&QTimer::timeout,this,handler);
    }
    static bool ok(Reply r) { return r.type()==QDBusMessage::ReplyMessage; }
    static QVariant first(Reply r) {
        if (!ok(r) || r.arguments().isEmpty()) return {};
        auto v=r.arguments().first();
        return v.userType()==qMetaTypeId<QDBusVariant>() ? v.value<QDBusVariant>().variant() : v;
    }
    template<typename T> static T decode(QVariant v) {
        return v.userType()==qMetaTypeId<QDBusArgument>() ? qdbus_cast<T>(v.value<QDBusArgument>()) : v.value<T>();
    }
    static QVariantMap map(Reply r) { return decode<QVariantMap>(first(r)); }
    static QString error(Reply r) {
        auto name=r.errorName().section('.',-1);
        if (name.contains("Denied") || name.contains("Authorized") || name.contains("Auth"))
            return "权限不足";
        return name.isEmpty()?QString("服务不可用"):name;
    }
    void fail(QString message,Reply r=QDBusMessage()) {
        if (r.type()==QDBusMessage::ErrorMessage) message+=" · "+error(r);
        emit feedback(message);
    }
    void call(Bus bus,QString service,QString path,QString iface,QString method,
              QVariantList args,Handler handler,int timeout=2200,bool interactive=false,bool autoStart=false) {
        QDBusMessage request=QDBusMessage::createMethodCall(service,path,iface,method);
        request.setAutoStartService(autoStart);
        request.setInteractiveAuthorizationAllowed(interactive);
        request.setArguments(args);
        // With no system bus, Qt can return an already-completed failure.
        // Do not leave controls stuck on their initial detecting state.
        if(!bus.isConnected()){
            const auto reply=request.createErrorReply(QDBusError::Disconnected,"No D-Bus connection");
            QTimer::singleShot(0,this,[handler,reply]{handler(reply);});
            return;
        }
        auto watcher=new QDBusPendingCallWatcher(bus.asyncCall(request,timeout),this);
        if(watcher->isFinished()){
            const auto reply=watcher->reply();
            watcher->deleteLater();
            QTimer::singleShot(0,this,[handler,reply]{handler(reply);});
            return;
        }
        connect(watcher,&QDBusPendingCallWatcher::finished,this,[handler](QDBusPendingCallWatcher *w){
            w->deleteLater();
            handler(w->reply());
        });
    }
    void listNames(Handler handler) {
        call(session,"org.freedesktop.DBus","/org/freedesktop/DBus","org.freedesktop.DBus","ListNames",{},handler);
    }
    void resolveOwner(Bus bus,const QString &name,std::function<void(const QString &)> handler) {
        call(bus,"org.freedesktop.DBus","/org/freedesktop/DBus","org.freedesktop.DBus","GetNameOwner",{name},
             [handler](Reply r){
            const QString owner=ok(r) ? first(r).toString() : QString();
            handler(owner.startsWith(':') ? owner : QString());
        });
    }
    void all(Bus bus,QString service,QString path,QString iface,Handler handler) {
        call(bus,service,path,properties,"GetAll",{iface},handler);
    }
    static QString rootPath(QString path) {
#ifdef TANDEM_SYSTEM_TEST
        return qEnvironmentVariable("TANDEM_TEST_ROOT")+path;
#else
        return path;
#endif
    }
    static QString program(QString name) {
#ifdef TANDEM_SYSTEM_TEST
        // The only child process allowed in tests is this same test binary.
        if (qEnvironmentVariable("TANDEM_TEST_TOOLS").split(',').contains(name))
            return QCoreApplication::applicationFilePath();
        return {};
#else
        if (name=="swaylock") {
            const QString path=QCoreApplication::applicationDirPath()+"/session/tandem-lock";
            if (QFileInfo(path).isExecutable()) return path;
            return QStandardPaths::findExecutable(name);
        }
        auto path="/usr/bin/"+name;
        return QFileInfo(path).isExecutable()?path:QString();
#endif
    }
    static QString readFile(QString path) {
        QFile f(path);
        if (!f.open(QIODevice::ReadOnly)) return {};
        return QString::fromUtf8(f.read(512)).trimmed();
    }
    static int number(QString path) {
        bool valid=false;
        const int n=readFile(path).toInt(&valid);
        return valid?n:-1;
    }
    QString adapter,wifiDevice;
    int wifiGeneration=0,btGeneration=0;
    void setRadio(QString service,QString path,QString iface,QString property,bool value) {
        call(system,service,path,properties,"Set",{iface,property,QVariant::fromValue(QDBusVariant(value))},
             [this,service](Reply r){
            if (!ok(r)) fail(service==nm?"无线网络切换失败":"蓝牙切换失败",r);
            radioDelay.start();
        },60000,true);
    }
    void wifiState(bool available,bool on,QString status) {
        if (!available||!on) wifiDevice.clear();
        put("wifiAvailable",available); put("wifi",on); put("wifiStatus",status);
    }
    void readWifi() {
        const int gen=++wifiGeneration;
        all(system,nm,nmPath,nm,[this,gen](Reply r){
            if (gen!=wifiGeneration) return;
            auto m=map(r);
            if (!m.contains("WirelessEnabled") || !m.value("NetworkingEnabled",true).toBool()) {
                put("wiredStatus",QString());
                return wifiState(false,false,m.contains("WirelessEnabled")?"系统联网已停用":"网络服务不可用");
            }
            const bool hardware=m.value("WirelessHardwareEnabled",true).toBool();
            auto devices=decode<QList<QDBusObjectPath>>(m.value("Devices"));
            readAdapters(gen,devices,hardware,m.value("WirelessEnabled").toBool());
        });
    }
    struct Adapters {
        QString wirelessPath,ethernet;
        QVariantMap wireless;
        int rank=-1;
    };
    // Walk the list once, including Ethernet devices following a Wi-Fi device.
    // An activated link does not establish internet access.
    void readAdapters(int gen,QList<QDBusObjectPath> devices,bool hardware,bool enabled,
                      std::shared_ptr<Adapters> found=std::make_shared<Adapters>()) {
        if (devices.isEmpty()) {
            put("wiredStatus",found->ethernet);
            return showWifi(gen,found->wirelessPath,found->wireless,hardware,enabled);
        }
        const QString path=devices.takeFirst().path();
        all(system,nm,path,nm+".Device",[this,gen,devices,path,hardware,enabled,found](Reply r){
            if (gen!=wifiGeneration) return;
            const auto dev=map(r);
            const int type=dev.value("DeviceType").toInt();
            if (type==2 && found->wirelessPath.isEmpty()) {
                found->wirelessPath=path;
                found->wireless=dev;
            } else if (type==1) {
                const int s=dev.value("State").toInt();
                const bool managed=dev.value("Managed",true).toBool();
                const int rank=!managed?0:s==100?3:s>=40 && s<100?2:1;
                if (rank>found->rank) {
                    found->rank=rank;
                    QString name=dev.value("Interface").toString();
                    if (!QRegularExpression("^[A-Za-z0-9_.:-]{1,15}$").match(name).hasMatch()) name.clear();
                    found->ethernet=(name.isEmpty()?QString():name+"  ·  ")+
                        (rank==3?"链路已连接":rank==2?"正在连接":rank==0?"未受管理":
                         s==120?"连接失败":s==0?"状态未知":"未连接");
                }
            }
            readAdapters(gen,devices,hardware,enabled,found);
        });
    }
    void showWifi(int gen,QString path,const QVariantMap &dev,bool hardware,bool enabled) {
        if (path.isEmpty()) return wifiState(false,false,"未检测到无线网卡");
        if (!hardware) return wifiState(false,false,"硬件开关已关闭");
        if (!dev.value("Managed",true).toBool()) return wifiState(false,false,"网卡未受管理");
        if (!enabled) return wifiState(true,false,"已关闭");
        wifiDevice=path;
        const int s=dev.value("State").toInt();
        if (s!=100) return wifiState(true,true,s>=40 && s<100?"正在连接":"已开启 · 未连接");
        call(system,nm,path,properties,"Get",{nm+".Device.Wireless","ActiveAccessPoint"},[this,gen](Reply ap){
            if (gen!=wifiGeneration) return;
            QString apPath=first(ap).value<QDBusObjectPath>().path();
            if (apPath.size()<2) return wifiState(true,true,"已连接");
            call(system,nm,apPath,properties,"Get",{nm+".AccessPoint","Ssid"},[this,gen](Reply ssid){
                if (gen!=wifiGeneration) return;
                QString name=QString::fromUtf8(first(ssid).toByteArray()).simplified();
                wifiState(true,true,name.isEmpty()?QString("已连接"):name);
            });
        });
    }
    void readBluetooth() {
        int gen=++btGeneration;
        call(system,"org.bluez","/","org.freedesktop.DBus.ObjectManager","GetManagedObjects",{},[this,gen](Reply r){
            if (gen!=btGeneration) return;
            auto tree=decode<TandemDevices>(first(r));
            adapter.clear();
            bool powered=false;
            int connected=0;
            for (auto it=tree.constBegin();it!=tree.constEnd();++it) {
                auto a=it.value().value("org.bluez.Adapter1");
                if (a.contains("Powered") && adapter.isEmpty()) {
                    adapter=it.key().path(); powered=a["Powered"].toBool();
                }
                if (it.key().path().startsWith(adapter+"/") &&
                    it.value().value("org.bluez.Device1").value("Connected").toBool()) ++connected;
            }
            put("bluetoothAvailable",!adapter.isEmpty());
            put("bluetooth",powered);
            if(comparing && (!powered || adapter!=compareDevice.parent))abandonComparison();
            put("bluetoothStatus",!ok(r)?QString("蓝牙服务不可用"):adapter.isEmpty()?QString("未检测到适配器"):
                !powered?QString("已关闭"):connected?QString("已连接 %1 台").arg(connected):QString("已开启"));
        });
    }

    using Output=std::function<void(bool,QString)>;
    struct Sink {
        QString tool,id,name,serial,label;
        bool pipewire=false;
        bool dummy() const {
            return name=="auto_null" || name.startsWith("auto_null.") ||
                   name=="support.null-audio-sink" || label.compare("Dummy Output",Qt::CaseInsensitive)==0;
        }
        bool same(const Sink &other) const {
            return !id.isEmpty() && !other.dummy() && tool==other.tool && pipewire==other.pipewire &&
                   id==other.id && name==other.name && serial==other.serial;
        }
        bool reviewable() const {
            return pipewire && !id.isEmpty() && !dummy() &&
                   QRegularExpression("^[1-9][0-9]*$").match(serial).hasMatch();
        }
    } sink;
    int desiredVolume=-1,desiredMute=-1;
    bool audioBusy=false,routing=false;
    void toolCommand(QString executable,QStringList args,Output done,int timeout=2000) {
        auto p=new QProcess(this);
        auto env=QProcessEnvironment::systemEnvironment();
        env.insert("LC_ALL","C");
        env.insert("PULSE_NO_AUTOSPAWN","1");
        p->setProcessEnvironment(env);
        connect(p,&QProcess::errorOccurred,this,[p,done](QProcess::ProcessError e){
            if (e==QProcess::FailedToStart) { p->deleteLater(); done(false,{}); }
        });
        connect(p,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),this,
                [p,done](int code,QProcess::ExitStatus status){
            p->deleteLater();
            done(!code && status==QProcess::NormalExit,
                 QString::fromUtf8(p->readAllStandardOutput()).trimmed());
        });
        QTimer::singleShot(timeout,p,[p]{ if (p->state()!=QProcess::NotRunning) p->kill(); });
        p->start(executable,args);
    }
    // Only transient display labels and (generation, index) reach QML. D-Bus
    // object paths, addresses, EDID and raw SSID bytes stay in this process.
    struct Target {
        QString path,parent,label,detail,action,address,security;
        QString owner,connection; // Pin the service for disconnect and numeric pairing.
        bool paired=false;
        QByteArray identity;
        int strength=-1,value=-1,maximum=-1;
    };
    int discovery=0;
    QString scanningAdapter;
    QVector<Target> targets;
    void stopDiscovery() {
        if (scanningAdapter.isEmpty()) return;
        const auto path=scanningAdapter;
        scanningAdapter.clear();
        call(system,"org.bluez",path,"org.bluez.Adapter1","StopDiscovery",{},[](Reply){});
    }
    void showDevices(const QString &status) {
        QVariantList rows;
        for (const auto &t:targets)
            rows.append(QVariantMap{{"generation",discovery},{"index",rows.size()},{"name",t.label},
                                   {"info",t.detail},{"action",t.action},{"brightness",t.value}});
        put("deviceRows",rows);
        put("deviceStatus",status);
        put("deviceBusy",false);
    }
    static bool displayName(const QString &s) {
        static const QRegularExpression unsafe("[\\p{Cc}\\p{Cf}]");
        return !s.trimmed().isEmpty() && !s.contains(unsafe);
    }
    // RequestScan only queues a scan. Wait for the monotonic LastScan to
    // advance before enumerating access points, then revalidate before use.
    void scanNetworks(int gen) {
        const auto dev=wifiDevice;
        if (dev.isEmpty()||!wifi()) return showDevices("请先开启无线网络");
        const QString iface=nm+".Device.Wireless";
        all(system,nm,dev,iface,[this,gen,dev,iface](Reply r){
            if (gen!=discovery) return;
            const auto before=map(r).value("LastScan");
            if (!before.isValid()) return showDevices("网卡不支持扫描");
            call(system,nm,dev,iface,"RequestScan",{QVariantMap{}},[this,gen,dev,before](Reply result){
                if (gen!=discovery) return;
                if (!ok(result)) return showDevices("扫描失败 · "+error(result));
                readNetworks(gen,dev,before.toLongLong(),16);
            },15000,true);
        });
    }
    static Target network(const QString &path,const QString &dev,const QVariantMap &data) {
        Target t;
        t.path=path;t.parent=dev;t.identity=data.value("Ssid").toByteArray();
        t.label=QString::fromUtf8(t.identity);
        t.address=data.value("HwAddress").toString();
        if (t.identity.size()>32||t.label.toUtf8()!=t.identity||!displayName(t.label)||
            t.address.isEmpty()||!data.contains("Flags")||!data.contains("RsnFlags")||
            !data.contains("WpaFlags")) return {};
        const uint caps=data.value("RsnFlags").toUInt()|data.value("WpaFlags").toUInt();
        t.strength=qBound(0,data.value("Strength").toInt(),100);
        if (caps&0x400) t.security="sae";
        else if (caps&0x100) t.security="wpa-psk";
        else if (caps&0x800) t.security="owe";
        else if (caps||(data.value("Flags").toUInt()&1)) t.security="unsupported";
        t.detail=QString("%1% · ").arg(t.strength)+(t.security.isEmpty()?"开放网络":
                 t.security=="unsupported"?"需在系统中配置":t.security=="owe"?"增强开放网络":"加密网络");
        if (t.security!="unsupported") t.action="连接";
        return t;
    }
    void readNetworks(int gen,QString dev,qint64 last,int remaining) {
        if (gen!=discovery) return;
        resolveOwner(system,nm,[this,gen,dev,last,remaining](const QString &owner){
            if (gen!=discovery) return;
            if (owner.isEmpty()||wifiDevice!=dev) return showDevices("网卡状态已变化，请重新扫描");
            all(system,owner,dev,nm+".Device.Wireless",[this,gen,dev,last,remaining,owner](Reply r){
                if (gen!=discovery) return;
                if (!ok(r)||wifiDevice!=dev) return showDevices("网卡状态已变化，请重新扫描");
                auto m=map(r);
                if (m.value("LastScan").toLongLong()<=last) {
                    if (remaining<=0) return showDevices("等待扫描结果超时，请稍后重试");
                    QTimer::singleShot(750,this,[this,gen,dev,last,remaining]{readNetworks(gen,dev,last,remaining-1);});
                    return;
                }
                auto paths=decode<QList<QDBusObjectPath>>(m.value("AccessPoints")).mid(0,64);
                auto active=m.value("ActiveAccessPoint").value<QDBusObjectPath>().path();
                if (paths.isEmpty()) return showDevices("未发现可用网络");
                auto left=std::make_shared<int>(paths.size());
                for (auto p:paths) all(system,owner,p.path(),nm+".AccessPoint",[this,gen,dev,active,p,left,owner](Reply data){
                    if (gen!=discovery) return;
                    Target t=network(p.path(),dev,map(data));
                    if (!t.label.isEmpty()) {
                        if (p.path()==active) { t.detail="已连接";t.action.clear();t.strength=101; }
                        // Separate encrypted and open networks sharing a name.
                        auto match=std::find_if(targets.begin(),targets.end(),[&](const Target &other){
                            return other.identity==t.identity&&other.security==t.security;
                        });
                        if (match==targets.end()) targets.append(t);
                        else if (t.strength>match->strength) *match=t;
                    }
                    if (--*left) return;
                    std::sort(targets.begin(),targets.end(),[](const Target &a,const Target &b){return a.strength>b.strength;});
                    if (targets.isEmpty()) return showDevices("未发现可显示的网络");
                    if (targets.first().path!=active) return showDevices("仅本次连接。密码由系统认证窗口处理。");
                    all(system,owner,dev,nm+".Device",[this,gen,owner](Reply device){
                        if (gen!=discovery) return;
                        const auto d=map(device);
                        const QString current=d.value("ActiveConnection").value<QDBusObjectPath>().path();
                        if (!activeWireless(d) || current.size()<2 || !owner.startsWith(':'))
                            return wifiResult("无法核对当前连接，请重新扫描");
                        enableDisconnect(targets.first(),owner,current);
                        showDevices("断开当前连接不会关闭 Wi-Fi。");
                    });
                });
            });
        });
    }
    static bool activeWireless(const QVariantMap &d) {
        return d.value("DeviceType").toInt()==2 && d.value("Managed").toBool() && d.value("State").toInt()==100;
    }
    static void enableDisconnect(Target &t,const QString &owner,const QString &connection) {
        t.owner=owner;t.connection=connection;
        t.detail="已连接";t.action="断开";
    }
    void wifiResult(const QString &status) {
        ++discovery;
        targets.clear();
        readWifi();
        showDevices(status);
    }
    void disconnectNetwork(int gen,Target t) {
        checkWindowSession([this,gen,t](bool allowed){
            if (gen!=discovery) return;
            if (!allowed) return wifiResult("请在已解锁的本机登录会话中操作");
            // Recheck the radio's AP, AP identity and connection in parallel.
            // Only after all three agree, reread Device.ActiveConnection.
            auto left=std::make_shared<int>(3);
            auto checked=[this,gen,t,left,epoch=reviewEpoch](bool match){
                if (gen!=discovery) return;
                if (!match) return wifiResult("连接已变化，请重新扫描");
                if (--*left) return;
                all(system,t.owner,t.parent,nm+".Device",[this,gen,t,epoch](Reply r){
                    if (gen!=discovery) return;
                    const auto d=map(r);
                    if (epoch!=reviewEpoch || !windowSessionActive()) return releaseDevices();
                    if (!wifi() || wifiDevice!=t.parent || !activeWireless(d) ||
                        d.value("ActiveConnection").value<QDBusObjectPath>().path()!=t.connection)
                        return wifiResult("连接已变化，请重新扫描");
                    // Never use Device.Disconnect: it could drop another connection.
                    put("deviceStatus","正在断开…");
                    call(system,t.owner,nmPath,nm,"DeactivateConnection",
                         {QVariant::fromValue(QDBusObjectPath(t.connection))},[this,gen,t](Reply result){
                        if (gen!=discovery) return;
                        if (!ok(result)) return wifiResult("断开失败 · "+error(result));
                        confirmDisconnected(gen,t,12);
                    },10000);
                });
            };
            all(system,t.owner,t.parent,nm+".Device.Wireless",[checked,t](Reply r){
                checked(map(r).value("ActiveAccessPoint").value<QDBusObjectPath>().path()==t.path);
            });
            all(system,t.owner,t.path,nm+".AccessPoint",[checked,t](Reply r){
                const auto now=network(t.path,t.parent,map(r));
                checked(now.identity==t.identity && now.address==t.address && now.security==t.security);
            });
            all(system,t.owner,t.connection,nm+".Connection.Active",[checked,t](Reply r){
                const auto c=map(r);
                const auto devs=decode<QList<QDBusObjectPath>>(c.value("Devices"));
                checked(c.value("Type")=="802-11-wireless" && c.value("State").toInt()==2 &&
                        c.value("SpecificObject").value<QDBusObjectPath>().path()==t.path &&
                        devs.size()==1 && devs.first().path()==t.parent);
            });
        });
    }
    void confirmDisconnected(int gen,Target t,int remaining) {
        if (gen!=discovery) return;
        all(system,t.owner,t.parent,nm+".Device",[this,gen,t,remaining](Reply r){
            if (gen!=discovery) return;
            const auto d=map(r);
            const QString active=d.value("ActiveConnection").value<QDBusObjectPath>().path();
            if (wifiDevice!=t.parent || d.value("DeviceType").toInt()!=2 ||
                (active!=t.connection && active!="/")) return wifiResult("连接已变化，请重新扫描");
            if (active=="/" && d.value("State").toInt()==30) return wifiResult("已断开 "+t.label);
            if (!remaining) return wifiResult("系统尚未确认断开，请重新扫描");
            QTimer::singleShot(250,this,[this,gen,t,remaining]{confirmDisconnected(gen,t,remaining-1);});
        });
    }
    std::function<bool()> wifiPrompt;
    static bool requiresPassword(const Target &t) {
        return t.security=="wpa-psk" || t.security=="sae";
    }
    void connectNetwork(int gen,Target t) {
        resolveOwner(system,nm,[this,gen,t](const QString &owner){
            if (gen!=discovery) return;
            if (owner.isEmpty()) return showDevices("网络已变化，请重新扫描");
            all(system,owner,t.path,nm+".AccessPoint",[this,gen,t,owner](Reply r){
                if (gen!=discovery) return;
                auto now=network(t.path,t.parent,map(r));
                if (!wifi()||wifiDevice!=t.parent||now.identity!=t.identity||now.address!=t.address||now.security!=t.security)
                    return showDevices("网络已变化，请重新扫描");
                // NetworkManager treats profiles without permissions as system-wide,
                // even when they live only for the duration of this connection.
                const auto *account=getpwuid(getuid());
                const auto name=account ? QString::fromLocal8Bit(account->pw_name) : QString();
                if (name.isEmpty() || name.contains(':') || name.contains(QChar::ReplacementCharacter))
                    return showDevices("无法确认当前用户，请重新登录");
                TandemInterfaces profile;
                profile["connection"]={{"type","802-11-wireless"},{"autoconnect",false},
                                       {"permissions",QStringList{QStringLiteral("user:%1:").arg(name)}}};
                profile["802-11-wireless"]={{"ssid",t.identity}};
                if (!t.security.isEmpty()) {
                    auto &sec=profile["802-11-wireless-security"];
                    sec["key-mgmt"]=t.security;
                    if (t.security!="owe") sec["psk-flags"]=uint(2); // NM_SETTING_SECRET_FLAG_NOT_SAVED
                }
                if (requiresPassword(t) && wifiPrompt) {
                    if (!wifiPrompt()) return showDevices("系统无线密码窗口不可用，请检查登录版配置");
                    put("deviceStatus","请在系统窗口输入无线密码，按 Esc 可取消");
                } else put("deviceStatus","等待系统确认连接…");
                call(system,owner,nmPath,nm,"AddAndActivateConnection2",
                    {QVariant::fromValue(profile),QVariant::fromValue(QDBusObjectPath(t.parent)),
                     QVariant::fromValue(QDBusObjectPath(t.path)),QVariantMap{{"persist","volatile"}}},
                    [this,gen,t,owner](Reply result){
                        if (gen!=discovery) return;
                        const auto active=result.arguments().value(1).value<QDBusObjectPath>().path();
                        if (!ok(result)||active.size()<2) return showDevices("连接请求失败 · "+error(result));
                        auto target=t;
                        target.owner=owner;
                        checkNetwork(gen,target,active,90);
                    },90000,true);
            });
        });
    }
    void checkNetwork(int gen,Target t,const QString &active,int retries) {
        if (gen!=discovery) return;
        all(system,t.owner,active,nm+".Connection.Active",[this,gen,t,active,retries](Reply r){
            if (gen!=discovery) return;
            const auto data=map(r);
            const int status=data.value("State").toInt();
            if (!ok(r)||status>=3) return showDevices("未连接，请检查系统密码代理与无线信号");
            if (status==2) {
                readWifi();targets.clear();
                if (data.value("SpecificObject").value<QDBusObjectPath>().path()!=t.path)
                    return showDevices("网络状态已变化，请刷新");
                ++discovery; // The old Connect button must never become a Disconnect action.
                targets.append(t);
                enableDisconnect(targets.first(),t.owner,active);
                return showDevices("已连接 "+t.label);
            }
            if (retries<=0) return showDevices("系统尚未确认连接，请检查无线网络状态");
            QTimer::singleShot(1000,this,[this,gen,t,active,retries]{checkNetwork(gen,t,active,retries-1);});
        });
    }

    // Use the default system agent outside the dedicated login VM.
    // Acquire and release just this client's discovery request.
    void scanBluetooth(int gen) {
        const QString dev=adapter;
        if (dev.isEmpty()||!bluetooth()) return showDevices("请先开启蓝牙");
        call(system,"org.bluez",dev,"org.bluez.Adapter1","StartDiscovery",{},[this,dev,gen](Reply r){
            if (gen!=discovery) {
                if (ok(r)) call(system,"org.bluez",dev,"org.bluez.Adapter1","StopDiscovery",{},[](Reply){});
                return;
            }
            if (!ok(r)) return showDevices("扫描蓝牙失败 · "+error(r));
            scanningAdapter=dev;
#ifdef TANDEM_SYSTEM_TEST
            const int delay=40;
#else
            const int delay=6500;
#endif
            QTimer::singleShot(delay,this,[this,dev,gen]{
                if (gen!=discovery) return;
                resolveOwner(system,"org.bluez",[this,dev,gen](const QString &owner){
                    if (gen!=discovery) return;
                    if (owner.isEmpty()||dev!=adapter||!bluetooth()) {
                        stopDiscovery();
                        return showDevices("蓝牙服务不可用");
                    }
                    call(system,owner,"/","org.freedesktop.DBus.ObjectManager","GetManagedObjects",{},[this,dev,gen,owner](Reply reply){
                        if (gen!=discovery) return;
                        stopDiscovery();
                        if (!ok(reply)||dev!=adapter||!bluetooth()) return showDevices("蓝牙服务不可用");
                        const auto tree=decode<TandemDevices>(first(reply));
                        for (auto it=tree.cbegin();it!=tree.cend();++it) {
                            const auto props=it.value().value("org.bluez.Device1");
                            Target t;
                            t.parent=dev;t.path=it.key().path();
                            t.label=props.value("Alias",props.value("Name")).toString();
                            t.address=props.value("Address").toString();
                            if (!t.path.startsWith(dev+"/")||t.address.isEmpty()||!displayName(t.label)||
                                props.value("Blocked").toBool()) continue;
                            const bool paired=props.value("Paired").toBool(),live=props.value("Connected").toBool();
                            if (!paired&&!live&&!props.contains("RSSI")) continue;
                            t.owner=owner;
                            t.paired=paired;
                            if (live) {
                                if (t.owner.startsWith(':') && sameBluetoothDevice(t,props)) t.action="断开";
                            } else t.action=paired?"连接":"配对";
                            t.detail=t.address.right(5)+(live?" · 已连接":paired?" · 已配对":" · 附近设备");
                            targets.append(t);
                        }
                        showDevices(targets.isEmpty()?"没有找到设备，请先使设备进入配对模式":
                            std::any_of(targets.cbegin(),targets.cend(),[](const Target &t){return t.action=="断开";})
                            ?"断开设备会停止它的所有蓝牙连接，保留配对。":"配对时请在系统窗口中确认。");
                    });
                });
            });
        },10000,true);
    }
    static bool sameBluetoothDevice(const Target &t,const QVariantMap &data) {
        return data.value("Adapter").value<QDBusObjectPath>().path()==t.parent &&
               data.value("Address")==t.address && data.value("Alias",data.value("Name")).toString()==t.label &&
               data.value("Paired").typeId()==QMetaType::Bool && data.value("Paired").toBool()==t.paired &&
               data.value("Connected").typeId()==QMetaType::Bool && !data.value("Blocked").toBool();
    }
    void bluetoothResult(const QString &message) {
        ++discovery;
        targets.clear();
        readBluetooth();
        showDevices(message);
    }
    void disconnectBluetooth(int gen,Target t) {
        checkWindowSession([this,gen,t](bool allowed){
            if (gen!=discovery) return;
            if (!allowed) return bluetoothResult("请在已解锁的本机登录会话中操作");
            all(system,t.owner,t.path,"org.bluez.Device1",[this,gen,t,epoch=reviewEpoch](Reply r){
                if (gen!=discovery) return;
                if (epoch!=reviewEpoch || !windowSessionActive()) return releaseDevices();
                const auto data=map(r);
                if (!bluetooth() || adapter!=t.parent || !sameBluetoothDevice(t,data) ||
                    !data.value("Connected").toBool()) return bluetoothResult("连接已变化，请重新扫描");
                put("deviceStatus","正在断开…");
                call(system,t.owner,t.path,"org.bluez.Device1","Disconnect",{},[this,gen,t](Reply action){
                    if (gen!=discovery) return;
                    if (!ok(action)) return bluetoothResult("断开失败 · "+error(action));
                    confirmBluetoothDisconnected(gen,t,12);
                },10000);
            });
        });
    }
    void confirmBluetoothDisconnected(int gen,Target t,int remaining) {
        if (gen!=discovery) return;
        all(system,t.owner,t.path,"org.bluez.Device1",[this,gen,t,remaining](Reply r){
            if (gen!=discovery) return;
            const auto data=map(r);
            if (!bluetooth() || adapter!=t.parent || !sameBluetoothDevice(t,data))
                return bluetoothResult("设备状态已变化，请重新扫描");
            if (!data.value("Connected").toBool()) return bluetoothResult("已断开 "+t.label);
            if (!remaining) return bluetoothResult("系统尚未确认断开，请重新扫描");
            QTimer::singleShot(250,this,[this,gen,t,remaining]{confirmBluetoothDisconnected(gen,t,remaining-1);});
        });
    }
    // Only the login VM supplies a pairing dialog. Other desktops retain
    // their own system agent. The unique BlueZ owner is pinned at discovery.
    BluezPrompt pairAgent;
    std::function<bool()> pairingForeground;
    QVariantMap pairing;
    quint64 pairingSerial=0;
    bool pairingCheck=false,comparing=false;
    void clearNumber(){
        pairingCheck=false;
        if(pairing.isEmpty())return;
        pairing.clear();
        emit pairingRequestChanged();
    }
    void finishComparison(bool cancel){
        comparing=false;
        pairAgent.close(system,cancel);
        compareDevice=Target{};
        clearNumber();
    }
    void abandonComparison(){
        if(!comparing)return;
        finishComparison(true);
        bluetoothResult("已取消配对，请重新扫描");
    }
    bool canCompare() const {
        return comparing && windowSessionActive() && devicePage()=="bluetooth" &&
               bluetooth() && pairingForeground && pairingForeground();
    }
    Target compareDevice;
    void replyToNumber(const QString &id,bool accept){
        if(!comparing || !pairAgent.waiting() || id.isEmpty() || pairing.value("id")!=id)return;
        if(!accept || !canCompare())return abandonComparison();
        if(pairingCheck)return;
        pairingCheck=true;
        const auto t=compareDevice;
        const auto gen=discovery;
        checkWindowSession([this,gen,t,id](bool allowed){
            if(gen!=discovery || pairing.value("id")!=id)return;
            if(!allowed || !canCompare())return abandonComparison();
            all(system,t.owner,t.path,"org.bluez.Device1",[this,gen,t,id,epoch=reviewEpoch](Reply r){
                if(gen!=discovery || pairing.value("id")!=id)return;
                if(!canCompare() || epoch!=reviewEpoch || t.parent!=adapter ||
                   !sameBluetoothDevice(t,map(r)) || !pairAgent.confirm(system))
                    return abandonComparison();
                clearNumber();
                put("deviceStatus","正在等待设备完成配对…");
            });
        });
    }
    void compareNumbers(int gen,const Target &t){
        comparing=true;
        compareDevice=t;
        if(!canCompare() || !t.owner.startsWith(':'))return abandonComparison();
        checkWindowSession([this,gen,t](bool allowed){
            if(gen!=discovery)return;
            if(!allowed || !canCompare())return abandonComparison();
            const auto id=QString::number(++pairingSerial);
            const auto path="/org/tandem/Pairing/p"+id;
            const auto show=[this,gen,t,id](uint number){
                if(gen!=discovery || !canCompare() || adapter!=t.parent)return abandonComparison();
                pairing={{"id",id},{"label",t.label.left(80)},{"address",t.address.right(5)},
                         {"number",QString::number(number).rightJustified(6,'0')}};
                emit pairingRequestChanged();
#ifdef TANDEM_SYSTEM_TEST
                const int timeout=1300;
#else
                const int timeout=25000;
#endif
                QTimer::singleShot(timeout,this,[this,gen,id]{
                    if(gen==discovery && pairing.value("id")==id)abandonComparison();
                });
            };
            if(!pairAgent.open(system,t.owner,t.path,path,show,[this]{abandonComparison();})){
                finishComparison(false);
                return bluetoothResult("无法打开配对确认窗口，请重新扫描");
            }
            call(system,t.owner,"/org/bluez","org.bluez.AgentManager1","RegisterAgent",
                 {QVariant::fromValue(QDBusObjectPath(path)),"DisplayYesNo"},[this,gen,t](Reply r){
                if(gen!=discovery)return;
                if(!ok(r)){
                    finishComparison(false);
                    return bluetoothResult("无法注册配对确认窗口 · "+error(r));
                }
                all(system,t.owner,t.path,"org.bluez.Device1",[this,gen,t](Reply read){
                    if(gen!=discovery)return;
                    const auto data=map(read);
                    if(!canCompare() || adapter!=t.parent || !sameBluetoothDevice(t,data) ||
                       data.value("Connected").toBool())return abandonComparison();
                    put("deviceStatus","正在配对，请核对两台设备上的数字…");
                    pairAgent.start();
                    call(system,t.owner,t.path,"org.bluez.Device1","Pair",{},[this,gen,t](Reply result){
                        if(gen!=discovery)return;
                        const bool done=ok(result) && !pairAgent.waiting();
                        // The operation has already returned. InProgress can
                        // refer to a different client's existing Pair request.
                        finishComparison(false);
                        if(!done)return bluetoothResult("配对未完成，请检查设备是否支持数字比对");
                        all(system,t.owner,t.path,"org.bluez.Device1",[this,gen,t](Reply status){
                            if(gen!=discovery)return;
                            auto expected=t;expected.paired=true;
                            bluetoothResult(bluetooth() && t.parent==adapter && sameBluetoothDevice(expected,map(status))
                                ? "已配对 "+t.label : "设备尚未确认，请重新扫描");
                        });
                    },95000);
                });
            });
        });
    }
    void pairDevice(int gen,Target t) {
        const bool pair=t.action=="配对";
        if(pair && pairingForeground)return compareNumbers(gen,t);
        const QString iface="org.bluez.Device1";
        all(system,"org.bluez",t.path,iface,[this,gen,t,pair,iface](Reply r){
            if (gen!=discovery) return;
            const auto props=map(r);
            if (!bluetooth()||adapter!=t.parent||props.value("Address")!=t.address||
                props.value("Blocked").toBool()||props.value("Connected").toBool()||props.value("Paired").toBool()==pair)
                return showDevices("蓝牙设备已变化，请重新扫描");
            put("deviceStatus",pair?"正在配对，请检查系统确认窗口…":"正在连接…");
            call(system,"org.bluez",t.path,iface,pair?"Pair":"Connect",{},[this,gen,t,pair,iface](Reply action){
                if (gen!=discovery) return;
                if (!ok(action)) return showDevices("蓝牙操作失败，请检查配对代理 · "+error(action));
                all(system,"org.bluez",t.path,iface,[this,gen,t,pair](Reply read){
                    if (gen!=discovery) return;
                    auto data=map(read);
                    if (data.value("Address")!=t.address||!data.value(pair?"Paired":"Connected").toBool())
                        return showDevices("设备尚未确认，请重新扫描");
                    targets.clear();readBluetooth();
                    showDevices((pair?"已配对 ":"已连接 ")+t.label);
                });
            },95000,true);
        });
    }

    // Never scan I2C buses blindly. A command must come from a connected
    // external DRM connector, with the same bus and EDID as the user saw.
    static Target display(const QString &connector) {
        static const QRegularExpression valid("^card[0-9]+-(HDMI-A|DP|DVI-D|DVI-I)-[0-9]+(-[0-9]+)*$");
        static const QRegularExpression i2c("^i2c-([0-9]{1,5})$");
        if (!valid.match(connector).hasMatch()) return {};
        const auto dir=rootPath("/sys/class/drm/")+connector;
        if (readFile(dir+"/status")!="connected") return {};
        const auto bus=i2c.match(QFileInfo(QFileInfo(dir+"/ddc").canonicalFilePath()).fileName());
        QFile edid(dir+"/edid");
        if (!bus.hasMatch()||!edid.open(QIODevice::ReadOnly)) return {};
        Target t;
        t.identity=edid.read(128);
        if (t.identity.size()!=128||!t.identity.startsWith(QByteArray::fromHex("00ffffffffffff00"))) return {};
        t.path=connector;t.address=bus.captured(1);t.label=connector.section('-',1);
        t.detail="无法读取亮度，请检查 DDC/CI 与设备权限";
        return t;
    }
    void scanDisplays(int gen) {
        if (program("ddcutil").isEmpty()) return showDevices("外接屏亮度需要 ddcutil");
        QDir drm(rootPath("/sys/class/drm"));
        for (const auto &name:drm.entryList({"card*-*"},QDir::Dirs)) {
            auto t=display(name);
            if (!t.path.isEmpty()) targets.append(t);
        }
        if (targets.isEmpty()) return showDevices("未发现可用的外接显示器");
        readDisplay(gen,0);
    }
    void readDisplay(int gen,int index) {
        const auto t=targets.at(index);
        toolCommand(program("ddcutil"),{"--bus",t.address,"getvcp","10","--terse"},[this,gen,t,index](bool ok,QString out){
            if (gen!=discovery) return;
            static const QRegularExpression reply(R"(^VCP\s+10\s+C\s+(\d+)\s+(\d+)$)");
            const auto m=reply.match(out);
            const auto now=display(t.path);
            const int value=m.captured(1).toInt(),maximum=m.captured(2).toInt();
            if (ok&&now.identity==t.identity&&now.address==t.address&&maximum>0&&maximum<=65535&&value<=maximum) {
                auto &screen=targets[index];
                screen.maximum=maximum;screen.value=qRound(value*100./maximum);screen.action="应用";
                screen.detail=QString("亮度 %1%").arg(screen.value);
            }
            if (index+1<targets.size()) readDisplay(gen,index+1);
            else showDevices("只调整外接屏亮度，确认后写入并重新读取。");
        },6000);
    }
    void setDisplay(int gen,Target t,int level) {
        const auto now=display(t.path);
        if (now.identity!=t.identity||now.address!=t.address||t.maximum<=0||level<1||level>100)
            return showDevices("显示器已变化或亮度无效，请重新检测");
        const int value=qMax(1,qRound(level*t.maximum/100.));
        toolCommand(program("ddcutil"),{"--bus",t.address,"setvcp","10",QString::number(value)},[this,gen](bool ok,QString){
            if (gen!=discovery) return;
            if (!ok) return showDevices("写入失败，请检查屏幕菜单中的 DDC/CI 设置与设备权限");
            targets.clear();scanDisplays(gen);
        },6000);
    }

    // Both PulseAudio and pipewire-pulse expose stable sink names via pactl.
    // Only enumerate on demand. The six-second volume poll stays inexpensive.
    using OutputList=std::function<void(bool,QVector<Target>)>;
    void listOutputs(OutputList done) {
        const auto tool=program("pactl");
        if (tool.isEmpty()) return done(false,{});
        toolCommand(tool,{"-f","json","list","sinks"},[this,done](bool ok,QString text){
            const auto doc=QJsonDocument::fromJson(text.toUtf8());
            if (!ok || !doc.isArray()) return done(false,{});
            QVector<Target> rows;
            for (const auto &value:doc.array()) {
                const auto row=value.toObject();
                const int index=row.value("index").toInt(-1);
                Sink out;
                out.name=row.value("name").toString();
                out.label=row.value("description").toString().simplified();
                static const QRegularExpression valid("^[A-Za-z_][A-Za-z0-9_.-]{0,254}$");
                if (index<0 || !valid.match(out.name).hasMatch() || out.dummy()) continue;
                Target t;
                t.path=out.name;
                t.label=displayName(out.label)?out.label.left(100):out.name.left(100);
                t.address=QString::number(index);
                t.identity=row.value("properties").toObject().value("object.serial").toVariant().toByteArray();
                rows.append(t);
            }
            defaultSink(false,[done,rows](Sink current) mutable {
                for (auto &t:rows) {
                    t.parent=current.name;
                    if (current.name==t.path) t.detail="当前输出";
                    else { t.detail="可用";t.action="使用"; }
                }
                done(!current.name.isEmpty() || rows.isEmpty(),rows);
            });
        });
    }
    void scanOutputs(int gen,QString expected={}) {
        listOutputs([this,gen,expected](bool ok,QVector<Target> rows){
            if (gen!=discovery) return;
            targets.clear();
            if (!ok) return showDevices("无法读取输出列表，请检查音频服务与 pactl");
            if (rows.isEmpty()) return showDevices("未检测到输出设备");
            targets=rows;
            if (!expected.isEmpty()) {
                for (const auto &t:targets)
                    if (t.path==expected && t.parent==expected) return showDevices("已切换默认输出");
                return showDevices("未能确认新的默认输出，请刷新");
            }
            showDevices("新播放的声音会使用默认输出。");
        });
    }
    void selectOutput(int gen,Target target,int retries=24) {
        if (gen!=discovery) return;
        if (blockPointerPress()) return releaseDevices();
        if (audioBusy || routing) {
            if (!retries) return showDevices("音频服务繁忙，请重试");
            QTimer::singleShot(75,this,[this,gen,target,retries]{selectOutput(gen,target,retries-1);});
            return;
        }
        emit manualAudioChange();
        volumeDelay.stop();
        desiredVolume=desiredMute=-1;
        routing=true;
        listOutputs([this,gen,target](bool ok,QVector<Target> rows){
            if (gen!=discovery || blockPointerPress()) {
                routing=false;
                if (gen==discovery) releaseDevices();
                return;
            }
            const auto current=std::find_if(rows.cbegin(),rows.cend(),[&target](const Target &t){
                return t.path==target.path && t.address==target.address && t.identity==target.identity &&
                       t.parent==target.parent && t.label==target.label && !t.action.isEmpty();
            });
            targets.clear();
            if (!ok || current==rows.cend()) {
                routing=false;
                readAudio();
                return showDevices("音频输出已变化，请刷新后重新选择");
            }
            toolCommand(program("pactl"),{"set-default-sink",target.path},[this,gen,target](bool success,QString){
                routing=false;
                readAudio();
                if (gen!=discovery) return;
                if (!success) return showDevices("切换失败，请检查输出设备后刷新");
                scanOutputs(++discovery,target.path);
            });
        });
    }
    // Resolve the default once and use the concrete node for all reads.
    // A null sink also answers get-volume, even without an output device.
    void defaultSink(bool wp,std::function<void(Sink)> done) {
        const auto tool=program(wp?"wpctl":"pactl");
        if (tool.isEmpty()) return done({});
        const QStringList args=wp?QStringList{"inspect","@DEFAULT_AUDIO_SINK@"}:QStringList{"get-default-sink"};
        toolCommand(tool,args,[wp,tool,done](bool success,QString text){
            if (!success) return done({});
            Sink output;
            output.tool=tool;
            output.pipewire=wp;
            if (wp) {
                const auto match=QRegularExpression(R"(^id\s+(\d+),\s+type\s+PipeWire:Interface:Node\b)").match(text);
                if (!match.hasMatch()) return done({});
                output.id=match.captured(1);
                QVariantMap props;
                const QRegularExpression entry("^\\s*\\*?\\s*([\\w.-]+)\\s*=\\s*\"([^\"]*)\"\\s*$");
                for (const auto &line:text.split('\n')) {
                    const auto field=entry.match(line);
                    if (field.hasMatch()) props.insert(field.captured(1),field.captured(2));
                }
                if (props.value("media.class")!="Audio/Sink") return done({});
                output.name=props.value("node.name").toString();
                output.label=props.value("node.description").toString().simplified().left(100);
                output.serial=props.value("object.serial").toString();
            } else {
                if (!QRegularExpression("^[A-Za-z0-9_][A-Za-z0-9_.-]*$").match(text).hasMatch()) return done({});
                output.id=output.name=text;
            }
            if (output.name.isEmpty()) return done({});
            if (output.label.isEmpty()) output.label=output.name.left(100);
            done(output);
        });
    }
    void audioState(Sink output,int level,bool mute) {
        audioBusy=false;
        if (output.id.isEmpty() || output.dummy()) {
            level=-1;mute=false;
            put("volumeStatus",output.dummy()?"未检测到输出设备":"音频输出不可用");
            output={};
        } else put("volumeStatus",mute?QString("静音"):QString::number(level)+"%");
        if ((desiredMute>=0 || desiredVolume>=0) && !sink.same(output)) {
            desiredMute=desiredVolume=-1;
            fail("音频输出已变化，请重新调节");
        }
        const bool outputChanged=sink.name!=output.name || sink.serial!=output.serial;
        sink=output;
        put("outputName",sink.label);
        put("volumeAvailable",!sink.id.isEmpty());
        put("volumeReviewAvailable",sink.reviewable() && level>=0 && level<=100);
        put("volume",level); put("muted",mute);
        if (outputChanged && devicePage()=="audio" && !deviceBusy() && !blockPointerPress()) {
            targets.clear();
            put("deviceRows",QVariantList{});
            put("deviceBusy",true);
            scanOutputs(++discovery);
        }
        if (!volumeDelay.isActive()) writeVolume();
    }
    void readNodeVolume(const Sink &output,std::function<void(int,bool)> done) {
        toolCommand(output.tool,{"get-volume",output.id},[done](bool success,QString text){
            const auto m=QRegularExpression(R"(^Volume:\s*(\d+(?:\.\d+)?)\s*(\[MUTED\])?$)").match(text);
            bool valid=false;
            const double level=m.captured(1).toDouble(&valid);
            if (!success || !valid || level>100) return done(-1,false);
            done(qRound(level*100),!m.captured(2).isEmpty());
        });
    }
    void readAudio() {
        if (audioBusy || routing) return;
        audioBusy=true;
        defaultSink(true,[this](Sink output){
            if (output.id.isEmpty()) return readPulse();
            if (output.dummy()) return audioState(output,-1,false);
            readNodeVolume(output,[this,output](int level,bool mute){
                if (level<0) return readPulse();
                audioState(output,level,mute);
            });
        });
    }
    void readPulse() {
        defaultSink(false,[this](Sink output){
            if (output.id.isEmpty() || output.dummy()) return audioState(output,-1,false);
            toolCommand(output.tool,{"get-sink-volume",output.id},[this,output](bool success,QString text){
                auto m=QRegularExpression(R"((\d{1,4})%)").match(text);
                if (!success || !m.hasMatch()) return audioState({},-1,false);
                int level=m.captured(1).toInt();
                toolCommand(output.tool,{"get-sink-mute",output.id},[this,output,level](bool success,QString text){
                    if (!success || (text!="Mute: yes" && text!="Mute: no"))
                        return audioState({},-1,false);
                    audioState(output,level,text.endsWith("yes"));
                });
            });
        });
    }
    // Both the slider and the assistant share one writer. Completion belongs
    // to the device service even if the originating view has been closed.
    void setNodeLevel(const Sink &output,bool mute,const QString &arg,std::function<void(bool)> done) {
        audioBusy=true;
        const QString verb=output.pipewire?(mute?"set-mute":"set-volume"):(mute?"set-sink-mute":"set-sink-volume");
        toolCommand(output.tool,{verb,output.id,arg},[this,done](bool success,QString){
            audioBusy=false;
            // audioState will flush any newer slider request after readback.
            readAudio();
            done(success);
        });
    }
    void writeVolume() {
        if (audioBusy) return;
        if (desiredMute<0 && desiredVolume<0) return;
        audioBusy=true;
        defaultSink(sink.pipewire,[this](Sink output){
            // A hotplug or external default change invalidates the old slider.
            if (!sink.same(output)) {
                desiredVolume=desiredMute=-1;
                audioBusy=false;
                fail("音频输出已变化，请重新调节");
                return readAudio();
            }
            const bool mute=desiredMute>=0;
            QString arg=mute?QString::number(desiredMute):QString::number(desiredVolume)+"%";
            if (mute) desiredMute=-1; else desiredVolume=-1;
            setNodeLevel(output,mute,arg,[this](bool success){
                if (!success) fail("音量设置失败，请检查输出设备与权限");
            });
        });
    }
    int batteryGeneration=0;
    void readBattery() {
        // The display device aggregates power packs. It excludes peripheral
        // batteries, e.g. the keyboard. No charger or power policy is changed.
        const int gen=++batteryGeneration;
        call(system,upower,powerPath+"/devices/DisplayDevice",properties,"GetAll",{upower+".Device"},
             [this,gen](Reply reply){
            if (gen!=batteryGeneration) return;
            const auto data=map(reply);
            const auto level=data.value("Percentage");
            const int kind=data.value("Type").toInt();
            if (data.value("IsPresent").toBool() && (kind==2 || kind==3) &&
                level.typeId()==QMetaType::Double && level.toDouble()>=0 && level.toDouble()<=100) {
                const int percent=qRound(level.toDouble());
                const int mode=data.value("State").toInt();
                put("batteryAvailable",true);put("batteryPercent",percent);put("charging",mode==1);
                put("batteryStatus",(kind==3?QString("UPS · "):QString())+
                    (mode==1?QString("充电中 · "):mode==4?QString("已充满 · "):QString())+
                    QString::number(percent)+"%");
                return;
            }
            if (!ok(reply)) return readBatteryFiles({});
            call(system,upower,powerPath,properties,"GetAll",{upower},[this,gen](Reply root){
                if (gen==batteryGeneration) readBatteryFiles(map(root).value("OnBattery"));
            });
        },2400,false,true);
    }
    void readBatteryFiles(QVariant onBattery) {
        QDir supplies(rootPath("/sys/class/power_supply"));
        int count=0,sum=0;
        bool mains=false,full=true;
        for (const auto &name : supplies.entryList(QDir::Dirs|QDir::NoDotAndDotDot)) {
            QString base=supplies.filePath(name)+"/";
            if (readFile(base+"type")!="Battery" || readFile(base+"scope")=="Device" ||
                number(base+"present")==0) continue;
            int percent=number(base+"capacity");
            if (percent<0) for (QString type : {"energy","charge"}) {
                int now=number(base+type+"_now"),max=number(base+type+"_full");
                if (max>0 && now>=0) { percent=qRound(now*100./max); break; }
            }
            if (percent<0 || percent>100) continue;
            const auto status=readFile(base+"status");
            mains |= status=="Charging";
            full &= status=="Full";
            ++count; sum+=percent;
        }
        int percent=count?qRound(double(sum)/count):-1;
        put("batteryAvailable",count>0); put("batteryPercent",percent); put("charging",mains);
        const QString supply=onBattery.typeId()!=QMetaType::Bool?"未检测到电池":
            onBattery.toBool()?"电池供电":"未使用电池供电";
        put("batteryStatus",!count?supply:
            (mains?QString("充电中 · "):full?QString("已充满 · "):QString())+QString::number(percent)+"%");
    }
    QString backlight;
    int desiredLight=-1,maxLight=0;
    bool lightBusy=false,lightWritable=false;
    void readLight() {
        if (lightBusy) return;
        QDir devices(rootPath("/sys/class/backlight"));
        backlight.clear();
        int percent=-1,priority=-1;
        for (const auto &dev : devices.entryList(QDir::Dirs|QDir::NoDotAndDotDot)) {
            auto dir=devices.filePath(dev)+"/";
            int upper=number(dir+"max_brightness"),level=number(dir+"brightness");
            if (upper<=0 || level<0 || level>upper) continue;
            QString type=readFile(dir+"type");
            int rank=type=="firmware"?3:type=="platform"?2:1;
            if (rank<=priority) continue;
            priority=rank;
            backlight=dev; maxLight=upper;
            lightWritable=QFileInfo(dir+"brightness").isWritable();
            percent=qRound(100.*level/upper);
        }
        bool available=!backlight.isEmpty() && (lightWritable || activeSession);
        put("brightnessAvailable",available);
        put("brightness",percent);
        put("brightnessStatus",percent<0?QString("未检测到屏幕背光"):
            QString::number(percent)+(available?"%":"% · 只读"));
    }
    void writeLight() {
        if (lightBusy || desiredLight<0) return;
        auto raw=uint(qMax(1,qRound(desiredLight*0.01*maxLight)));
        desiredLight=-1;
        if (!brightnessAvailable()) return fail(brightnessStatus());
        if (lightWritable) {
            QFile f(rootPath("/sys/class/backlight/")+backlight+"/brightness");
            QByteArray bytes=QByteArray::number(raw)+"\n";
            if (f.open(QIODevice::WriteOnly) && f.write(bytes)==bytes.size() && f.flush()) {
                f.close(); readLight(); return;
            }
        }
        if (!activeSession) return fail("背光调节需要权限");
        lightBusy=true;
        call(system,login,sessionPath,loginSession,"SetBrightness",{"backlight",backlight,raw},
             [this](Reply r){
            lightBusy=false;
            if (!ok(r)) fail("背光调节失败",r);
            readLight(); writeLight();
        });
    }

    QString player,identityOf;
    int mediaGeneration=0;
    static QString coverArt(QString uri) {
        QUrl file(uri);
        if (!file.isLocalFile() || !file.host().isEmpty()) return {};
        auto cache=QFileInfo(QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation)).canonicalFilePath();
        if (cache.isEmpty()) return {};
        auto requested=QDir::cleanPath(file.toLocalFile());
        if (!requested.startsWith(cache+"/")) return {};
        auto path=QFileInfo(requested).canonicalFilePath();
        if (!path.startsWith(cache+"/")) return {};
        QFileInfo info(path);
        if (!info.isFile() || info.size()>8*1024*1024 || !info.isReadable()) return {};
        if (!QStringList{"jpeg","jpg","png","webp"}.contains(info.suffix().toLower())) return {};
        return QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded);
    }
    void mediaState(QString name,QVariantMap data) {
        player=name;
        if (identityOf!=name) identityOf.clear();
        auto meta=decode<QVariantMap>(data.value("Metadata"));
        bool controls=data.value("CanControl").toBool();
        put("mediaAvailable",!name.isEmpty());
        if (identityOf.isEmpty()) put("mediaPlayer",name.mid(playerPrefix.length()).section('.',0,0));
        put("mediaPlaying",data.value("PlaybackStatus")=="Playing");
        for (QString key : {"CanPlay","CanPause","CanGoNext","CanGoPrevious"}) {
            put("media"+QString(key).remove("Go"),controls && data.value(key).toBool());
        }
        put("mediaTitle",meta.value("xesam:title").toString().simplified().left(512));
        auto artist=meta.value("xesam:artist");
        put("mediaArtist",artist.toStringList().join("、").simplified().left(512));
        put("mediaAlbum",meta.value("xesam:album").toString().simplified().left(512));
        put("mediaArtUrl",coverArt(meta.value("mpris:artUrl").toString()));
    }
    void readPlayers() {
        int gen=++mediaGeneration;
        listNames([this,gen](Reply names){
            if (gen!=mediaGeneration) return;
            QStringList list;
            for (auto name : first(names).toStringList()) {
                if (name.startsWith(playerPrefix)) list<<name;
            }
            if (list.isEmpty()) return mediaState({},{});
            list.sort();
            struct Selection { int left,score=-1; QString name; QVariantMap data; };
            auto pick=QSharedPointer<Selection>::create();
            pick->left=list.size();
            for (auto name : list) all(session,name,playerPath,playerIface,[this,gen,name,pick](Reply r){
                if (gen!=mediaGeneration) return;
                auto m=map(r);
                if (m.contains("PlaybackStatus")) {
                    int score=m["PlaybackStatus"]=="Playing"?10:m["PlaybackStatus"]=="Paused"?5:0;
                    if (name==player) ++score;
                    if (score>pick->score) { pick->score=score; pick->name=name; pick->data=m; }
                }
                if (--pick->left==0) {
                    mediaState(pick->name,pick->data);
                    if (player.isEmpty()) return;
                    call(session,player,playerPath,properties,"Get",{"org.mpris.MediaPlayer2","Identity"},[this,gen](Reply r){
                        auto identity=first(r).toString().simplified();
                        if (gen==mediaGeneration && !identity.isEmpty()) {
                            identityOf=player;
                            put("mediaPlayer",identity.left(128));
                        }
                    });
                }
            });
        });
    }

    enum PowerTransition : unsigned { Sleep=1, Shutdown=2 };
    unsigned preparingPower=0,awaitingPower=0;
    quint64 loginGeneration=0,reviewEpoch=0,sleepRequest=0;
    QString unlockNotice;
    bool powerWatch=false,observedIdle=false,observedUnlocked=false;
    bool powerPending=false,activeSession=false,hintKnown=false,lockedHint=false;
    bool lockPending=false,verifiedLock=false,saverActive=false;
    int sessionGeneration=0,lockerGeneration=0;
    QString sessionPath,saverName,saverPath;
    QPointer<QProcess> locker;
    bool useSway() const {
        return qgetenv("TANDEM_LOCKER")=="swaylock" && !qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY");
    }
    QString cancelledSleep() const {
        return vmPause() ? "已取消虚拟机暂停请求。" : "已取消睡眠。";
    }
    void sleepNotice(const QString &message) {
        // A toast under an authenticated lock would expire before it is seen.
        if (locker && locked()) unlockNotice=message;
        else fail(message);
    }
    void lockForSleep(bool dark) {
        if (lockPending || locker || locked()) return;
        if (!windowSessionActive()) return fail("无法确认当前登录会话，"+cancelledSleep());
        if (!lockAvailable()) return fail("无法锁定屏幕，"+cancelledSleep());
        // Revoke before the first asynchronous check. Only this request can
        // consume a ready signal from the new locker, never an earlier lock.
        const auto ticket=sleepRequest=++reviewEpoch;
        emit taskSessionInvalidated();
        emit windowSessionChanged();
        call(system,login,loginPath,manager,"CanSuspend",{},[this,ticket,dark](Reply r){
            if (ticket!=sleepRequest) return;
            const auto answer=first(r).toString();
            if (answer!="yes") {
                sleepRequest=0;
                invalidateSession();
                const QString action=vmPause() ? "暂停虚拟机" : "睡眠";
                return fail(answer=="challenge" ?
                    action+"需要额外授权，当前桌面无法在锁屏后完成授权。" : "无法确认"+action+"权限，"+cancelledSleep());
            }
            lockPending=true;
            startSway(dark);
        });
    }
    void suspendIfLocked() {
        const auto ticket=sleepRequest;
        if (!ticket) return;
        // Losing Wayland keyboard focus is expected. Recheck the local
        // login and power state, and keep the locker alive throughout.
        all(system,login,sessionPath,loginSession,[this,ticket](Reply sessionReply){
            if (ticket!=sleepRequest) return;
            if (!localUnlocked(map(sessionReply))) return invalidateSession();
            all(system,login,loginPath,manager,[this,ticket](Reply powerReply){
                if (ticket!=sleepRequest) return;
                if (!idlePower(powerReply) || !locked() || !locker || locker->state()!=QProcess::Running ||
                        !canSuspend() || !system.isConnected()) return invalidateSession();
                sleepRequest=0;
                // No polkit interaction is possible behind a session lock.
                requestPower("Suspend",false);
            });
        });
    }
    void transitionPower(unsigned flag,bool active) {
        // Keep independent latches. A periodic idle snapshot cannot undo a
        // true edge, and a wakeup must not cancel a pending shutdown.
        if (active) {
            preparingPower|=flag;
            awaitingPower&=~flag;
        } else preparingPower&=~flag;
        invalidateSession();
    }
    static bool refusedPower(Reply r) {
        if (r.type()!=QDBusMessage::ErrorMessage) return false;
        // Generic failures are ambiguous: keep access closed until a
        // complete transition or an authoritative new login1 instance.
        const auto name=r.errorName();
        return name=="org.freedesktop.DBus.Error.AccessDenied" ||
               name=="org.freedesktop.DBus.Error.InteractiveAuthorizationRequired" ||
               name=="org.freedesktop.PolicyKit1.Error.NotAuthorized" ||
               name=="org.freedesktop.PolicyKit1.Error.Cancelled";
    }
    static bool idlePower(Reply r) {
        const auto m=map(r);
        const auto sleep=m.value("PreparingForSleep"),shutdown=m.value("PreparingForShutdown");
        return sleep.typeId()==QMetaType::Bool && !sleep.toBool() &&
               shutdown.typeId()==QMetaType::Bool && !shutdown.toBool();
    }
    void readPower() {
        for (QString action : {"Suspend","Reboot","PowerOff"}) {
            call(system,login,loginPath,manager,"Can"+action,{},[this,action](Reply r){
                QString result=first(r).toString();
                put("can"+action,result=="yes" || result=="challenge");
            });
        }
    }
    void verify(bool value) {
        if (verifiedLock!=value) { verifiedLock=value; emit lockedChanged(); }
    }
    void refreshLockStatus() {
        bool use=useSway();
        bool available=use?!program("swaylock").isEmpty():
            !saverName.isEmpty() || (activeSession && hintKnown);
        put("lockAvailable",available);
        if (!use && hintKnown) verify(lockedHint);
        emit windowSessionChanged();
        put("lockStatus",locked()?"会话已锁定":lockPending?"正在等待系统锁定":
            use?(available?"使用 swaylock 锁定":"未安装 swaylock"):
            !saverName.isEmpty()?"使用系统锁屏服务":available?"请求当前会话锁定":"未找到可用的锁屏服务");
    }
    static bool localWayland(const QVariantMap &m) {
        return m.value("Type").typeId()==QMetaType::QString && m.value("Type")=="wayland"
            && m.value("Remote").typeId()==QMetaType::Bool && !m.value("Remote").toBool();
    }
    static bool localUnlocked(const QVariantMap &m) {
        // A greeter or a separate lock UI can also be active, local and
        // report LockedHint=false. Require a completed user login both on
        // initial discovery and on the fresh GetAll before each approval.
        const auto kind=m.value("Class");
        if(kind.typeId()!=QMetaType::QString)return false;
        const auto name=kind.toString();
        return (name=="user" || name=="user-early" || name=="user-light" || name=="user-early-light")
            && localWayland(m) && m.value("Active").typeId()==QMetaType::Bool && m.value("Active").toBool()
            && m.value("LockedHint").typeId()==QMetaType::Bool && !m.value("LockedHint").toBool();
    }
    void readSession() {
        int gen=++sessionGeneration;
        // The desktop can start during an existing transition or after
        // login1 has restarted. Absence of a signal is not an idle state.
        all(system,login,loginPath,manager,[this,gen](Reply r){
            if (gen!=sessionGeneration) return;
            const bool idle=idlePower(r);
            if (sleepRequest && !idle) return invalidateSession();
            if (!idle && observedIdle) {
                observedIdle=false;
                ++reviewEpoch;
                emit windowSessionChanged();
            }
            readLogin(gen,idle);
        });
    }
    void readLogin(int gen,bool idle) {
        call(system,login,loginPath,manager,"GetSessionByPID",{uint(QCoreApplication::applicationPid())},[this,gen,idle](Reply r){
            if (gen!=sessionGeneration) return;
            auto path=first(r).value<QDBusObjectPath>().path();
            if (path.isEmpty() || path=="/") return sessionState({}, {});
            all(system,login,path,loginSession,[this,gen,path,idle](Reply data){
                if (gen==sessionGeneration) sessionState(path,map(data),idle);
            });
        });
    }
    void sessionState(QString path,QVariantMap m,bool idle=false) {
        if (sleepRequest && (sessionPath!=path || !idle || !localUnlocked(m))) return invalidateSession();
        if (sessionPath!=path) { ++reviewEpoch;observedUnlocked=false;emit windowSessionChanged(); }
        sessionPath=path;
        observedIdle=idle;
        observedUnlocked=localUnlocked(m);
        // Don't disable the lock operation if Class is missing. Only Agent
        // access and local recovery depend on the stricter check above.
        const bool local=localWayland(m);
        activeSession=local && m.value("Active").typeId()==QMetaType::Bool && m.value("Active").toBool();
        hintKnown=local && m.value("LockedHint").typeId()==QMetaType::Bool;
        lockedHint=hintKnown && m.value("LockedHint").toBool();
        refreshLockStatus();
        readLight();
    }
    void readLocker() {
        if (useSway()) return refreshLockStatus();
        int gen=++lockerGeneration;
        listNames([this,gen](Reply r){
            if (gen!=lockerGeneration) return;
            auto names=first(r).toStringList();
            QList<QPair<QString,QString>> candidates;
            for (QString name : {"org.freedesktop.ScreenSaver","org.gnome.ScreenSaver",
                                 "org.mate.ScreenSaver","org.cinnamon.ScreenSaver","org.xfce.ScreenSaver"}) {
                if (!names.contains(name)) continue;
                candidates.append({name,"/"+QString(name).replace('.','/')});
                if (name=="org.freedesktop.ScreenSaver") candidates.append({name,"/ScreenSaver"});
            }
            probeSaver(gen,candidates);
        });
    }
    void probeSaver(int gen,QList<QPair<QString,QString>> candidates) {
        if (candidates.isEmpty()) {
            saverName.clear(); saverPath.clear(); saverActive=false;
            return refreshLockStatus();
        }
        auto pair=candidates.takeFirst();
        call(session,pair.first,pair.second,pair.first,"GetActive",{},[this,gen,candidates,pair](Reply r){
            if (gen!=lockerGeneration) return;
            if (first(r).typeId()!=QMetaType::Bool) return probeSaver(gen,candidates);
            saverName=pair.first; saverPath=pair.second; saverActive=first(r).toBool();
            refreshLockStatus();
        });
    }
    void finishLock(bool success,QString message) {
        lockPending=false;
        if (!success && sleepRequest) {
            sleepRequest=0;
            invalidateSession();
            message+="，"+cancelledSleep();
        }
        refreshLockStatus();
        emit lockResult(success,message);
    }
    void checkLock(int retries) {
        if (!lockPending) return;
        if (locked()) return finishLock(true,"会话已锁定");
        if (!retries) return finishLock(false,saverActive?
            "屏保已激活，无法确认会话已锁定":"未收到系统锁定确认，请检查会话锁屏服务");
        readSession();
        if (!hintKnown && !saverName.isEmpty()) readLocker();
        QTimer::singleShot(350,this,[this,retries]{checkLock(retries-1);});
    }
    void startSway(bool dark) {
        QString exe=program("swaylock");
        if (exe.isEmpty()) return finishLock(false,"未安装 swaylock");
        // Never terminate a running locker on timeout or when the shell exits.
        auto p=new QProcess;
        locker=p;
        p->setReadChannel(QProcess::StandardOutput);
        p->setStandardErrorFile(QProcess::nullDevice());
#ifdef TANDEM_SYSTEM_TEST
        constexpr int readyTimeout=600;
#else
        constexpr int readyTimeout=8000;
#endif
        QElapsedTimer started;
        started.start();
        connect(p,&QProcess::readyReadStandardOutput,this,[this,p,started]{
            if (locker!=p || locked() || !p->canReadLine() || p->readLine()!="\n") return;
            if (lockPending && started.elapsed()>=readyTimeout)
                finishLock(false,"未收到 swaylock 锁定确认");
            verify(true);
            if (!lockPending) return refreshLockStatus(); // Late lock, no late suspend.
            finishLock(true,"会话已锁定");
            suspendIfLocked();
        });
        connect(p,&QProcess::errorOccurred,this,[this,p](QProcess::ProcessError e){
            if (e!=QProcess::FailedToStart) return;
            locker=nullptr;
            p->deleteLater();
            finishLock(false,"swaylock 启动失败");
        });
        connect(p,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),p,&QProcess::deleteLater);
        connect(p,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),this,
                [this,p](int code,QProcess::ExitStatus status){
            if (locker!=p) return;
            bool wasReady=locked();
            locker=nullptr;
            verify(false);
            if (lockPending) finishLock(false,"swaylock 未能锁定此会话");
            else if (sleepRequest) invalidateSession();
            else if (!wasReady || code || status!=QProcess::NormalExit)
                fail("swaylock 异常退出，请检查会话状态");
            refreshLockStatus();
            if (!unlockNotice.isEmpty()) {
                const auto text=unlockNotice;
                unlockNotice.clear();
                fail(text);
            }
        });
        QTimer::singleShot(readyTimeout,p,[this,guard=QPointer<SystemServices>(this),p]{
            if (guard && locker==p && lockPending) finishLock(false,"未收到 swaylock 锁定确认");
        });
        QString file=QCoreApplication::applicationDirPath()+"/assets/wallpaper-"+(dark?"dark":"light")+".jpg";
        QStringList args{"--ready-fd","1","--config","/dev/null"};
        if (QFileInfo(file).isReadable()) args<<"--image"<<file<<"--scaling"<<"fill";
        else args<<"--color"<<(dark?"141b28":"e5edf6");
        refreshLockStatus();
        p->start(exe,args);
    }
};
