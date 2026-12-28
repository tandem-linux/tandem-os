#pragma once
#include "SystemServices.h"
#include <QCryptographicHash>
#include <QDir>
#include <QFileInfo>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QPointer>
#include <QProcess>
#include <QQuickWindow>
#include <QSettings>
#include <QTimer>
#include <QUuid>

// One foreground review, one saved calendar row and one private ACI process.
// The provider only sees this row's summary, wall time and opaque identity.
class CalendarFileSession final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    SystemServices &system;
    const bool enabled;
    const QString base=QCoreApplication::applicationDirPath();
    QPointer<QQuickItem> owner;
    QProcess *child=nullptr;
    QTimer timer;
    QJsonObject selected;
    int index=-1;
    QString operation,permitted,waiting;
    bool current() const {
        if(!owner || !owner->isVisible() || !owner->isEnabled() || !owner->window() ||
           owner->window()!=QGuiApplication::focusWindow() || !system.windowSessionActive() ||
           QGuiApplication::applicationState()!=Qt::ApplicationActive)return false;
        auto *focus=owner->window()->activeFocusItem();
        if(!focus || (owner!=focus && !owner->isAncestorOf(focus)))return false;
        QSettings data(QSettings::IniFormat,QSettings::UserScope,"tandem","desktop");
        data.sync();
        const auto tasks=QJsonDocument::fromJson(data.value("widgets").toString().toUtf8())
                             .object()["tasks"].toArray();
        if(data.status()!=QSettings::NoError || index<0 || index>=tasks.size())return false;
        int matches=0;
        for(int i=0;i<tasks.size();++i){
            const auto row=tasks.at(i).toObject();
            const QJsonObject event{{"date",row["date"]},{"time",row["time"].toString()},
                                    {"text",row["text"]},{"id",row["assistantId"].toString()},
                                    {"revision",row["assistantRevision"].toString()}};
            if(event==selected)++matches;
            else if(i==index)return false;
        }
        // Identical legacy rows have no persistent IDs. Don't guess which
        // receipt belongs to which reminder.
        return matches==1;
    }
    void fail(){
        stop();
        emit result("error",{},{});
    }
    void send(const QJsonObject &record){
        const auto line=QJsonDocument(record).toJson(QJsonDocument::Compact)+'\n';
        timer.start(18000);
        if(line.size()>4096 || !child || child->write(line)!=line.size())fail();
    }
    void receive(){
        if(!child)return;
        if(child->bytesAvailable()>512)return fail();
        if(!child->canReadLine())return;
        const auto msg=QJsonDocument::fromJson(child->readLine(513)).object();
        const QString id=msg["op_id"].toString(), status=msg["status"].toString();
        if(msg.size()!=2 || child->bytesAvailable() || waiting.isEmpty() || !current() ||
           QUuid(id).isNull() || QUuid(id).toString(QUuid::WithoutBraces)!=id ||
           (!operation.isEmpty() && operation!=id))return fail();
        QString state=status;
        if(waiting=="check" && (status=="draft" || status=="created")){
            operation=id;
            permitted=status=="draft"?"export":"archive";
            timer.start(60000);
        }else if(waiting=="export" && status=="created")state="saved";
        else if(status!="undone" && status!="changed" && status!="interrupted")return fail();
        waiting.clear();
        const auto path=QDir::homePath()+"/Documents/Tandem/Calendar/"+
                        (state=="undone"?"archive/":"")+id+".ics";
        if(permitted.isEmpty())stop();
        emit result(state,id,path);
    }
public:
    CalendarFileSession(SystemServices &services,bool regular):system(services),enabled(regular){
        timer.setSingleShot(true);
        timer.setTimerType(Qt::PreciseTimer);
        connect(&timer,&QTimer::timeout,this,&CalendarFileSession::fail);
        connect(&system,&SystemServices::taskSessionInvalidated,this,[this]{if(child)fail();});
        connect(&system,&SystemServices::windowSessionChanged,this,[this]{
            if(child && !system.windowSessionActive())fail();
        });
        connect(qGuiApp,&QGuiApplication::focusWindowChanged,this,[this](QWindow *window){
            if(child && (!owner || !window || owner->window()!=window))fail();
        });
    }
    ~CalendarFileSession() override {
        stop();
        for(auto *p:findChildren<QProcess *>(QString(),Qt::FindDirectChildrenOnly)){
            if(p->state()!=QProcess::NotRunning && !p->waitForFinished(1800)){
                p->kill();p->waitForFinished(500);
            }
        }
    }
    bool available() const {
        return enabled && QFileInfo("/usr/bin/python3").isExecutable() &&
               QFileInfo(base+"/aci-manager").isExecutable() &&
               QFileInfo(base+"/tools/calendar_file.py").isFile() &&
               QFileInfo(base+"/tools/private_aci.py").isFile() &&
               (QFileInfo(base+"/sdk/python/markdown_tasks.py").isFile() ||
                QFileInfo(base+"/../../services/aci/sdk/python/markdown_tasks.py").isFile());
    }
    Q_INVOKABLE void stop(){
        owner.clear();selected={};index=-1;
        operation.clear();permitted.clear();waiting.clear();
        timer.stop();
        if(!child)return;
        auto *p=child;
        child=nullptr;
        p->disconnect(this);
        p->closeWriteChannel();
        if(p->state()==QProcess::NotRunning)p->deleteLater();
        else {
            connect(p,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),p,&QObject::deleteLater);
            QTimer::singleShot(2500,p,[p]{if(p->state()!=QProcess::NotRunning)p->kill();});
        }
    }
    Q_INVOKABLE void preview(QQuickItem *view,int row,const QVariantMap &event){
        stop();
        owner=view;index=row;selected=QJsonObject::fromVariantMap(event);
        if(!available() || !current())return fail();
        auto data=selected;
        const auto identity=QJsonDocument(QJsonArray{data.take("id"),data.take("revision")});
        data["source"]=QString::fromLatin1(QCryptographicHash::hash(
            identity.toJson(QJsonDocument::Compact),QCryptographicHash::Sha256).toHex());
        child=new QProcess(this);
        QProcessEnvironment env;
        env.insert("PATH","/usr/bin:/bin");
        env.insert("LANG","C.UTF-8");
        env.insert("HOME",QDir::homePath());
        child->setProcessEnvironment(env);
        child->setWorkingDirectory("/");
        child->setStandardErrorFile(QProcess::nullDevice());
        connect(child,&QProcess::readyReadStandardOutput,this,&CalendarFileSession::receive);
        connect(child,&QProcess::errorOccurred,this,[this](QProcess::ProcessError){fail();});
        connect(child,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,[this]{
            auto *old=child;
            receive();
            if(child && old==child)fail();
        });
        waiting="check";
        child->start("/usr/bin/python3",{"-IB",base+"/tools/calendar_file.py"});
        send(data);
    }
    Q_INVOKABLE void confirm(const QString &op,const QString &action){
        if(!child || op!=operation || action!=permitted || action.isEmpty() ||
           !timer.isActive() || !current())return fail();
        permitted.clear();
        QPointer<CalendarFileSession> self(this);
        QPointer<QProcess> broker(child);
        system.checkWindowSession([self,broker,op,action](bool ok){
            if(!self || !broker || self->child!=broker)return;
            if(!ok || !self->timer.isActive() || !self->current())return self->fail();
            self->waiting=action;
            self->send({{"op_id",op},{"confirm",action}});
        });
    }
signals:
    void result(QString status,QString id,QString path);
};
