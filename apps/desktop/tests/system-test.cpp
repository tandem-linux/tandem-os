// Run via system.sh, in a private bus and a throwaway filesystem.
#ifndef TANDEM_SYSTEM_TEST
#error This test requires TANDEM_SYSTEM_TEST
#endif
#include "SystemServices.h"
#include "moc_system.cpp"
#include <QtCore/QElapsedTimer>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QTemporaryDir>
#include <QtCore/QDebug>
#include <QtCore/QThread>
#include <QtDBus/QDBusVirtualObject>
#include <sys/stat.h>
#include <unistd.h>
#define VERIFY(x) do {if (!(x)) qFatal("Failed at line %d: %s",__LINE__,#x);} while(false)
#define WAIT(x) do {QElapsedTimer elapsed; elapsed.start(); while (!(x) && elapsed.elapsed()<4500) {QCoreApplication::processEvents(); QThread::msleep(5);} VERIFY(x);} while(false)

struct Fixture : QDBusVirtualObject {
    bool playing=true,wifi=true,bluetooth=true,locked=false;
    bool wired=false;
    int ethernetState=100;
    int next=0,saver=0,power=0;
    QString canSuspend="yes";
    const SystemServices *expectLocked=nullptr;
    int sessionReads=0;
    int timeReads=0;
    QVariantMap timeProperties;
    QVariantMap displayPower;
    bool onBattery=false;
    bool holdManager=false;
    QList<QDBusMessage> held;
    QVariantMap idle{{"PreparingForSleep",false},{"PreparingForShutdown",false}};
    QDBusError::ErrorType powerReply=QDBusError::NoError;
    int scans=0,activations=0,btStarts=0,btStops=0;
    int wifiSets=0,btSets=0,denied=0;
    bool deviceServer=false;
    bool paired=false,connected=false,deny=false;
    bool deferBt=false,holdBt=false;
    int btDisconnects=0,btCancels=0;
    QString agentPath,agentClient;
    QDBusMessage pairCall;
    QString btAlias="Test headset";
    QString btAddress="01:02:03:04:05:06",btAdapter="/org/bluez/hci0";
    QByteArray ssid="Tandem guest";
    QString active="/active",ap="/ap",station="/devices/wlan";
    int deactivations=0,disconnectReads=0;
    bool deferDisconnect=false,holdConnection=false;
    QDBusObjectPath activeAccessPoint() const {
        return QDBusObjectPath(active=="/" ? "/" : ap);
    }
    QVariantMap headset() const {
        return {{"Alias",btAlias},{"Address",btAddress},{"RSSI",short(-40)},
                {"Adapter",QVariant::fromValue(QDBusObjectPath(btAdapter))},
                {"Paired",paired},{"Connected",connected}};
    }
    QString introspect(const QString &) const override {return {};}
    bool handleMessage(const QDBusMessage &m,const QDBusConnection &bus) override {
        QString method=m.member(),iface=m.arguments().value(0).toString();
        auto send=[&](QVariant v){return bus.send(m.createReply(v));};
        auto prop=[&](QVariant v){return send(QVariant::fromValue(QDBusVariant(v)));};
        auto done=[&](){return bus.send(m.createReply());};
        if (m.path().startsWith("/org/freedesktop/UPower")) {
            VERIFY(method=="GetAll" && !m.isInteractiveAuthorizationAllowed());
            if (iface=="org.freedesktop.UPower.Device") {
                VERIFY(m.path()=="/org/freedesktop/UPower/devices/DisplayDevice");
                return send(displayPower);
            }
            VERIFY(iface=="org.freedesktop.UPower");
            return send(QVariantMap{{"OnBattery",onBattery}});
        }
        if (m.path()=="/org/freedesktop/timedate1") {
            VERIFY(m.interface()=="org.freedesktop.DBus.Properties" && method=="GetAll");
            VERIFY(iface=="org.freedesktop.timedate1" && m.signature()=="s");
            VERIFY(m.autoStartService() && !m.isInteractiveAuthorizationAllowed());
            ++timeReads;
            return send(timeProperties);
        }
        if (deviceServer && m.path()=="/test" && m.interface()=="org.tandem.Test.Devices") {
            if (method=="State" && m.signature().isEmpty()) {
                QJsonObject state{{"wifi",wifi},{"bluetooth",bluetooth},{"scans",scans},
                    {"btStarts",btStarts},{"btStops",btStops},{"wifiSets",wifiSets},{"btSets",btSets},
                    {"deny",deny},{"denied",denied},{"activations",activations},{"paired",paired},
                    {"connected",connected},{"locked",locked},{"deactivations",deactivations}};
                return send(QString::fromUtf8(QJsonDocument(state).toJson(QJsonDocument::Compact)));
            }
            if (method=="Deny" && m.signature()=="b") {
                deny=m.arguments().first().toBool();
                return done();
            }
            if (method=="Lock" && m.signature()=="b") {
                locked=m.arguments().first().toBool();
                auto signal=QDBusMessage::createSignal("/org/freedesktop/ScreenSaver",
                                                     "org.freedesktop.ScreenSaver","ActiveChanged");
                signal<<locked;
                bus.send(signal);
                return done();
            }
            return bus.send(m.createErrorReply(QDBusError::InvalidArgs,"Invalid device test command"));
        }
        // Refuse new device operations, but allow ongoing discovery to stop.
        if (deny && (method=="RequestScan" || method=="StartDiscovery" || method=="Set" || method=="DeactivateConnection" ||
                     method=="Pair" || method=="Connect" || method=="Disconnect" || method=="AddAndActivateConnection2")) {
            ++denied;
            return bus.send(m.createErrorReply(QDBusError::AccessDenied,"test"));
        }
        if (method=="GetAll") {
            if (iface=="org.mpris.MediaPlayer2.Player") {
                QVariantMap meta{{"xesam:title","Tandem test"},{"xesam:artist",QStringList{"One","Two"}},
                    {"xesam:album","Album"},{"mpris:artUrl","https://invalid.example/private.jpg"}};
                return send(QVariantMap{{"Metadata",meta},{"PlaybackStatus",playing?"Playing":"Paused"},
                    {"CanControl",true},{"CanGoNext",true},{"CanGoPrevious",false},{"CanPlay",true},{"CanPause",true}});
            }
            if (iface=="org.freedesktop.NetworkManager") {
                QList<QDBusObjectPath> devices{QDBusObjectPath("/devices/wlan")};
                if (wired) devices<<QDBusObjectPath("/devices/other")<<QDBusObjectPath("/devices/wired");
                return send(QVariantMap{{"WirelessEnabled",wifi},{"WirelessHardwareEnabled",true},
                        {"Devices",QVariant::fromValue(devices)}});
            }
            if (iface=="org.freedesktop.NetworkManager.Device" && m.path()=="/devices/other")
                return send(QVariantMap{{"DeviceType",uint(1)},{"State",uint(20)},{"Managed",false}});
            if (iface=="org.freedesktop.NetworkManager.Device" && m.path()=="/devices/wired")
                return send(QVariantMap{{"DeviceType",uint(1)},{"State",uint(ethernetState)},{"Interface","enp0s4"}});
            if (iface=="org.freedesktop.NetworkManager.Device") {
                if (deactivations) ++disconnectReads;
                return send(QVariantMap{{"DeviceType",uint(2)},{"State",uint(active=="/"?30:100)},{"Managed",true},
                            {"ActiveConnection",QVariant::fromValue(QDBusObjectPath(active))}});
            }
            if (iface=="org.freedesktop.NetworkManager.Device.Wireless") {
                QList<QDBusObjectPath> points{QDBusObjectPath("/guest"),QDBusObjectPath("/bad")};
                return send(QVariantMap{{"LastScan",qlonglong(scans)},{"AccessPoints",QVariant::fromValue(points)},
                            {"ActiveAccessPoint",QVariant::fromValue(activeAccessPoint())}});
            }
            if (iface=="org.freedesktop.NetworkManager.AccessPoint")
                return send(QVariantMap{{"Ssid",m.path()=="/bad"?QByteArray("bad\nname"):ssid},
                            {"HwAddress","00:11:22:33:44:55"},{"Strength",uchar(74)},{"Flags",uint(1)},
                            {"RsnFlags",uint(0x100)},{"WpaFlags",uint(0)}});
            if (iface=="org.freedesktop.NetworkManager.Connection.Active") {
                QList<QDBusObjectPath> devices{QDBusObjectPath(station)};
                QVariantMap connection{{"State",uint(2)},{"SpecificObject",QVariant::fromValue(QDBusObjectPath("/guest"))},
                                       {"Devices",QVariant::fromValue(devices)},{"Type","802-11-wireless"}};
                if (!holdConnection) return send(connection);
                m.setDelayedReply(true);
                held.append(m.createReply(connection));
                return true;
            }
            if (iface=="org.bluez.Device1") {
                if (!holdBt) return send(headset());
                m.setDelayedReply(true);
                held.append(m.createReply(headset()));
                return true;
            }
            if (iface=="org.freedesktop.login1.Manager") {
                VERIFY(m.path()=="/org/freedesktop/login1");
                if (!holdManager) return send(idle);
                m.setDelayedReply(true);
                held.append(m.createReply(idle));
                return true;
            }
            if (iface=="org.freedesktop.login1.Session") {
                ++sessionReads;
                return send(QVariantMap{{"Active",true},{"Type","wayland"},{"Class","user"},
                                        {"Remote",false},{"LockedHint",locked}});
            }
        }
        if (method=="GetManagedObjects") {
            TandemDevices tree;
            tree[QDBusObjectPath("/org/bluez/hci0")]["org.bluez.Adapter1"]={{"Powered",bluetooth}};
            tree[QDBusObjectPath("/org/bluez/hci0/dev_test")]["org.bluez.Device1"]=headset();
            return send(QVariant::fromValue(tree));
        }
        if (method=="RequestScan") {
            ++scans;return done();
        }
        if (method=="AddAndActivateConnection2") {
            const auto args=m.arguments();
            VERIFY(args.size()==4);
            const auto profile=qdbus_cast<TandemInterfaces>(args[0].value<QDBusArgument>());
            const auto options=qdbus_cast<QVariantMap>(args[3].value<QDBusArgument>());
            const auto security=profile.value("802-11-wireless-security");
            VERIFY(options.value("persist")=="volatile");
            VERIFY(profile.value("connection").value("autoconnect")==false);
            const auto *account=getpwuid(getuid());
            VERIFY(account);
            VERIFY(profile.value("connection").value("permissions").toStringList()==
                   QStringList{QStringLiteral("user:%1:").arg(QString::fromLocal8Bit(account->pw_name))});
            VERIFY(profile.value("802-11-wireless").value("ssid").toByteArray()==ssid);
            VERIFY(security.value("key-mgmt")=="wpa-psk"&&security.value("psk-flags").toUInt()==2&&!security.contains("psk"));
            VERIFY(args[1].value<QDBusObjectPath>().path()=="/devices/wlan");
            VERIFY(args[2].value<QDBusObjectPath>().path()=="/guest");
            ++activations;active="/active";ap="/guest";
            return bus.send(m.createReply(QVariantList{QVariant::fromValue(QDBusObjectPath("/profile")),
                    QVariant::fromValue(QDBusObjectPath("/active")),QVariantMap{}}));
        }
        if (method=="DeactivateConnection") {
            VERIFY(m.path()=="/org/freedesktop/NetworkManager" && m.interface()=="org.freedesktop.NetworkManager");
            VERIFY(m.signature()=="o" && !m.isInteractiveAuthorizationAllowed());
            VERIFY(active=="/active" && m.arguments().first().value<QDBusObjectPath>().path()==active);
            ++deactivations;
            if (!deferDisconnect) active="/";
            return done();
        }
        if (method=="Disconnect") {
            VERIFY(m.interface()=="org.bluez.Device1" && m.path()=="/org/bluez/hci0/dev_test");
            VERIFY(!m.isInteractiveAuthorizationAllowed() && m.arguments().isEmpty() && connected);
            ++btDisconnects;
            if (!deferBt) connected=false;
            return done();
        }
        if (method=="StartDiscovery") {++btStarts;return done();}
        if (method=="StopDiscovery") {++btStops;return done();}
        if(method=="RegisterAgent" || method=="UnregisterAgent"){
            VERIFY(m.path()=="/org/bluez" && m.interface()=="org.bluez.AgentManager1");
            const auto path=m.arguments().first().value<QDBusObjectPath>().path();
            if(method=="RegisterAgent"){
                VERIFY(agentPath.isEmpty() && m.signature()=="os" && m.arguments()[1]=="DisplayYesNo");
                agentPath=path;agentClient=m.service();
            }else{
                VERIFY(m.service()==agentClient && path==agentPath);
                agentPath.clear();agentClient.clear();
            }
            return done();
        }
        if(method=="CancelPairing"){
            ++btCancels;
            VERIFY(m.service()==agentClient && m.path()=="/org/bluez/hci0/dev_test");
            if(pairCall.type()==QDBusMessage::MethodCallMessage){
                bus.send(pairCall.createErrorReply("org.bluez.Error.Canceled","Canceled"));
                pairCall=QDBusMessage();
            }
            return done();
        }
        if (method=="Pair" && !agentPath.isEmpty()){
            VERIFY(!paired && m.service()==agentClient && m.path()=="/org/bluez/hci0/dev_test");
            m.setDelayedReply(true);
            pairCall=m;
            return true;
        }
        if (method=="Pair") {VERIFY(!paired);paired=true;return done();}
        if (method=="Connect") {VERIFY(paired);connected=true;return done();}
        if (method=="Get") {
            if (m.arguments()[1]=="Identity") return prop("Test player");
            if (m.arguments()[1]=="ActiveAccessPoint") return prop(QVariant::fromValue(activeAccessPoint()));
            if (m.arguments()[1]=="Ssid") return prop(deviceServer && m.path()=="/guest" ? ssid : QByteArray("Test Wi-Fi"));
        }
        if (method=="Set") {
            bool v=m.arguments()[2].value<QDBusVariant>().variant().toBool();
            if (m.arguments()[1]=="WirelessEnabled") {wifi=v;++wifiSets;}
            else if (m.arguments()[1]=="Powered") {bluetooth=v;++btSets;}
            else return false;
            return done();
        }
        if (method=="PlayPause") {playing=!playing; return done();}
        if (method=="Next") {++next;return done();}
        if (method=="GetSessionByPID") return send(QVariant::fromValue(QDBusObjectPath("/sess")));
        if (method=="GetActive") return send(locked);
        if (method=="Lock" && m.interface()=="org.freedesktop.ScreenSaver") {
            ++saver;locked=true;return done();
        }
        if (method=="CanPowerOff") return send("yes");
        if (method=="CanSuspend") return send(canSuspend);
        if (method=="CanReboot") return send("no");
        if (method=="Suspend" || method=="PowerOff") {
            VERIFY(m.path()=="/org/freedesktop/login1" && m.interface()=="org.freedesktop.login1.Manager");
            VERIFY(m.signature()=="b" && m.arguments()[0].toBool()==!expectLocked);
            VERIFY(m.isInteractiveAuthorizationAllowed()==!expectLocked);
            if (expectLocked) VERIFY(method=="Suspend" && expectLocked->locked());
            ++power;
            if (powerReply!=QDBusError::NoError) return bus.send(m.createErrorReply(powerReply,"fixture"));
            return done();
        }
        return false;
    }
};

