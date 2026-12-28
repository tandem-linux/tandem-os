#pragma once
#include "TaskSession.h"

// A private process can refer to this one proposal, but cannot choose a
// device or value. The actual adjustment stays in the foreground desktop.
class VolumeSession final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available CONSTANT)
    Q_PROPERTY(QVariantMap state READ state NOTIFY changed)
    using Sink=SystemServices::Sink;
    SystemServices &system;
    TaskSession broker;
    Sink target;
    QTimer lifetime{this};
    QString phase,task,revision,operation;
    int from=-1,to=-1;
    bool muted=false;
    bool requested=false,submitted=false,verified=false;
    quint64 generation=0;
    void phaseTo(QString next){
        phase=next;
        emit changed();
    }
    void clear(){
        ++generation;
        lifetime.stop();
        broker.stop();
        operation.clear();
        task.clear();
        revision.clear();
        requested=submitted=verified=false;
    }
    void end(QString result){
        clear();
        phaseTo(result);
    }
    void interrupted(){
        if(!task.isEmpty())end(submitted?"unknown":"changed");
    }
    bool active() const {
        return !task.isEmpty() && system.windowSessionActive() && !system.routing &&
               system.desiredVolume<0 && system.desiredMute<0;
    }
    void begin(QString op){
        lifetime.stop();
        requested=submitted=verified=false;
        operation=op;
        ++generation;
        phaseTo("checking");
        if(active())broker.request(op,task,revision);
        else interrupted();
    }
    void answer(QString status,int count){broker.answer(status,count);}
    void stopAction(){
        if(submitted)return answer("unknown",0);
        answer("changed",1);
    }
    // Resolve twice to avoid previewing or changing an output that was
    // replaced while wpctl was reading its volume. No default alias on writes.
    void observe(bool checkingResult,int retries=20){
        if(!checkingResult && system.audioBusy){
            if(!retries || !active())return stopAction();
            QTimer::singleShot(50,this,[this,n=generation,retries]{
                if(n==generation)observe(false,retries-1);
            });
            return;
        }
        QPointer<VolumeSession> self(this);
        const auto current=[self,n=generation]{return self && self->generation==n;};
        system.defaultSink(true,[this,current,checkingResult](Sink out){
            if(!current())return;
            if(!active() || !out.reviewable())return stopAction();
            system.readNodeVolume(out,[this,current,out,checkingResult](int level,bool mute){
                if(!current())return;
                if(level<0 || level>100 || !active())return stopAction();
                system.defaultSink(true,[this,current,out,level,mute,checkingResult](Sink now){
                    if(!current())return;
                    if(!active() || !out.same(now) || out.label!=now.label)return stopAction();
                    if(operation=="preview_volume"){
                        target=now;
                        from=level;
                        muted=mute;
                        verified=true;
                        return answer("ok",1);
                    }
                    const bool undo=operation=="undo_volume";
                    const int before=undo?to:from, after=undo?from:to;
                    if(!target.same(now) || target.label!=now.label || mute!=muted ||
                       level!=(checkingResult?after:before))return stopAction();
                    if(checkingResult){
                        verified=true;
                        return answer(undo?"undone":"created",undo?0:1);
                    }
                    // TaskSession checked login1 before dispatch. Never wait
                    // for another service between the final node check and write.
                    if(system.audioBusy)return stopAction();
                    submitted=true;
                    system.setNodeLevel(target,false,QString::number(after)+"%",[this,current,undo](bool ok){
                        if(!current())return;
                        if(!ok || !active())return stopAction();
                        answer(undo?"undone":"created",undo?0:1);
                    });
                });
            });
        });
    }
    void action(QString name,QString op){
        if(!active() || operation!=op || phase!="checking")return interrupted();
        if(!requested && name=="audio."+op){
            requested=true;
            return observe(false);
        }
        if(submitted && !verified && name=="audio.get_status")return observe(true);
        interrupted();
    }
    void finished(QString op,QString result,int count){
        if(!active() || operation!=op || !verified || !requested)return interrupted();
        operation.clear();
        ++generation;
        if(op=="preview_volume" && !submitted && result=="ok" && count==1){
            if(from==to)return end("same");
            lifetime.start(90000);
            return phaseTo("preview");
        }
        if(op=="apply_volume" && submitted && result=="created" && count==1){
            submitted=false;
            lifetime.start(90000);
            return phaseTo("applied");
        }
        if(op=="undo_volume" && submitted && result=="undone" && count==0)return end("undone");
        interrupted();
    }
public:
    VolumeSession(SystemServices &services,bool enabled)
        :system(services),broker(TaskSession::Scope::Audio,services,enabled){
        lifetime.setSingleShot(true);
        lifetime.setTimerType(Qt::PreciseTimer);
        connect(&lifetime,&QTimer::timeout,this,[this]{
            if(phase=="applied")end("expired");
            else if(phase=="preview")end("timeout");
        });
        connect(&broker,&TaskSession::action,this,&VolumeSession::action);
        connect(&broker,&TaskSession::finished,this,&VolumeSession::finished);
        connect(&broker,&TaskSession::lost,this,&VolumeSession::interrupted);
        connect(&system,&SystemServices::manualAudioChange,this,&VolumeSession::interrupted);
        connect(&system,&SystemServices::taskSessionInvalidated,this,&VolumeSession::stop);
        connect(&system,&SystemServices::windowSessionChanged,this,[this]{
            if(!system.windowSessionActive())stop();
        });
    }
    bool available() const {return broker.available();}
    QVariantMap state() const {
        return {{"phase",phase},{"from",from},{"to",to},{"muted",muted},{"device",target.label}};
    }
    Q_INVOKABLE void preview(int percent){
        if(!phase.isEmpty() || percent<0 || percent>100 || !available())return;
        task=broker.newId();
        revision=broker.newId();
        to=percent;
        begin("preview_volume");
    }
    Q_INVOKABLE void apply(){if(phase=="preview")begin("apply_volume");}
    Q_INVOKABLE void undo(){if(phase=="applied")begin("undo_volume");}
    Q_INVOKABLE void stop(){
        if(phase.isEmpty() && task.isEmpty())return;
        clear();
        target={};
        from=to=-1;
        muted=false;
        phaseTo({});
    }
signals:
    void changed();
};
