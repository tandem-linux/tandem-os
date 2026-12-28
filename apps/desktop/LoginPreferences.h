#pragma once
#include "SystemServices.h"
#include "BrowserWorkspace.h"
#include "DisplayModes.h"
#include "WidgetsBackend.h"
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
    Q_PROPERTY(bool hasBrowser READ hasBrowser CONSTANT)
    Q_PROPERTY(bool working READ working NOTIFY changed)
    Q_PROPERTY(bool viewer READ viewer CONSTANT)
    Q_PROPERTY(bool localPlanning READ localPlanning NOTIFY changed)
    Q_PROPERTY(QVariantMap displayInfo READ displayInfo NOTIFY displayChanged)
    QWindow *const window;
    SystemServices &system;
    WidgetsBackend &widgets;
    static constexpr auto tool="/opt/tandem/session/password.sh";
    const QString file=QDir::homePath()+"/.config/tandem/idle-seconds";
    int next=activeMinutes();
    QSettings desktop{QSettings::IniFormat,QSettings::UserScope,"tandem","desktop"};
    bool planning=PlanningPreference::enabled(desktop);
    bool opening=false;
    bool terminalOpen=false;
    bool browserOpen=false;
    quint64 pending=0;
    quint64 browserTicket=0;
    static constexpr auto firefox="/usr/bin/firefox-esr";
    static constexpr auto foot="/usr/bin/foot";
    static constexpr auto sway="/usr/bin/swaymsg";
    bool interactive() const {return window->isActive() && system.windowSessionActive();}