// Separate process for real QML integration tests. Refuse ordinary login buses
// and homes before acquiring any well-known service name.
static int serveDevices(QCoreApplication &app) {
    const auto home=qgetenv("HOME"),run=qgetenv("XDG_RUNTIME_DIR");
    const auto root=home.left(home.lastIndexOf('/'));
    const auto address=qgetenv("DBUS_SESSION_BUS_ADDRESS");
    auto privateDir=[](const QByteArray &path) {
        struct stat st{};
        return !lstat(path.constData(),&st) && S_ISDIR(st.st_mode) &&
               st.st_uid==getuid() && (st.st_mode&0777)==0700;
    };
    const auto socket=QRegularExpression(R"(^unix:path=(/tmp/dbus-[A-Za-z0-9]+)(?:,guid=[a-fA-F0-9]+)?$)")
                      .match(QString::fromLatin1(address)).captured(1).toLatin1();
    struct stat st{};
    if (!getuid() || geteuid()!=getuid() || qgetenv("TANDEM_WINDOW_TEST")!="isolated" ||
        !QRegularExpression("^/tmp/td-devices[.][a-zA-Z0-9]{8}$").match(QString::fromLatin1(root)).hasMatch() ||
        home!=root+"/home" || run!=root+"/run" || !privateDir(root) || !privateDir(home) || !privateDir(run) ||
        address!=qgetenv("DBUS_SYSTEM_BUS_ADDRESS") || socket.isEmpty() ||
        lstat(socket.constData(),&st) || !S_ISSOCK(st.st_mode) || st.st_uid!=getuid()) {
        qWarning()<<"Expected isolated td-devices profile and private dbus-run-session";
        return 2;
    }
    qDBusRegisterMetaType<TandemInterfaces>();
    qDBusRegisterMetaType<TandemDevices>();
    Fixture backend;
    backend.deviceServer=true;
    auto bus=QDBusConnection::sessionBus();
    if (!bus.registerVirtualObject("/",&backend,QDBusConnection::SubPath)) return 3;
    // The harness polls the last name for readiness.
    for (QString name : {"org.freedesktop.NetworkManager","org.bluez","org.freedesktop.login1",
                         "org.freedesktop.ScreenSaver","org.tandem.Test.Devices"})
        if (!bus.registerService(name)) return 3;
    bus.connect("","/org/freedesktop/DBus/Local","org.freedesktop.DBus.Local",
                "Disconnected",&app,SLOT(quit()));
    return app.exec();
}

