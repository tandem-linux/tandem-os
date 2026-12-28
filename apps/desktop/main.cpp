#include <QApplication>
#include <QGuiApplication>
#include <QDir>
#include <QSaveFile>
#include <QFileDialog>
#include <QSettings>
#include <QLockFile>
#include <QMessageBox>
#include <QStandardPaths>
#include <QInputMethodEvent>
#include <QJsonObject>
#include <QJsonArray>
#include <functional>
#include <QJsonDocument>
#include <QMouseEvent>
#include <QKeyEvent>
#include <QQuickItem>
#include <QQuickView>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickStyle>
#include <QSocketNotifier>
#include <QTimer>
#include <QIcon>
#include <QScreen>
#include <QPalette>
#include <QFont>
#include <QClipboard>
#include <cstdio>
#include <memory>
#include "WishStream.h"
#include "WeatherNetwork.h"
#include "SystemServices.h"
#include "LoginPreferences.h"
#include "WifiPrompt.h"
#include "WindowActions.h"
#include "NativeTask.h"
#include "SessionLayout.h"
#ifdef TANDEM_BUILD_MENU
#include "MenuLayer.h"
#endif
#include "WidgetsBackend.h"
#include "NotificationService.h"
#include "FileManagerService.h"
#include "FileSupport.h"
#include "IndexClient.h"
#include "TaskSession.h"
#include "VolumeSession.h"
#include "InboxSession.h"
#include "RenameSession.h"
#include "CalendarFileSession.h"
#include "FileOps.h"
#include <pwd.h>
#include <unistd.h>

