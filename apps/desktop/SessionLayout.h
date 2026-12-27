#pragma once
#include <QSettings>
#include <QDateTime>
#include <QCryptographicHash>
#include <QJsonDocument>
#include <QJsonArray>
#include <QJsonObject>
#include <QVariantList>
#include <cmath>

// A single local rollback point for the desk's layout presets. Never export it
// to a provider. This lives in the same atomic INI update as the session it
// describes. It is not an Agent receipt, a capability or a photo selection.
namespace SessionLayout {
inline const QString key = QStringLiteral("agentLayoutRecoveryV1");
template<typename T> inline QString compact(const T &json) {
    return QString::fromUtf8(QJsonDocument(json).toJson(QJsonDocument::Compact));
}
inline bool validMode(const QString &s) {
    return s=="left" || s=="right" || s=="free" || s=="max";
}
inline int find(const QJsonArray &items,const QString &id,int space) {
    if (id!="files" && id!="notes" && id!="studio" && id!="settings") return -1;
    int index=-1;
    for (int i=0; i<items.size(); ++i) {
        const auto row=items.at(i).toObject();
        if (row["id"]!=id) continue;
        if (index>=0 || row["space"].toInt(-1)!=space || !row["min"].isBool() ||
            row["min"].toBool() || !validMode(row["mode"].toString()) ||
            !row["group"].isString() || row["group"].toString().isEmpty()) return -1;
        for (const auto k : {"x","y","w","h"}) {
            const auto n=row[k];
            if (!n.isDouble() || !std::isfinite(n.toDouble())) return -1;
        }
        if (row["w"].toDouble()<=0 || row["h"].toDouble()<=0) return -1;
        index=i;
    }
    return index;
}

// Bind the target geometry and expected post-action modes without copying
// paths, launch arguments, content, group names or the rest of the desktop.
// This checksum detects conflicts and accidental corruption, not malicious
// edits by a writer with access to the user's profile.
inline QString fingerprint(const QJsonObject &record,const QJsonArray &items) {
    const auto changes=record["changes"].toArray();
    const int space=record["space"].toInt(-1);
    if (space<0 || space>=6 || changes.isEmpty() || changes.size()>2) return {};
    QJsonArray targets;
    QString first;
    for (int i=0;i<changes.size();++i) {
        const auto entry=changes.at(i).toObject();
        const auto id=entry["app"].toString();
        const auto mode=entry["to"].toString();
        const int idx=find(items,id,space);
        if (idx<0 || id==first || entry.size()!=3 ||
            !validMode(entry["from"].toString()) ||
            (changes.size()==2 && mode!=(i==0?"left":"right"))) return {};
        const auto row=items.at(idx).toObject();
        if (row["mode"]!=mode) return {};
        first=id;
        targets.append(QJsonArray{row["group"], row["x"], row["y"], row["w"], row["h"]});
    }
    const auto bytes=QJsonDocument(QJsonArray{record,targets}).toJson(QJsonDocument::Compact);
    return QString::fromLatin1(QCryptographicHash::hash(bytes,QCryptographicHash::Sha256).toHex());
}

inline QVariantList inspect(QSettings &data,const QString &session,int space,
                            qint64 now=QDateTime::currentSecsSinceEpoch()) {
    if (data.status()!=QSettings::NoError) return {};
    const auto raw=data.value(key).toString();
    if (raw.isEmpty() || raw.size()>1024) return {};
    const auto names=QJsonDocument::fromJson(data.value("spaceNames").toString().toUtf8()).array();
    if (space<0 || space>=names.size() || names.size()>6 ||
        data.value("spaceIndex").toString()!=QString::number(space)) return {};
    for(const auto &name:names) if(!name.isString() || name.toString().trimmed().isEmpty())return {};
    auto record=QJsonDocument::fromJson(raw.toUtf8()).object();
    const auto when=record["time"].toDouble(-1);
    if (record.size()!=5 || record["v"].toInt()!=1 || record["space"].toInt(-1)!=space ||
        when>now || when<=now-86400 || std::floor(when)!=when || compact(record)!=raw) return {};
    const auto expected=record.take("fingerprint").toString();
    if (expected.size()!=64 ||
        fingerprint(record,QJsonDocument::fromJson(session.toUtf8()).array())!=expected ||
        fingerprint(record,QJsonDocument::fromJson(data.value("session").toString().toUtf8()).array())!=expected)
        return {};
    return record["changes"].toArray().toVariantList();
}

// No event loop turn between staging the four keys and sync. QSettings uses
// its atomic save path. Do not publish a failed update later on destruction.
inline bool store(QSettings &data,const QString &names,int space,const QString &session,const QString &record) {
    if (data.status()!=QSettings::NoError || !data.isAtomicSyncRequired()) return false;
    const auto spaces=QJsonDocument::fromJson(names.toUtf8()).array();
    if (space<0 || space>=spaces.size() || spaces.size()>6 ||
        !QJsonDocument::fromJson(session.toUtf8()).isArray()) return false;
    for(const auto &name:spaces) if(!name.isString() || name.toString().trimmed().isEmpty())return false;
    const QStringList keys{"spaceNames","spaceIndex","session",key};
    QVariantList previous;
    for (const auto &name:keys) previous.append(data.value(name));
    data.setValue("spaceNames",names);
    data.setValue("spaceIndex",QString::number(space));
    data.setValue("session",session);
    if (record.isEmpty()) data.remove(key); else data.setValue(key,record);
    data.sync();
    if (data.status()==QSettings::NoError) return true;
    for (int i=0;i<keys.size();++i) {
        if (previous.at(i).isValid()) data.setValue(keys.at(i),previous.at(i));
        else data.remove(keys.at(i));
    }
    return false;
}

inline bool save(QSettings &data,const QString &names,int space,const QString &session) {
    const auto record=inspect(data,session,space).isEmpty()?QString():data.value(key).toString();
    return store(data,names,space,session,record);
}
inline bool apply(QSettings &data,const QString &names,int space,const QString &session,
                  const QString &a,const QString &mode,const QString &b,const QString &other,bool back) {
    if (a==b || !validMode(mode) || (!b.isEmpty() && (!validMode(other) ||
        (!back && (mode!="left" || other!="right"))))) return false;
    auto items=QJsonDocument::fromJson(session.toUtf8()).array();
    QJsonArray changes;
    bool modified=false;
    for (const auto &id:{a,b}) {
        if (id.isEmpty()) {
            if (id==a) return false;
            continue;
        }
        const auto target=id==a?mode:other;
        const int i=find(items,id,space);
        if (i<0) return false;
        auto row=items.at(i).toObject();
        const auto from=row["mode"].toString();
        changes.append(QJsonObject{{"app",id},{"from",from},{"to",target}});
        modified |= from!=target;
        row["mode"]=target;
        items.replace(i,row);
    }
    QString raw;
    if (!modified) return save(data,names,space,session);
    if (!back) {
        QJsonObject record{{"v",1},{"time",QDateTime::currentSecsSinceEpoch()},
                           {"space",space},{"changes",changes}};
        const auto stamp=fingerprint(record,items);
        if (stamp.isEmpty()) return false;
        record["fingerprint"]=stamp;
        raw=compact(record);
    }
    return store(data,names,space,compact(items),raw);
}

inline bool resolve(QSettings &data,const QString &names,int space,const QString &session,
                    const QVariantList &expected,bool restore) {
    // Recheck after the asynchronous local-login check, before any writes.
    data.sync();
    if (expected.isEmpty() || inspect(data,session,space)!=expected) return false;
    auto items=QJsonDocument::fromJson(session.toUtf8()).array();
    if (restore) for (const auto &value:expected) {
        const auto change=value.toMap();
        const int idx=find(items,change["app"].toString(),space);
        if (idx<0) return false;
        auto row=items.at(idx).toObject();
        row["mode"]=change["from"].toString();
        items.replace(idx,row);
    }
    return store(data,names,space,compact(items),{});
}
}