static void verifyTime(SystemServices &api,Fixture &fake,QDBusConnection &bus) {
    const QString service="org.freedesktop.timedate1";
    VERIFY(api.timeInfo().isEmpty() && !api.timeBusy());
    api.refreshTime();
    WAIT(!api.timeBusy());
    VERIFY(api.timeInfo().value("available")==false && !api.timeInfo().contains("NTP"));
    VERIFY(bus.registerService(service));
    fake.timeProperties={{"Timezone","Asia/Shanghai"},{"CanNTP",true},{"NTP",true},{"NTPSynchronized",false}};
    api.refreshTime();
    api.refreshTime();
    WAIT(!api.timeBusy());
    VERIFY(fake.timeReads==1 && api.timeInfo().value("available")==true);
    VERIFY(api.timeInfo().value("Timezone")=="Asia/Shanghai" && api.timeInfo().value("CanNTP")==true);
    VERIFY(api.timeInfo().value("NTP")==true && api.timeInfo().value("NTPSynchronized")==false);
    bool changed=false;
    auto listener=QObject::connect(&api,&SystemServices::timeSettingsChanged,[&]{changed=true;});
    fake.timeProperties["NTPSynchronized"]=true;
    auto signal=QDBusMessage::createSignal("/org/freedesktop/timedate1",
                                          "org.freedesktop.DBus.Properties","PropertiesChanged");
    signal<<service<<QVariantMap{{"NTPSynchronized",true}}<<QStringList{};
    VERIFY(bus.send(signal));
    WAIT(changed);
    QObject::disconnect(listener);
    VERIFY(fake.timeReads==1); // No subscriber page to trigger a fresh read.
    api.refreshTime();
    WAIT(!api.timeBusy());
    VERIFY(api.timeInfo().value("NTPSynchronized")==true);
    fake.timeProperties={{"CanNTP",false},{"NTP",false},{"NTPSynchronized","yes"},{"Timezone",42}};
    api.refreshTime();
    WAIT(!api.timeBusy());
    VERIFY(api.timeInfo().value("CanNTP")==false && api.timeInfo().value("NTP")==false);
    VERIFY(!api.timeInfo().contains("NTPSynchronized") && !api.timeInfo().contains("Timezone"));
    VERIFY(bus.unregisterService(service));
    api.refreshTime();
    WAIT(!api.timeBusy());
    VERIFY(api.timeInfo().size()==1 && api.timeInfo().value("available")==false);
    qInfo()<<"timedated: read-only activation, missing service, mixed NTP states, invalid properties, service loss: OK";
}

static void verifyPrivatePowerBus(const QDBusConnection &bus) {
    // Even inside the throwaway bus, issue calls only while our own fake
    // owns login1 as seen by the very connection used by SystemServices.
    auto who=QDBusMessage::createMethodCall("org.freedesktop.DBus","/org/freedesktop/DBus",
                                            "org.freedesktop.DBus","GetNameOwner");
    who<<QStringLiteral("org.freedesktop.login1");
    const auto owner=QDBusConnection::systemBus().call(who,QDBus::Block,1000);
    VERIFY(owner.type()==QDBusMessage::ReplyMessage && owner.arguments().value(0).toString()==bus.baseService());
}