// Legacy notebook storage is separate from FileOps and the local index.
class Host final : public QObject {
    Q_OBJECT
    QSettings data{QSettings::IniFormat, QSettings::UserScope, "tandem", "desktop"};
    QQuickView *view;
    const SystemServices &system;
    QString assets;
    bool isolated;
    QString reviewRecord;
    QVariantList reviewChanges;
    bool offered=false;
    QHash<QString,QString> transient;
    static QString suggested(const QString &s) {
        return QStandardPaths::writableLocation(QStandardPaths::DocumentsLocation)+"/"+QFileInfo(s).fileName();
    }
public:
    Host(QQuickView *v,const SystemServices &services,QString dir,bool fresh)
        :view(v),system(services),assets(dir),isolated(fresh){}
    Q_INVOKABLE QString read(const QString &k,const QString &fallback) const {
        return isolated ? transient.value(k,fallback) : data.value(k,fallback).toString();
    }
    Q_INVOKABLE bool write(const QString &k,const QString &v) {
        if(isolated) { transient.insert(k,v); return true; }
        data.setValue(k,v);
        // Confirm durable storage before allowing the editor to show “已保存”.
        if (k == "tandem.files.v1" || k == "tandem.native.wishes.v1" || k == "tandem.deliveries.v1") data.sync();
        return data.status() == QSettings::NoError;
    }
    // A reminder and its delivery/undo state share one atomic settings entry.
    // Sync only the calendar transactions, not each edit to the sticky note.
    Q_INVOKABLE bool commitWidgets(const QString &expected,const QString &next) {
        const QString key="widgets";
        const auto doc=QJsonDocument::fromJson(next.toUtf8());
        if (system.blockPointerPress() || !doc.isObject() || !doc.object().value("tasks").isArray())
            return false;
        if (isolated) return transient.value(key)==expected && write(key,next);
        if (data.status()!=QSettings::NoError || !data.isAtomicSyncRequired()) return false;
        data.sync();
        const auto previous=data.value(key);
        if (data.status()!=QSettings::NoError || previous.toString()!=expected ||
            (!expected.isEmpty() && !QJsonDocument::fromJson(expected.toUtf8()).isObject())) return false;
        data.setValue(key,next);
        data.sync();
        if (data.status()==QSettings::NoError && data.value(key).toString()==next) return true;
        if (previous.isValid()) data.setValue(key,previous);
        else data.remove(key);
        return false;
    }
    Q_INVOKABLE bool saveDesktop(const QString &names,int space,const QString &session) {
        if (isolated || !data.contains(SessionLayout::key)) {
            return write("spaceNames",names) && write("spaceIndex",QString::number(space))
                && write("session",session);
        }
        return SessionLayout::save(data,names,space,session);
    }
    Q_INVOKABLE bool commitLayout(const QString &names,int space,const QString &session,
                                  const QString &app,const QString &mode,
                                  const QString &pair,const QString &other,bool back) {
        if (isolated) return true;
        const auto before=data.value(SessionLayout::key).toString();
        if (!SessionLayout::apply(data,names,space,session,app,mode,pair,other,back)) return false;
        const auto after=data.value(SessionLayout::key).toString();
        // A no-op (e.g. an album placed on an existing split) must leave the
        // previous local recovery point intact. Capture only our own writes.
        if (after!=before) {
            reviewRecord=after;
            reviewChanges.clear();
        }
        return true;
    }
    Q_INVOKABLE QVariantList previousLayout(const QString &session,int space) {
        if (isolated || offered) return {};
        offered=true;
        reviewChanges=SessionLayout::inspect(data,session,space);
        if (!reviewChanges.isEmpty()) reviewRecord=data.value(SessionLayout::key).toString();
        else if (data.contains(SessionLayout::key)) forgetLayout();
        return reviewChanges;
    }
    Q_INVOKABLE QVariantList revisitLayout(const QString &session,int space) {
        if (isolated || reviewRecord.isEmpty()) return {};
        data.sync();
        if (data.value(SessionLayout::key).toString()!=reviewRecord) return {};
        reviewChanges=SessionLayout::inspect(data,session,space);
        return reviewChanges;
    }
    Q_INVOKABLE void forgetLayout() {
        if (!isolated && data.contains(SessionLayout::key)) {
            data.remove(SessionLayout::key);
            data.sync();
        }
    }
    Q_INVOKABLE void discardPrevious() {
        if (isolated || reviewRecord.isEmpty()) return;
        if (data.value(SessionLayout::key).toString()==reviewRecord) forgetLayout();
        reviewRecord.clear();
        reviewChanges.clear();
    }
    Q_INVOKABLE bool resolvePrevious(const QString &names,int space,const QString &session,bool restore) {
        if (isolated || reviewRecord.isEmpty()) return false;
        data.sync();
        if (data.value(SessionLayout::key).toString()!=reviewRecord ||
            !SessionLayout::resolve(data,names,space,session,reviewChanges,restore)) return false;
        reviewRecord.clear();
        reviewChanges.clear();
        return true;
    }
    Q_INVOKABLE void exitDesktop() { QTimer::singleShot(0,qApp,&QCoreApplication::quit); }
    Q_INVOKABLE bool systemDark() const {return QApplication::palette().color(QPalette::Window).lightness()<120;}
    Q_INVOKABLE QString battery() const {
        QDir power("/sys/class/power_supply");
        for (const auto &source: power.entryList(QStringList{"BAT*"},QDir::Dirs|QDir::NoDotAndDotDot)){
            QFile f(power.filePath(source+"/capacity"));
            if (f.open(QIODevice::ReadOnly)) return QString::fromLatin1(f.readLine().trimmed())+"%";
        }
        return QStringLiteral("未检测到电池");
    }
    Q_INVOKABLE QVariantMap importTextFile() const {
        QString path=QFileDialog::getOpenFileName(nullptr,"导入手记",suggested(""),"文本与 Markdown (*.txt *.md *.markdown)");
        QFile file(path);
        if (path.isEmpty() || !file.open(QIODevice::ReadOnly) || file.size()>4*1024*1024) return {};
        return {{"name",QFileInfo(path).completeBaseName()},{"text",QString::fromUtf8(file.readAll())}};
    }
    Q_INVOKABLE bool exportTextFile(QString name,const QString &text) const {
        if(!name.endsWith(".txt",Qt::CaseInsensitive))name+=".txt";
        auto path=QFileDialog::getSaveFileName(nullptr,"导出手记",suggested(name),"文本 (*.txt)");
        if(path.isEmpty())return false;
        QSaveFile file(path);
        auto bytes=text.toUtf8();
        return file.open(QIODevice::WriteOnly)&&file.write(bytes)==bytes.size()&&file.commit();
    }
    Q_INVOKABLE bool exportImageFile(QString name,QString source) const {
        auto origin=QFileInfo(QUrl(source).toLocalFile()).canonicalFilePath();
        if (!origin.startsWith(assets+"/")) return false;
        QImage img(origin);
        if(img.isNull())return false;
        if(!name.endsWith(".png",Qt::CaseInsensitive))name+=".png";
        auto path=QFileDialog::getSaveFileName(nullptr,"导出图片",suggested(name),"PNG (*.png)");
        if(path.isEmpty())return false;
        QSaveFile file(path);
        return file.open(QIODevice::WriteOnly)&&img.save(&file,"PNG")&&file.commit();
    }
    Q_INVOKABLE void copy(const QString &text) {QApplication::clipboard()->setText(text);}
    Q_INVOKABLE void fullScreen() {
        if(view->visibility()==QWindow::FullScreen) {
            view->showNormal();
            const QRect available=view->screen()->availableGeometry();
            const QSize size=QSize(1440,810).boundedTo(available.size()*.90);
            view->setGeometry(QRect(available.center()-QPoint(size.width()/2,size.height()/2),size));
        } else view->showFullScreen();
    }
    bool eventFilter(QObject *watched,QEvent *event) override {
        // A delayed press must not be delivered to a window that was under
        // a confirmation card when it disappeared on lock. Let Qt finish
        // outstanding grabs, but do not start a new gesture.
        if(watched==view && system.blockPointerPress() &&
           (event->type()==QEvent::MouseButtonPress || event->type()==QEvent::MouseButtonDblClick ||
            event->type()==QEvent::TouchBegin || event->type()==QEvent::TabletPress ||
            event->type()==QEvent::Wheel)){
            event->accept();
            return true;
        }
        if(watched==view&&event->type()==QEvent::MouseButtonPress&&view->rootObject()){
            auto m=static_cast<QMouseEvent*>(event);
            QMetaObject::invokeMethod(view->rootObject(),"pointerStart",Q_ARG(QVariant,m->position().x()),Q_ARG(QVariant,m->position().y()));
        }
        return false;
    }
};

