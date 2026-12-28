#pragma once

#include <QDeadlineTimer>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMutex>
#include <QProcess>
#include <QRegularExpression>
#include <QThread>
#include <QWaitCondition>
#include <functional>
#include <optional>
#include <sys/stat.h>
#include <unistd.h>

// No user-entered connector, mode, command or IPC address is accepted from
// QML. The UI sees only labels and short-lived indices into the last scan.
namespace DisplayModes {
struct Mode {
    int w=0,h=0,hz=0; // Sway reports millihertz.
    static Mode parse(const QJsonValue &v) {
        const auto o=v.toObject();
        return {o["width"].toInt(),o["height"].toInt(),o["refresh"].toInt()};
    }
    bool operator==(const Mode &other) const {return w==other.w && h==other.h && hz==other.hz;}
    bool safe() const {return w>=640 && w<=16384 && h>=480 && h<=16384 && hz>=24000 && hz<=500000;}
    QString label() const {
        QString value=QString("%1 × %2").arg(w).arg(h);
        if(hz>0)value+=" · "+QString::number(hz/1000.,'f',hz%1000?3:0)+" Hz";
        return value;
    }
};

struct Screen {
    QString name;
    Mode current;
    QList<Mode> choices;
    QJsonObject identity,rect;
    bool same(const Screen &other) const {
        return identity==other.identity && current==other.current && rect==other.rect;
    }
};
using Screens=QList<Screen>;

inline Screens parse(const QJsonArray &outputs) {
    // Real connectors end in a numeric port. In particular, never treat a
    // compositor selector such as "current" as an individual display name.
    static const QRegularExpression connector("\\A[A-Za-z][A-Za-z0-9_-]{0,55}-[0-9]{1,6}\\z");
    Screens result;
    for(const auto v:outputs) {
        const auto o=v.toObject();
        Screen s;
        s.name=o["name"].toString();
        if(!connector.match(s.name).hasMatch() || o["id"].toInt()<=0 ||
           !o["active"].toBool() || !o["power"].toBool(o["dpms"].toBool()) ||
           o["non_desktop"].toBool())continue;
        for(const auto &existing:result)if(existing.name==s.name)return {};
        s.current=Mode::parse(o["current_mode"]);
        s.rect=o["rect"].toObject();
        for(const auto key:{"id","name","make","model","serial","scale","transform","modes"})
            s.identity.insert(key,o[key]);
        const auto scale=o["scale"].toDouble();
        const auto rotation=o["transform"].toString();
        const bool rotated=rotation.endsWith("90") || rotation.endsWith("270");
        bool original=false;
        if(s.current.safe() && scale>0 && !rotation.isEmpty() && !s.rect.isEmpty()) {
            for(const auto entry:o["modes"].toArray()) {
                const auto m=Mode::parse(entry);
                if(m==s.current) { original=true; continue; }
                if(m.safe() && (rotated?m.h:m.w)/scale>=960 && (rotated?m.w:m.h)/scale>=600 &&
                   !s.choices.contains(m))s.choices.append(m);
            }
        }
        if(!original)s.choices.clear(); // A custom or unlisted original cannot be reliably restored.
        result.append(s);
    }
    return result;
}

// Pin the socket inode for the entire trial, including the rollback. swaymsg
// is called directly, never through a shell or the user's executable search path.
class Sway {
    QByteArray path=qgetenv("SWAYSOCK");
    struct stat original{};
    bool matches() const {
        struct stat now{};
        return path.startsWith('/') && !::lstat(path.constData(),&now) && S_ISSOCK(now.st_mode)
            && now.st_uid==::getuid() && now.st_dev==original.st_dev && now.st_ino==original.st_ino;
    }
    QJsonArray call(QStringList args) const {
        if(!matches())return {};
        QProcess client;
        client.setStandardInputFile(QProcess::nullDevice());
        client.setStandardErrorFile(QProcess::nullDevice());
        client.start("/usr/bin/swaymsg",QStringList{"-s",QString::fromLocal8Bit(path),"-r"}+args);
        if(!client.waitForStarted(800) || !client.waitForFinished(1400)) {
            client.kill();
            client.waitForFinished(400);
            return {};
        }
        if(client.exitCode()!=0 || client.exitStatus()!=QProcess::NormalExit || !matches())return {};
        return QJsonDocument::fromJson(client.readAllStandardOutput()).array();
    }
public:
    Sway() {::lstat(path.constData(),&original);}
    Screens read() const {return parse(call({"-t","get_outputs"}));}
    bool apply(const QString &name,Mode m) const {
        const auto spec=QString("%1x%2@%3Hz").arg(m.w).arg(m.h).arg(m.hz/1000.,0,'f',3);
        const auto reply=call({"output",name,"mode",spec});
        return reply.size()==1 && reply.first().toObject()["success"].toBool();
    }
};

// The GUI only displays the countdown. Even a stalled GUI cannot extend it.
// A disconnected or externally changed output must never receive an old mode.
class Job final : public QThread {
    QMutex mutex;
    QWaitCondition wake;
    QDeadlineTimer deadline;
    enum Decision { Pending, Keep, Cancel } decision=Pending;
    bool testing=false;
    struct Trial { Screen original;Mode desired; };
    std::optional<Trial> trial;
    Sway socket;
    std::optional<Screen> find(const Screen &screen) const {
        const auto list=read();
        for(const auto &s:list)if(s.identity==screen.identity)return s;
        return {};
    }
    QString attempt(const Trial &t) {
        const auto before=find(t.original);
        if(!before || !before->same(t.original) || !before->choices.contains(t.desired))
            return "显示器或模式已变化，请重新选择。";
        {
            QMutexLocker lock(&mutex);
            if(decision!=Pending)return "已取消试用。";
        }
        const bool applied=socket.apply(before->name,t.desired);
        auto shown=find(*before);
        // A modeset can transiently hide an output. Never send a second
        // write until the same output is verifiably on our proposed mode.
        if(!shown || shown->same(*before)) {
            msleep(150);
            shown=find(*before);
        }
        if(!shown || !(shown->current==t.desired))
            return "未能确认新模式，请检查当前显示。";
        bool keep=false;
        if(applied) {
            QMutexLocker lock(&mutex);
            deadline=QDeadlineTimer(15000,Qt::PreciseTimer);
            testing=true;
            while(decision==Pending && !deadline.hasExpired())wake.wait(&mutex,deadline);
            keep=decision==Keep;
            testing=false;
        }
        auto current=find(*shown);
        if(!current) {
            msleep(150);
            current=find(*shown);
        }
        if(!current || !current->same(*shown))return "显示器或模式已变化，未覆盖当前设置。";
        if(keep)return "已保留新模式，本次登录有效。";
        socket.apply(before->name,before->current);
        const auto restored=find(*before);
        if(!restored || !(restored->current==before->current))return "未能确认恢复，请检查当前显示。";
        return "已恢复原显示模式。";
    }
    void run() override {
        message=trial?attempt(*trial):QString();
        screens=read();
        if(screens.isEmpty() && message.isEmpty())message="没有可读取的活动显示器。";
    }
public:
    // Tests may supply advertised modes for Sway headless outputs, which
    // normally publish an empty table. The installed desktop always uses read().
    std::function<Screens()> read=[this]{return socket.read();};
    Screens screens;
    QString message;
    ~Job() override {cancel();wait();}
    void scan() {
        trial.reset();
        socket=Sway();
        start();
    }
    void preview(Screen original,Mode desired) {
        QMutexLocker lock(&mutex);
        trial=Trial{std::move(original),desired};
        decision=Pending;
        start();
    }
    int remaining() {
        QMutexLocker lock(&mutex);
        return testing && decision==Pending ? int((deadline.remainingTime()+999)/1000):0;
    }
    void keep() {
        QMutexLocker lock(&mutex);
        if(testing && decision==Pending && !deadline.hasExpired()){decision=Keep;wake.wakeAll();}
    }
    void cancel() {
        QMutexLocker lock(&mutex);
        decision=Cancel;
        wake.wakeAll();
    }
};
}
