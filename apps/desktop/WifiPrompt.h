#pragma once
#include "SystemServices.h"
#include <QElapsedTimer>
#include <QFileInfo>
#include <QProcess>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QPointer>
#include <QWindow>
#include <sys/stat.h>

// The stock NetworkManager agent owns the dialog and all secret exchange.
// Only a deliberate connection request can temporarily leave fullscreen.
// Never match window titles or put user-supplied strings in sway commands.
class WifiPrompt final : public QObject {
    SystemServices &services;
    QWindow *const desktop;
    QProcess agent;
    QTimer poll;
    QElapsedTimer elapsed,restart;
    int restoreId=0,workspaceId=0;
    bool pending=false,reading=false;
    static constexpr auto applet="/usr/bin/nm-applet";
    static constexpr auto sway="/usr/bin/swaymsg";

    struct Surface {
        int id=0,workspace=0,fullscreen=0;
        bool focused=false,visible=false;
    };
    struct Windows {
        Surface shell,dialog;
        int shells=0,dialogs=0;
        void visit(const QJsonObject &n,qint64 pid,int workspace=0){
            const int id=n.value("id").toInt();
            if(n.value("type")=="workspace")workspace=id;
            const auto owner=n.value("pid").toVariant().toLongLong();
            const auto app=n.value("app_id").toString();
            const Surface view{id,workspace,n.value("fullscreen_mode").toInt(),
                               n.value("focused").toBool(),n.value("visible").toBool()};
            if(owner==QCoreApplication::applicationPid() && app=="tandem-os"){
                shell=view;
                ++shells;
            }
            if(pid>0 && owner==pid && app=="nm-applet"){
                dialog=view;
                ++dialogs;
            }
            for(const auto name:{"nodes","floating_nodes"})
                for(const auto child:n.value(name).toArray())visit(child.toObject(),pid,workspace);
        }
    };
    bool available() const {
        struct stat socket{};
        return qgetenv("TANDEM_WIFI_AGENT")=="1" &&
            qgetenv("TANDEM_SESSION_DIR")=="/opt/tandem/session" &&
            stat(qgetenv("SWAYSOCK").constData(),&socket)==0 && S_ISSOCK(socket.st_mode) &&
            socket.st_uid==getuid() && QFileInfo(applet).isExecutable() && QFileInfo(sway).isExecutable();
    }
    void session(){
        const bool active=services.windowSessionActive() && services.wifi() && services.devicePage()=="wifi";
        if(restoreId && !poll.isActive() && services.windowSessionActive()){
            elapsed.restart();
            poll.start(150);
        }
        if(!active){
            cancel();
            return;
        }
        if(agent.state()==QProcess::NotRunning && (!restart.isValid() || restart.elapsed()>1500)){
            restart.start();
            agent.start(applet,QStringList{"--indicator"});
        }
    }
    void cancel(){
        pending=false;
        if(agent.state()!=QProcess::NotRunning){
            agent.terminate();
            restart.invalidate();
        }
        if(!restoreId || !services.windowSessionActive())poll.stop();
    }
    bool requested(){
        if(!desktop->isActive() || !services.windowSessionActive() || pending || restoreId ||
           agent.state()!=QProcess::Running)return false;
        pending=true;
        elapsed.restart();
        poll.start(150);
        return true;
    }
    void run(const QStringList &args,std::function<void(bool,QByteArray)> done){
        reading=true;
        auto *p=new QProcess(this);
        p->setStandardInputFile(QProcess::nullDevice());
        p->setStandardErrorFile(QProcess::nullDevice());
        QTimer::singleShot(2000,p,[p]{p->kill();});
        connect(p,&QProcess::errorOccurred,this,[this,p,done](QProcess::ProcessError err){
            if(err!=QProcess::FailedToStart)return;
            p->deleteLater();
            reading=false;
            done(false,{});
        });
        connect(p,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),this,
            [this,p,done](int code,QProcess::ExitStatus status){
                p->deleteLater();
                reading=false;
                done(status==QProcess::NormalExit && code==0,p->readAllStandardOutput());
            });
        p->start(sway,args);
    }
    void update(){
        if(reading || !services.windowSessionActive())return;
        if(!pending && !restoreId)return poll.stop();
        run({"-r","-t","get_tree"},[this](bool ok,QByteArray raw){
            if(!services.windowSessionActive())return;
            Windows w;
            if(ok)w.visit(QJsonDocument::fromJson(raw).object(),agent.processId());
            const auto &s=w.shell;
            const auto &a=w.dialog;
            const bool ours=w.shells==1 && s.id>0 && s.workspace>0;
            if(restoreId){
                if(elapsed.elapsed()>105000)return restored();
                if(!ours || s.id!=restoreId || s.workspace!=workspaceId)return;
                if(w.dialogs){
                    if(elapsed.elapsed()>95000)cancel();
                    return;
                }
                // If the user switched away, wait until they return.
                if(!s.focused || !s.visible)return;
                if(s.fullscreen==1)return restored();
                run({"-q",QString("[con_id=%1] fullscreen enable").arg(restoreId)},
                    [this](bool success,QByteArray){if(success)restored();});
                return;
            }
            if(!pending)return;
            if(elapsed.elapsed()>8000 || !desktop->isActive() || agent.state()!=QProcess::Running)
                return cancel();
            if(!services.wifi() || services.devicePage()!="wifi")return cancel();
            if(!ours || !s.focused || !s.visible || s.fullscreen!=1 ||
               w.dialogs!=1 || a.id<=0 || a.workspace!=s.workspace)return;
            restoreId=s.id;
            workspaceId=s.workspace;
            pending=false;
            poll.start(400);
            run({"-q",QString("[con_id=%1] floating enable, move position center; "
                              "[con_id=%2] fullscreen disable; [con_id=%1] focus").arg(a.id).arg(s.id)},
                [this](bool success,QByteArray){if(!success)cancel();});
        });
    }
    void restored(){
        restoreId=workspaceId=0;
        poll.stop();
    }
public:
    WifiPrompt(QWindow *view,SystemServices &system):QObject(view),services(system),desktop(view){
        QPointer<WifiPrompt> self=this;
        services.setWifiPrompt([self]{return self && self->requested();});
        if(!available())return;
        auto env=QProcessEnvironment::systemEnvironment();
        env.insert("GDK_BACKEND","wayland");
        env.insert("LC_ALL","zh_CN.UTF-8");
        env.insert("LANGUAGE","zh_CN");
        agent.setProcessEnvironment(env);
        agent.setStandardInputFile(QProcess::nullDevice());
        agent.setStandardOutputFile(QProcess::nullDevice());
        agent.setStandardErrorFile(QProcess::nullDevice());
        connect(&poll,&QTimer::timeout,this,&WifiPrompt::update);
        connect(&services,&SystemServices::windowSessionChanged,this,&WifiPrompt::session);
        connect(&services,&SystemServices::changed,this,&WifiPrompt::session);
        session();
    }
    ~WifiPrompt() override {
        if(agent.state()!=QProcess::NotRunning){
            agent.terminate();
            agent.waitForFinished(250);
        }
    }
};