// Opt-in QA channel for reproducible interaction tests. It accepts local stdin
// only, with no script evaluation, shell access or network listener.
static void handleInput(QQuickView &view,QSocketNotifier &input) {
    char line[16384];
    if(!std::fgets(line,sizeof line,stdin)){input.setEnabled(false);return;}
    auto msg=QJsonDocument::fromJson(line).object();
    auto action=msg.value("action").toString();
    if(action=="items"){
        QJsonArray items;
        std::function<void(QQuickItem*)> visit = [&](QQuickItem *i) {
            if (!i->isVisible()||!i->isEnabled()||i->opacity()<.2) return;
            const QString name=i->objectName();
            // Inspector output never includes masked text or a password field's children.
            const auto echo=i->property("echoMode");
            const bool concealed=name=="homeToken" || (echo.isValid() && echo.toInt()!=0);
            const QString label=concealed?QString():i->property("text").toString();
            if ((!name.isEmpty()||!label.isEmpty())&&i->width()>0&&i->height()>0) {
                auto pt=i->mapToScene(QPointF(i->width()/2,i->height()/2));
                items.append(QJsonArray{name,label.left(48),qRound(pt.x()),qRound(pt.y()),qRound(i->width()),qRound(i->height())});
            }
            if(!concealed)for (auto c:i->childItems())visit(c);
        };
        visit(view.contentItem());
        std::printf("%s\n",QJsonDocument(items).toJson(QJsonDocument::Compact).constData());std::fflush(stdout);
        return;
    }
    if(action=="quit"){QApplication::quit();return;}
    if(action=="text"){
        QInputMethodEvent e;e.setCommitString(msg["text"].toString());
        if(auto obj=qApp->focusObject())QApplication::sendEvent(obj,&e);
    }else if(action=="key"){
        auto key=msg["key"].toInt();auto mod=Qt::KeyboardModifiers(msg["mod"].toInt());
        for(auto t:{QEvent::KeyPress,QEvent::KeyRelease}){
            QKeyEvent e(t,key,mod); QApplication::sendEvent(&view,&e);
        }
    }else if(action=="press"||action=="release"||action=="move"||action=="doubleClick"){
        auto point=QPointF(msg["x"].toDouble(),msg["y"].toDouble());
        auto type=action=="move"?QEvent::MouseMove:
                  action=="press"?QEvent::MouseButtonPress:
                  action=="doubleClick"?QEvent::MouseButtonDblClick:QEvent::MouseButtonRelease;
        auto button=msg["right"].toBool()?Qt::RightButton:Qt::LeftButton;
        auto held=action=="press"||action=="doubleClick"||msg["held"].toBool();
        QMouseEvent ev(type,point,view.mapToGlobal(point),action=="move"?Qt::NoButton:button,
                       held?button:Qt::NoButton,Qt::KeyboardModifiers(msg["mod"].toInt()));
        QApplication::sendEvent(&view,&ev);
    }else if(action=="capture"){
        const QString file=msg["file"].toString();
        if(file.endsWith(".png")||file.endsWith(".jpg"))view.grabWindow().save(file.toUtf8().constData(),nullptr,96);
    }
    QVariant state;
    QMetaObject::invokeMethod(view.rootObject(),"snapshot",Q_RETURN_ARG(QVariant,state));
    std::printf("%s\n",state.toString().toUtf8().constData());std::fflush(stdout);
}

