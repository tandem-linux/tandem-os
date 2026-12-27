#pragma once
#include "SystemServices.h"
#include <QFileInfo>
#include <QQuickItem>
#include <QSaveFile>
#include <QWindow>

// Created only for the installed SDDM session. The system password program
// owns its own terminal. No credential, username or command comes from QML.
class LoginPreferences final : public QObject {
    Q_OBJECT
    Q_PROPERTY(int activeMinutes READ activeMinutes CONSTANT)
    Q_PROPERTY(int minutes READ minutes NOTIFY changed)
    Q_PROPERTY(bool hasTool READ hasTool CONSTANT)
    Q_PROPERTY(bool working READ working NOTIFY changed)
    Q_PROPERTY(bool viewer READ viewer CONSTANT)
    QWindow *const window;
    SystemServices &system;
    static constexpr auto tool="/opt/tandem/session/password.sh";
    const QString file=QDir::homePath()+"/.config/tandem/idle-seconds";
    int next=activeMinutes();
    bool opening=false;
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
private:
    void finished(bool ok){
        opening=false;
        emit changed();
        if(!ok)emit unavailable();
    }
};
