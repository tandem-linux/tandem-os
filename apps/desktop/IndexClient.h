#pragma once

#include <QJsonObject>
#include <QLocalSocket>
#include <QTimer>
#include <QHash>
#include <QVariant>
#include "FileIndex.h"

// One interface for QML. A remote service and a local cache writer are mutually exclusive.
class IndexClient final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString root READ root NOTIFY changed)
    Q_PROPERTY(QString revision READ revision NOTIFY changed)
    Q_PROPERTY(QString grantId READ grantId NOTIFY changed)
    Q_PROPERTY(QString status READ status NOTIFY changed)
    Q_PROPERTY(QString modelStatus READ modelStatus NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(bool paused READ paused NOTIFY changed)
    Q_PROPERTY(bool lowBattery READ lowBattery NOTIFY changed)
    Q_PROPERTY(bool ocr READ ocr NOTIFY changed)
    Q_PROPERTY(bool ocrAvailable READ ocrAvailable NOTIFY changed)
    Q_PROPERTY(int count READ count NOTIFY changed)
    Q_PROPERTY(bool remote READ remote CONSTANT)
    Q_PROPERTY(bool online READ online NOTIFY changed)
public:
    IndexClient();
    ~IndexClient() override;
    bool remote() const {return !local;}
    bool online() const {return local ? local->ownsStore() : ready;}
    QString root() const {return local ? local->root() : state["root"].toString();}
    QString revision() const {return local ? local->revision() : state["revision"].toString();}
    QString grantId() const {return local ? local->grantId() : state["grantId"].toString();}
    QString status() const {return local ? local->status() : state["status"].toString();}
    QString modelStatus() const {return local ? local->modelStatus() : state["modelStatus"].toString();}
    bool busy() const {return local ? local->busy() : state["busy"].toBool();}
    bool paused() const {return local ? local->paused() : state["paused"].toBool();}
    bool lowBattery() const {return local ? local->lowBattery() : state["lowBattery"].toBool();}
    bool ocr() const {return local ? local->ocr() : state["ocr"].toBool();}
    bool ocrAvailable() const {return local ? local->ocrAvailable() : state["ocrAvailable"].toBool();}
    int count() const {return local ? local->count() : state["count"].toInt();}
    Q_INVOKABLE QString directoryKey(const QString &path) const {return FileIndex::directoryKey(path);}
    Q_INVOKABLE int submitSettings(QString path, bool enableOcr, bool selected, QString selection);
    Q_INVOKABLE void refresh();
    Q_INVOKABLE void setPaused(bool on);
    Q_INVOKABLE void search(QString tag, QString query, QString scope, QString imagePath, QString imageVersion=QString(), bool review=false);
signals:
    // Dispatch independently of the QML property notification. QML may
    // synchronously clear the selection while processing changed().
    void scopeChanged(const QString &grant);
    void applied(int ticket,bool ok);
    void changed();
    void results(QString tag,QVariantList entries,QString error);
    void refreshed();
private:
    std::unique_ptr<FileIndex> local;
    QLocalSocket socket;
    QString path;
    QJsonObject state;
    QTimer retry, deadline, applyTimeout;
    struct Query {QString tag,revision;};
    QHash<QString,Query> queries;
    quint64 sequence=0;
    QString applyBasis;
    int last=0, applying=0, backoff=250;
    bool ready=false;
    void notifyState();
    void dial();
    bool send(const QJsonObject &request);
    void offline();
    void receive();
};
