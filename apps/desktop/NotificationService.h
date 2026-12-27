#pragma once
#include <QtDBus/QDBusConnection>
#include <QtDBus/QDBusContext>
#include <QtDBus/QDBusMessage>
#include <QHash>
#include <QTimer>
#include <QVariantMap>

// A passive guest on an existing desktop. A dedicated tandem session may
// explicitly claim the freedesktop notification service if nobody owns it.
// Never request replacement, launch commands, or load caller supplied images.
class NotificationService final : public QObject, protected QDBusContext {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface","org.freedesktop.Notifications")
    Q_PROPERTY(bool active READ active CONSTANT)
    struct Entry { QString owner; QTimer *timeout; };
    QHash<uint,Entry> entries;
    uint serial=0;
    bool registered=false;
    void remove(uint id,uint reason) {
        auto i=entries.find(id);
        if(i==entries.end())return;
        i->timeout->deleteLater();
        entries.erase(i);
        emit expired(id,reason);
        emit NotificationClosed(id,reason);
    }
public:
    explicit NotificationService(bool requested) {
        if(!requested)return;
        auto bus=QDBusConnection::sessionBus();
        const auto path=QStringLiteral("/org/freedesktop/Notifications");
        if(!bus.isConnected()||!bus.registerObject(path,this,
            QDBusConnection::ExportScriptableSlots|QDBusConnection::ExportScriptableSignals))return;
        registered=bus.registerService("org.freedesktop.Notifications");
        if(!registered)bus.unregisterObject(path);
    }
    bool active() const { return registered; }
    Q_INVOKABLE void dismiss(uint id){ remove(id,2); }
signals:
    Q_SCRIPTABLE void NotificationClosed(uint id,uint reason);
    void posted(uint id,QString source,QString title,QString text,int progress,bool transient);
    void expired(uint id,uint reason);
public slots:
    Q_SCRIPTABLE QStringList GetCapabilities() const {return {QStringLiteral("body")};}
    Q_SCRIPTABLE QString GetServerInformation(QString &vendor,QString &version,QString &spec) const {
        vendor="tandem"; version="2.0"; spec="1.2"; return "tandem OS";
    }
    Q_SCRIPTABLE void CloseNotification(uint id){
        if(entries.contains(id)&&message().service()==entries[id].owner)remove(id,3);
    }
    Q_SCRIPTABLE uint Notify(const QString &app,uint replaces,const QString &,
                             const QString &summary,const QString &body,const QStringList &,
                             const QVariantMap &hints,int timeout) {
        const auto caller=message().service();
        uint id=replaces;
        if(!id||!entries.contains(id)||entries[id].owner!=caller){
            if(entries.size()>=100)remove(entries.constBegin().key(),1);
            do {id=++serial;}while(!id||entries.contains(id));
            auto *clock=new QTimer(this);
            clock->setSingleShot(true);
            connect(clock,&QTimer::timeout,this,[this,id]{remove(id,1);});
            entries.insert(id,{caller,clock});
        }
        auto &entry=entries[id];
        entry.timeout->stop();
        if(timeout!=0)entry.timeout->start(timeout<0?5500:qBound(1,timeout,86400000));
        bool ok=false;
        const auto value=hints.value("value").toInt(&ok);
        emit posted(id,app.simplified().left(48),summary.simplified().left(100),body.simplified().left(550),
                    ok?qBound(0,value,100):-1,hints.value("transient").toBool());
        return id;
    }
};
