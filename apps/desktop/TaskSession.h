#pragma once
#include "FileIndex.h"
#include "IndexClient.h"
#include "SystemServices.h"
#include <QCoreApplication>
#include <QFileInfo>
#include <QImageReader>
#include <QJsonDocument>
#include <QMutex>
#include <QProcess>
#include <QQuickImageProvider>
#include <QTimer>
#include <QBuffer>

// The image loader and the UI live on different threads. A QML URL is a
// one-use session reference, never the name of a file to reopen later.
class TaskImages final : public QQuickImageProvider {
    QMutex mutex;
    QHash<QString,QVariantMap> sources;
public:
    TaskImages():QQuickImageProvider(Image,ForceAsynchronousImageLoading){}
    QString add(const QVariantMap &source) {
        QMutexLocker lock(&mutex);
        const auto id=QUuid::createUuid().toString(QUuid::WithoutBraces);
        sources.insert(id,source);
        return "image://task-source/"+id;
    }
    void clear(){QMutexLocker lock(&mutex);sources.clear();}
    QImage requestImage(const QString &id,QSize *size,const QSize &requested) override {
        QVariantMap source;
        {QMutexLocker lock(&mutex);source=sources.value(id);}
        QByteArray bytes;
        QImage result;
        if(!source.isEmpty() && FileIndex::checkSource(source,&bytes)){
            QBuffer stream(&bytes);
            stream.open(QIODevice::ReadOnly);
            QImageReader reader(&stream);
            const auto format=reader.format().toLower();
            if(format=="png" || format=="jpeg" || format=="webp" || format=="bmp"){
                const auto bounds=reader.size();
                if(bounds.isValid() && !bounds.isEmpty() &&
                   qint64(bounds.width())*bounds.height()<=32000000){
                    auto cap=QSize(640,480);
                    if(!requested.isEmpty())cap=cap.boundedTo(requested);
                    reader.setScaledSize(bounds.scaled(cap,Qt::KeepAspectRatio));
                    reader.setAutoTransform(true);
                    result=reader.read();
                }
            }
        }
        {QMutexLocker lock(&mutex);if(!sources.contains(id))result={};}
        if(result.isNull()){result=QImage(1,1,QImage::Format_ARGB32);result.fill(Qt::transparent);}
        if(size)*size=result.size();
        return result;
    }
};

// One local task per child. The private ACI manager receives only opaque
// IDs, counts and status. The desktop retains the query and all user data.
class TaskSession final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    IndexClient &index;
    TaskImages &images;
    SystemServices *const calendar;
    const bool enabled;
    QProcess *process=nullptr;
    const QString program=QCoreApplication::applicationDirPath()+"/tandem-tasks";
    QTimer deadline;
    QString task,revision,operation;
    bool ready=false;
    int pending=0,last=0;
    void fail(){
        stop();
        emit lost();
    }
    void write(const QJsonObject &msg){
        auto frame=QJsonDocument(msg).toJson(QJsonDocument::Compact)+'\n';
        if(!process || process->write(frame)!=frame.size())fail();
    }
    void dispatch(){
        write({{"op",operation},{"task",task},{"revision",revision}});
    }
    void readFrames(){
        while(process && process->canReadLine()){
            const auto line=process->readLine(4097);
            if(line.size()>4096 || !line.endsWith('\n'))return fail();
            auto msg=QJsonDocument::fromJson(line).object();
            auto type=msg["type"].toString();
            if(!ready){
                if(type!="ready")return fail();
                ready=true;
                dispatch();
                continue;
            }
            if(operation.isEmpty() || pending || msg["task"]!=task || msg["revision"]!=revision)
                return fail();
            if(type=="call"){
                pending=msg["seq"].toInt();
                if(pending<=last)return fail();
                last=pending;
                const QString name=msg["action"].toString();
                if(calendar && (name=="calendar.create_reminder" || name=="calendar.undo_reminder")){
                    // Recheck login1 after confirmation. Revoking the panel
                    // detaches the child, even if a second request follows.
                    QPointer<TaskSession> self(this);
                    QPointer<QProcess> broker(process);
                    const int seq=pending;
                    calendar->checkWindowSession([self,broker,seq,name](bool active){
                        if(!self || !broker || self->process!=broker || self->pending!=seq)return;
                        if(!active)return self->fail();
                        emit self->action(name,self->operation);
                    });
                }else emit action(name,operation);
            }else if(type=="result" && msg["op"]==operation){
                deadline.stop();
                const auto op=operation;
                operation.clear();
                emit finished(op,msg["status"].toString(),msg["count"].toInt());
            }else return fail();
        }
        if(process && process->bytesAvailable()>4096)fail();
    }
