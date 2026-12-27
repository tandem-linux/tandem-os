// Hold, cancel, crash and retry through the actual Qt worker lifecycle.
#include "WishStream.h"
#include <QTemporaryDir>
#include <QElapsedTimer>
#include <QThread>
#include <sys/wait.h>
#include <cassert>
#include <cstdio>

static const QString busy=QStringLiteral("本机模型正在使用中，请稍后重试");
static void until(const std::function<bool()> &condition){
    QElapsedTimer t;
    t.start();
    while(!condition()){
        assert(t.elapsed()<4000);
        QCoreApplication::processEvents(QEventLoop::AllEvents,20);
        QCoreApplication::sendPostedEvents(nullptr,QEvent::DeferredDelete);
        QThread::msleep(2);
    }
}

static void compete(){
    // The winner blocks on its pipe until killed, so all other attempts must
    // finish immediately. Synchronize on actual kernel pipe events.
    int start[2],out[2],hold[2];
    assert(!pipe(start)&&!pipe(out)&&!pipe(hold));
    constexpr int jobs=16;
    pid_t pids[jobs],winner=0;
    for(int i=0;i<jobs;i++){
        const pid_t pid=fork();assert(pid>=0);
        if(pid==0){
            close(start[1]);close(out[0]);close(hold[1]);
            char ch;
            if(read(start[0],&ch,1)!=1)_exit(2);
            InferenceLease slot;
            auto error=slot.acquire();
            int result=error.isEmpty()?i:error==busy?-1:-2;
            if(write(out[1],&result,sizeof result)!=sizeof result)_exit(3);
            if(result>=0)while(read(hold[0],&ch,1)>0){}
            _exit(0);
        }
        pids[i]=pid;
    }
    close(start[0]);close(out[1]);close(hold[0]);
    for(int i=0;i<jobs;i++)assert(write(start[1],"x",1)==1);
    for(int i=0;i<jobs;i++){
        int result;
        assert(read(out[0],&result,sizeof result)==sizeof result);
        assert(result>=-1 && result<jobs);
        if(result>=0){assert(winner==0);winner=pids[result];}
    }
    assert(winner>0);
    InferenceLease retry;
    assert(retry.acquire()==busy);
    assert(!kill(winner,SIGKILL));
    for(auto pid:pids){
        int status;
        assert(waitpid(pid,&status,0)==pid);
        if(pid==winner)assert(WIFSIGNALED(status)&&WTERMSIG(status)==SIGKILL);
        else assert(WIFEXITED(status)&&WEXITSTATUS(status)==0);
    }
    close(start[1]);close(out[0]);close(hold[1]);
    assert(retry.acquire().isEmpty());
    puts("PASS 16 process race, one winner, 15 busy, kernel released lock on SIGKILL");
}

static void unsafe(const QString &root){
    auto path=(root+"/tandem-inference.lock").toLocal8Bit();
    auto other=(root+"/other").toLocal8Bit();
    InferenceLease attempt;
    auto reject=[&]{
        auto error=attempt.acquire();
        assert(!error.isEmpty()&&error!=busy);
    };
    assert(!unlink(path));
    assert(!symlink("other",path));reject();assert(!unlink(path));
    assert(!mkfifo(path,0600));reject();assert(!unlink(path));
    assert(!mkdir(path,0700));reject();assert(!rmdir(path));
    QFile file(path);assert(file.open(QIODevice::NewOnly|QIODevice::WriteOnly));file.close();
    assert(!chmod(path,0644));reject();assert(!chmod(path,0600));
    assert(!link(path,other));reject();assert(!unlink(other));
    assert(file.open(QIODevice::WriteOnly));assert(file.write("sentinel")==8);file.close();
    reject();assert(file.open(QIODevice::ReadOnly));assert(file.readAll()=="sentinel");file.close();
    assert(!unlink(path));
    assert(!chmod(root.toLocal8Bit(),0755));reject();assert(!chmod(root.toLocal8Bit(),0700));
    qputenv("XDG_RUNTIME_DIR","relative");reject();
    qunsetenv("XDG_RUNTIME_DIR");reject();
    qputenv("XDG_RUNTIME_DIR",root.toLocal8Bit());
    assert(attempt.acquire().isEmpty());
    puts("PASS 9 invalid runtime or file cases rejected, nonempty sentinel untouched");
}

int main(int argc,char **argv){
    if(argc==5 && QByteArray(argv[1])=="-IB"){
        // Minimal fixture in place of the runtime. Deliberately never uses
        // paths supplied by the input JSON or writes to real application data.
        QFile in;assert(in.open(stdin,QIODevice::ReadOnly));
        auto prompt=QJsonDocument::fromJson(in.readAll()).object()["prompt"].toString();
        if(prompt=="crash")return 2;
        if(prompt=="hold"){
            QFile marker(QString::fromLocal8Bit(argv[3])+"/started");
            assert(marker.open(QIODevice::NewOnly|QIODevice::WriteOnly));marker.close();
            for(;;)pause();
        }
        puts(R"({"beginRendering":{"surfaceId":"wish-generated-x"}})");
        puts(R"({"done":true})");return 0;
    }
    assert(argc==1);
    umask(0077);
    QTemporaryDir dir;assert(dir.isValid());
    qputenv("XDG_RUNTIME_DIR",dir.path().toLocal8Bit());
    compete();
    unsafe(dir.path());
    QCoreApplication app(argc,argv);
    qputenv("TANDEM_WISH_URL","local-model");
    qputenv("TANDEM_AGENT_MODEL_DIR",dir.path().toLocal8Bit());
    qputenv("TANDEM_AGENT_NODE","/test-node");
    qputenv("TANDEM_AGENT_PYTHON",app.applicationFilePath().toLocal8Bit());
    WishStream stream(false);
    int failed=0,done=0;
    QObject::connect(&stream,&WishStream::failed,[&]{++failed;});
    QObject::connect(&stream,&WishStream::completed,[&]{++done;});
    auto start=[&](QString prompt){return stream.start("generated:x",{{"prompt",prompt}});};
    InferenceLease probe;
    assert(probe.acquire().isEmpty());
    assert(start("normal")==busy && !stream.findChild<QProcess*>());
    probe.release();
    assert(start("hold").isEmpty());
    until([&]{return QFileInfo::exists(dir.path()+"/started");});
    assert(probe.acquire()==busy);
    stream.cancel();
    until([&]{return probe.acquire().isEmpty();});
    probe.release();
    assert(!failed && !done);
    assert(start("crash").isEmpty());
    until([&]{return failed==1;});
    qputenv("TANDEM_AGENT_PYTHON",(dir.path()+"/absent").toLocal8Bit());
    assert(start("normal").isEmpty());
    until([&]{return failed==2;});
    qputenv("TANDEM_AGENT_PYTHON",app.applicationFilePath().toLocal8Bit());
    for(int n=1;n<=24;++n){
        assert(start("normal").isEmpty());
        until([&]{return done==n;});
    }
    assert(probe.acquire().isEmpty()&&failed==2);
    puts("PASS real WishStream with fixture worker: busy before launch, cancel, crash, missing executable and 24 retries");
}