static void verifyPower(SystemServices &api,Fixture &fake,const QDBusConnection &bus,int &failed) {
    auto request=[&](const QString &action){
        verifyPrivatePowerBus(bus);
        VERIFY(api.windowSessionActive());
        api.power(action);
        VERIFY(!api.windowSessionActive()); // Before processing the method reply.
    };
    auto edge=[&](const QString &name,bool active){
        auto msg=QDBusMessage::createSignal("/org/freedesktop/login1","org.freedesktop.login1.Manager",name);
        msg<<active;
        VERIFY(bus.send(msg));
    };
    auto release=[&]{
        fake.holdManager=false;
        VERIFY(!fake.held.isEmpty());
        for (const auto &reply:fake.held) VERIFY(bus.send(reply));
        fake.held.clear();
    };
    auto stillBlocked=[&]{
        VERIFY(!api.windowSessionActive());
        bool reopened=false;
        auto watch=QObject::connect(&api,&SystemServices::windowSessionChanged,[&]{
            if (api.windowSessionActive()) reopened=true;
        });
        int before=fake.sessionReads;
        api.refresh();
        WAIT(fake.sessionReads>before);
        QElapsedTimer timer; timer.start();
        WAIT(timer.elapsed()>=80);
        QObject::disconnect(watch);
        VERIFY(!reopened && !api.windowSessionActive());
    };

    WAIT(api.windowSessionActive() && api.canPowerOff());
    int failures=failed;
    fake.holdManager=true;
    fake.powerReply=QDBusError::AccessDenied;
    request("suspend");
    WAIT(fake.power==1 && failed==failures+1 && !fake.held.isEmpty());
    VERIFY(!api.windowSessionActive());
    const int sessions=fake.sessionReads;
    release();
    WAIT(api.windowSessionActive() && fake.sessionReads>sessions);
    qInfo()<<"PASS local power revokes synchronously, explicit denial needs fresh Manager and Session";

    // Signal edges and snapshots deliberately disagree. Neither a successful
    // method reply nor an unrelated false edge may release an earlier hold.
    fake.powerReply=QDBusError::NoError;
    request("suspend");
    WAIT(fake.power==2);
    edge("PrepareForSleep",false);
    stillBlocked();
    edge("PrepareForSleep",true);
    edge("PrepareForShutdown",true);
    edge("PrepareForSleep",false);
    stillBlocked();
    edge("PrepareForShutdown",false);
    WAIT(api.windowSessionActive());
    fake.powerReply=QDBusError::NoReply;
    request("poweroff");
    WAIT(fake.power==3 && failed==failures+2);
    edge("PrepareForSleep",true);
    edge("PrepareForSleep",false);
    stillBlocked();
    edge("PrepareForShutdown",true);
    edge("PrepareForShutdown",false);
    WAIT(api.windowSessionActive());
    fake.powerReply=QDBusError::Failed;
    request("suspend");
    WAIT(fake.power==4 && failed==failures+3);
    stillBlocked();
    edge("PrepareForSleep",true);
    WAIT(api.windowSessionStatus().contains("准备睡眠"));
    edge("PrepareForSleep",false);
    WAIT(api.windowSessionActive());
    qInfo()<<"PASS early success, lost reply, ambiguous error, unrelated wake and overlapping power transitions";

    fake.holdManager=true;
    int reviews=0;
    auto rejected=[&](bool valid){VERIFY(!valid);++reviews;};
    api.checkWindowSession(rejected);
    WAIT(!fake.held.isEmpty());
    edge("PrepareForSleep",true);
    WAIT(!api.windowSessionActive());
    fake.holdManager=false;
    edge("PrepareForSleep",false);
    WAIT(api.windowSessionActive());
    release();
    WAIT(reviews==1);
    VERIFY(api.windowSessionActive());
    // At approval time the manager can already know about a transition
    // before the corresponding signal has reached this process.
    fake.idle["PreparingForShutdown"]=true;
    api.checkWindowSession(rejected);
    WAIT(reviews==2 && !api.windowSessionActive());
    fake.idle.remove("PreparingForShutdown");
    stillBlocked();
    fake.idle["PreparingForShutdown"]=QStringLiteral("false");
    stillBlocked();
    fake.idle["PreparingForShutdown"]=false;
    api.refresh();
    WAIT(api.windowSessionActive());
    qInfo()<<"PASS late pre-sleep approval rejected after wake, silent and malformed Manager state denied";
}

static void verifySwaySleep(SystemServices &api,Fixture &fake,const QDBusConnection &bus) {
    const int before=fake.power;
    VERIFY(api.lockBeforeSleep() && !api.vmPause());
    fake.expectLocked=&api;
    fake.powerReply=QDBusError::NoError;
    qunsetenv("TANDEM_TEST_LOCK_FAIL");
    QStringList notices,errors;
    int revoked=0,locks=0;
    QObject scope;
    QObject::connect(&api,&SystemServices::taskSessionInvalidated,&scope,[&]{++revoked;});
    QObject::connect(&api,&SystemServices::lockResult,&scope,[&](bool ok,QString text){
        if (ok) ++locks;
        else errors.append(text);
    });
    QObject::connect(&api,&SystemServices::feedback,&scope,[&](QString text){notices.append(text);});
    auto request=[&](bool dark=false) {
        verifyPrivatePowerBus(bus);
        WAIT(api.windowSessionActive());
        notices.clear();
        errors.clear();
        qputenv("TANDEM_TEST_LOCK_COLOR",dark?"141b28":"e5edf6");
        const int epoch=revoked;
        api.power("suspend",dark);
        VERIFY(!api.windowSessionActive() && api.blockPointerPress() && revoked>epoch);
        api.power("suspend",!dark); // Ignore a second click during the permission check.
    };
    auto transition=[&] {
        for (bool active:{true,false}) {
            auto edge=QDBusMessage::createSignal("/org/freedesktop/login1",
                "org.freedesktop.login1.Manager","PrepareForSleep");
            edge<<active;
            VERIFY(bus.send(edge));
        }
    };
    fake.canSuspend="challenge";
    request();
    WAIT(api.windowSessionActive());
    VERIFY(notices.contains("睡眠需要额外授权，当前桌面无法在锁屏后完成授权。"));
    VERIFY(!locks && errors.isEmpty() && fake.power==before);
    fake.canSuspend="yes";
    qputenv("TANDEM_TEST_LOCK_FAIL","1");
    request();
    WAIT(api.windowSessionActive());
    VERIFY(errors.size()==1 && errors[0].contains("取消睡眠") && !locks && fake.power==before);
    qunsetenv("TANDEM_TEST_LOCK_FAIL");

    // The locker may become ready even after a timeout. Keep the lock but
    // never let that late byte or a click behind the lock send Suspend.
    qputenv("TANDEM_TEST_LOCK_DELAY","950");
    request();
    WAIT(!errors.isEmpty());
    VERIFY(errors.first().contains("取消睡眠") && !api.locked());
    WAIT(api.locked());
    api.power("suspend");
    WAIT(api.windowSessionActive());
    VERIFY(!locks && fake.power==before);
    qInfo()<<"PASS Sway challenge without hidden prompt, failed lock and late ready without suspend";

    qputenv("TANDEM_TEST_LOCK_DELAY","150");
    request();
    WAIT(api.lockStatus().contains("正在等待系统锁定"));
    transition();
    WAIT(api.locked());
    WAIT(api.windowSessionActive());
    VERIFY(fake.power==before && !notices.isEmpty());

    // login1 can already have changed while its signal is still queued.
    // The authoritative snapshot just after ready must catch that too.
    request();
    WAIT(api.lockStatus().contains("正在等待系统锁定"));
    fake.locked=true;
    WAIT(api.locked());
    WAIT(!api.locked());
    VERIFY(fake.power==before && !notices.isEmpty());
    fake.locked=false;
    api.refresh();
    WAIT(api.windowSessionActive());
    qunsetenv("TANDEM_TEST_LOCK_DELAY");

    fake.holdManager=true;
    request();
    WAIT(api.locked() && !fake.held.isEmpty());
    WAIT(!api.locked());  // Authentication completed before the final GetAll.
    fake.holdManager=false;
    for (const auto &reply:fake.held) VERIFY(bus.send(reply));
    fake.held.clear();
    WAIT(api.windowSessionActive());
    VERIFY(fake.power==before && !notices.isEmpty());
    qInfo()<<"PASS Sway power transition, changed session and unlock retire the pending sleep request";

    request(true);
    WAIT(fake.power==before+1);
    VERIFY(api.locked() && errors.isEmpty());
    api.power("suspend");
    transition();
    WAIT(api.windowSessionActive());
    VERIFY(fake.power==before+1 && notices.isEmpty());
    fake.powerReply=QDBusError::AccessDenied;
    request();
    WAIT(fake.power==before+2);
    VERIFY(api.locked() && notices.isEmpty());
    WAIT(api.windowSessionActive());
    VERIFY(notices.size()==1 && notices.first()=="系统未允许本次睡眠。");
    qputenv("TANDEM_VM_PAUSE","true");
    VERIFY(!api.vmPause());
    qputenv("TANDEM_VM_PAUSE","1");
    VERIFY(api.property("vmPause").toBool());
    fake.powerReply=QDBusError::Failed;
    request();
    VERIFY(api.windowSessionStatus().contains("暂停虚拟机"));
    WAIT(fake.power==before+3);
    VERIFY(api.locked() && notices.isEmpty());
    transition();
    WAIT(api.windowSessionActive());
    VERIFY(notices.size()==1 && notices.first().startsWith("未能确认虚拟机是否已暂停"));
    qunsetenv("TANDEM_VM_PAUSE");
    qInfo()<<"PASS VM pause requires Sway and opt-in, no false success on failure";
    fake.expectLocked=nullptr;
    qunsetenv("TANDEM_TEST_LOCK_COLOR");
    qInfo()<<"PASS Sway light/dark lock first, exactly one non-interactive Suspend, deferred denial";
}

