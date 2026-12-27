#include "TaskSession.h"
#include <QDBusConnectionInterface>
#include <QThread>
#include <iostream>

#ifndef TANDEM_SYSTEM_TEST
#error Only build via tests/task-session.sh with fake login1 and no system tools
#endif

#define CHECK(ok) do { if(!(ok)){std::cerr<<"FAIL line "<<__LINE__<<": "<<#ok<<"\n";std::exit(1);} } while(false)
#define WAIT(ok) do { QElapsedTimer t; t.start(); while(!(ok)){QCoreApplication::processEvents();QThread::msleep(2);CHECK(t.elapsed()<4000);} } while(false)

// The child protocol uses only test IDs, counts and status. Each bad broker
// must be disconnected before its unexpected action reaches the desktop.
static int child(QString mode) {
    std::string line;
    int seq=0;
    std::cout<<"{\"type\":\"ready\"}"<<std::endl;
    while(std::getline(std::cin,line)){
        const auto cmd=QJsonDocument::fromJson(QByteArray::fromStdString(line)).object();
        const auto id=cmd["task"].toString(),op=cmd["op"].toString();
        auto send=[&](QJsonObject packet){
            packet["task"]=id;
            packet["revision"]=cmd["revision"];
            std::cout<<QJsonDocument(packet).toJson(QJsonDocument::Compact).constData()<<std::endl;
        };
        auto call=[&](QString action){
            send({{"type","call"},{"action",action},{"seq",++seq}});
            if(!std::getline(std::cin,line))std::exit(0);
            const auto reply=QJsonDocument::fromJson(QByteArray::fromStdString(line)).object();
            CHECK(reply["seq"]==seq && reply["count"]==0);
            return reply["status"].toString();
        };
        QString status;
        if(mode.isEmpty() && op=="status")status=call("notes.get_status");
        else if(mode=="--calendar" && op=="reminder_status")status=call("calendar.get_status");
        else if(mode=="--followup" && op=="preview_followup"){
            if(id=="stray")call("notes.get_status");
            if(id=="early")call("lists.create");
            CHECK(call("lists.get_status")=="missing");
            status="ok";
        }else if(mode=="--followup" && op=="create_followup"){
            if(id=="unchecked")call("lists.create");
            CHECK(call("lists.get_status")=="missing");
            if(id=="wrong")call("lists.undo");
            CHECK(call("lists.create")=="created");
            if(id=="twice")call("lists.create");
            status=call("lists.get_status");
        }else return 2;
        send({{"type","result"},{"op",op},{"status",status},{"count",0}});
    }
    return 0;
}

int main(int argc,char **argv) {
    if(QFileInfo(argv[0]).fileName()=="tandem-tasks")return child(argc==2?argv[1]:"");
    CHECK(qgetenv("TANDEM_WINDOW_TEST")=="isolated" && !qgetenv("DBUS_SESSION_BUS_ADDRESS").isEmpty() &&
          qgetenv("DBUS_SYSTEM_BUS_ADDRESS")==qgetenv("DBUS_SESSION_BUS_ADDRESS") &&
          qgetenv("HOME")==qgetenv("TANDEM_TEST_ROOT")+"/home");
    QCoreApplication app(argc,argv);
    auto bus=QDBusConnection::sessionBus();
    WAIT(bus.interface()->isServiceRegistered("org.freedesktop.login1").value());
    auto login=[&](QString fn){
        auto msg=QDBusMessage::createMethodCall("org.freedesktop.login1","/session","org.tandem.Test",fn);
        if(fn=="SetState")msg<<"active";
        auto reply=bus.call(msg,QDBus::Block,1500);
        CHECK(reply.type()==QDBusMessage::ReplyMessage);
        return reply.arguments().value(0).toInt();
    };
    login("SetState");
    SystemServices system;
    WAIT(system.windowSessionActive());
    IndexClient index;
    TaskImages images;
    TaskSession normal(index,images),calendar(TaskSession::Scope::Calendar,system,true),
                follow(TaskSession::Scope::Followup,system,true),off(TaskSession::Scope::Followup,system,false);
    CHECK(!off.available() && normal.available() && calendar.available() && follow.available());
    CHECK(!follow.valid({}) && follow.thumbnail({}).isEmpty());
    QStringList actions;
    QString result,id;
    int writes=0;
    const auto rev=follow.newId();
    for(auto *session:{&normal,&calendar,&follow,&off}){
        QObject::connect(session,&TaskSession::lost,[&]{result="lost";});
        QObject::connect(session,&TaskSession::finished,[&](QString,QString status,int count){
            CHECK(count==0);
            result=status;
        });
        QObject::connect(session,&TaskSession::action,[&,session](QString name,QString op){
            actions.append(name);
            if(name=="lists.create")++writes;
            if(op=="create_followup" && name=="lists.get_status" && !writes){
                if(id=="cancel")login("HoldChecks");
                if(id=="greeter")login("SetSilentGreeter");
            }
            session->answer(writes?"created":"missing",0);
        });
    }
    auto run=[&](TaskSession &session,QString op,QString expected,QString revision=QString()){
        result.clear();
        session.request(op,id,revision.isEmpty()?rev:revision);
        WAIT(!result.isEmpty());
        CHECK(result==expected);
    };
    id="basic";
    run(off,"preview_followup","lost");
    run(normal,"preview_followup","lost");
    run(calendar,"create_followup","lost");
    run(follow,"reminder_status","lost");
    run(follow,"create_list","lost");
    run(follow,"create_followup","lost");
    CHECK(actions.isEmpty());
    run(normal,"status","missing");
    run(calendar,"reminder_status","missing");
    CHECK(actions==QStringList({"notes.get_status","calendar.get_status"}));
    actions.clear();
    for(const auto &bad:{"early","stray"}){
        id=bad;run(follow,"preview_followup","lost");CHECK(actions.isEmpty());
    }
    for(const auto &bad:{"unchecked","wrong","revision","greeter"}){
        id=bad;
        run(follow,"preview_followup","ok");
        run(follow,"create_followup","lost",id=="revision"?follow.newId():rev);
        CHECK(!writes && actions.count()==actions.count("lists.get_status"));
        if(id=="greeter"){login("SetState");WAIT(system.windowSessionActive());}
    }
    id="cancel";
    run(follow,"preview_followup","ok");
    actions.clear();
    follow.request("create_followup",id,rev);
    WAIT(!actions.isEmpty());
    QEventLoop hold;
    QTimer::singleShot(120,&hold,&QEventLoop::quit);
    hold.exec();
    follow.stop();
    CHECK(login("ReleaseChecks")>0);
    CHECK(writes==0 && actions==QStringList{"lists.get_status"});
    for(const auto &next:{"twice","done"}){
        id=next;writes=0;actions.clear();
        run(follow,"preview_followup","ok");
        run(follow,"create_followup",id=="twice"?"lost":"created");
        CHECK(writes==1 && actions.count("lists.create")==1);
    }
    CHECK(actions==QStringList({"lists.get_status","lists.get_status","lists.create","lists.get_status"}));
    std::cout<<"PASS isolated task, calendar and followup actions, login1 recheck and cancellation\n";
}
