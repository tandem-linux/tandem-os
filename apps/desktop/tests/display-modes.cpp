// Exercise only the compositor launched here. No inherited display or session socket.
#include "../DisplayModes.h"
#include <QCoreApplication>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QTemporaryDir>
#include <cstdio>

using namespace DisplayModes;
#define CHECK(expr) do {if(!(expr)){std::fprintf(stderr,"FAIL line %d: %s\n",__LINE__,#expr);return 1;}}while(0)
static const QString first="HEADLESS-1", second="HEADLESS-2";
static const Mode original{1366,768,60000}, desired{1280,720,59940}, other{1152,720,60000};
static QJsonObject mode(Mode m) {return {{"width",m.w},{"height",m.h},{"refresh",m.hz}};}
static Screen screen(const Screens &screens,const QString &name=first){
    for(auto s:screens)if(s.name==name)return s;
    return {};
}
static bool started(Job &job) {
    for(int i=0;i<100 && job.isRunning();++i) {
        if(job.remaining())return true;
        QThread::msleep(25);
    }
    return false;
}

static int verify() {
    QJsonObject sample{{"id",7},{"name","HDMI-A-1"},{"active",true},{"power",true},
        {"scale",1},{"transform","normal"},{"rect",QJsonObject{{"width",1366},{"height",768}}},
        {"current_mode",mode(original)},{"modes",QJsonArray{mode(original),mode(desired),mode(desired),
            mode({1280,720,0}),mode({640,480,60000})}}};
    CHECK(parse({sample}).first().choices==QList<Mode>{desired});
    CHECK(parse({sample,sample}).isEmpty());
    auto copy=sample;
    copy["scale"]=2;
    CHECK(parse({copy}).first().choices.isEmpty());
    copy=sample;copy["modes"]=QJsonArray{mode(desired)};
    CHECK(parse({copy}).first().choices.isEmpty());
    copy=sample;copy["active"]=false;
    CHECK(parse({copy}).isEmpty());
    copy=sample;copy["name"]="HDMI-A-1 bad";
    CHECK(parse({copy}).isEmpty());
    copy=sample;copy["name"]="current";
    CHECK(parse({copy}).isEmpty());
    qInfo("PASS advertised choices only, safe size, unique connector, restorable original");

    Sway sway;
    const auto initial=sway.read();
    const auto untouched=screen(initial,second);
    CHECK(initial.size()==2 && screen(initial).current==original && untouched.name==second);
    CHECK(screen(initial).choices.isEmpty()); // Headless Sway has no monitor timing table.
    Job job;
    job.read=[&]{
        auto list=sway.read();
        for(auto &s:list)if(s.name==first)s.choices={original,desired,other};
        return list;
    };
    const auto saved=screen(job.read());
    QElapsedTimer elapsed;
    elapsed.start();
    job.preview(saved,desired);
    CHECK(started(job) && screen(sway.read()).current==desired);
    // Deliberately never run the GUI event loop or send a reply.
    CHECK(job.wait(23000) && elapsed.elapsed()>=14900 && screen(sway.read()).current==original);
    CHECK(job.message.contains("已恢复"));
    qInfo("PASS timed rollback without GUI events in %lld ms, including 59.940 Hz",elapsed.elapsed());
    job.preview(saved,desired);
    CHECK(started(job) && job.remaining()>=14);
    job.cancel();
    CHECK(job.wait(5000) && screen(sway.read()).current==original);
    job.preview(saved,desired);
    CHECK(started(job));
    job.keep();
    CHECK(job.wait(5000) && screen(sway.read()).current==desired && job.message.contains("已保留"));
    job.preview(saved,other);
    CHECK(job.wait(5000) && screen(sway.read()).current==desired && job.message.contains("重新选择"));
    qInfo("PASS cancel, keep, stale source rejected");
    job.preview(screen(job.read()),original);
    CHECK(started(job) && sway.apply(first,other));
    job.cancel();
    CHECK(job.wait(5000) && screen(sway.read()).current==other && job.message.contains("未覆盖"));
    job.preview(screen(job.read()),desired);
    CHECK(started(job));
    CHECK(QProcess::execute("/usr/bin/swaymsg",{"-s",qEnvironmentVariable("SWAYSOCK"),"-q","output",first,"unplug"})==0);
    job.cancel();
    CHECK(job.wait(5000) && screen(sway.read()).name.isEmpty() && job.message.contains("未覆盖"));
    CHECK(untouched.same(screen(sway.read(),second)));
    qInfo("PASS external mode left intact, unplug respected, second output unchanged");
    return 0;
}

int main(int argc,char **argv) {
    QCoreApplication app(argc,argv);
    CHECK(::getuid()!=0);
    QTemporaryDir home("/tmp/td-modes.XXXXXXXX");
    CHECK(home.isValid());
    QFile config(home.filePath("sway.conf"));
    CHECK(config.open(QIODevice::WriteOnly|QIODevice::NewOnly));
    config.write("xwayland disable\noutput HEADLESS-1 mode 1366x768@60Hz pos 0 0\n"
                 "output HEADLESS-2 mode 1440x900@60Hz pos 1366 0\n");
    config.close();
    QProcessEnvironment env;
    env.insert("PATH","/usr/bin:/bin");
    env.insert("HOME",home.path());
    env.insert("XDG_RUNTIME_DIR",home.path());
    env.insert("WLR_BACKENDS","headless");
    env.insert("WLR_RENDERER","pixman");
    env.insert("WLR_HEADLESS_OUTPUTS","2");
    env.insert("WLR_LIBINPUT_NO_DEVICES","1");
    QProcess server;
    server.setProcessEnvironment(env);
    server.start("/usr/bin/sway",{"-c",config.fileName()});
    CHECK(server.waitForStarted(3000));
    const auto path=home.filePath(QString("sway-ipc.%1.%2.sock").arg(getuid()).arg(server.processId()));
    qputenv("SWAYSOCK",path.toLocal8Bit());
    for(int i=0;i<150&&!QFile::exists(path);++i)QThread::msleep(30);
    CHECK(QFile::exists(path) && !QFileInfo(path).isSymLink());
    const int result=verify();
    server.terminate();
    if(!server.waitForFinished(2000)){server.kill();server.waitForFinished();}
    return result;
}
