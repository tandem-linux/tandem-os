#pragma once
#include "SystemServices.h"
#include <QDir>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QPointer>
#include <QProcess>
#include <QRegularExpression>
#include <QTimer>
#include <QUuid>
#include <sys/stat.h>
#include <unistd.h>

// Only the foreground desktop can originate a file selection. A stored path,
// an assistant prompt and an MCP client are not sources of file references.
class RenameSession final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    SystemServices &system;
    const QString base = QCoreApplication::applicationDirPath();
    const bool enabled;
    QProcess *child = nullptr;
    QTimer timer;
    QString id, waiting, permitted;
    QVariantList selection;
    QString prefix;
    bool moving=false;
    QVariantMap sourceDir, targetDir;
    quint64 epoch = 0;
    static QString ns(timespec t){
        return QString::number(qlonglong(t.tv_sec)*1000000000LL+t.tv_nsec);
    }
    static bool allowedDirectory(const QString &path,struct stat &dir){
        const auto home=QDir::homePath();
        if(path!=home && !path.startsWith(home+"/"))return false;
        if(path.contains("/.") || path.contains(QChar::Null) || QDir::cleanPath(path)!=path ||
           QFileInfo(path).canonicalFilePath()!=path)return false;
        for(auto current=path; ; current=QFileInfo(current).absolutePath()){
            struct stat entry{};
            if(lstat(QFile::encodeName(current).constData(),&entry) ||
               !S_ISDIR(entry.st_mode) || entry.st_uid!=geteuid() || (entry.st_mode&0022))return false;
            if(current==path)dir=entry;
            if(current==home)return true;
            if(!current.startsWith(home+"/"))return false;
        }
    }
    bool foreground() const {
        return enabled && system.windowSessionActive() && QGuiApplication::focusWindow()
               && QGuiApplication::applicationState()==Qt::ApplicationActive;
    }
    bool selected() const {
        if(moving && (targetDir.isEmpty() || sourceDir.isEmpty() ||
           bindDirectory(targetDir.value("path").toString())!=targetDir ||
           bindDirectory(sourceDir.value("path").toString())!=sourceDir))return false;
        for(const auto &entry:selection){
            auto ref=entry.toMap();
            if(ref.isEmpty() || bindFile(ref.value("path").toString())!=ref)return false;
        }
        return true;
    }
    void failed(){
        stop();
        emit result({{"status",system.windowSessionActive()?"error":"session"}});
    }
    void send(const QJsonObject &obj){
        auto bytes=QJsonDocument(obj).toJson(QJsonDocument::Compact)+'\n';
        timer.start(20000);
        if(bytes.size()>196608 || !child || child->write(bytes)!=bytes.size())failed();
    }
    void receive(){
        if(!child)return;
        if(!child->canReadLine()){
            if(child->bytesAvailable()>98304)failed();
            return;
        }
        const auto line=child->readLine(98305);
        if(waiting.isEmpty() || line.size()>98304 || !line.endsWith('\n') ||
           child->bytesAvailable() || !foreground())return failed();
        const auto obj=QJsonDocument::fromJson(line).object();
        const auto state=obj.value("status").toString(), op=obj.value("op_id").toString();
        const auto count=obj.value("count").toInt(-1);
        const auto items=obj.value("items").toArray();
        const auto folder=obj.value("folder").toString(),target=obj.value("target").toString();
        if(obj.size()!=6 || !obj.value("items").isArray() || !obj.value("folder").isString() ||
           !obj.value("target").isString() || (!moving && !target.isEmpty()) ||
           count<0 || count>32 || items.size()>32 || (!id.isEmpty() && op!=id))return failed();
        if(waiting=="preview" && state=="draft"){
            if(count || selection.isEmpty() || items.size()!=selection.size() || !selected())return failed();
            if(moving && (target!=targetDir.value("path").toString() ||
                          folder!=sourceDir.value("path").toString()))return failed();
            for(int i=0;i<items.size();++i){
                const auto row=items[i].toObject();
                QFileInfo info(selection[i].toMap().value("path").toString());
                if(obj.value("folder")!=info.absolutePath() || row.value("before")!=info.fileName() ||
                   row.value("after")!=prefix+info.fileName())return failed();
            }
            permitted="apply";
        }else if(waiting=="latest" && (state=="applied" || state=="partial")){
            if(!count || count!=items.size())return failed();
            if(moving){
                sourceDir=bindDirectory(folder);
                targetDir=bindDirectory(target);
                if(folder==target || !selected())return failed();
                for(const auto &entry:items){
                    const auto row=entry.toObject();
                    if(row.value("before").toString().isEmpty() ||
                       row.value("before")!=row.value("after"))return failed();
                }
            }
            permitted="undo";
        }else if(!((waiting=="latest" && state=="empty") ||
                   ((waiting=="latest" || waiting=="preview") && state=="other" && items.isEmpty() && !count) ||
                   (waiting=="apply" && (state=="applied" || state=="partial")) ||
                   (waiting=="undo" && (state=="undone" || state=="partial")) ||
                   state=="changed" || state=="review" || state=="conflict"))return failed();
        waiting.clear();
        if(!permitted.isEmpty()){
            if(QUuid(op).isNull() || QUuid(op).toString(QUuid::WithoutBraces)!=op)return failed();
            id=op;
            timer.start(60000);
        }else stop();
        emit result(obj.toVariantMap());
    }
    void begin(const QString &mode,const QJsonObject &msg){
        if(!available() || !foreground())return failed();
        child=new QProcess(this);
        QProcessEnvironment env;
        env.insert("LANG","C.UTF-8");
        env.insert("PATH","/usr/bin:/bin");
        env.insert("HOME",QDir::homePath());
        if(qEnvironmentVariableIsSet("XDG_STATE_HOME"))
            env.insert("XDG_STATE_HOME",qEnvironmentVariable("XDG_STATE_HOME"));
        child->setProcessEnvironment(env);
        child->setWorkingDirectory("/");
        child->setStandardErrorFile(QProcess::nullDevice());
        connect(child,&QProcess::readyReadStandardOutput,this,&RenameSession::receive);
        connect(child,&QProcess::errorOccurred,this,[this](QProcess::ProcessError){failed();});
        connect(child,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),this,[this]{
            const auto token=epoch;
            receive();
            if(child && token==epoch)failed();
        });
        waiting=mode;
        child->start("/usr/bin/python3",{"-IB",base+"/tools/rename_host.py"});
        send(msg);
    }
