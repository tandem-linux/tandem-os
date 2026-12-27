// Only started by window-actions.sh on a private D-Bus, never on a login bus.
#include <QtCore/QCoreApplication>
#include <QtDBus/QDBusObjectPath>
#include <QtDBus/QDBusConnection>
#include <QtDBus/QDBusVirtualObject>
#include <QtDBus/QDBusMessage>

class Login final : public QDBusVirtualObject {
    QString mode="unknown";
    enum class SleepReport { Normal, Missing, Invalid };
    SleepReport sleepReport=SleepReport::Normal;
    bool preparingForSleep=false, preparingForShutdown=false;
    // Private fake login1 only. Keep a real pending GetAll reply until the
    // harness has moved the confirmation to a different display mode.
    bool holding=false;
    QList<QDBusMessage> replies;
    bool setPower(const QDBusMessage &m,const QDBusConnection &bus){
        const auto invalid=[&]{
            return bus.send(m.createErrorReply("org.freedesktop.DBus.Error.InvalidArgs",
                                               "Expected one known power fixture mode"));
        };
        if(m.signature()!="s")return invalid();
        const QString action=m.arguments().first().toString();
        QString signal;
        const bool on=action.endsWith("-on");
        if(action=="sleep-on" || action=="sleep-off"){
            preparingForSleep=on;
            signal="PrepareForSleep";
        }else if(action=="shutdown-on" || action=="shutdown-off"){
            preparingForShutdown=on;
            signal="PrepareForShutdown";
        }else if(action=="silent-sleep-on" || action=="silent-sleep-off"){
            preparingForSleep=on;
        }else if(action=="missing"){
            sleepReport=SleepReport::Missing;
        }else if(action=="invalid"){
            sleepReport=SleepReport::Invalid;
        }else if(action=="normal"){
            sleepReport=SleepReport::Normal;
        }else return invalid();
        if(!signal.isEmpty()){
            auto notify=QDBusMessage::createSignal("/org/freedesktop/login1",
                                                  "org.freedesktop.login1.Manager",signal);
            notify<<on;
            bus.send(notify);
        }
        return bus.send(m.createReply());
    }
    QString introspect(const QString &) const override {return {};}
    bool handleMessage(const QDBusMessage&m,const QDBusConnection&bus) override{
        if(m.member()=="GetSessionByPID")
            return bus.send(m.createReply(QVariant::fromValue(QDBusObjectPath("/session"))));
        if(m.path()=="/org/freedesktop/login1" && m.interface()=="org.freedesktop.DBus.Properties" &&
           m.member()=="GetAll" && m.arguments().value(0).toString()=="org.freedesktop.login1.Manager"){
            // Keep manager snapshots live while the session reply is held.
            QVariantMap state{{"PreparingForShutdown",preparingForShutdown}};
            if(sleepReport==SleepReport::Normal)state["PreparingForSleep"]=preparingForSleep;
            if(sleepReport==SleepReport::Invalid)state["PreparingForSleep"]=QStringLiteral("false");
            return bus.send(m.createReply(state));
        }
        if(m.member()=="GetAll" && m.arguments().value(0).toString()=="org.freedesktop.login1.Session"){
            QVariantMap state{{"Active",mode!="inactive"},{"Type",mode=="tty"?"tty":"wayland"},{"Remote",mode=="remote"}};
            if(mode!="unknown")state["LockedHint"]=mode=="locked";
            // Class-only failures keep all the other local login fields valid.
            // The existing "unknown" fixture still means a missing LockedHint.
            if(mode=="class-invalid-type")state["Class"]=true;
            else if(mode!="class-missing")
                state["Class"]=mode.startsWith("class-")?mode.mid(6):QStringLiteral("user");
            if(holding && replies.size()<8){
                m.setDelayedReply(true);
                replies.push_back(m.createReply(state));
                return true;
            }
            return bus.send(m.createReply(state));
        }
        if(m.path()=="/session" && m.interface()=="org.tandem.Test" && m.member()=="SetPower")
            return setPower(m,bus);
        if(m.interface()=="org.tandem.Test" && m.member()=="HoldChecks"){
            holding=true;
            return bus.send(m.createReply());
        }
        if(m.interface()=="org.tandem.Test" && m.member()=="ReleaseChecks"){
            holding=false;
            const int count=replies.size();
            for(const auto &reply:replies)bus.send(reply);
            replies.clear();
            return bus.send(m.createReply(QVariant::fromValue(count)));
        }
        if(m.interface()=="org.tandem.Test" && m.member()=="SetSilentGreeter"){
            // A property signal may be delayed behind the next GetAll.
            // Only the private regression can change this mock session.
            mode="class-greeter";
            return bus.send(m.createReply());
        }
        if(m.interface()=="org.tandem.Test" && m.member()=="SetState"){
            const auto previous=mode;
            mode=m.arguments().value(0).toString();
            auto notify=QDBusMessage::createSignal("/session","org.freedesktop.DBus.Properties","PropertiesChanged");
            const auto classMode=[](const QString &s){return s=="active" || s.startsWith("class-");};
            const bool classOnly=previous!=mode && classMode(previous) && classMode(mode);
            const QStringList fields=classOnly ? QStringList{"Class"} : QStringList{"Active","LockedHint","Type","Remote","Class"};
            notify<<QString("org.freedesktop.login1.Session")<<QVariantMap()<<fields;
            bus.send(notify);
            return bus.send(m.createReply());
        }
        return false;
    }
};
int main(int argc,char**argv){
    if(qgetenv("TANDEM_WINDOW_TEST")!="isolated"||qgetenv("DBUS_SESSION_BUS_ADDRESS").isEmpty()||
       qgetenv("DBUS_SYSTEM_BUS_ADDRESS")!=qgetenv("DBUS_SESSION_BUS_ADDRESS"))return 2;
    QCoreApplication a(argc,argv);
    Login login;
    auto bus=QDBusConnection::sessionBus();
    if(!bus.registerVirtualObject("/",&login,QDBusConnection::SubPath)||
       !bus.registerService("org.freedesktop.login1"))return 3;
    return a.exec();
}
