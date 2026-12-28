// Run only via login-workspaces.sh. All executable roles are this test binary.
#include <QtCore>
#include <QGuiApplication>
#include <QQuickWindow>

struct WidgetsBackend {
    bool offline() const {return false;}
    QVariantList articles() const {return {QVariantMap{{"link","fixture"}}};}
    bool publicFeed(const QString &) const {return true;}
};
struct SystemServices : QObject {
    Q_OBJECT
public:
    bool active=true,delay=false;
    std::function<void(bool)> pending;
    bool windowSessionActive() const {return active;}
    void checkWindowSession(std::function<void(bool)> done){
        if(delay)pending=done;
        else done(active);
    }
signals:
    void windowSessionChanged();
};
#include "moc_login.cpp"
#include "login-workspaces.moc"

#define CHECK(expr) do {if(!(expr))qFatal("Failed at %d: %s",__LINE__,#expr);} while(0)
static bool until(std::function<bool()> check) {
    QDeadlineTimer limit(5000);
    while(!limit.hasExpired()){
        QCoreApplication::processEvents();
        if(check())return true;
        QThread::msleep(20);
    }
    return false;
}
static QJsonDocument sway(QString command={}){
    QProcess proc;
    proc.start("/usr/bin/swaymsg",command.isEmpty()?QStringList{"-r","-t","get_tree"}:QStringList{"-r",command});
    CHECK(proc.waitForFinished(2500) && proc.exitCode()==0);
    return QJsonDocument::fromJson(proc.readAllStandardOutput());
}
static int focused(const QString &app,const QJsonObject &node){
    if(node["focused"].toBool() && node["app_id"]==app)return node["id"].toInt();
    for(auto key:{"nodes","floating_nodes"})
        for(auto child:node[key].toArray())if(int id=focused(app,child.toObject()))return id;
    return 0;
}
static int focusId(const QString &app){
    return focused(app,sway().object());
}
static bool onOutput(const QString &name,const QString &output){
    const auto tree=sway().object();
    for(const QJsonValue screen:tree["nodes"].toArray())
        if(screen["name"]==output)
            for(const QJsonValue space:screen["nodes"].toArray())
                if(space["type"]=="workspace" && space["name"]==name)return true;
    return false;
}
static void command(int id,QString action){
    CHECK(id>0 && sway(QString("[con_id=%1] ").arg(id)+action).array().first()["success"].toBool());
}

