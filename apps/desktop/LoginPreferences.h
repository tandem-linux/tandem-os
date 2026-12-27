#pragma once
#include "SystemServices.h"
#include "PlanningPreference.h"
#include <QFileInfo>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSaveFile>
#include <QWindow>
#include <sys/stat.h>

// Created only for the installed SDDM session. The system password program
// owns its own terminal. No credential, username or command comes from QML.
class LoginPreferences final : public QObject {
    Q_OBJECT
    Q_PROPERTY(int activeMinutes READ activeMinutes CONSTANT)
    Q_PROPERTY(int minutes READ minutes NOTIFY changed)
    Q_PROPERTY(bool hasTool READ hasTool CONSTANT)
    Q_PROPERTY(bool hasTerminal READ hasTerminal CONSTANT)
    Q_PROPERTY(bool working READ working NOTIFY changed)
    Q_PROPERTY(bool viewer READ viewer CONSTANT)
    Q_PROPERTY(bool localPlanning READ localPlanning NOTIFY changed)
    QWindow *const window;
    SystemServices &system;
    static constexpr auto tool="/opt/tandem/session/password.sh";
    const QString file=QDir::homePath()+"/.config/tandem/idle-seconds";
    int next=activeMinutes();
    QSettings desktop{QSettings::IniFormat,QSettings::UserScope,"tandem","desktop"};
    bool planning=PlanningPreference::enabled(desktop);
    bool opening=false;
    bool terminalOpen=false;
    quint64 pending=0;
    static constexpr auto foot="/usr/bin/foot";
    static constexpr auto sway="/usr/bin/swaymsg";
    bool interactive() const {return window->isActive() && system.windowSessionActive();}
public:
    LoginPreferences(QWindow *view,SystemServices &services):QObject(view),window(view),system(services){}
    int activeMinutes() const {
        const auto value=qgetenv("TANDEM_LOCK_SECONDS");
        return value=="60"?1:value=="900"?15:5;
    }
    int minutes() const {return next;}
    bool working() const {return opening;}
    bool viewer() const {return qgetenv("TANDEM_LOGIN_VIEWER")=="1";}
    bool hasTool() const {
        return QFileInfo(tool).isExecutable() && QFileInfo("/usr/bin/python3").isExecutable() &&
               QFileInfo("/usr/bin/foot").isExecutable() &&
               QFileInfo("/usr/bin/passwd").isExecutable();
    }
    bool hasTerminal() const {
        struct stat socket{};
        if(qgetenv("XDG_SESSION_TYPE")!="wayland" || qgetenv("TANDEM_SESSION_DIR")!="/opt/tandem/session" ||
           stat(qgetenv("SWAYSOCK").constData(),&socket) || !S_ISSOCK(socket.st_mode) || socket.st_uid!=getuid())return false;
        for(const auto path:{foot,sway,"/bin/bash"}){
            const QFileInfo executable(path);
            if(!executable.isFile() || !executable.isExecutable())return false;
        }
        return true;
    }
    Q_INVOKABLE void cancelTerminal(){++pending;}
    Q_INVOKABLE void openTerminal(QQuickItem *finder){
        if(terminalOpen || opening || !finder || finder->window()!=window ||
           !finder->hasActiveFocus() || !finder->isVisible() || !interactive() || !hasTerminal()){
            emit terminalUnavailable();
            return;
        }
        const auto ticket=++pending;
        QPointer<LoginPreferences> owner=this;
        QPointer<QQuickItem> source=finder;
        system.checkWindowSession([owner,source,ticket](bool allowed){
            if(!owner || owner->pending!=ticket || !source || !source->isVisible() ||
               !source->hasActiveFocus() || source->window()!=owner->window)return;
            if(!allowed || !owner->interactive() || owner->opening || !owner->hasTerminal()){
                emit owner->terminalUnavailable();
                return;
            }
            owner->startTerminal();
        });
    }
    bool localPlanning() const {return planning;}
    Q_INVOKABLE bool chooseLocalPlanning(bool allow){
        if(!interactive() || opening || !PlanningPreference::save(desktop,allow))return false;
        planning=allow;
        emit changed();
        return true;
    }
    Q_INVOKABLE bool chooseMinutes(int value){
        if(!interactive() || (value!=1 && value!=5 && value!=15))return false;
        const auto bytes=QByteArray::number(value*60)+"\n";
        QSaveFile out(file);
        if(QFileInfo(file).isSymLink() || !out.open(QIODevice::WriteOnly) ||
           out.write(bytes)!=bytes.size() || !out.commit())return false;
        next=value;
        emit changed();
        return true;
    }
    Q_INVOKABLE void openTool(QQuickItem *button){
        if(opening)return;
        if(!button || button->window()!=window || !button->isVisible() || !interactive() || !hasTool()){
            emit unavailable();
            return;
        }
        opening=true;
        emit changed();
        QPointer<LoginPreferences> owner=this;
        QPointer<QQuickItem> source=button;
        system.checkWindowSession([owner,source](bool allowed){
            if(!owner)return;
            if(!source || !source->isVisible() || source->window()!=owner->window){
                owner->finished(true);
                return;
            }
            if(!allowed || !owner->interactive()){
                owner->finished(false);
                return;
            }
            auto *child=new QProcess(owner);
            child->setStandardInputFile(QProcess::nullDevice());
            child->setStandardOutputFile(QProcess::nullDevice());
            child->setStandardErrorFile(QProcess::nullDevice());
            connect(child,&QProcess::errorOccurred,owner,[owner,child](QProcess::ProcessError e){
                if(e==QProcess::FailedToStart){child->deleteLater();owner->finished(false);}
            });
            connect(child,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),owner,
                [owner,child](int code,QProcess::ExitStatus status){
                    child->deleteLater();
                    owner->finished(status==QProcess::NormalExit && code==0);
                });
            child->start(tool,QStringList{});
        });
    }
