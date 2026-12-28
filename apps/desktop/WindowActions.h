#pragma once
#include "InferenceLease.h"
#include "InferenceProcess.h"
#include <QDeadlineTimer>
#include <QJsonObject>
#include <QFileSystemWatcher>
#include <QPointer>
#include <QProcess>
#include <QTimer>
#include <QThreadPool>
#include <atomic>
#include <memory>

class QQuickView;
class SystemServices;

// Layout changes are limited to presets on existing tandem-owned windows.
// Neither the bearer of a revision nor the provider can approve a change.
class WindowActions final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool enabled READ enabled NOTIFY hostChanged)
    Q_PROPERTY(bool canHost READ canHost NOTIFY hostChanged)
    Q_PROPERTY(bool recoveryAvailable READ recoveryAvailable NOTIFY hostChanged)
    Q_PROPERTY(bool localAvailable READ localAvailable CONSTANT)
    Q_PROPERTY(bool localBusy READ localBusy NOTIFY hostChanged)
    Q_PROPERTY(QString localTask READ localTask NOTIFY hostChanged)
    Q_PROPERTY(bool hosting READ hosting NOTIFY hostChanged)
    Q_PROPERTY(bool indexedPreview READ indexedPreview NOTIFY changed)
    Q_PROPERTY(bool photoMode READ photoMode NOTIFY hostChanged)
    Q_PROPERTY(QStringList album READ album NOTIFY changed)
    Q_PROPERTY(QStringList previewPhotos READ previewPhotos NOTIFY changed)
    Q_PROPERTY(QString hostStatus READ hostStatus NOTIFY hostChanged)
    Q_PROPERTY(int pairingPid READ pairingPid NOTIFY hostChanged)
    Q_PROPERTY(QString phase READ phase NOTIFY changed)
    Q_PROPERTY(QString app READ app NOTIFY changed)
    Q_PROPERTY(QString pair READ pair NOTIFY changed)
    Q_PROPERTY(QString layout READ layout NOTIFY changed)
    Q_PROPERTY(bool reversing READ reversing NOTIFY changed)
    Q_PROPERTY(int seconds READ seconds NOTIFY tick)
public:
    WindowActions(SystemServices &, bool requested, bool regularSession);
    ~WindowActions() override;
    bool enabled() const {return optIn || live;}
    bool canHost() const;
    bool recoveryAvailable() const;
    Q_INVOKABLE void reviewRecovery(bool restore);
    Q_INVOKABLE void cancelRecovery(){++reviewGeneration;}
    bool localAvailable() const;
    bool localBusy() const { return asking; }
    QString localTask() const { return intent; }
    Q_INVOKABLE void askLocal(const QString &prompt);
    Q_INVOKABLE void askPreparedPair(bool photos);
    bool hosting() const {return live;}
    bool indexedPreview() const {return target=="album"&&!selectionGrant.isEmpty();}
    bool photoMode() const {return live && allowPhotos;}
    QStringList album() const {return activeAlbum;}
    QStringList previewPhotos() const {return proposedAlbum;}
    QString hostStatus() const;
    int pairingPid() const {return peerPid;}
    Q_INVOKABLE void approvePeer(int expectedPid);
    Q_INVOKABLE void startHost(bool allowLayout);
    Q_INVOKABLE void startPhotoHost();
    Q_INVOKABLE void albumDragged();
    Q_INVOKABLE void removeAlbum();
    Q_INVOKABLE void stopHost();
    Q_INVOKABLE void leaveSpace();
    void indexScopeChanged(const QString &grant);
    void attach(QQuickView &, bool waitForWorkspace);
    QString phase() const {return pending && !decode ? "preview" : receipt.isEmpty() ? "" : "undo";}
    QString app() const {return first;}
    QString pair() const {return second;}
    QString layout() const {return target;}
    bool reversing() const {return reverse;}
    int seconds() const {return int(((pending?previewUntil:undoUntil).remainingTime()+999)/1000);}
    Q_INVOKABLE void invalidate();
    Q_INVOKABLE void accept();
    Q_INVOKABLE void decline();
    Q_INVOKABLE void undo();
    Q_INVOKABLE void dismissUndo();
signals:
    void recoveryDecision(bool valid,bool restore);
    void localNotice(const QString &message);
    void changed();
    void tick();
    void hostChanged();
private:
    SystemServices &system;
    const bool optIn,regular;
    bool installed=false,live=false,allowProposals=false;
    bool outputWatchReady=true;
    QTimer displayBatch;
    bool sandboxSession=false;
    bool allowPhotos=false;
    enum class Connection { Idle, Starting, Waiting, Pairing, Approved, Connected };
    Connection connection=Connection::Idle;
    int peerPid=0;
    QStringList photoIds, proposedAlbum, activeAlbum;
    // Kept in the desktop only. No directory or grant identifier goes to MCP.
    QString indexGrant, selectionGrant, cardGrant;
    QString selectedSource() const;
    QThreadPool photoPool;
    std::shared_ptr<std::atomic_bool> decode;
    void preparePhotos(int seq);
    bool brokerReady() const;
    void beginHost(bool write,bool photos,bool local=false);
    InferenceLease planningLease;
    InferenceProcess localHost;
    QString intent;
    bool asking=false,proposed=false;
    // Private submission snapshot, never sent to the model or the provider.
    quint64 submittedWindows=0,submittedSelection=0;
    QStringList submittedPhotoIds;
    bool checkSubmission();
    void initLocal();
    void startRequest(const QString &prompt,const QString &prepared);
    void localMessage(const QJsonObject &);
    bool localPeer() const;
    bool localProposal(const QJsonObject &) const;
    QStringList selectedPaths(QStringList *ids=nullptr) const;
    QStringList selectedVersions() const;
    bool selectionMatches() const;
    void finishApply(bool back);
    quint64 generation=0,reviewGeneration=0,undoGeneration=0;
    QString liveStatus;
    QProcess broker;
    void startProvider(const QString &runtime);
    void brokerMessage(const QJsonObject &);
    void endHost(const QString &message);
    QPointer<QQuickView> view;
    QProcess process;
    QTimer expiry,countdown;
    QDeadlineTimer contextUntil;
    QFileSystemWatcher watcher;
    QByteArray policyStamp;
    QString policyPath;
    QByteArray currentPolicy() const;
    void watchPolicy();
    QDeadlineTimer previewUntil,undoUntil;
    QString revision,receipt,first,second,target,oldFirst,oldSecond;
    int pending=0;
    bool reverse=false,confirming=false,approved=false,applying=false,localUndoOnly=false;
    bool available() const;
    QJsonObject state() const;
    QString previous(const QString &id) const;
    void receive(const QJsonObject &);
    void send(int seq,QJsonObject data);
    void fail(int seq,QString error);
    void endPrompt(QString error);
    void apply(bool back);
    void expire();
    void reset();
};