int main(int argc,char **argv) {
    QCoreApplication app(argc,argv);
    if (argc>1) {
        auto args=app.arguments();
        if (args.size()==2 && args[1]=="--devices") return serveDevices(app);
        if (args[1]=="--ready-fd") {
            if (args.value(2)!="1" || qEnvironmentVariableIsSet("TANDEM_TEST_LOCK_FAIL")) return 1;
            const auto color=qEnvironmentVariable("TANDEM_TEST_LOCK_COLOR");
            if (!color.isEmpty() && args.value(args.indexOf("--color")+1)!=color) return 1;
            if (const auto delay=qEnvironmentVariableIntValue("TANDEM_TEST_LOCK_DELAY"); delay>0)
                QThread::msleep(delay);
            puts(""); fflush(stdout); QThread::msleep(200); return 0;
        }
        QDir root(qEnvironmentVariable("TANDEM_TEST_ROOT"));
        if (!root.exists("private-fixture")) return 1;
        if (args[1]=="--bus") {
            if (args[2]!="7"||args[4]!="10") return 1;
            QFile screen(root.filePath("ddc"));
            if (args[3]=="getvcp"&&args[5]=="--terse"&&screen.open(QIODevice::ReadOnly)) {
                printf("VCP 10 C %d 250\n",screen.readAll().toInt());
                return 0;
            }
            if (args[3]=="setvcp"&&screen.open(QIODevice::WriteOnly)) {
                return screen.write(args[5].toLatin1())>0?0:1;
            }
            return 1;
        }
        QFile level(root.filePath("level")),mute(root.filePath("mute"));
        const auto audio=qgetenv("TANDEM_TEST_AUDIO");
        if (args[1]=="inspect") {
            if (audio=="slow") QThread::msleep(3000);
            if (args.value(2)!="@DEFAULT_AUDIO_SINK@" || audio=="missing") return 1;
            printf("id 42, type PipeWire:Interface:Node\n"
                   "  * media.class = \"Audio/Sink\"\n"
                   "  * node.name = \"%s\"\n"
                   "    node.description = \"%s\"\n"
                   "  * object.serial = \"%s\"\n",
                   audio=="dummy"?"auto_null":"alsa_output.test",
                   audio=="dummy-label"?"Dummy Output":audio=="switched"?"Headphones":"Test speakers",
                   audio=="switched"?"301":"300");
            return 0;
        }
        QFile route(root.filePath("headphones"));
        if (args.mid(1)==QStringList{"-f","json","list","sinks"}) {
            if (audio=="invalid-list") { puts("unavailable");return 0; }
            printf(R"([{"index":12,"name":"alsa_output.pulse","description":"Speakers"},
                       {"index":13,"name":"usb.headphones","description":"Headphones","properties":{"object.serial":"%d"}},
                       {"index":14,"name":"auto_null","description":"Dummy Output"}])",
                   audio=="replaced"?906:905);
            return 0;
        }
        if (args[1]=="set-default-sink") {
            if (audio=="ignored") return 0;
            if (args.value(2)=="usb.headphones") return route.open(QIODevice::WriteOnly)?0:1;
            if (args.value(2)=="alsa_output.pulse") return route.remove()?0:1;
            return 1;
        }
        const auto endpoint=route.exists()?"usb.headphones":"alsa_output.pulse";
        if (args[1]=="get-default-sink") {
            puts(audio=="dummy"?"auto_null":endpoint);
            return 0;
        }
        if (args.value(2)!=(args[1].contains("-sink-")?endpoint:"42")) return 1;
        if (args[1]=="get-sink-volume") {
            if (!level.open(QIODevice::ReadOnly)) return 1;
            printf("Volume: front-left: 12345 / %d%% / -1.00 dB\n",level.readAll().toInt());
            return 0;
        }
        if (args[1]=="get-sink-mute") {
            if (!mute.open(QIODevice::ReadOnly)) return 1;
            printf("Mute: %s\n",mute.readAll()=="1"?"yes":"no");
            return 0;
        }
        args[1].replace("set-sink-","set-");
        if (args[1]=="get-volume") {
            if (!level.open(QIODevice::ReadOnly) || !mute.open(QIODevice::ReadOnly)) return 1;
            printf("Volume: %.2f%s\n",level.readAll().toInt()/100.,mute.readAll()=="1"?" [MUTED]":"");
            return 0;
        }
        if (args[1]!="set-volume" && args[1]!="set-mute") return 1;
        QFile &f=args[1]=="set-volume"?level:mute;
        if (audio=="adjusted" && args[1]=="set-volume") args[3]="49%";
        return f.open(QIODevice::WriteOnly) && f.write(args.value(3).remove('%').toLatin1())>0 ? 0 : 1;
    }
    qunsetenv("TANDEM_TEST_TOOLS");
    qunsetenv("TANDEM_TEST_AUDIO");
    qunsetenv("TANDEM_TEST_LOCK_FAIL");
    qunsetenv("TANDEM_TEST_LOCK_COLOR");
    qunsetenv("TANDEM_TEST_LOCK_DELAY");
    qunsetenv("TANDEM_VM_PAUSE");
    auto address=qgetenv("DBUS_SESSION_BUS_ADDRESS");
    VERIFY(!address.isEmpty() && address==qgetenv("DBUS_SYSTEM_BUS_ADDRESS"));
    VERIFY(address.contains("/tmp/") || address.contains("abstract="));
    QTemporaryDir temp;
    VERIFY(temp.isValid());
    qputenv("TANDEM_TEST_ROOT",temp.path().toUtf8());
    qunsetenv("TANDEM_LOCKER");
    auto write=[&](QString path,QByteArray data){
        VERIFY(QDir::isRelativePath(path) && !path.contains(".."));
        QFile f(temp.filePath(path));
        VERIFY(QDir().mkpath(QFileInfo(f).absolutePath()));
        VERIFY(f.open(QIODevice::WriteOnly) && f.write(data)==data.size());

    };
    auto bus=QDBusConnection::connectToBus(QDBusConnection::SessionBus,"test");
    VERIFY(bus.isConnected());
    Fixture backend;
    VERIFY(bus.registerVirtualObject("/",&backend,QDBusConnection::SubPath));
    SystemServices api;
    int failed=0,success=0,rejected=0;
    QObject::connect(&api,&SystemServices::feedback,[&](QString){++failed;});
    QObject::connect(&api,&SystemServices::lockResult,[&](bool ok,QString){if(ok) ++success; else ++rejected;});
    WAIT(api.lockStatus().contains("未找到") && api.wifiStatus().contains("不可用"));
    VERIFY(!api.volumeAvailable() && api.volume()==-1 && !api.brightnessAvailable());
    VERIFY(!api.mediaAvailable() && !api.batteryAvailable() && !api.lockAvailable());
    api.setWifi(true);api.setBluetooth(true);api.setVolume(55);api.setBrightness(80);api.media("next");
    api.lock();VERIFY(rejected==1 && failed==5);
    qInfo()<<"Unavailable state: OK";
    verifyTime(api,backend,bus);
    VERIFY(bus.registerService("org.freedesktop.UPower"));
    api.refresh();
    WAIT(!api.batteryAvailable() && api.batteryStatus()=="未使用电池供电");
    backend.displayPower={{"Type",uint(2)},{"IsPresent",true},{"Percentage",64.7},{"State",uint(1)}};
    api.refresh();
    WAIT(api.batteryAvailable() && api.batteryPercent()==65 && api.charging());
    backend.displayPower["Type"]=uint(3);
    backend.displayPower["State"]=uint(2);
    api.refresh();
    WAIT(!api.charging() && api.batteryStatus()=="UPS · 65%");
    backend.displayPower["Percentage"]=145.0;
    backend.onBattery=true;
    api.refresh();
    WAIT(!api.batteryAvailable() && api.batteryStatus()=="电池供电");
    VERIFY(bus.unregisterService("org.freedesktop.UPower"));
    api.refresh();
    WAIT(api.batteryStatus()=="未检测到电池");
    qInfo()<<"UPower: display battery, UPS, invalid value, external supply and service loss: OK";
    for (QString service : {"org.mpris.MediaPlayer2.test","org.freedesktop.NetworkManager","org.bluez",
                            "org.freedesktop.ScreenSaver","org.freedesktop.login1"})
        VERIFY(bus.registerService(service));
    qputenv("TANDEM_TEST_TOOLS","wpctl");
    write("private-fixture","test");write("level","53");write("mute","");
    write("sys/class/backlight/test/max_brightness","250");write("sys/class/backlight/test/brightness","125");
    write("sys/class/power_supply/test/type","Battery");
    write("sys/class/power_supply/test/capacity","79");
    write("sys/class/power_supply/test/status","Charging");
    api.refresh();
    WAIT(api.mediaAvailable() && api.mediaPlayer()=="Test player");
    VERIFY(api.mediaPlaying() && api.mediaTitle()=="Tandem test" && api.mediaArtist()=="One、Two" &&
           api.mediaAlbum()=="Album" && api.mediaArtUrl().isEmpty() && api.mediaCanNext() && !api.mediaCanPrevious());
    api.media("playPause"); WAIT(!api.mediaPlaying());
    api.media("next");WAIT(backend.next==1);
    api.media("previous"); VERIFY(failed==6);
    VERIFY(bus.unregisterService("org.mpris.MediaPlayer2.test"));
    WAIT(!api.mediaAvailable() && api.mediaTitle().isEmpty() && api.mediaPlayer().isEmpty());
    qInfo()<<"MPRIS metadata, playback, skip, no remote artwork, player exit: OK";
    WAIT(api.volumeAvailable() && api.volume()==53);
    VERIFY(api.volumeReviewAvailable());
    VERIFY(api.outputName()=="Test speakers" && !api.muted());
    api.setVolume(10);api.setVolume(67);api.setMuted(true);
    WAIT(api.volume()==67 && api.muted());
    api.setMuted(false);WAIT(!api.muted());
    write("level","28");write("mute","1");
    api.refreshAudio();
    WAIT(api.volume()==28 && api.muted());
    qputenv("TANDEM_TEST_AUDIO","adjusted");
    api.setVolume(50);
    WAIT(api.volume()==49 && api.muted());
    for (const auto &mode:{"dummy","dummy-label","missing"}) {
        qputenv("TANDEM_TEST_AUDIO",mode);
        api.refreshAudio();
        WAIT(!api.volumeAvailable() && api.volume()==-1 && api.outputName().isEmpty());
        VERIFY(!api.muted());
        qunsetenv("TANDEM_TEST_AUDIO");
        api.refreshAudio();
        WAIT(api.volumeAvailable() && api.volume()==49 && api.muted());
    }
    VERIFY(api.brightnessAvailable() && api.brightness()==50);api.setBrightness(40);WAIT(api.brightness()==40);
    VERIFY(api.batteryAvailable() && api.charging() && api.batteryPercent()==79);
    qputenv("TANDEM_TEST_TOOLS","pactl");
    write("level","38");api.refresh();WAIT(api.volume()==38);
    VERIFY(api.outputName()=="alsa_output.pulse");
    VERIFY(!api.volumeReviewAvailable());
    api.setVolume(56);api.setMuted(true);WAIT(api.volume()==56 && api.muted());
    api.setMuted(false);WAIT(!api.muted());
    qputenv("TANDEM_TEST_AUDIO","dummy");
    api.refreshAudio();WAIT(!api.volumeAvailable());
    qunsetenv("TANDEM_TEST_AUDIO");
    api.refreshAudio();WAIT(api.volumeAvailable() && api.volume()==56);
    qInfo()<<"PipeWire, PulseAudio, mute, brightness, battery: OK";
    WAIT(api.wifiStatus()=="Test Wi-Fi" && api.bluetooth() && api.wifi());
    VERIFY(api.wiredStatus().isEmpty());
    backend.wired=true;api.refresh();
    WAIT(api.wiredStatus()=="enp0s4  ·  链路已连接" && api.wifi());
    backend.ethernetState=30;api.refresh();
    WAIT(api.wiredStatus()=="enp0s4  ·  未连接" && api.wifi());
    backend.wired=false;api.refresh();
    WAIT(api.wiredStatus().isEmpty());
    qInfo()<<"NetworkManager: independent Ethernet and Wi-Fi, unplug, removal: OK";
    auto generation=[&](){return api.deviceRows().first().toMap().value("generation").toInt();};
    const auto headphones=temp.filePath("headphones");
    auto outputs=[&]{
        api.browseDevices("audio");
        WAIT(!api.deviceBusy() && api.deviceRows().size()==2);
        VERIFY(api.deviceRows().at(0).toMap().value("action").toString().isEmpty());
        VERIFY(api.deviceRows().at(1).toMap().value("name")=="Headphones");
    };
    outputs();
    qputenv("TANDEM_TEST_AUDIO","replaced");
    api.chooseDevice(generation(),1,-1);
    WAIT(!api.deviceBusy() && api.deviceStatus().contains("变化"));
    VERIFY(!QFileInfo::exists(headphones));
    qputenv("TANDEM_TEST_AUDIO","ignored");
    outputs();
    api.chooseDevice(generation(),1,-1);
    WAIT(!api.deviceBusy() && api.deviceStatus().contains("未能确认"));
    qunsetenv("TANDEM_TEST_AUDIO");
    outputs();
    const int oldOutputs=generation();
    api.setVolume(4);
    api.chooseDevice(oldOutputs,1,-1);
    WAIT(!api.deviceBusy() && api.outputName()=="usb.headphones");
    VERIFY(QFileInfo::exists(headphones) && api.volume()==56 && generation()!=oldOutputs);
    VERIFY(api.deviceRows().at(1).toMap().value("info")=="当前输出");
    api.chooseDevice(oldOutputs,0,-1);
    VERIFY(!api.deviceBusy());
    api.chooseDevice(generation(),0,-1);
    WAIT(!api.deviceBusy() && api.outputName()=="alsa_output.pulse");
    VERIFY(!QFileInfo::exists(headphones));
    outputs();
    api.chooseDevice(generation(),1,-1);
    api.releaseDevices();
    qputenv("TANDEM_TEST_AUDIO","invalid-list");
    api.browseDevices("audio");
    WAIT(!api.deviceBusy());
    VERIFY(api.deviceRows().isEmpty() && !QFileInfo::exists(headphones));
    qunsetenv("TANDEM_TEST_AUDIO");
    api.releaseDevices();
    qInfo()<<"Default audio output, stale serial, readback, cancelled selection and pending volume: OK";
    auto scan=[&](const QString &kind){
        api.browseDevices(kind);
        WAIT(!api.deviceBusy() && api.deviceRows().size()==1);
    };
    scan("wifi");
    VERIFY(api.deviceRows().first().toMap().value("name")=="Tandem guest");
    WAIT(api.windowSessionActive());
    int prompts=0;
    bool agentReady=false;
    api.setWifiPrompt([&]{++prompts;return agentReady;});
    const int old=generation();
    backend.ssid="Changed";
    api.chooseDevice(old,0,-1);WAIT(!api.deviceBusy());
    VERIFY(backend.activations==0&&api.deviceStatus().contains("变化")&&!prompts);
    scan("wifi");
    api.chooseDevice(old,0,-1);VERIFY(!api.deviceBusy());
    const int connectGeneration=generation();
    api.chooseDevice(connectGeneration,0,-1);WAIT(!api.deviceBusy());
    VERIFY(prompts==1 && !backend.activations && api.deviceStatus().contains("密码窗口不可用"));
    agentReady=true;
    api.chooseDevice(connectGeneration,0,-1);WAIT(!api.deviceBusy());
    VERIFY(prompts==2 && backend.activations==1&&api.deviceStatus().contains("已连接"));
    api.setWifiPrompt({});
    VERIFY(api.deviceRows().size()==1 && api.deviceRows().first().toMap().value("action")=="断开");
    api.chooseDevice(connectGeneration,0,-1);
    VERIFY(!api.deviceBusy() && generation()!=connectGeneration);
    backend.deny=true;
    api.browseDevices("wifi");WAIT(!api.deviceBusy());
    VERIFY(api.deviceRows().isEmpty()&&api.deviceStatus().contains("权限"));
    VERIFY(backend.denied==1);
    backend.deny=false;
    qInfo()<<"Wi-Fi scan, volatile connection, stale target and denied permission: OK";
    auto connectedRow=[&]{
        WAIT(api.windowSessionActive());
        scan("wifi");
        VERIFY(api.deviceRows().first().toMap().value("action")=="断开");
    };
    auto staleLink=[&]{
        api.chooseDevice(generation(),0,-1);WAIT(!api.deviceBusy());
        VERIFY(api.deviceRows().isEmpty() && api.deviceStatus().contains("变化") && !backend.deactivations);
    };
    connectedRow();backend.ap="/other";staleLink();backend.ap="/guest";
    connectedRow();backend.station="/devices/other";staleLink();backend.station="/devices/wlan";
    connectedRow();backend.ssid="Renamed";staleLink();backend.ssid="Changed";
    for (const QString mode:{"close","lock","replace"}) {
        connectedRow();
        backend.holdConnection=true;
        api.chooseDevice(generation(),0,-1);
        WAIT(!backend.held.isEmpty());
        if (mode=="close") api.releaseDevices();
        if (mode=="lock") {backend.locked=true;api.refresh();WAIT(api.locked());}
        if (mode=="replace") backend.active="/replacement"; // Same AP, new connection during verification.
        backend.holdConnection=false;
        VERIFY(bus.send(backend.held.takeFirst()));
        WAIT(!api.deviceBusy());
        VERIFY(!backend.deactivations && api.deviceRows().isEmpty());
        if (mode=="replace") VERIFY(api.deviceStatus().contains("变化"));
        else VERIFY(api.devicePage().isEmpty());
        backend.active="/active";backend.locked=false;api.refresh();
    }
    connectedRow();backend.deny=true;
    api.chooseDevice(generation(),0,-1);WAIT(!api.deviceBusy());
    VERIFY(!backend.deactivations && api.deviceStatus().contains("权限") && backend.active=="/active");
    backend.deny=false;
    connectedRow();backend.deferDisconnect=true;
    const int disconnectGeneration=generation();
    api.chooseDevice(disconnectGeneration,0,-1);
    api.chooseDevice(disconnectGeneration,0,-1);
    WAIT(backend.disconnectReads>0);
    VERIFY(api.deviceBusy() && !api.deviceStatus().contains("已断开"));
    backend.active="/";
    WAIT(!api.deviceBusy() && api.wifiStatus().contains("未连接"));
    VERIFY(api.deviceStatus()=="已断开 Changed" && api.deviceRows().isEmpty());
    api.chooseDevice(disconnectGeneration,0,-1);
    VERIFY(backend.deactivations==1 && backend.activations==1 && !backend.wifiSets && backend.wifi && api.wifi());
    scan("wifi");
    VERIFY(api.deviceRows().first().toMap().value("action")=="连接");
    qInfo()<<"Wi-Fi disconnect: target binding, cancel, lock, denied permission, no radio toggle, delayed readback: OK";
    scan("bluetooth");WAIT(backend.btStarts==backend.btStops);
    api.chooseDevice(generation(),0,-1);WAIT(!api.deviceBusy()&&backend.paired);
    scan("bluetooth");api.chooseDevice(generation(),0,-1);WAIT(!api.deviceBusy()&&backend.connected);
    api.browseDevices("bluetooth");api.releaseDevices();
    WAIT(backend.btStops==3);VERIFY(api.deviceRows().isEmpty()&&api.devicePage().isEmpty());
    qInfo()<<"BlueZ discovery, pair, connect and discovery cleanup: OK";
    auto liveHeadset=[&]{
        WAIT(api.windowSessionActive());
        scan("bluetooth");
        VERIFY(api.deviceRows().first().toMap().value("action")=="断开");
    };
    for (const QString mode:{"address","adapter","paired","gone","deny","cancel","lock"}) {
        liveHeadset();
        const auto saved=backend.btAddress;
        if (mode=="address") backend.btAddress="02:02:03:04:05:06";
        if (mode=="adapter") backend.btAdapter="/org/bluez/hci1";
        if (mode=="paired") backend.paired=false;
        if (mode=="gone") backend.connected=false;
        if (mode=="deny") backend.deny=true;
        backend.holdBt=mode=="cancel" || mode=="lock";
        api.chooseDevice(generation(),0,-1);
        if (backend.holdBt) {
            WAIT(!backend.held.isEmpty());
            if (mode=="cancel") api.releaseDevices();
            else {backend.locked=true;api.refresh();WAIT(api.locked());}
            backend.holdBt=false;
            VERIFY(bus.send(backend.held.takeFirst()));
        }
        WAIT(!api.deviceBusy());
        VERIFY(!backend.btDisconnects && api.deviceRows().isEmpty());
        if (mode=="deny") VERIFY(api.deviceStatus().contains("权限"));
        else if (mode=="cancel" || mode=="lock") VERIFY(api.devicePage().isEmpty());
        else VERIFY(api.deviceStatus().contains("变化"));
        backend.btAddress=saved;backend.btAdapter="/org/bluez/hci0";
        backend.deny=backend.locked=false;backend.connected=backend.paired=true;api.refresh();
    }
    liveHeadset();backend.deferBt=true;
    const int btList=generation();
    api.chooseDevice(btList,0,-1);api.chooseDevice(btList,0,-1);
    WAIT(backend.btDisconnects==1);
    VERIFY(api.deviceBusy() && !api.deviceStatus().contains("已断开"));
    backend.connected=false;
    WAIT(!api.deviceBusy());
    VERIFY(api.deviceStatus()=="已断开 Test headset" && api.deviceRows().isEmpty());
    api.chooseDevice(btList,0,-1);
    VERIFY(!api.deviceBusy() && backend.btDisconnects==1 && backend.paired && !backend.btSets && api.bluetooth());
    qInfo()<<"BlueZ disconnect: service target, cancellation, lock, permission and readback without unpairing: OK";
    bool foreground=true;
    api.setPairingView([&]{return foreground;});
    backend.paired=false;
    auto challenge=[&](QDBusConnection from,QString device,uint number){
        auto request=QDBusMessage::createMethodCall(backend.agentClient,backend.agentPath,
                                                   "org.bluez.Agent1","RequestConfirmation");
        request<<QDBusObjectPath(device)<<number;
        return from.asyncCall(request,3500);
    };
    const QString correct="/org/bluez/hci0/dev_test";
    auto stranger=QDBusConnection::connectToBus(QDBusConnection::SessionBus,"unrelated");
    QString previous;
    WAIT(api.windowSessionActive());
    scan("bluetooth");
    api.chooseDevice(generation(),0,-1);
    WAIT(backend.pairCall.type()==QDBusMessage::MethodCallMessage);
    VERIFY(bus.send(backend.pairCall.createErrorReply("org.bluez.Error.InProgress","Other client")));
    backend.pairCall=QDBusMessage();
    WAIT(!api.deviceBusy() && backend.agentPath.isEmpty());
    VERIFY(!backend.btCancels && api.pairingRequest().isEmpty());
    for(const QString scenario:{"reject","timeout","switch","lock","closed","wrong owner",
                                "wrong device","out of range","alias","address","accept"}){
        WAIT(api.windowSessionActive());
        scan("bluetooth");
        api.chooseDevice(generation(),0,-1);
        WAIT(backend.pairCall.type()==QDBusMessage::MethodCallMessage);
        VERIFY(api.deviceBusy() && api.pairingRequest().isEmpty());
        auto reply=challenge(scenario=="wrong owner"?stranger:bus,
                             scenario=="wrong device"?correct+"2":correct,
                             scenario=="out of range"?1000000u:27u);
        if(scenario.startsWith("wrong") || scenario=="out of range"){
            WAIT(reply.isFinished());
            VERIFY(reply.isError() && api.pairingRequest().isEmpty());
            api.releaseDevices();
        }else{
            WAIT(!api.pairingRequest().isEmpty());
            const auto request=api.pairingRequest();
            const auto id=request.value("id").toString();
            VERIFY(request.size()==4 && request["number"]=="000027" && request["address"]=="05:06");
            VERIFY(!id.isEmpty() && id!=previous);
            api.answerPairing(previous,true);
            previous=id;
            VERIFY(!reply.isFinished() && api.pairingRequest()==request);
            if(scenario=="reject")api.answerPairing(id,false);
            if(scenario=="switch"){foreground=false;api.pairingFocusChanged();}
            if(scenario=="closed")api.releaseDevices();
            if(scenario=="lock"){backend.locked=true;api.refresh();WAIT(api.locked());}
            if(scenario=="alias")backend.btAlias="Another headset";
            if(scenario=="address")backend.btAddress="00:00:00:00:05:06";
            if(scenario=="alias" || scenario=="address" || scenario=="accept"){
                api.answerPairing(id,true);
                api.answerPairing(id,true);
            }
            WAIT(reply.isFinished());
            if(scenario=="accept"){
                VERIFY(!reply.isError() && api.pairingRequest().isEmpty());
                backend.paired=true;
                VERIFY(bus.send(backend.pairCall.createReply()));
                backend.pairCall=QDBusMessage();
            }else VERIFY(reply.isError());
        }
        WAIT(!api.deviceBusy() && backend.agentPath.isEmpty());
        VERIFY(api.pairingRequest().isEmpty() && backend.paired==(scenario=="accept"));
        if(backend.paired)VERIFY(api.deviceStatus()=="已配对 Test headset");
        foreground=true;backend.btAlias="Test headset";backend.btAddress="01:02:03:04:05:06";
        backend.locked=false;api.refresh();
    }
    api.setPairingView({});
    qInfo()<<"PASS BlueZ per-call agent, target, sender, digits, focus, lock, timeout, cancellation and readback";
    qputenv("TANDEM_TEST_TOOLS","pactl,ddcutil");
    const QString connector="sys/class/drm/card0-DP-1/";
    write(connector+"status","connected");
    write(connector+"edid",QByteArray::fromHex("00ffffffffffff00")+QByteArray(120,'a'));
    write("ddc","125");
    VERIFY(QDir().mkpath(temp.filePath("i2c-7")));
    VERIFY(QFile::link(temp.filePath("i2c-7"),temp.filePath(connector+"ddc")));
    scan("external");
    VERIFY(api.deviceRows().first().toMap().value("brightness")==50);
    api.chooseDevice(generation(),0,64);WAIT(!api.deviceBusy());
    VERIFY(api.deviceRows().first().toMap().value("brightness")==64);
    write(connector+"edid",QByteArray::fromHex("00ffffffffffff00")+QByteArray(120,'b'));
    api.chooseDevice(generation(),0,89);WAIT(!api.deviceBusy());
    VERIFY(api.deviceStatus().contains("变化"));
    QFile check(temp.filePath("ddc"));
    VERIFY(check.open(QIODevice::ReadOnly)&&check.readAll()=="160");
    api.releaseDevices();
    qInfo()<<"DDC brightness, readback and replaced display rejection: OK";
    api.setWifi(false);api.setBluetooth(false);
    WAIT(!api.wifi() && !api.bluetooth() && !backend.wifi && !backend.bluetooth);
    qInfo()<<"NetworkManager and BlueZ: OK";
    WAIT(api.canSuspend() && !api.canReboot() && api.lockStatus().contains("系统锁屏"));
    api.power("reboot"); api.power("unsupported"); VERIFY(failed==8);
    verifyPower(api,backend,bus,failed);
    api.lock(); WAIT(api.locked() && success==1 && backend.saver==1);
    backend.locked=false;api.refresh();WAIT(!api.locked());
    qInfo()<<"Private login1 and ScreenSaver: OK";
    qputenv("TANDEM_VM_PAUSE","1");
    VERIFY(!api.vmPause());
    qunsetenv("TANDEM_VM_PAUSE");
    qputenv("TANDEM_LOCKER","swaylock");qputenv("WAYLAND_DISPLAY","wayland-test");
    qputenv("TANDEM_TEST_TOOLS","swaylock");
    api.refresh();api.lock(true);WAIT(success==2 && api.locked());WAIT(!api.locked());
    qputenv("TANDEM_TEST_LOCK_FAIL","1");
    api.lock();WAIT(rejected==2 && !api.locked());
    qInfo()<<"swaylock readiness, exit and failure: OK";
    verifySwaySleep(api,backend,bus);
    qputenv("TANDEM_TEST_TOOLS","wpctl");
    api.refreshAudio();WAIT(api.outputName()=="Test speakers");
    const int before=failed;
    qputenv("TANDEM_TEST_AUDIO","switched");
    api.setVolume(9);
    WAIT(failed==before+1 && api.outputName()=="Headphones");
    VERIFY(api.volume()==56);
    qInfo()<<"Audio external changes, adjusted readback, missing and dummy sinks, reused node ID: OK";
    qputenv("TANDEM_TEST_AUDIO","slow");
    bool stopped=false;
    {
        SystemServices probe;
        probe.refreshAudio();
        auto *process=probe.findChild<QProcess*>();
        VERIFY(process && process->waitForStarted(1500));
        QObject::connect(process,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),
                         &app,[&](int,QProcess::ExitStatus){stopped=true;});
    }
    VERIFY(stopped);
    qInfo()<<"Transient device probe stopped before desktop exit: OK";
}