int main(int argc,char **argv){
    // Fail closed outside the isolated test root. Never run real external programs.
    struct stat me{},other{};
    CHECK(!::stat("/proc/self/exe",&me) && qgetenv("WLR_BACKENDS")=="headless"
          && qgetenv("XDG_RUNTIME_DIR")=="/runtime" && qgetenv("HOME")=="/home");
    for(auto path:{"/session","/usr/bin/foot","/usr/bin/firefox-esr","/opt/tandem/session/password.sh"})
        CHECK(!::stat(path,&other) && me.st_dev==other.st_dev && me.st_ino==other.st_ino);
    const QString role=argv[0];
    if(role=="/opt/tandem/session/password.sh"){QThread::msleep(300);return 0;}
    const bool desktop=role=="/session",browser=role=="/usr/bin/firefox-esr";
    if(!desktop)CHECK(QString(argv[argc-1])==(browser?"about:blank":"/bin/bash"));
    argc=1;
    QGuiApplication app(argc,argv);
    QGuiApplication::setDesktopFileName(desktop?"tandem-os":browser?"firefox-esr":"org.tandem.Terminal");
    QQuickWindow window;
    auto source=window.contentItem();
    if(desktop)window.showFullScreen();
    else window.show();
    if(!desktop)return app.exec();

    SystemServices services;
    WidgetsBackend widgets;
    LoginPreferences login(&window,services,widgets);
    int browsers=0,terminals=0,blocked=0;
    QObject::connect(&login,&LoginPreferences::browserUnavailable,[&]{++blocked;});
    QObject::connect(&login,&LoginPreferences::browserOpening,[&]{CHECK(login.working());++browsers;});
    QObject::connect(&login,&LoginPreferences::terminalOpening,[&]{CHECK(login.working());++terminals;});
    auto active=[&]{return window.isActive() && source->hasActiveFocus();};
    source->forceActiveFocus();
    CHECK(until(active));
    const int original=focusId("tandem-os");
    CHECK(original>0 && login.hasTerminal() && login.hasBrowser() && login.hasTool());
    auto home=[&]{
        command(original,"focus");
        CHECK(until(active));
    };

    services.delay=true;
    login.openTerminal(source);
    CHECK(until([&]{return bool(services.pending);}));
    login.cancelTerminal();
    services.pending(true);
    services.pending={};
    login.openBrowser(source);
    CHECK(until([&]{return bool(services.pending);}));
    services.active=false;
    emit services.windowSessionChanged();
    services.active=true;
    emit services.windowSessionChanged();
    services.pending(true);
    services.delay=false;
    CHECK(!login.working() && terminals==0 && browsers==0);
    qInfo("PASS cancelled and locked requests do not start after reactivation");

    login.openBrowser(source);
    CHECK(until([&]{return login.browserRunning() && focusId("firefox-esr");}));
    const int web=focusId("firefox-esr");
    CHECK(onOutput("tandem-browser","HEADLESS-1"));
    command(web,"move workspace to output right");
    CHECK(onOutput("tandem-browser","HEADLESS-2"));
    CHECK(!login.working() && !window.isActive());
    login.openTerminal(source);
    CHECK(!terminals);
    home();
    login.openArticle(source,0);
    login.openWeather(source);
    CHECK(blocked==2 && browsers==1 && active());
    services.pending={};
    services.delay=true;
    login.openBrowser(source);
    CHECK(bool(services.pending));
    services.active=false;
    emit services.windowSessionChanged();
    services.active=true;
    emit services.windowSessionChanged();
    services.pending(true);
    services.delay=false;
    login.openBrowser(source);
    CHECK(until([&]{return !login.working() && focusId("firefox-esr")==web;}));
    CHECK(browsers==2 && blocked==2 && login.browserRunning());
    home();
    qInfo("PASS original browser on right, no article, weather or stale focus request");
    CHECK(login.chooseLocalPlanning(false) && !login.localPlanning());
    login.openTool(source);
    CHECK(login.working());
    login.openTerminal(source);
    CHECK(until([&]{return !login.working();}));
    CHECK(!terminals && browsers==2 && login.browserRunning());
    qInfo("PASS foreground required, single browser, settings enabled, password tool exclusive");

    login.openTerminal(source);
    CHECK(until([&]{return login.terminalRunning() && focusId("org.tandem.Terminal");}));
    const int first=focusId("org.tandem.Terminal");
    CHECK(onOutput("tandem-terminal","HEADLESS-1") && onOutput("tandem-browser","HEADLESS-2"));
    CHECK(login.browserRunning() && !login.working());
    home();
    login.openTerminal(source);
    CHECK(until([&]{return !login.working() && focusId("org.tandem.Terminal")==first;}));
    CHECK(terminals==2);
    qInfo("PASS original terminal on left with browser still running");
    command(web,"focus");
    CHECK(focusId("firefox-esr")==web);
    command(first,"focus");
    command(first,"kill");
    CHECK(until([&]{return !login.terminalRunning() && active();}));
    CHECK(focusId("tandem-os")==original && login.browserRunning());
    qInfo("PASS desktop -> terminal -> browser -> terminal -> close returns to the same desktop");

    login.openTerminal(source);
    CHECK(until([&]{return login.terminalRunning() && focusId("org.tandem.Terminal");}));
    const int second=focusId("org.tandem.Terminal");
    command(web,"kill");
    CHECK(until([&]{return !login.browserRunning();}));
    CHECK(focusId("org.tandem.Terminal")==second);
    home();
    login.openBrowser(source);
    CHECK(until([&]{return login.browserRunning() && focusId("firefox-esr");}));
    const int next=focusId("firefox-esr");
    CHECK(onOutput("tandem-browser","HEADLESS-2"));
    command(next,"move container to workspace tandem-terminal");
    home();
    login.openBrowser(source);
    CHECK(until([&]{return blocked==3;}));
    CHECK(active() && focusId("tandem-os")==original && login.browserRunning());
    command(second,"focus");
    command(second,"kill");
    CHECK(until([&]{return !login.terminalRunning();}));
    CHECK(focusId("firefox-esr")==next);
    home();
    command(next,"kill");
    CHECK(until([&]{return !login.browserRunning();}));
    CHECK(focusId("tandem-os")==original && terminals==3 && browsers==3 && !login.working());
    qInfo("PASS reverse launch, no focus theft while away or with another window present");
}