public:
    RenameSession(SystemServices &services,bool regular):system(services),enabled(regular){
        timer.setSingleShot(true);
        timer.setTimerType(Qt::PreciseTimer);
        connect(&timer,&QTimer::timeout,this,&RenameSession::failed);
        connect(&system,&SystemServices::windowSessionChanged,this,[this]{
            if(child && !system.windowSessionActive())failed();
        });
        connect(&system,&SystemServices::taskSessionInvalidated,this,[this]{if(child)failed();});
        connect(qGuiApp,&QGuiApplication::applicationStateChanged,this,[this]{
            if(child && !foreground())failed();
        });
    }
    ~RenameSession() override {
        stop();
        for(auto *p:findChildren<QProcess *>(QString(),Qt::FindDirectChildrenOnly)){
            if(p->state()!=QProcess::NotRunning && !p->waitForFinished(2200)){
                p->kill();
                p->waitForFinished(500);
            }
        }
    }
    bool available() const {
        return enabled && QFileInfo("/usr/bin/python3").isExecutable()
            && QFileInfo(base+"/aci-manager").isExecutable()
            && QFileInfo(base+"/tools/rename_host.py").isFile()
            && QFileInfo(base+"/tools/private_aci.py").isFile()
            && QFileInfo(base+"/tools/rename_store.py").isFile()
            && (QFileInfo(base+"/sdk/python/workflow.py").isFile() ||
                QFileInfo(base+"/../../services/aci/sdk/python/workflow.py").isFile());
    }
    Q_INVOKABLE QVariantMap bindDirectory(const QString &path) const {
        struct stat dir{};
        if(!enabled || !allowedDirectory(path,dir))return {};
        const QStringList parts={QString::number(qulonglong(dir.st_dev)),
            QString::number(qulonglong(dir.st_ino)),ns(dir.st_ctim)};
        return {{"path",path},{"version",parts.join(':')}};
    }
    Q_INVOKABLE QVariantMap bindFile(const QString &path) const {
        const auto home=QDir::homePath();
        if(!enabled || !path.startsWith(home+"/") || path.contains("/.") ||
           path.contains(QChar::Null) || QDir::cleanPath(path)!=path ||
           QFileInfo(path).canonicalFilePath()!=path)return {};
        struct stat s{},dir{};
        if(lstat(QFile::encodeName(path).constData(),&s) || !S_ISREG(s.st_mode) ||
           s.st_nlink!=1 || s.st_uid!=geteuid() || (s.st_mode&(S_ISUID|S_ISGID|0022)))return {};
        if(!allowedDirectory(QFileInfo(path).absolutePath(),dir))return {};
        const QStringList parts={QString::number(qulonglong(s.st_dev)),QString::number(qulonglong(s.st_ino)),
            QString::number(qlonglong(s.st_size)),ns(s.st_mtim),ns(s.st_ctim),
            QString::number(qulonglong(dir.st_dev)),QString::number(qulonglong(dir.st_ino))};
        return {{"path",path},{"version",parts.join(':')}};
    }
    Q_INVOKABLE void stop(){
        ++epoch;
        timer.stop();
        moving=false;sourceDir.clear();targetDir.clear();
        id.clear();permitted.clear();waiting.clear();selection.clear();prefix.clear();
        if(!child)return;
        auto *p=child;
        child=nullptr;
        p->disconnect(this);
        // The provider also watches this pipe before every rename syscall.
        p->closeWriteChannel();
        if(p->state()==QProcess::NotRunning)p->deleteLater();
        else {
            connect(p,qOverload<int,QProcess::ExitStatus>(&QProcess::finished),p,&QObject::deleteLater);
            QTimer::singleShot(2500,p,[p]{if(p->state()!=QProcess::NotRunning)p->kill();});
        }
    }
    Q_INVOKABLE void preview(const QVariantList &refs,const QString &text){
        stop();
        static const QRegularExpression valid(QStringLiteral("\\A[\\x{3400}-\\x{4dbf}\\x{4e00}-\\x{9fff}A-Za-z0-9_-]{1,24}\\z"));
        if(refs.isEmpty() || refs.size()>32 || !valid.match(text).hasMatch())return failed();
        selection=refs;prefix=text;
        if(!selected())return failed();
        begin("preview",{{"mode","preview"},{"refs",QJsonArray::fromVariantList(refs)},{"prefix",text}});
    }
    Q_INVOKABLE void latest(){
        stop();
        begin("latest",{{"mode","latest"}});
    }
    Q_INVOKABLE void previewMove(const QVariantList &refs,const QVariantMap &destination){
        stop();
        if(refs.isEmpty() || refs.size()>32 || destination.isEmpty())return failed();
        const auto folder=QFileInfo(refs.first().toMap().value("path").toString()).absolutePath();
        if(destination.value("path").toString()==folder)return failed();
        moving=true;
        sourceDir=bindDirectory(folder);
        targetDir=destination;
        selection=refs;
        if(!selected())return failed();
        begin("preview",{{"mode","move"},{"refs",QJsonArray::fromVariantList(refs)},
                         {"destination",QJsonObject::fromVariantMap(destination)}});
    }
    Q_INVOKABLE void latestMove(){
        stop();
        moving=true;
        begin("latest",{{"mode","latest_move"}});
    }
    Q_INVOKABLE void confirm(const QString &op,const QString &action){
        if(!foreground() || !child || op!=id || action!=permitted || permitted.isEmpty() ||
           !timer.isActive() || !selected())return failed();
        permitted.clear();
        const auto token=epoch;
        QPointer<RenameSession> self(this);
        system.checkWindowSession([self,token,op,action](bool ok){
            if(!self || token!=self->epoch)return;
            if(!ok || !self->foreground() || !self->timer.isActive() || !self->selected())
                return self->failed();
            self->waiting=action;
            self->send({{"op_id",op},{"confirm",action}});
        });
    }
signals:
    void result(QVariantMap data);
};
