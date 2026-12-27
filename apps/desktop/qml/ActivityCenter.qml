import QtQuick 2.15
import QtQuick.Controls 2.15
Item {
    id: center
    property var history: []
    property var jobs: ({})
    // Only the current presentation of a live notification has actions.
    // History entries (including expired messages) never contain callbacks.
    property var actionMap: ({})
    function updateActions(number){
        var key="dbus:"+number,info=sessionNotices.actions(number)
        if(!info.revision && !actionMap[key])return
        var next=Object.assign({},actionMap)
        if(info.revision)next[key]=info
        else delete next[key]
        actionMap=next
    }
    property bool quiet: desk.stored("notice.silent",false)
    property int sequence:0
    property bool initialized:false
    property int unread:history.filter(function(r){return !r.read}).length
    readonly property var live:{
        var store=desk.wishes, a=[], now=store.clockNow, revision=store.dataRevision, schema=store.schemaRevision
        if(fileOps.busy)a.push({id:"files",title:"文件",text:fileOps.progress,progress:-1})
        if(fileIndex.busy)a.push({id:"files",title:"文件索引",text:fileIndex.status,progress:-1})
        if(store.busy) a.push({id:"studio",title:"许愿画室",text:store.feedback||"正在生成",progress:store.networkJob?-1:store.step/Math.max(1,store.pending.length)})
        if(store.activeTimers) Object.keys(store.records).forEach(function(id){
            var doc=store.records[id]
            doc.components.forEach(function(p){
                if(!p.component.TandemTimer)return
                var n=p.component.TandemTimer.seconds, time=store.timerState(id,p.id,n)
                if(!time.end)return
                var remaining=store.remaining(id,p.id,n)
                a.push({id:id,title:doc.title,text:"剩余 "+Math.floor(remaining/60)+":"+("0"+remaining%60).slice(-2),progress:Math.max(0,1-remaining/n)})
            })
        })
        if(desk.widgets&&desk.widgets.focusActivity)a.push(desk.widgets.focusActivity)
        Object.keys(jobs).forEach(function(i){a.push(jobs[i])})
        return a
    }
    Component.onCompleted:{
        sessionNotices.setLocked(systemServices.locked)
        var previous=desk.stored("notice.history.v1",[])
        if(Array.isArray(previous))history=previous.filter(function(r){return r&&r.uid&&r.id&&!r.remote}).slice(0,70)
        initialized=true
    }
    function save(){
        if(initialized) bridge.write("notice.history.v1",JSON.stringify(history.filter(function(r){return !r.remote}).slice(0,70)))
    }
    function post(entry,seen) {
        var r=Object.assign({},entry,{time:Date.now(),uid:Date.now()+"-"+(++sequence),read:!!seen})
        history=[r].concat(history.filter(function(row){return !r.remote||row.id!==r.id})).slice(0,100)
        if(!r.remote)save()
    }
    function matches(row,id,ref){
        return (!id || row.id===id) && (!ref || (row.reminder && row.reminder.id===ref.id &&
            row.reminder.revision===ref.revision))
    }
    function mark(id,ref){
        if(!history.some(function(r){return !r.read && matches(r,id,ref)}))return
        history=history.map(function(r){return matches(r,id,ref)?Object.assign({},r,{read:true}):r});save()
    }
    function clearRow(r,request){
        history=history.filter(function(e){return e.uid!==r.uid})
        if(!history.some(function(e){return e.id===r.id&&!e.read}))desk.readAlert(r.id)
        if(request&&r.remote)sessionNotices.dismiss(r.remote)
        save()
    }
    function clearAll(){
        var list=history;history=[];desk.notices=[];desk.banner=null;save()
        list.forEach(function(r){if(r.remote)sessionNotices.dismiss(r.remote)})
    }
    function drop(id){
        if(jobs[id]){var next=Object.assign({},jobs);delete next[id];jobs=next}
    }
    Connections {
        target:sessionNotices
        function onActionsRevoked(number){center.updateActions(number)}
        function onPosted(number,source,title,text,progress,temporary){
            var id="dbus:"+number,n={id:id,app:"settings",title:title||source||"通知",text:text,source:source,remote:number,temporary:temporary}
            center.updateActions(number)
            if(temporary || (progress>=0&&progress<100))
                center.history=center.history.filter(function(r){return r.id!==id})
            if(progress>=0&&progress<100){
                if(desk.banner&&desk.banner.id===id)desk.banner=null
                var updated=Object.assign({},center.jobs)
                updated[id]={id:id,title:n.title,text:text||source,progress:progress/100,remote:number}
                center.jobs=updated
                return
            }
            center.drop(id)
            if(!temporary)center.post(n,desk.panel==="notifications")
            if(!center.quiet&&desk.panel!=="notifications")desk.presentBanner(n)
        }
        function onExpired(number,reason){
            center.updateActions(number)
            var id="dbus:"+number;center.drop(id)
            if(desk.banner&&desk.banner.id===id)desk.banner=null
            if(reason!==1)center.history=center.history.filter(function(r){return r.id!==id})
        }
    }
    onQuietChanged:if(initialized){bridge.write("notice.silent",String(quiet));if(quiet)desk.banner=null}
    readonly property bool opened:desk.panel==="notifications"
    onOpenedChanged:if(opened)scroll.contentY=0
    visible:opacity>0
    enabled:opened
    width:Math.min(418,desk.width-26)
    height:Math.min(desk.dockY-desk.barH-33,Math.max(268,column.height+110))
    y:desk.barH+13
    x:desk.width-width-16+(1-opacity)*38
    opacity:opened?1:0
    Behavior on opacity {enabled:!reduceMotion;NumberAnimation {duration:185;easing.type:Easing.OutCubic}}
    Glass {anchors.fill:parent;texture:desk.overlayMap;radius:26;shade:1.55;tint:desk.dark?"#ca162338":"#c5f1f6fe"}
    MouseArea {anchors.fill:parent;acceptedButtons:Qt.AllButtons}
    Caption {x:22;y:19;text:"通知中心";px:22;strong:true}
    TileButton {x:parent.width-width-18;y:16;text:center.quiet?"已静音":"勿扰";objectName:"quietMode";symbol:"moon";selected:center.quiet;base:desk.hover;onClicked:center.quiet=!center.quiet}
    Row {x:20;y:60;spacing:6
        Caption {width:center.width-209;height:30;text:(sessionNotices.active?"系统与应用":"tandem OS")+"  ·  "+center.unread+" 条未读";color:desk.muted;px:13}
        TileButton {text:"全部已读";objectName:"noticeRead";px:13;height:30;enabled:center.unread>0;onClicked:{center.mark("");desk.notices=[];desk.banner=null}}
        TileButton {text:"清除";objectName:"noticeClear";px:13;height:30;enabled:center.history.length>0;onClicked:center.clearAll()}
    }
    Flickable {
        id:scroll;x:13;y:99;width:parent.width-26;height:parent.height-y-13;clip:true
        boundsBehavior:Flickable.StopAtBounds;contentWidth:width;contentHeight:column.height
        ScrollBar.vertical: ScrollBar{}
        Column {
            id:column;width:scroll.width;spacing:9
            Repeater {
                model:center.live
                delegate:Rectangle{
                    width:column.width;height:77+(jobActions.visible?jobActions.height+9:0);radius:17
                    color:desk.dark?"#b036495f":"#b7ffffff"
                    Caption {x:16;y:10;strong:true;width:parent.width-132;text:modelData.title;px:15}
                    Caption {x:16;y:33;px:12;color:desk.muted;width:parent.width-40;text:modelData.text}
                    Caption {anchors.right:parent.right;anchors.rightMargin:16;y:11;px:12;color:desk.muted;text:"实时活动"}
                    Rectangle{x:16;y:59;width:parent.width-32;height:4;radius:2;color:desk.line
                        Rectangle{width:parent.width*(modelData.progress<0?.26:modelData.progress);height:4;radius:2;color:desk.accent
                            SequentialAnimation on x {running:modelData.progress<0&&center.opened&&!reduceMotion;loops:Animation.Infinite
                                NumberAnimation{from:0;to:230;duration:810}NumberAnimation{to:0;duration:810}}
                        }
                    }
                    MouseArea {
                        width:parent.width;height:jobActions.visible?70:parent.height
                        onClicked:modelData.remote?desk.followAlert(modelData):desk.followActivity(modelData)
                    }
                    NoticeActions {
                        id:jobActions;notice:modelData;prefix:"activity-action-"+index
                        x:14;y:72;width:parent.width-2*x
                    }
                }
            }
            Item {
                visible:!center.history.length&&!center.live.length;width:column.width;height:124
                Column {anchors.centerIn:parent;spacing:9
                    Mark {name:"bell";size:25;anchors.horizontalCenter:parent.horizontalCenter}
                    Caption{text:"暂无通知";strong:true;anchors.horizontalCenter:parent.horizontalCenter}
                    Caption{text:"计时结束与任务更新会显示在这里";px:13;color:desk.muted}
                }
            }
            Repeater {
                model:center.history
                delegate:Rectangle {
                    width:column.width;height:historyActions.visible?historyActions.y+historyActions.height+11:Math.max(88,body.height+57);radius:17
                    color:desk.dark?"#981d2d43":"#b8ffffff"
                    Image{x:13;y:17;width:35;height:35;source:desk.icon(modelData.app)}
                    Rectangle{x:39;y:14;width:10;height:10;radius:5;color:"#558bdf";visible:!modelData.read}
                    Caption{x:59;y:14;text:modelData.title;strong:true;px:15;width:parent.width-182}
                    Caption{x:parent.width-116;y:15;text:Qt.formatDateTime(new Date(modelData.time),"M/d hh:mm");px:12;color:desk.muted}
                    Text{id:body;x:59;y:40;textFormat:Text.PlainText;wrapMode:Text.Wrap;maximumLineCount:5;elide:Text.ElideRight;width:parent.width-76;text:(modelData.source?modelData.source+" · ":"")+modelData.text;color:desk.muted;font.pixelSize:13}
                    MouseArea {
                        width:parent.width;height:historyActions.visible?historyActions.y:parent.height
                        objectName:"notice-"+index;onClicked:desk.followAlert(modelData)
                    }
                    NoticeActions {
                        id:historyActions;notice:modelData;prefix:"notice-action-"+index
                        x:14;y:Math.max(68,body.y+body.height+9);width:parent.width-2*x
                    }
                    TileButton{x:parent.width-34;y:9;symbol:"close";objectName:"dismiss-"+index;width:26;height:26;onClicked:center.clearRow(modelData,true)}
                }
            }
        }
    }
}
