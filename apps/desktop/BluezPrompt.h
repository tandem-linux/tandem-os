#pragma once

#include <QtDBus/QDBusConnection>
#include <QtDBus/QDBusMessage>
#include <QtDBus/QDBusVirtualObject>
#include <QtDBus/QDBusObjectPath>
#include <functional>

// A temporary Agent1 on the same connection as Device1.Pair. Never ask for
// default-agent privileges or authorize a device/service implicitly.
class BluezPrompt final : public QDBusVirtualObject {
    QDBusMessage question;
    QString owner,device,object;
    bool requested=false,asked=false;
    std::function<void(uint)> present;
    std::function<void()> canceled;
    QString introspect(const QString &) const override {
        return "<interface name=\"org.bluez.Agent1\">"
               "<method name=\"RequestConfirmation\"><arg type=\"o\" direction=\"in\"/>"
               "<arg type=\"u\" direction=\"in\"/></method>"
               "<method name=\"Cancel\"/><method name=\"Release\"/></interface>";
    }
    bool handleMessage(const QDBusMessage &m,const QDBusConnection &bus) override {
        const auto reject=[&]{
            return bus.send(m.createErrorReply("org.bluez.Error.Rejected","Not available"));
        };
        if(!active() || m.interface()!="org.bluez.Agent1" || m.type()!=QDBusMessage::MethodCallMessage ||
           m.service()!=owner || m.path()!=object)return reject();
        if((m.member()=="Release" || m.member()=="Cancel") && m.signature().isEmpty()){
            bus.send(m.createReply());
            // BlueZ has withdrawn the request. Never reply to it afterwards.
            question=QDBusMessage();
            const auto stop=canceled;
            stop();
            return true;
        }
        if(!requested || asked || m.member()!="RequestConfirmation" || m.signature()!="ou" ||
           m.arguments().at(0).value<QDBusObjectPath>().path()!=device ||
           m.arguments().at(1).toUInt()>999999 || !m.isReplyRequired())return reject();
        m.setDelayedReply(true);
        question=m;
        asked=true;
        const auto show=present;
        show(m.arguments().at(1).toUInt());
        return true;
    }
public:
    bool active() const {return !object.isEmpty();}
    bool waiting() const {return question.type()==QDBusMessage::MethodCallMessage;}
    bool open(QDBusConnection bus,QString server,QString path,QString endpoint,
              std::function<void(uint)> show,std::function<void()> stop) {
        if(active() || !server.startsWith(':') || !bus.registerVirtualObject(endpoint,this))return false;
        owner=server;device=path;object=endpoint;
        present=std::move(show);canceled=std::move(stop);
        asked=requested=false;
        return true;
    }
    void start(){requested=true;}
    bool confirm(const QDBusConnection &bus){
        if(!waiting())return false;
        const bool sent=bus.send(question.createReply());
        if(sent)question=QDBusMessage();
        return sent;
    }
    void close(QDBusConnection bus,bool cancel){
        if(!active())return;
        bus.unregisterObject(object);
        if(waiting()){
            bus.send(question.createErrorReply("org.bluez.Error.Rejected","Canceled"));
            question=QDBusMessage();
        }
        if(cancel && requested)
            bus.send(QDBusMessage::createMethodCall(owner,device,"org.bluez.Device1","CancelPairing"));
        // This is queued after RegisterAgent on the same connection, even
        // when the user closed the panel before registration completed.
        auto remove=QDBusMessage::createMethodCall(owner,"/org/bluez","org.bluez.AgentManager1","UnregisterAgent");
        remove<<QDBusObjectPath(object);
        bus.send(remove);
        object.clear();owner.clear();device.clear();
        present={};canceled={};
    }
};