signals:
    void changed();
    void unavailable();
    void terminalOpening();
    void terminalUnavailable();
private:
    // The desktop is a fullscreen Sway surface. Use its own adjacent workspace
    // for foot. No search text, document path or command comes from the caller.
    void startTerminal(){
        terminalOpen=true;
        emit terminalOpening();
        run(sway,{"-q","workspace","tandem-terminal"},[this](bool switched,QByteArray){
            if(!switched)return terminalDone(false);
            if(!system.windowSessionActive())return returnToDesktop(false);
            run(foot,{"-c","/dev/null","-F","--app-id=org.tandem.Terminal","--title=终端",
                      "-f","monospace:size=13","-o","key-bindings.spawn-terminal=none","/bin/bash"},
                [this](bool ok,QByteArray){returnToDesktop(ok);});
        });
    }
    void returnToDesktop(bool ok){
        run(sway,{"-r","-t","get_workspaces"},[this,ok](bool read,QByteArray bytes){
            const auto spaces=QJsonDocument::fromJson(bytes).array();
            for(const auto &entry:spaces){
                const auto w=entry.toObject();
                if(w.value("focused").toBool() && w.value("name").toString()=="tandem-terminal"){
                    run(sway,{"-q","workspace","back_and_forth"},
                        [this,ok](bool restored,QByteArray){terminalDone(ok && restored);});
                    return;
                }
            }
            terminalDone(ok && read); // Do not pull users back if they switched away.
        });
    }
    void terminalDone(bool ok){
        terminalOpen=false;
        if(!ok)emit terminalUnavailable();
    }
    void run(const QString &program,const QStringList &args,std::function<void(bool,QByteArray)> done){
        auto *child=new QProcess(this);
        child->setWorkingDirectory(QDir::homePath());
        child->setStandardInputFile(QProcess::nullDevice());
        child->setStandardErrorFile(QProcess::nullDevice());
        if(program==foot)child->setStandardOutputFile(QProcess::nullDevice());
        else QTimer::singleShot(2500,child,[child]{if(child->state()!=QProcess::NotRunning)child->kill();});
        connect(child,&QProcess::errorOccurred,this,[child,done](QProcess::ProcessError e){
            if(e==QProcess::FailedToStart){child->deleteLater();done(false,{});}
        });
        connect(child,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),this,
            [child,done](int code,QProcess::ExitStatus status){
                child->deleteLater();
                done(status==QProcess::NormalExit && code==0,child->readAllStandardOutput());
            });
        child->start(program,args);
    }
    void finished(bool ok){
        opening=false;
        emit changed();
        if(!ok)emit unavailable();
    }
};
