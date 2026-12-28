#pragma once
#include "FileIndex.h"
#include "IndexClient.h"
#include "ReferenceImage.h"
#include <QDir>
#include <QFile>
#include <unistd.h>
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
public:
    enum class Scope { Tasks, Calendar, Followup, Audio };
private:
    IndexClient *const index;
    TaskImages *const images;
    SystemServices *const session;
    const bool followup;
    const bool audio;
    const bool enabled;
    QProcess *process=nullptr;
    const QString program=QCoreApplication::applicationDirPath()+"/tandem-tasks";
    QTimer deadline;
    QString task,revision,operation;
    bool ready=false;
    bool checking=false,previewed=false,missing=false,issued=false;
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
                if(audio && (!session->windowSessionActive() ||
                   (name!="audio."+operation && !(name=="audio.get_status" && operation!="preview_volume"))))
                    return fail();
                if(followup){
                    if(!session->windowSessionActive())return fail();
                    if(name=="lists.create"){
                        if(operation!="create_followup" || !missing || issued)return fail();
                        issued=true;
                    }else if(name!="lists.get_status")return fail();
                }
                if(session && (name=="calendar.create_reminder" || name=="calendar.undo_reminder" ||
                               (followup && name=="lists.create") ||
                               (audio && (name=="audio.apply_volume" || name=="audio.undo_volume")))){
                    // Recheck login1 after confirmation. Revoking the panel
                    // detaches the child, even if a second request follows.
                    QPointer<TaskSession> self(this);
                    QPointer<QProcess> broker(process);
                    const int seq=pending;
                    checking=true;
                    session->checkWindowSession([self,broker,seq,name](bool active){
                        if(!self || !broker || self->process!=broker || self->pending!=seq)return;
                        self->checking=false;
                        if(!active)return self->fail();
                        emit self->action(name,self->operation);
                    });
                }else emit action(name,operation);
            }else if(type=="result" && msg["op"]==operation){
                deadline.stop();
                const auto op=operation;
                if(followup)previewed=op=="preview_followup" && missing &&
                    msg["status"]=="ok" && msg["count"].toInt(-1)==0;
                operation.clear();
                emit finished(op,msg["status"].toString(),msg["count"].toInt());
            }else return fail();
        }
        if(process && process->bytesAvailable()>4096)fail();
    }
    TaskSession(IndexClient *idx,TaskImages *loader,SystemServices *system,Scope scope,bool allow)
        :index(idx),images(loader),session(system),followup(scope==Scope::Followup),
         audio(scope==Scope::Audio),enabled(allow) {
        deadline.setSingleShot(true);
        connect(&deadline,&QTimer::timeout,this,&TaskSession::fail);
        if(followup || audio)connect(session,&SystemServices::windowSessionChanged,this,[this]{
            if(process && !session->windowSessionActive())fail();
        });
    }
public:
    TaskSession(IndexClient &idx,TaskImages &loader)
        :TaskSession(&idx,&loader,nullptr,Scope::Tasks,true){}
    TaskSession(Scope scope,SystemServices &system,bool allow)
        :TaskSession(nullptr,nullptr,&system,scope,allow && scope!=Scope::Tasks){}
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
        return index && !source.contains("manual") && index->online() && !index->grantId().isEmpty()
            && index->root()==source.value("root").toString()
            && FileIndex::checkSource(source);
    }
    // A manual selection exists only in a foreground file pane. Its
    // parent is the displayed folder, never an index root or a subtree.
    // Check metadata only. TaskImages opens and rechecks the exact object
    // through FileIndex::checkSource after the separate read approval.
    Q_INVOKABLE bool manualValid(const QVariantMap &source) const {
        if(!index || !source.value("manual").toBool() || source.contains("grant") ||
           source.contains("indexRevision"))return false;
        const auto home=QDir::homePath(), path=source.value("path").toString();
        const auto root=source.value("root").toString(), scope=index->root();
        const auto key=source.value("directoryKey").toString(), version=source.value("version").toString();
        if(home=="/" || !path.startsWith(home+"/") || path.contains(QChar::Null) ||
           path.contains("/.") || QDir::cleanPath(path)!=path || QFileInfo(path).absolutePath()!=root ||
           (!scope.isEmpty() && (root==scope || root.startsWith(scope+"/"))) ||
           key.isEmpty() || version.isEmpty() || FileIndex::directoryKey(root)!=key)return false;
        const auto ext=QFileInfo(path).suffix().toLower();
        if(ext!="png" && ext!="jpg" && ext!="jpeg" && ext!="webp")return false;
        struct stat st{};
        return !::lstat(QFile::encodeName(path).constData(),&st) && st.st_uid==::geteuid() &&
               st.st_nlink==1 && ReferenceImage::version(st)==version;
    }
    Q_INVOKABLE QString manualThumbnail(const QVariantMap &source) {
        return operation=="search" && pending && manualValid(source)?images->add(source):QString();
    }
    Q_INVOKABLE QString thumbnail(const QVariantMap &source) {
        return valid(source)?images->add(source):QString();
    }
    Q_INVOKABLE void clearImages(){if(images)images->clear();}
    Q_INVOKABLE void stop(){
        deadline.stop();
        operation.clear();task.clear();revision.clear();
        pending=last=0;
        ready=checking=previewed=missing=issued=false;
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
        const bool followupOp=op=="preview_followup" || op=="create_followup";
        const bool audioOp=op=="preview_volume" || op=="apply_volume" || op=="undo_volume";
        if(audio!=audioOp || followup!=followupOp || bool(session && !followup && !audio)!=reminder ||
           (session && !session->windowSessionActive()))return fail();
        if(followup && (issued || (op=="create_followup" && !previewed)))return fail();
        if(!available() || !operation.isEmpty() || id.isEmpty() || rev.isEmpty() ||
            (process && (id!=task || rev!=revision)))return fail();
        previewed=missing=false;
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
        process->start(program,session ? QStringList{audio?"--audio":followup?"--followup":"--calendar"} : QStringList());
    }
    Q_INVOKABLE void answer(QString status,int count) {
        if(!pending || checking)return fail();
        if(followup)missing=!issued && status=="missing" && count==0;
        const int seq=pending;
        pending=0;
        write({{"seq",seq},{"status",status},{"count",count}});
    }
signals:
    void action(QString name,QString op);
    void finished(QString op,QString status,int count);
    void lost();
};