int main(int argc,char **argv){
    if(qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))QQuickStyle::setStyle("Basic");
    QApplication app(argc,argv);
    app.setApplicationName("tandem OS"); app.setOrganizationName("tandem");
    QFont font("Noto Sans CJK SC");font.setPixelSize(14);app.setFont(font);
    const auto args=app.arguments();
    NativeTask first(NativeTask::Role::Desktop), second(NativeTask::Role::Desktop);
    QVariantList nativeTasks;
    if(args.contains("--native-task")){
        // Up to two ephemeral tasks in the private Wayland harness. Keep this
        // path separate from inspection, normal sessions and Agent pairing.
        if(!args.contains("--windowed") || !args.contains("--fresh") || !args.contains("--offline")
           || args.contains("--inspect") || args.contains("--aci-windows") || args.contains("--agent-workspace")
           || !app.platformName().startsWith("wayland")) return 2;
        const auto channels=qgetenv("TANDEM_NATIVE_TASK_FD").split(',');
        qunsetenv("TANDEM_NATIVE_TASK_FD");
        if(channels.isEmpty() || channels.size()>2 || !first.attach(channels[0])) return 2;
        nativeTasks.append(QVariant::fromValue(static_cast<QObject*>(&first)));
        if(channels.size()==2){
            if(!second.attach(channels[1], &first)) return 2;
            nativeTasks.append(QVariant::fromValue(static_cast<QObject*>(&second)));
        }
        app.setDesktopFileName("org.tandem.Desktop");
    }
    // Keep one writer per library. QSettings uses its own, separate lock
    // when committing the INI file. A --fresh session is fully in memory.
    std::unique_ptr<QLockFile> writer;
    if (!args.contains("--fresh")) {
        const QFileInfo config(QSettings(QSettings::IniFormat, QSettings::UserScope,
                                          "tandem","desktop").fileName());
        writer.reset(new QLockFile(config.filePath()+".session"));
        writer->setStaleLockTime(0);
        if (!QDir().mkpath(config.absolutePath()) || !writer->tryLock(0)) {
            const auto message = writer->error()==QLockFile::LockFailedError
                ? QStringLiteral("这个资料库已在另一个 tandem OS 窗口中打开。请切换到该窗口，或用 --fresh 开启临时会话。")
                : QStringLiteral("无法写入配置目录 %1。请检查目录权限或使用 --fresh。").arg(config.absolutePath());
            qWarning().noquote()<<message;
            if (!args.contains("--inspect")) QMessageBox::information(nullptr,"tandem OS",message);
            return 3;
        }
    }
    QString base=app.applicationDirPath(),assets=base+"/assets";
    app.setWindowIcon(QIcon(assets+"/icons/brand.svg"));
    std::unique_ptr<Host> service;
    WishStream stream(args.contains("--offline"));
    WeatherNetwork weather(args.contains("--offline")||args.contains("--no-weather"));
    SystemServices system;
    WidgetsBackend cards;
    NotificationService notifications(args.contains("--notifications"));
    const bool desktopLogin=qgetenv("XDG_SESSION_DESKTOP")=="tandem" && app.platformName().startsWith("wayland")
        && !args.contains("--fresh") && !args.contains("--inspect") && !args.contains("--agent-workspace");
    FileManagerService fileManager(args.contains("--file-manager") && desktopLogin,
        [&system]{return system.windowSessionActive() && !QGuiApplication::modalWindow()
                         && !QApplication::activePopupWidget();});
    FileOps operations;
    FileSupport files;
    IndexClient index;
    // A regular desktop can grant access only from local controls. The
    // command-line opt-in is restricted to the disposable launcher or tests.
    const bool inspect=args.contains("--inspect");
    const bool isolated=inspect && qgetenv("TANDEM_WINDOW_TEST")=="isolated"
        && !qgetenv("DBUS_SYSTEM_BUS_ADDRESS").isEmpty()
        && qgetenv("DBUS_SESSION_BUS_ADDRESS")==qgetenv("DBUS_SYSTEM_BUS_ADDRESS");
    const bool temporary=args.contains("--aci-windows") && args.contains("--fresh")
        && args.contains("--offline") && (isolated || (!inspect && args.contains("--agent-workspace")));
    WindowActions actions(system,temporary,!inspect && !args.contains("--fresh")
                          && !args.contains("--aci-windows") && !args.contains("--agent-workspace"));
    QObject::connect(&index,&IndexClient::scopeChanged,&actions,&WindowActions::indexScopeChanged);
    actions.indexScopeChanged(index.online()?index.grantId():QString());
    auto taskImages=new TaskImages;
    TaskSession taskSession(index,*taskImages);
    const bool localTaskAccess=!args.contains("--fresh") && !args.contains("--aci-windows")
        && !args.contains("--agent-workspace") && (!inspect || isolated)
        && QGuiApplication::platformName().startsWith("wayland");
    TaskSession calendarSession(TaskSession::Scope::Calendar,system,localTaskAccess);
    CalendarFileSession calendarFileSession(system,localTaskAccess);
    VolumeSession volumeSession(system,localTaskAccess);
    TaskSession followupSession(TaskSession::Scope::Followup,system,localTaskAccess);
    InboxSession inboxSession(!args.contains("--fresh") && !args.contains("--aci-windows")
                              && (!inspect || isolated));
    RenameSession renameSession(system,!args.contains("--fresh") && !args.contains("--aci-windows")
                                && !args.contains("--agent-workspace") && (!inspect || isolated)
                                && QGuiApplication::platformName().startsWith("wayland"));
    QQuickView view;
    view.engine()->addImageProvider("task-source",taskImages);
    view.engine()->addImageProvider("native",new NativeThumbnails);
    view.setTitle("tandem OS");
    view.setResizeMode(QQuickView::SizeRootObjectToView);
    view.setMinimumSize(QSize(720,490));
    service.reset(new Host(&view,system,assets,args.contains("--fresh")));
    Host &host=*service;
    auto ctx=view.rootContext();
    const bool sddm=desktopLogin && qgetenv("TANDEM_SDDM_SESSION")=="1"
        && !args.contains("--windowed") && !args.contains("--aci-windows") && getuid()!=0;
    ctx->setContextProperty("sddmSession",sddm);
    if(sddm)ctx->setContextProperty("loginPreferences",new LoginPreferences(&view,system,cards));
    if(sddm && qgetenv("TANDEM_LOGIN_VIEWER")=="1"){
        new WifiPrompt(&view,system);
        system.setPairingView([window=QPointer<QWindow>(&view)]{
            return window && window->isVisible() && window->isActive();
        });
        QObject::connect(&view,&QWindow::activeChanged,&system,&SystemServices::pairingFocusChanged);
    }
    ctx->setContextProperty("taskSession",&taskSession);
    ctx->setContextProperty("calendarSession",&calendarSession);
    ctx->setContextProperty("volumeSession",&volumeSession);
    ctx->setContextProperty("followupSession",&followupSession);
    ctx->setContextProperty("inboxSession",&inboxSession);
    ctx->setContextProperty("renameSession",&renameSession);
    ctx->setContextProperty("calendarFileSession",&calendarFileSession);
    ctx->setContextProperty("windowActions",&actions);
    ctx->setContextProperty("nativeTasks",nativeTasks);
