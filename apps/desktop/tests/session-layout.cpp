// Exercise the same persistent settings path as the desktop in a disposable profile.
#include "SessionLayout.h"
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSettings>
#include <QTemporaryDir>
#include <cassert>
#include <cstdio>
#include <sys/wait.h>
#include <unistd.h>

#ifdef NDEBUG
#error Session layout tests require active assertions
#endif

namespace {
const auto recovery = QStringLiteral("agentLayoutRecoveryV1");
const auto names = QStringLiteral("[\"Workspace\",\"Second\"]");
const auto canary = QStringLiteral("private-path-or-notebook-title");
const auto apps = QJsonArray{
    QJsonObject{{"id","files"},{"group","files"},{"space",0},{"order",3},
                {"x",175.5},{"y",88},{"w",910},{"h",604},{"mode","free"},
                {"min",false},{"front",true},{"arg",canary}},
    QJsonObject{{"id","notes"},{"group","notes"},{"space",0},{"order",2},
                {"x",110},{"y",123.5},{"w",716},{"h",517},{"mode","max"},
                {"min",false},{"front",false},{"arg",""}},
    QJsonObject{{"id","settings"},{"group","settings"},{"space",1},{"order",1},
                {"x",260},{"y",108},{"w",840},{"h",633},{"mode","free"},
                {"min",true},{"front",false},{"arg",""}}
};

template<class T> QString json(const T &doc) {
    return QString::fromUtf8(QJsonDocument(doc).toJson(QJsonDocument::Compact));
}
QJsonArray patch(QJsonArray rows, int index, const QString &key, const QJsonValue &value) {
    auto item = rows.at(index).toObject();
    item[key] = value;
    rows[index] = item;
    return rows;
}
QJsonArray session(const QSettings &data) {
    auto s = QJsonDocument::fromJson(data.value("session").toString().toUtf8());
    assert(s.isArray());
    return s.array();
}
QJsonObject record(const QSettings &data) {
    auto doc = QJsonDocument::fromJson(data.value(recovery).toString().toUtf8());
    assert(doc.isObject());
    return doc.object();
}
const auto split = patch(patch(apps,0,"mode","left"),1,"mode","right");

void splitWindows(QSettings &data) {
    assert(SessionLayout::apply(data,names,0,json(apps),"files","left","notes","right",false));
    assert(data.status()==QSettings::NoError && session(data)==split && data.contains(recovery));
}
QVariantList prompt(QSettings &data) {
    const auto expected = SessionLayout::inspect(data,json(split),0);
    assert(expected.size()==2);
    assert(expected[0].toMap().value("app")=="files");
    assert(expected[0].toMap().value("from")=="free");
    assert(expected[0].toMap().value("to")=="left");
    assert(expected[1].toMap().value("app")=="notes");
    assert(expected[1].toMap().value("from")=="max");
    assert(expected[1].toMap().value("to")=="right");
    return expected;
}

// A normal close would disguise a missing synchronous write in apply or resolve.
template<class Action> void crashAfter(Action action) {
    const auto child = fork();
    assert(child>=0);
    if (child==0) { action(); _exit(1); }
    int status;
    assert(waitpid(child,&status,0)==child);
    assert(WIFEXITED(status) && WEXITSTATUS(status)==0);
}

void restart(const QString &file,bool restore) {
    crashAfter([&]{
        QSettings data(file,QSettings::IniFormat);
        data.setValue("tandem.files.v1",canary);
        splitWindows(data);
        _exit(0); // skip settings destructor
    });
    crashAfter([&]{
        QSettings data(file,QSettings::IniFormat);
        assert(data.value("tandem.files.v1")==canary && session(data)==split);
        const auto metadata = record(data);
        assert(metadata.value("v").toInt()==1 && metadata.value("space").toInt(-1)==0);
        assert(metadata.value("changes").toArray().size()==2);
        assert(metadata.value("fingerprint").toString().size()==64);
        for (const auto &k : {canary,QStringLiteral("receipt"),QStringLiteral("token"),
                               QStringLiteral("album"),QStringLiteral("arg")})
            assert(!data.value(recovery).toString().contains(k));
        const auto choices = prompt(data);
        assert(SessionLayout::resolve(data,names,0,json(split),choices,restore));
        _exit(0);
    });
    QSettings data(file,QSettings::IniFormat);
    assert(!data.contains(recovery));
    assert(data.value("tandem.files.v1")==canary);
    assert(session(data)==(restore ? apps : split));
    assert(SessionLayout::inspect(data,json(session(data)),0).isEmpty());
}

void singleAndUndo(const QString &file) {
    QSettings data(file,QSettings::IniFormat);
    assert(SessionLayout::apply(data,names,0,json(apps),"files","max","","",false));
    auto single = patch(apps,0,"mode","max");
    assert(session(data)==single);
    const QVariantList expected=SessionLayout::inspect(data,json(single),0);
    assert(expected.size()==1);
    assert(SessionLayout::resolve(data,names,0,json(single),expected,true));
    assert(!data.contains(recovery) && session(data)==apps);
    assert(!SessionLayout::resolve(data,names,0,json(single),expected,true));
    splitWindows(data);
    assert(SessionLayout::apply(data,names,0,json(split),"files","free","notes","max",true));
    assert(session(data)==apps && !data.contains(recovery));
}

void conflicts(const QString &file) {
    QSettings data(file,QSettings::IniFormat);
    splitWindows(data);
    const auto expected=prompt(data);
    const auto before=data.value(recovery);
    assert(SessionLayout::apply(data,names,0,json(split),"files","left","notes","right",false));
    assert(data.value(recovery)==before && prompt(data)==expected);
    // Focus/order, folder navigation and unrelated frames must survive a rollback.
    const auto newer=patch(patch(patch(split,2,"x",555),0,"order",14),0,"arg","elsewhere");
    assert(SessionLayout::save(data,names,0,json(newer)));
    assert(SessionLayout::resolve(data,names,0,json(newer),expected,true));
    assert(session(data)==patch(patch(newer,0,"mode","free"),1,"mode","max"));
    splitWindows(data);
    const auto original=data.value(recovery);
    auto duplicate=split;
    duplicate.append(split.at(0));
    auto missing=split;
    missing.removeAt(1);
    const QList<QJsonArray> invalid {
        missing, duplicate, patch(split,0,"id","browser"), patch(split,0,"space",1),
        patch(split,1,"x",111), patch(split,0,"y",89), patch(split,1,"w",715),
        patch(split,0,"h",605), patch(split,0,"min",true), patch(split,1,"group","regrouped"),
        patch(split,1,"mode","free"), patch(split,0,"x","175.5")
    };
    for(const auto &changed:invalid) {
        assert(SessionLayout::inspect(data,json(changed),0).isEmpty());
        assert(!SessionLayout::resolve(data,names,0,json(changed),expected,true));
        assert(session(data)==split && data.value(recovery)==original);
    }
    assert(SessionLayout::inspect(data,json(split),1).isEmpty());
    assert(!SessionLayout::resolve(data,names,1,json(split),expected,true));
    assert(!SessionLayout::resolve(data,names,0,json(split),{},true));
    assert(!SessionLayout::resolve(data,names,0,json(split),{expected.first()},true));
    // The live and saved layouts must both still match after local confirmation.
    const auto moved=patch(split,0,"x",503);
    data.setValue("session",json(moved));
    assert(!SessionLayout::resolve(data,names,0,json(split),expected,true));
    assert(session(data)==moved);
    data.setValue("session",json(split));
    assert(SessionLayout::save(data,names,0,json(moved)));
    assert(!data.contains(recovery));
    assert(SessionLayout::save(data,names,0,json(split)));
    assert(!SessionLayout::resolve(data,names,0,json(split),expected,true));
    assert(session(data)==split);
}

void metadata(const QString &file) {
    QSettings data(file,QSettings::IniFormat);
    splitWindows(data);
    const auto expected=prompt(data);
    const auto pristine=record(data);
    const auto issued=qint64(pristine["time"].toDouble());
    assert(SessionLayout::inspect(data,json(split),0,issued-1).isEmpty());
    assert(SessionLayout::inspect(data,json(split),0,issued)==expected);
    assert(SessionLayout::inspect(data,json(split),0,issued+86399)==expected);
    assert(SessionLayout::inspect(data,json(split),0,issued+86400).isEmpty());
    data.setValue("spaceIndex","1");
    assert(SessionLayout::inspect(data,json(split),0).isEmpty());
    data.setValue("spaceIndex","0");
    for (const auto malformed : {"[]","{}","[1]","[null]","[\"\"]","[\"  \"]"}) {
        data.setValue("spaceNames",malformed);
        assert(SessionLayout::inspect(data,json(split),0).isEmpty());
    }
    data.setValue("spaceNames",names);
    auto reject=[&](const QString &bad) {
        data.setValue(recovery,bad);
        assert(SessionLayout::inspect(data,json(split),0).isEmpty());
        assert(!SessionLayout::resolve(data,names,0,json(split),expected,true));
        assert(session(data)==split);
    };
    for (const auto &s : {QString(),QString("{"),QString("[]"),QString(2048,'a'),
                          json(pristine)+" ",json(pristine).replace("free","right")})
        reject(s);
    for (const auto &key : pristine.keys()) {
        auto bad=pristine;
        bad.remove(key);
        reject(json(bad));
    }
    const auto changes=pristine["changes"].toArray();
    for(const auto &badChanges : {QJsonArray(), QJsonArray{changes[0],changes[0]},
            patch(changes,0,"from","unsupported"),patch(changes,0,"app","browser"),
            patch(changes,1,"to","left"),patch(changes,1,"extra",canary)}) {
        auto bad=pristine;
        bad["changes"]=badChanges;
        reject(json(bad));
    }
    data.setValue(recovery,json(pristine));
    assert(prompt(data)==expected);
}

void refused(const QString &file) {
    QSettings data(file,QSettings::IniFormat);
    splitWindows(data);
    const auto saved=data.value(recovery);
    auto reject=[&](const QJsonArray &rows,const QString &id,const QString &mode,
                    const QString &other="",const QString &secondMode="") {
        assert(!SessionLayout::apply(data,names,0,json(rows),id,mode,other,secondMode,false));
        assert(session(data)==split && data.value(recovery)==saved);
    };
    reject(apps,"files","left","files","right");
    reject(apps,"files","right","notes","left");
    reject(apps,"files","left","settings","right");
    reject(apps,"files","unrecognised");
    reject(patch(apps,0,"id","browser"),"browser","max");
    reject(patch(apps,0,"w",0),"files","max");
    reject(patch(apps,0,"min",true),"files","max");
    auto duplicate=apps;
    duplicate.append(apps[0]);
    reject(duplicate,"files","left");
    assert(!SessionLayout::save(data,names,-1,json(apps)));
    assert(!SessionLayout::save(data,names,2,json(apps)));
    assert(!SessionLayout::save(data,names,0,"{}"));
    assert(!SessionLayout::save(data,"[\"  \"]",0,json(apps)));
    assert(!SessionLayout::apply(data,"[1]",0,json(apps),"files","left","","",false));
    data.setAtomicSyncRequired(false);
    assert(!SessionLayout::save(data,names,0,json(apps)));
    assert(!SessionLayout::resolve(data,names,0,json(split),prompt(data),true));
    assert(session(data)==split && data.value(recovery)==saved);
}

void writeFailure(const QString &dir) {
    // An ordinary file cannot be a settings directory, even when running as root.
    QFile block(dir+"/not-a-directory");
    assert(block.open(QIODevice::WriteOnly|QIODevice::NewOnly));
    block.close();
    QSettings failed(block.fileName()+"/desktop.ini",QSettings::IniFormat);
    assert(!SessionLayout::apply(failed,names,0,json(apps),"files","max","","",false));
    assert(failed.status()!=QSettings::NoError);
    assert(!failed.contains(recovery) && !failed.contains("session"));
    assert(!SessionLayout::save(failed,names,0,json(apps)));

    // Make the settings directory temporarily unavailable, then restore it
    // before destruction. No rejected update may be flushed on a later sync.
    const auto folder=dir+"/profile";
    const auto file=folder+"/desktop.ini";
    assert(QDir().mkdir(folder));
    QVariant recoveryBefore;
    {
        QSettings data(file,QSettings::IniFormat);
        splitWindows(data);
        recoveryBefore=data.value(recovery);
        assert(QDir().rename(folder,folder+".saved"));
        QFile obstacle(folder);
        assert(obstacle.open(QIODevice::WriteOnly|QIODevice::NewOnly));
        obstacle.close();
        assert(!SessionLayout::apply(data,names,0,json(split),"files","free","notes","max",true));
        assert(data.status()!=QSettings::NoError);
        assert(QFile::rename(folder,folder+".obstacle"));
        assert(QDir().rename(folder+".saved",folder));
        assert(data.value(recovery)==recoveryBefore && session(data)==split);
        data.sync();
    }
    QSettings reopened(file,QSettings::IniFormat);
    assert(reopened.value(recovery)==recoveryBefore && session(reopened)==split);
    assert(prompt(reopened).size()==2);
}
}

int main(int argc,char **argv) {
    QCoreApplication app(argc,argv);
    QTemporaryDir tmp;
    assert(tmp.isValid());
    restart(tmp.filePath("restore.ini"),true);
    restart(tmp.filePath("keep.ini"),false);
    puts("PASS independent-process split, restart, local restore or keep, private metadata and no reuse");
    singleAndUndo(tmp.filePath("undo.ini"));
    puts("PASS single-window restore and immediate paired undo");
    conflicts(tmp.filePath("conflicts.ini"));
    puts("PASS geometry, mode, space, identity, partial selection, manual edits and no stale revival");
    metadata(tmp.filePath("metadata.ini"));
    puts("PASS exact 24-hour cutoff, clock rollback and corrupt recovery rejection");
    refused(tmp.filePath("refused.ini"));
    writeFailure(tmp.path());
    puts("PASS invalid targets, duplicate apps, disabled atomic sync, write failure and durable rollback");
}
