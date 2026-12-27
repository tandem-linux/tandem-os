#pragma once
#include <QtDBus/QDBusConnection>
#include <QtDBus/QDBusContext>
#include <QtDBus/QDBusMessage>
#include <QHash>
#include <QSet>
#include <QStringList>
#include <QTimer>
#include <QVariantMap>

// A passive guest on an existing desktop. A dedicated tandem session may
// explicitly claim the freedesktop notification service if nobody owns it.
// Never request replacement, launch commands, or load caller supplied images.
class NotificationService final : public QObject, protected QDBusContext {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface","org.freedesktop.Notifications")
    Q_PROPERTY(bool active READ active CONSTANT)
    struct Actions {
        uint revision=0;
        bool hasDefault=false, resident=false;
        QStringList keys,labels;
    };
    struct Entry { QString owner; QTimer *timeout; Actions actions; };
    QHash<uint,Entry> entries;
    uint serial=0,revision=0;
    bool registered=false,locked=false;
    const QString interface="org.freedesktop.Notifications", path="/org/freedesktop/Notifications";

    Actions parse(const QStringList &pairs,bool resident) {
        Actions a;
        if (locked || pairs.isEmpty() || pairs.size()>64 || pairs.size()%2) return {};
        QSet<QString> seen;
        for (int i=0;i<pairs.size();i+=2) {
            const auto &key=pairs[i];
            if (key.isEmpty() || key.size()>256 || seen.contains(key)) return {};
            seen.insert(key);
            if (key=="default") { a.hasDefault=true; continue; }
            // Keep a bounded set of fully displayed plain text buttons.
            const auto label=pairs[i+1].simplified();
            if (a.keys.size()>=3 || label.isEmpty() || label.size()>48) continue;
            bool safe=true;
            for (const auto c:label)
                if (c.category()==QChar::Other_Control || c.category()==QChar::Other_Format) safe=false;
            if (!safe) continue;
            a.keys.append(key);
            a.labels.append(label);
        }
        if (!a.hasDefault && a.keys.isEmpty()) return {};
        a.resident=resident;
        do { a.revision=++revision; } while(!a.revision);
        return a;
    }
    // Export the standard signals for introspection, but send each signal
    // directly to its unique sender. A Qt signal emission would broadcast.
    bool sendTo(const QString &owner,const QString &name,uint id,const QVariant &value) {
        auto msg=QDBusMessage::createTargetedSignal(owner,path,interface,name);
        msg<<id<<value;
        return QDBusConnection::sessionBus().send(msg);
    }
    void revoke(const QString &owner) {
        for (auto id:entries.keys()) {
            auto it=entries.find(id);
            if (it==entries.end() || !it->actions.revision || (!owner.isEmpty() && it->owner!=owner))continue;
            it->actions={};
            emit actionsRevoked(id);
        }
    }
    void remove(uint id,uint reason) {
        auto i=entries.find(id);
        if(i==entries.end())return;
        const auto owner=i->owner;
        i->timeout->deleteLater();
        entries.erase(i);
        emit expired(id,reason);
        sendTo(owner,"NotificationClosed",id,reason);
    }
private slots:
    void ownerChanged(const QString &name,const QString &,const QString &current) {
        if(name.startsWith(':') && current.isEmpty()) revoke(name);
    }
public:
    explicit NotificationService(bool requested) {
        if(!requested)return;
        auto bus=QDBusConnection::sessionBus();
        if(!bus.isConnected()||!bus.registerObject(path,this,
            QDBusConnection::ExportScriptableSlots|QDBusConnection::ExportScriptableSignals))return;
        registered=bus.connect("org.freedesktop.DBus","/org/freedesktop/DBus","org.freedesktop.DBus",
                               "NameOwnerChanged",this,SLOT(ownerChanged(QString,QString,QString))) &&
                   bus.registerService(interface);
        if(!registered)bus.unregisterObject(path);
    }
    bool active() const { return registered; }
    Q_INVOKABLE void dismiss(uint id){ remove(id,2); }
    Q_INVOKABLE void revokeActions(){ revoke({}); }
    Q_INVOKABLE void setLocked(bool value){ locked=value; if(locked)revokeActions(); }
    Q_INVOKABLE QVariantMap actions(uint id) const {
        const auto it=entries.constFind(id);
        if(it==entries.cend() || !it->actions.revision)return {};
        const auto &a=it->actions;
        return {{"revision",a.revision},{"hasDefault",a.hasDefault},{"labels",a.labels}};
    }
    Q_INVOKABLE bool invoke(uint id,uint version,int index) {
        const auto it=entries.constFind(id);
        if(locked || !version || it==entries.cend() || it->actions.revision!=version ||
           (it->timeout->isActive() && it->timeout->remainingTime()==0))return false;
        const auto &a=it->actions;
        const auto key=index==-1 && a.hasDefault ? QStringLiteral("default") : a.keys.value(index);
        if(key.isEmpty() || !sendTo(it->owner,"ActionInvoked",id,key))return false;
        if(!a.resident)remove(id,2);
        return true;
    }
signals:
    Q_SCRIPTABLE void NotificationClosed(uint id,uint reason);
    Q_SCRIPTABLE void ActionInvoked(uint id,QString actionKey);
    void actionsRevoked(uint id);
    void posted(uint id,QString source,QString title,QString text,int progress,bool transient);
    void expired(uint id,uint reason);
public slots:
    Q_SCRIPTABLE QStringList GetCapabilities() const {return {QStringLiteral("body"),QStringLiteral("actions")};}
    Q_SCRIPTABLE QString GetServerInformation(QString &vendor,QString &version,QString &spec) const {
        vendor="tandem"; version="2.0"; spec="1.2"; return "tandem OS";
    }
    Q_SCRIPTABLE void CloseNotification(uint id){
        if(entries.contains(id)&&message().service()==entries[id].owner)remove(id,3);
    }
    Q_SCRIPTABLE uint Notify(const QString &app,uint replaces,const QString &,
                             const QString &summary,const QString &body,const QStringList &pairs,
                             const QVariantMap &hints,int timeout) {
        const auto caller=message().service();
        uint id=replaces;
        if(!id||!entries.contains(id)||entries[id].owner!=caller){
            if(entries.size()>=100)remove(entries.constBegin().key(),1);
            do {id=++serial;}while(!id||entries.contains(id));
            auto *clock=new QTimer(this);
            clock->setSingleShot(true);
            connect(clock,&QTimer::timeout,this,[this,id]{remove(id,1);});
            entries.insert(id,{caller,clock,{}});
        }
        auto &entry=entries[id];
        entry.actions=parse(pairs,hints.value("resident").toBool());
        entry.timeout->stop();
        if(timeout!=0)entry.timeout->start(timeout<0?5500:qBound(1,timeout,86400000));
        bool ok=false;
        const auto value=hints.value("value").toInt(&ok);
        emit posted(id,app.simplified().left(48),summary.simplified().left(100),body.simplified().left(550),
                    ok?qBound(0,value,100):-1,hints.value("transient").toBool());
        return id;
    }
};
