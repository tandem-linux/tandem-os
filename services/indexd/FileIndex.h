#pragma once

#include <QObject>
#include <QLockFile>
#include <memory>
#include <functional>
#include <QThread>
#include <QUuid>
#include <QVariant>

class IndexWorker;

// All properties live on the Qt UI thread. The only connection to SQLite,
// inotify, decoders and optional models belongs to the low-priority worker.
class FileIndex final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString root READ root NOTIFY changed)
    Q_PROPERTY(QString status READ status NOTIFY changed)
    Q_PROPERTY(QString modelStatus READ modelStatus NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(bool paused READ paused NOTIFY changed)
    Q_PROPERTY(bool lowBattery READ lowBattery NOTIFY changed)
    Q_PROPERTY(bool ocr READ ocr NOTIFY changed)
    Q_PROPERTY(bool ocrAvailable READ ocrAvailable CONSTANT)
    Q_PROPERTY(int count READ count NOTIFY changed)
public:
    explicit FileIndex(QObject *parent=nullptr);
    ~FileIndex() override;
    bool ownsStore() const { return worker != nullptr; }
    QString root() const { return dir; }
    static constexpr int protocolVersion=2;
    static QString directoryKey(const QString &path);
    // Reopen only an exact version previously returned by the index. If
    // bytes is null, verify the reference without reading the image.
    static bool checkSource(const QVariantMap &source, QByteArray *bytes=nullptr);
    QString revision() const { return requestRevision; }
    QString grantId() const { return grant; }
    QString status() const { return message; }
    QString modelStatus() const { return model; }
    bool busy() const { return working; }
    bool paused() const { return suspended; }
    bool lowBattery() const { return power; }
    bool ocr() const { return recognize; }
    bool ocrAvailable() const;
    int count() const { return total; }
    Q_INVOKABLE void setRoot(QString path);
    // The return value means accepted. Only completion confirms deletion.
    bool applySettings(QString path, bool enableOcr, std::function<void(bool)> completion={},
                       bool selected=true, const QString &expectedKey=QString());
    Q_INVOKABLE void refresh();
    Q_INVOKABLE void setPaused(bool on);
    Q_INVOKABLE void setLowBattery(bool on);
    Q_INVOKABLE void setOcr(bool on);
    Q_INVOKABLE void search(QString tag, QString query, QString scope, QString imagePath, QString imageVersion=QString(), bool review=false);
signals:
    void changed();
    void results(QString tag, QVariantList entries, QString error);
    void refreshed();
private:
    friend class IndexWorker;
    std::unique_ptr<QLockFile> writeLock;
    QThread thread;
    IndexWorker *worker=nullptr;
    QString dir,identity,grant,message="选取一个本机文件夹建立索引",model="本地检索";
    bool working=false,suspended=false,power=false,recognize=false,ephemeral=false;
    bool purgePending=false, clearing=false;
    int total=0;
    // A progress notification does not invalidate a settings snapshot.
    // A new worker configuration (including after restart) always does.
    QString requestRevision=QUuid::createUuid().toString(QUuid::WithoutBraces);
    void advanceRevision(){requestRevision=QUuid::createUuid().toString(QUuid::WithoutBraces);}
    quint64 generation=0;
    bool persistClear(bool pending);
    void detach();
    void configure(bool reset=false);
};
