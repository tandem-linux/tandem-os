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
    Q_PROPERTY(bool browserRunning READ browserRunning NOTIFY changed)
    Q_PROPERTY(bool terminalRunning READ terminalRunning NOTIFY changed)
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
    using App=BrowserWorkspace::App;
    enum class State { Idle, Starting, Running };
    State terminal=State::Idle,browser=State::Idle;
    State &state(App app){return app==App::Browser ? browser : terminal;}
    struct LiveWindow {
        QPointer<QProcess> child;
        BrowserWorkspace entered;
        struct stat image{};
        bool owns(qint64 pid) const {
            struct stat exe{};
            return child && child->state()==QProcess::Running && pid>0 && child->processId()==pid &&
                   !::stat(("/proc/"+QByteArray::number(pid)+"/exe").constData(),&exe) &&
                   S_ISREG(image.st_mode) && image.st_dev==exe.st_dev && image.st_ino==exe.st_ino;
        }
    } webWindow,shellWindow;
    LiveWindow &live(App app){return app==App::Browser ? webWindow : shellWindow;}
    bool switching=false;
    const QByteArray ipc=qgetenv("SWAYSOCK");
    struct stat compositor{};
    quint64 pending=0;
    quint64 browserTicket=0;
    quint64 sessionEpoch=0;
    static constexpr auto firefox="/usr/bin/firefox-esr";
    static constexpr auto foot="/usr/bin/foot";
    static constexpr auto sway="/usr/bin/swaymsg";
    bool interactive() const {return window->isActive() && system.windowSessionActive();}