public:
    TaskSession(IndexClient &idx,TaskImages &loader,SystemServices *calendarOnly=nullptr,bool allow=true)
        :index(idx),images(loader),calendar(calendarOnly),enabled(allow) {
        deadline.setSingleShot(true);
        connect(&deadline,&QTimer::timeout,this,&TaskSession::fail);
    }
    ~TaskSession() override{
        stop();
        // On desktop exit the event loop can no longer deliver the deferred
        // cleanup timer. Let every retiring broker handle EOF and reap its manager.
        for(auto *child:findChildren<QProcess*>(QString(),Qt::FindDirectChildrenOnly)){
            if(child->state()!=QProcess::NotRunning && !child->waitForFinished(1800)){
                child->kill();
                child->waitForFinished(500);
            }
        }
    }
    bool available() const {
        return enabled && QFileInfo(program).isExecutable() &&
               QFileInfo(QCoreApplication::applicationDirPath()+"/aci-manager").isExecutable();
    }
    Q_INVOKABLE QString newId() const {return QUuid::createUuid().toString(QUuid::WithoutBraces);}
    Q_INVOKABLE bool valid(const QVariantMap &source) const {
        return !calendar && index.online() && !index.grantId().isEmpty() && index.root()==source.value("root").toString()
            && FileIndex::checkSource(source);
    }
    Q_INVOKABLE QString thumbnail(const QVariantMap &source) {
        return valid(source)?images.add(source):QString();
    }
    Q_INVOKABLE void clearImages(){if(!calendar)images.clear();}
    Q_INVOKABLE void stop(){
        deadline.stop();
        operation.clear();task.clear();revision.clear();
        pending=last=0;
        ready=false;
        if(!process)return;
        auto child=process;
        process=nullptr;
        child->disconnect(this);
        child->closeWriteChannel();
        // EOF gives the broker time to stop its private manager. Never
        // reuse an old process or its buffered replies for a new grant.
        if(child->state()==QProcess::NotRunning)child->deleteLater();
        else{
            connect(child,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),child,&QObject::deleteLater);
            QTimer::singleShot(1800,child,[child]{if(child->state()!=QProcess::NotRunning)child->kill();});
        }
    }
    Q_INVOKABLE void request(QString op,QString id,QString rev) {
        const bool reminder=op=="preview_reminder" || op=="create_reminder" ||
                            op=="reminder_status" || op=="undo_reminder";
        if(bool(calendar)!=reminder || (calendar && !calendar->windowSessionActive()))return fail();
        if(!available() || !operation.isEmpty() || id.isEmpty() || rev.isEmpty() ||
            (process && (id!=task || rev!=revision)))return fail();
        operation=op;task=id;revision=rev;
        deadline.start(30000);
        if(process){dispatch();return;}
        process=new QProcess(this);
        auto env=QProcessEnvironment();
        for(auto key:{"HOME","XDG_RUNTIME_DIR","LANG"})
            if(qEnvironmentVariableIsSet(key))env.insert(key,qEnvironmentVariable(key));
        env.insert("PATH","/usr/bin:/bin");
        process->setProcessEnvironment(env);
        process->setStandardErrorFile(QProcess::nullDevice());
        connect(process,&QProcess::errorOccurred,this,[this](QProcess::ProcessError){fail();});
        connect(process,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,[this]{
            readFrames();
            if(!operation.isEmpty())fail();else stop();
        });
        connect(process,&QProcess::readyReadStandardOutput,this,&TaskSession::readFrames);
        process->start(program,calendar ? QStringList{"--calendar"} : QStringList());
    }
    Q_INVOKABLE void answer(QString status,int count) {
        if(!pending)return fail();
        const int seq=pending;
        pending=0;
        write({{"seq",seq},{"status",status},{"count",count}});
    }
signals:
    void action(QString name,QString op);
    void finished(QString op,QString status,int count);
    void lost();
};