#ifdef TANDEM_BUILD_MENU
    if(nativeTasks.size()==2 && qgetenv("TANDEM_MENU_LAYER")=="1")
        ctx->setContextProperty("systemMenuLayer",new MenuLayer(&view,first,second));
#endif
    const bool agentWorkspace=actions.enabled() && args.contains("--agent-workspace")
                             && args.contains("--fresh") && args.contains("--offline");
    ctx->setContextProperty("agentWorkspace",agentWorkspace);
    ctx->setContextProperty("fileOps",&operations);
    ctx->setContextProperty("fileIndex",&index);
    ctx->setContextProperty("fileSupport",&files);
    auto pw=getpwuid(getuid());
    const auto account=pw?QString::fromLocal8Bit(pw->pw_name):QStringLiteral("tandem");
    const auto avatar=QDir::home().filePath(".face");
    ctx->setContextProperty("accountName",account);
    ctx->setContextProperty("avatarSource",QFileInfo(avatar).isFile()?QUrl::fromLocalFile(avatar).toString():QString());
    ctx->setContextProperty("startWelcome",args.contains("--welcome"));
    ctx->setContextProperty("startAnimation",!args.contains("--inspect")&&!args.contains("--reduced-motion"));
    ctx->setContextProperty("systemServices",&system);
    ctx->setContextProperty("widgetBackend",&cards);
    ctx->setContextProperty("sessionNotices",&notifications);
    ctx->setContextProperty("sessionFiles",&fileManager);
    ctx->setContextProperty("wishStream",&stream);
    ctx->setContextProperty("weatherNetwork",&weather);
    ctx->setContextProperty("bridge",&host);
    ctx->setContextProperty("assetBase",QUrl::fromLocalFile(assets+"/").toString());
    ctx->setContextProperty("initialAppearance",args.contains("--dark")?"dark":args.contains("--light")?"light":"");
    ctx->setContextProperty("softwareMode",qgetenv("QT_QUICK_BACKEND")=="software");
    ctx->setContextProperty("offlineMode",args.contains("--offline")||args.contains("--no-weather"));
    ctx->setContextProperty("reduceMotion",args.contains("--reduced-motion"));
    view.setSource(QUrl::fromLocalFile(base+"/qml/Main.qml"));
    if(view.status()!=QQuickView::Ready)return 2;
    fileManager.attach(view.rootObject());
    actions.attach(view,agentWorkspace);
    view.installEventFilter(&host);
    // A bare X server has no WM to negotiate the initial fullscreen size.
    view.resize(args.contains("--windowed") ? QSize(1440,810).boundedTo(view.screen()->availableSize()*.90)
                                            : view.screen()->size());
    if(args.contains("--windowed"))view.show();else view.showFullScreen();
    QSocketNotifier input(0,QSocketNotifier::Read);
    input.setEnabled(args.contains("--inspect"));
    QObject::connect(&input,&QSocketNotifier::activated,&app,[&](int){handleInput(view,input);});
    return app.exec();
}
#include "main.moc"
#include "moc_login.cpp"
#include "moc_wish.cpp"
#include "moc_task.cpp"
#include "moc_session.cpp"
#include "moc_volume.cpp"
#include "moc_inbox.cpp"
#include "moc_rename.cpp"
#include "moc_calendar_file.cpp"
#include "moc_weather.cpp"
#include "moc_system.cpp"
#include "moc_widgets.cpp"
#include "moc_notifications.cpp"

#include "moc_fileops.cpp"
#include "moc_filesupport.cpp"
#include "moc_fileindex.cpp"

#include "moc_windows.cpp"