public:
    LoginPreferences(QWindow *view,SystemServices &services,WidgetsBackend &cards):
        QObject(view),window(view),system(services),widgets(cards){
        ::lstat(ipc.constData(),&compositor);
        connect(&displayJob,&QThread::finished,this,&LoginPreferences::displayFinished);
        connect(&displayTick,&QTimer::timeout,this,[this]{
            if(!canDisplay())return closeDisplays();
            const int left=displayJob.remaining();
            if(left!=display.value("remaining").toInt()) {
                display["remaining"]=left;
                emit displayChanged();
            }
        });
        auto invalidate=[this]{
            if(interactive())return;
            ++pending;
            ++browserTicket;
            // Moving to the target workspace normally takes focus away from Qt.
            if(!system.windowSessionActive())++sessionEpoch;
            if(displayOwner)closeDisplays();
        };
        connect(window,&QWindow::activeChanged,this,invalidate);
        connect(&system,&SystemServices::windowSessionChanged,this,invalidate);
    }
    int activeMinutes() const {
        const auto value=qgetenv("TANDEM_LOCK_SECONDS");
        return value=="60"?1:value=="900"?15:5;
    }
    int minutes() const {return next;}
    // The password tool is exclusive until exit. Other windows only block
    // launches while we enter the workspace and start the child process.
    bool working() const {return opening || switching || browser==State::Starting || terminal==State::Starting;}
    bool browserRunning() const {return browser==State::Running;}
    bool terminalRunning() const {return terminal==State::Running;}
    bool viewer() const {return qgetenv("TANDEM_LOGIN_VIEWER")=="1";}
    bool hasTool() const {
        return QFileInfo(tool).isExecutable() && QFileInfo("/usr/bin/python3").isExecutable() &&
               QFileInfo("/usr/bin/foot").isExecutable() &&
               QFileInfo("/usr/bin/passwd").isExecutable();
    }
    bool hasSessionSocket() const {
        struct stat socket{};
        if(qgetenv("XDG_SESSION_TYPE")!="wayland" || qgetenv("TANDEM_SESSION_DIR")!="/opt/tandem/session" ||
           !ipc.startsWith('/') || ipc!=qgetenv("SWAYSOCK") || ::lstat(ipc.constData(),&socket) ||
           !S_ISSOCK(socket.st_mode) || socket.st_uid!=getuid() ||
           socket.st_dev!=compositor.st_dev || socket.st_ino!=compositor.st_ino)return false;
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
    Q_INVOKABLE void openBrowser(QQuickItem *finder){requestApp(App::Browser,finder);}
    Q_INVOKABLE void openWeather(QQuickItem *button){requestApp(App::Browser,button,Weather);}
    Q_INVOKABLE void openArticle(QQuickItem *button,int index){
        if(index<0 || index>=widgets.articles().size())return;
        requestApp(App::Browser,button,index);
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
        requestApp(App::Terminal,finder);
    }
    bool localPlanning() const {return planning;}
    Q_INVOKABLE bool chooseLocalPlanning(bool allow){
        if(!interactive() || working() || !PlanningPreference::save(desktop,allow))return false;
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
        ++pending;
        ++browserTicket;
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
    bool currentSource(App app,QQuickItem *source,State required=State::Idle) {
        return source && source->window()==window && source->isVisible() && source->isEnabled()
            && source->hasActiveFocus() && interactive() && !working() && state(app)==required
            && (app==App::Browser ? hasBrowser() : hasTerminal());
    }
    void tree(App app,std::function<void(BrowserWorkspace)> done,qint64 pid=0){
        run(sway,{"-r","-t","get_tree"},[app,pid,done](bool ok,QByteArray data){
            done(ok ? BrowserWorkspace::fromTree(data,QCoreApplication::applicationPid(),app,pid) : BrowserWorkspace{});
        });
    }
    void unavailableApp(App app){
        if(app==App::Browser)emit browserUnavailable();
        else emit terminalUnavailable();
    }
    quint64 &ticketFor(App app){return app==App::Browser ? browserTicket : pending;}
    // Finder/launcher only. An article or weather request must never be
    // forwarded to another process or silently replaced with a focus change.
    void focusExisting(App app,QQuickItem *item){
        const auto child=live(app).child;
        const auto pid=child ? child->processId() : 0;
        if(!currentSource(app,item,State::Running) || !live(app).owns(pid))return unavailableApp(app);
        const auto ticket=++ticketFor(app);
        auto valid=[owner=QPointer<LoginPreferences>(this),source=QPointer<QQuickItem>(item),app,child,pid,ticket]{
            return owner && ticket==owner->ticketFor(app) && owner->currentSource(app,source,State::Running)
                && owner->live(app).child==child && owner->live(app).owns(pid);
        };
        system.checkWindowSession([this,app,valid,pid](bool allowed){
            if(!valid())return;
            if(!allowed)return unavailableApp(app);
            tree(app,[this,app,valid,pid](BrowserWorkspace target){
                if(!valid())return;
                auto &entered=live(app).entered;
                if(!target.canFocus(app,entered))return unavailableApp(app);
                entered.windowId=target.windowId;
                entered.appId=target.appId;
                // Recheck the exact container, PID and fixed names in the
                // compositor itself. No title, URL or user input enters IPC.
                const auto command=QString("[con_id=%1 pid=%2 workspace=\"^%3$\" app_id=\"^%4$\"] focus")
                    .arg(target.windowId).arg(pid).arg(BrowserWorkspace::name(app),target.appId.replace(".","[.]"));
                switching=true;
                ++pending;
                ++browserTicket;
                run(sway,{"-q",command},[this,app](bool ok,QByteArray){
                    switching=false;
                    emit changed();
                    if(!ok)unavailableApp(app);
                });
                if(app==App::Browser)emit browserOpening();
                else emit terminalOpening();
                emit changed();
            },pid);
        });
    }
    void requestApp(App app,QQuickItem *item,int index=Blank){
        if(index==Blank && state(app)==State::Running)return focusExisting(app,item);
        const auto target=app==App::Browser ? browserTarget(index) : QVariantMap{};
        if(!currentSource(app,item) || (index!=Blank && !widgets.publicFeed(target.value("link").toString())))
            return unavailableApp(app);
        const auto ticket=++ticketFor(app);
        QPointer<LoginPreferences> owner=this;
        QPointer<QQuickItem> source=item;
        tree(app,[this,owner,app,source,index,target,ticket](BrowserWorkspace before){
            if(ticket!=ticketFor(app) || !currentSource(app,source))return;
            if(!before.canOpen())return unavailableApp(app);
            system.checkWindowSession([owner,app,source,index,target,ticket,before](bool allowed){
                if(!owner || ticket!=owner->ticketFor(app) || !owner->currentSource(app,source))return;
                if(!allowed || (app==App::Browser && owner->browserTarget(index)!=target))
                    return owner->unavailableApp(app);
                owner->launch(app,before,target.value("link").toString());
            });
        });
    }
    void launch(App app,BrowserWorkspace before,const QString &url){
        state(app)=State::Starting;
        ++pending;
        ++browserTicket;
        const auto epoch=sessionEpoch;
        if(app==App::Browser)emit browserOpening();
        else emit terminalOpening();
        emit changed();
        run(sway,{"-q","workspace",BrowserWorkspace::name(app)},[this,app,before,url,epoch](bool ok,QByteArray){
            if(!ok)return appDone(app,false);
            tree(app,[this,app,before,url,epoch](BrowserWorkspace entered){
                if(!entered.emptyAt(before.desktopId,before.workspaceId) ||
                   epoch!=sessionEpoch || !system.windowSessionActive())return appDone(app,false);
                auto done=[this,app,entered](bool ok,QByteArray){
                    live(app)={};
                    returnToDesktop(app,entered,ok);
                };
                auto started=[this,app,entered](QProcess *child){
                    auto &record=live(app);
                    record.child=child;
                    record.entered=entered;
                    ::stat(QFile::encodeName(child->program()).constData(),&record.image);
                    state(app)=State::Running;
                    emit changed();
                };
                if(app==App::Terminal){
                    // Neither search text nor an application argument reaches foot.
                    run(foot,{"-c","/dev/null","-F","--app-id=org.tandem.Terminal","--title=终端",
                              "-f","monospace:size=13","-o","key-bindings.spawn-terminal=none","/bin/bash"},
                        done,started);
                    return;
                }
                const QString root=QDir::homePath()+"/.local/share/tandem";
                const QString profile=root+"/firefox-esr";
                const auto path=QFile::encodeName(profile);
                struct stat dir{};
                if(!QDir().mkpath(root) || (::mkdir(path.constData(),0700) && errno!=EEXIST) ||
                   ::lstat(path.constData(),&dir) || !S_ISDIR(dir.st_mode) || dir.st_uid!=getuid() ||
                   (dir.st_mode&0077)!=0)
                    return returnToDesktop(app,entered,false);
                // Only a checked article, the weather attribution or a blank tab.
                run(firefox,{"--no-remote","--profile",profile,"--new-window",url},done,started);
            });
        });
    }
    void returnToDesktop(App app,BrowserWorkspace entered,bool ok){
        tree(app,[this,app,entered,ok,epoch=sessionEpoch](BrowserWorkspace current){
            // The user may have switched away, opened another window here,
            // started the password tool or recreated a workspace with this name.
            if(!current.emptyAt(entered.desktopId,entered.workspaceId) ||
               !system.windowSessionActive() || epoch!=sessionEpoch || opening)
                return appDone(app,ok);
            run(sway,{"-q",QString("[con_id=%1] focus").arg(entered.desktopId)},
                [this,app,ok](bool restored,QByteArray){appDone(app,ok && restored);});
        });
    }
    void appDone(App app,bool ok){
        state(app)=State::Idle;
        emit changed();
        if(!ok)unavailableApp(app);
    }
    void run(const QString &program,const QStringList &args,std::function<void(bool,QByteArray)> done,
             std::function<void(QProcess *)> started={}){
        if(program==sway && !hasSessionSocket())return done(false,{});
        auto *child=new QProcess(this);
        if(started)connect(child,&QProcess::started,this,[child,started]{started(child);});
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
                done(status==QProcess::NormalExit && code==0,
                     child->isReadable()?child->readAllStandardOutput():QByteArray{});
            });
        child->start(program,program==sway ? QStringList{"-s",QString::fromLocal8Bit(ipc)}+args : args);
    }
    void finished(bool ok){
        opening=false;
        emit changed();
        if(!ok)emit unavailable();
    }
};
