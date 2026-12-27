#include "FileManagerService.h"
#include <QCoreApplication>
#include <QDBusPendingCallWatcher>
#include <QEventLoop>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QTimer>
#include <iostream>
#include <memory>

#define CHECK(test) do { if(!(test)){std::cerr<<"FAIL line "<<__LINE__<<": "<<#test<<"\n";std::exit(1);} } while(false)
namespace {
const QString name="org.freedesktop.FileManager1",path="/org/freedesktop/FileManager1";
const QString denied="org.freedesktop.DBus.Error.AccessDenied",invalid="org.freedesktop.DBus.Error.InvalidArgs";
QString uri(const QString &file){return QUrl::fromLocalFile(file).toString(QUrl::FullyEncoded);}
void touch(const QString &file) {
    QFile f(file);
    CHECK(f.open(QIODevice::WriteOnly|QIODevice::NewOnly));
    CHECK(f.write("test")==4);
}
}

int main(int argc,char **argv) {
    CHECK(!qgetenv("TANDEM_TEST_BUS").isEmpty() &&
          qgetenv("TANDEM_TEST_BUS")==qgetenv("DBUS_SESSION_BUS_ADDRESS"));
    QCoreApplication app(argc,argv);
    auto client=QDBusConnection::connectToBus(QDBusConnection::SessionBus,"isolated-client");
    CHECK(client.isConnected());
    auto claimed=[&]{
        auto status=client.interface()->isServiceRegistered(name);
        CHECK(status.isValid());
        return status.value();
    };
    CHECK(!claimed());
    bool available=true;
    auto active=[&]{return available;};
    FileManagerService disabled(false,active);
    CHECK(!disabled.active() && !claimed());
    CHECK(client.registerService(name));
    FileManagerService conflict(true,active);
    CHECK(!conflict.active() && client.interface()->serviceOwner(name).value()==client.baseService());
    CHECK(client.unregisterService(name) && !claimed()); // no queued takeover

    // A real QML function and a second bus connection exercise the same
    // dispatch and type checks as the desktop, with no display or plugins.
    qmlRegisterType<QObject>("TestGate",1,0,"FakeDesktop");
    QQmlEngine engine;
    QQmlComponent component(&engine);
    component.setData(R"(import TestGate 1.0
        FakeDesktop {
            property var answer: true
            property int calls: 0
            property string target: ""
            property bool item: false
            function showFileRequest(file, isItem) {
                calls++
                target=file
                item=isItem
                return answer
            }
        })",QUrl());
    if(component.isError())std::cerr<<component.errorString().toStdString();
    std::unique_ptr<QObject> gate(component.create());
    CHECK(gate);
    auto invoke=[&](QString method,QStringList locations,QString error=QString()){
        auto msg=QDBusMessage::createMethodCall(name,path,name,method);
        msg<<locations<<QString("untrusted-startup-id");
        QDBusPendingCallWatcher watcher(client.asyncCall(msg,2000));
        QEventLoop loop;
        QObject::connect(&watcher,&QDBusPendingCallWatcher::finished,&loop,&QEventLoop::quit);
        QTimer::singleShot(3000,&loop,&QEventLoop::quit);
        if(!watcher.isFinished())loop.exec();
        CHECK(watcher.isFinished());
        auto reply=watcher.reply();
        if(reply.errorName()!=error)
            std::cerr<<"Expected "<<error.toStdString()<<" got "<<reply.errorName().toStdString()<<"\n";
        CHECK(reply.errorName()==error);
        CHECK(error.isEmpty()?(reply.type()==QDBusMessage::ReplyMessage && reply.arguments().isEmpty())
                             :reply.type()==QDBusMessage::ErrorMessage);
    };
    const auto home=QDir::homePath(), dir=home+"/旅行 记录", file=dir+"/清单 #1%.md";
    const auto outside=home+"-other";
    CHECK(QDir().mkdir(dir) && QDir().mkdir(outside));
    touch(file);touch(dir+"/.hidden");touch(outside+"/test");
    CHECK(QDir().mkdir(dir+"/.cache"));
    touch(dir+"/.cache/child");
    CHECK(QFile::link(file,dir+"/alias") && QFile::link(dir,home+"/link"));
    CHECK(::mkfifo(QFile::encodeName(dir+"/fifo").constData(),0600)==0);
    {
        FileManagerService service(true,active);
        CHECK(service.active() && claimed());
        invoke("ShowItems",{uri(file)},denied);
        QObject unhandled;
        service.attach(&unhandled);
        invoke("ShowFolders",{uri(dir)},denied);
        service.attach(gate.get());
        available=false;
        invoke("ShowItems",{uri(file)},denied);
        invoke("ShowFolders",{uri(dir)},denied);
        CHECK(gate->property("calls").toInt()==0);
        CHECK(disabled.canReveal(file) && !disabled.canReveal("") && !disabled.canReveal("relative") &&
              !disabled.canReveal(uri(file)) && !disabled.canReveal(dir+"/alias") &&
              !disabled.canReveal(outside+"/test") && !disabled.canReveal(dir+"/.hidden"));
        available=true;
        invoke("ShowItems",{uri(file)});
        CHECK(gate->property("target")==file && gate->property("item").toBool());
        invoke("ShowItems",{uri(dir)});
        CHECK(gate->property("target")==dir && gate->property("item").toBool());
        invoke("ShowFolders",{uri(dir)+"/"});
        CHECK(gate->property("target")==dir && !gate->property("item").toBool());
        invoke("ShowFolders",{uri(home)});
        CHECK(gate->property("target")==home && !gate->property("item").toBool());
        gate->setProperty("answer",false);
        invoke("ShowItems",{uri(file)},denied);
        gate->setProperty("answer","true");
        invoke("ShowFolders",{uri(dir)},denied);
        CHECK(gate->property("calls").toInt()==6);
        gate->setProperty("answer",true);
        invoke("ShowItems",{},invalid);
        invoke("ShowItems",{uri(file),uri(dir)},invalid);
        invoke("ShowFolders",{uri(file)},invalid);
        invoke("ShowItems",{uri(home)},invalid);
        for(const auto &value:QStringList{
                file,uri(file)+"/",uri(file)+"#fragment",uri(file)+"?query",uri(dir)+"/%00",
                uri(file)+"%FF",uri(dir)+"/%zz",uri(dir)+"/%2e%2e/"+uri(file).section('/',-1),
                uri(home)+"//"+uri(dir).section('/',-1),uri(dir)+"/%2F",uri(dir)+"/missing",
                uri(dir+"/.hidden"),uri(dir+"/.cache/child"),uri(dir+"/alias"),uri(dir+"/fifo"),
                uri(home+"/link/清单 #1%.md"),uri(outside+"/test"),"file://localhost"+uri(file).mid(7),
                "file://remote.invalid"+uri(file).mid(7),"smb://remote.invalid/share","https://remote.invalid/",
                "file:///"+QString(16384,'a')})
            invoke("ShowItems",{value},invalid);
        CHECK(gate->property("calls").toInt()==6);
        gate.reset();
        invoke("ShowFolders",{uri(dir)},denied);
    }
    CHECK(!claimed());
    std::cout<<"PASS isolated FileManager1 registration, QML acceptance, refusal and local path boundaries\n";
}