public:
    LoginPreferences(QWindow *view,SystemServices &services,WidgetsBackend &cards):
        QObject(view),window(view),system(services),widgets(cards){
        connect(&displayJob,&QThread::finished,this,&LoginPreferences::displayFinished);
        connect(&displayTick,&QTimer::timeout,this,[this]{
            if(!canDisplay())return closeDisplays();
            const int left=displayJob.remaining();
            if(left!=display.value("remaining").toInt()) {
                display["remaining"]=left;
                emit displayChanged();
            }
        });
        auto invalidate=[this]{if(displayOwner && !interactive())closeDisplays();};
        connect(window,&QWindow::activeChanged,this,invalidate);
        connect(&system,&SystemServices::windowSessionChanged,this,invalidate);
    }
    int activeMinutes() const {
        const auto value=qgetenv("TANDEM_LOCK_SECONDS");
        return value=="60"?1:value=="900"?15:5;
    }
    int minutes() const {return next;}
    bool working() const {return opening || browserOpen;}
    bool viewer() const {return qgetenv("TANDEM_LOGIN_VIEWER")=="1";}
    bool hasTool() const {
        return QFileInfo(tool).isExecutable() && QFileInfo("/usr/bin/python3").isExecutable() &&
               QFileInfo("/usr/bin/foot").isExecutable() &&
               QFileInfo("/usr/bin/passwd").isExecutable();
    }
    bool hasSessionSocket() const {
        struct stat socket{};
        if(qgetenv("XDG_SESSION_TYPE")!="wayland" || qgetenv("TANDEM_SESSION_DIR")!="/opt/tandem/session" ||
           stat(qgetenv("SWAYSOCK").constData(),&socket) || !S_ISSOCK(socket.st_mode) || socket.st_uid!=getuid())return false;
        return QFileInfo(sway).isExecutable();
    }
    bool hasBrowser() const {
        return viewer() && !widgets.offline() && qgetenv("TANDEM_BROWSER")=="1" &&
               hasSessionSocket() && QFileInfo(firefox).isExecutable();
    }
    QVariantMap displayInfo() const {return display;}
    Q_INVOKABLE void closeDisplays() {
        ++displayEpoch;
        displayOwner.clear();
        displayTick.stop();
        displayJob.cancel();
        display={{"message","本次操作已取消，请重新读取显示器。"}};
        emit displayChanged();
    }
    Q_INVOKABLE void scanDisplays(QQuickItem *source) {
        if(displayOwner && display.value("busy").toBool())return;
        displayOwner=source;
        ++displayEpoch;
        if(!canDisplay()) {
            display={{"message","请在已解锁的本机登录桌面上操作。"}};
        } else {
            display={{"busy",true},{"message",displayRunning?"正在恢复显示…":"正在读取显示器…"}};
            if(!displayRunning){displayRunning=true;displayJob.scan();}
        }
        emit displayChanged();
    }
    Q_INVOKABLE void previewDisplay(int generation,int index) {
        if(generation!=displayEpoch || displayRunning || !canDisplay() ||
           index<0 || index>=displayChoices.size() || display.value("busy").toBool())return;
        const auto choice=displayChoices[index];
        display={{"busy",true},{"message","正在核对并切换…"},
                 {"label",choice.first.name+" · "+choice.second.label()}};
        emit displayChanged();
        authorizeDisplay([this,choice]{
            displayRunning=true;
            displayTick.start(150);
            displayJob.preview(choice.first,choice.second);
        });
    }
    Q_INVOKABLE void finishDisplay(bool keep) {
        if(!displayRunning || !displayOwner || !displayJob.remaining())return;
        if(!keep) {
            ++displayEpoch;
            displayJob.cancel();
            display["message"]="正在恢复原模式…";
        } else if(!display.value("confirming").toBool()) {
            display["confirming"]=true;
            authorizeDisplay([this]{displayJob.keep();});
        }
        emit displayChanged();
    }
    Q_INVOKABLE void cancelBrowser(){++browserTicket;}
    Q_INVOKABLE void openBrowser(QQuickItem *finder){requestBrowser(finder,Blank);}
    Q_INVOKABLE void openWeather(QQuickItem *button){requestBrowser(button,Weather);}
    Q_INVOKABLE void openArticle(QQuickItem *button,int index){
        if(index<0 || index>=widgets.articles().size())return;
        requestBrowser(button,index);
    }
    bool hasTerminal() const {
        if(!hasSessionSocket())return false;
        for(const auto path:{foot,"/bin/bash"}){
            const QFileInfo executable(path);
            if(!executable.isFile() || !executable.isExecutable())return false;
        }
        return true;
    }
    Q_INVOKABLE void cancelTerminal(){++pending;}
    Q_INVOKABLE void openTerminal(QQuickItem *finder){
        if(terminalOpen || working() || !finder || finder->window()!=window ||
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
            if(!allowed || !owner->interactive() || owner->working() || !owner->hasTerminal()){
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
        if(working())return;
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
    void displayChanged();
    void changed();
    void unavailable();
    void terminalOpening();
    void terminalUnavailable();
    void browserOpening();
    void browserUnavailable();
private:
    DisplayModes::Job displayJob;
    QTimer displayTick;
    QPointer<QQuickItem> displayOwner;
    QVariantMap display;
    QList<QPair<DisplayModes::Screen,DisplayModes::Mode>> displayChoices;
    int displayEpoch=0;
    bool displayRunning=false;
    bool canDisplay() const {
        return displayOwner && displayOwner->window()==window && displayOwner->isVisible() &&
               displayOwner->isEnabled() && displayOwner->hasActiveFocus() && !opening &&
               window->isVisible() && interactive() && hasSessionSocket();
    }
    void authorizeDisplay(std::function<void()> approved) {
        QPointer<LoginPreferences> owner=this;
        system.checkWindowSession([owner,epoch=displayEpoch,approved](bool allowed){
            if(!owner || epoch!=owner->displayEpoch)return;
            if(!allowed || !owner->canDisplay())return owner->closeDisplays();
            approved();
        });
    }
    void displayFinished() {
        displayTick.stop();
        displayRunning=false;
        if(!displayOwner)return;
        ++displayEpoch;
        displayChoices.clear();
        QVariantList rows;
        for(const auto &output:displayJob.screens) {
            rows.append(QVariantMap{{"label",output.name+" · "+output.current.label()},
                                    {"index",-1},{"readOnly",output.choices.isEmpty()}});
            for(const auto &mode:output.choices) {
                rows.append(QVariantMap{{"label",output.name+" · "+mode.label()},{"index",displayChoices.size()}});
                displayChoices.append({output,mode});
            }
        }
        display={{"rows",rows},{"generation",displayEpoch},{"message",displayJob.message}};
        emit displayChanged();
    }
    enum { Blank=-2, Weather=-1 };
    QVariantMap browserTarget(int index) const {
        if(index==Blank)return {{"link","about:blank"}};
        if(index==Weather)return {{"link","https://open-meteo.com/"}};
        return widgets.articles().value(index).toMap();
    }
    bool currentSource(QQuickItem *source) const {
        return source && source->window()==window && source->isVisible() && source->isEnabled()
            && source->hasActiveFocus() && interactive() && !working() && !terminalOpen && hasBrowser();
    }
    void tree(std::function<void(BrowserWorkspace)> done){
        run(sway,{"-r","-t","get_tree"},[done](bool ok,QByteArray data){
            done(ok ? BrowserWorkspace::fromTree(data,QCoreApplication::applicationPid()) : BrowserWorkspace{});
        });
    }
    void requestBrowser(QQuickItem *item,int index){
        const auto target=browserTarget(index);
        const auto link=target.value("link").toString();
        if(!currentSource(item) || (index!=Blank && !widgets.publicFeed(link))){
            emit browserUnavailable();
            return;
        }
        const auto ticket=++browserTicket;
        QPointer<LoginPreferences> owner=this;
        QPointer<QQuickItem> source=item;
        tree([this,owner,source,index,target,link,ticket](BrowserWorkspace before){
            if(ticket!=browserTicket || !currentSource(source))return;
            if(!before.canOpen())return emit browserUnavailable();
            system.checkWindowSession([owner,source,index,target,link,ticket,before](bool allowed){
                if(!owner || ticket!=owner->browserTicket || !owner->currentSource(source))return;
                if(!allowed || owner->browserTarget(index)!=target)return emit owner->browserUnavailable();
                owner->launchBrowser(before.desktopId,link);
            });
        });
    }
    void launchBrowser(int original,const QString &url){
        browserOpen=true;
        ++pending;
        emit browserOpening();
        emit changed();
        run(sway,{"-q","workspace","tandem-browser"},[this,original,url](bool ok,QByteArray){
            if(!ok)return browserDone(false);
            tree([this,original,url](BrowserWorkspace entered){
                if(!entered.emptyAt(original) || !system.windowSessionActive())
                    return browserReturn(original,false);
                const QString root=QDir::homePath()+"/.local/share/tandem";
                const QString profile=root+"/firefox-esr";
                const auto path=QFile::encodeName(profile);
                struct stat dir{};
                if(!QDir().mkpath(root) || (::mkdir(path.constData(),0700) && errno!=EEXIST) ||
                   ::lstat(path.constData(),&dir) || !S_ISDIR(dir.st_mode) || dir.st_uid!=getuid() ||
                   (dir.st_mode&0077)!=0)
                    return browserReturn(original,false);
                // Only a presentation URL from the current article, the
                // weather attribution or a blank tab reaches this process.
                run(firefox,{"--no-remote","--profile",profile,"--new-window",url},
                    [this,original](bool ok,QByteArray){browserReturn(original,ok);});
            });
        });
    }
    void browserReturn(int original,bool ok){
        tree([this,original,ok](BrowserWorkspace state){
            if(!state.emptyAt(original))return browserDone(ok);
            run(sway,{"-q",QString("[con_id=%1] focus").arg(original)},
                [this,ok](bool restored,QByteArray){browserDone(ok && restored);});
        });
    }
    void browserDone(bool ok){
        browserOpen=false;
        emit changed();
        if(!ok)emit browserUnavailable();
    }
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
        if(program==firefox){
            auto env=QProcessEnvironment::systemEnvironment();
            env.insert("MOZ_ENABLE_WAYLAND","1");
            env.insert("GDK_BACKEND","wayland");
            env.insert("LC_ALL","zh_CN.UTF-8");
            env.insert("LANGUAGE","zh_CN");
            child->setProcessEnvironment(env);
        }
        if(program==foot || program==firefox)child->setStandardOutputFile(QProcess::nullDevice());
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
