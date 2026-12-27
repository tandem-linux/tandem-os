import QtQuick 2.15
import QtQuick.Window 2.15

// A local choice at startup or from the Window menu after disconnection. There is deliberately no MCP action, global
// shortcut, automatic timeout decision, or previous Agent connection here.
Glass {
    id: card
    // Only a previous launch opens the prompt automatically. In the same
    // session the user has to explicitly ask to review the committed layout.
    property var changes:[]
    property var currentTargets:[]
    property string layoutStamp:""
    property bool deciding:false
    readonly property string targetState: {
        var targets=changes.length ? changes : currentTargets
        if(!targets.length)return ""
        var rows=[desk.spaceIndex]
        for(var i=0;i<targets.length;++i) {
            var f=desk.lookup(targets[i].app)
            if(!f || f.closing || f.moving || f.minimized || !f.local)return ""
            rows.push([f.appId,f.space,f.groupId,f.layoutMode,f.px,f.py,f.pw,f.ph])
        }
        return JSON.stringify(rows)
    }
    onTargetStateChanged: {
        if(layoutStamp && targetState!==layoutStamp) {
            // Revoke synchronously but release the delegate list only after
            // this binding has finished reading it.
            layoutStamp=""
            deciding=false
            windowActions.cancelRecovery()
            if(changes.length)bridge.discardPrevious()
            else bridge.forgetLayout()
            Qt.callLater(function(){
                if(!card.layoutStamp){card.changes=[];card.currentTargets=[]}
            })
        }
    }
    function start(){
        changes=bridge.previousLayout(desk.sessionJson(),desk.spaceIndex)
        if(changes.length)layoutStamp=targetState
    }
    readonly property bool canRevisit: currentTargets.length>0 && changes.length===0 &&
        !!layoutStamp && targetState===layoutStamp && windowActions.recoveryAvailable &&
        !desk.stage && !desk.inWelcome && !systemServices.locked && !deciding
    function revisit(){
        if(!canRevisit || !Window.active || desk.panel || menu.visible || desk.requestedPower ||
           desk.pinZone || tiles.modalOpen || fileOps.busy || desk.snapPreview)return
        var saved=bridge.revisitLayout(desk.sessionJson(),desk.spaceIndex)
        if(!saved.length){
            superseded()
            desk.toast("布局记录已过期或已变化")
            return
        }
        changes=saved
        currentTargets=[]
    }
    function watchCurrent(a,b){
        currentTargets=b?[{app:a},{app:b}]:[{app:a}]
        layoutStamp=targetState
        if(!layoutStamp)bridge.forgetLayout()
    }
    function superseded(){
        layoutStamp=""
        changes=[]
        currentTargets=[]
        deciding=false
        windowActions.cancelRecovery()
    }
    function decide(restore){
        if(!visible||deciding||!layoutStamp||targetState!==layoutStamp)return
        deciding=true
        windowActions.reviewRecovery(restore)
    }
    function summary(){
        if(!changes.length)return ""
        var names={left:"左半屏",right:"右半屏",max:"最大化",free:"自由布局"}
        var a=changes[0],b=changes[1]
        if(!b || a.from===b.from)
            return desk.labels[a.app]+(b?"和"+desk.labels[b.app]:"")+"将恢复为"+names[a.from]
        return desk.labels[a.app]+" · "+names[a.from]+"    "+desk.labels[b.app]+" · "+names[b.from]
    }
    Connections {
        target:windowActions
        function onRecoveryDecision(valid,restore){
            if(!card.deciding)return
            card.deciding=false
            if(!valid || !card.visible || !card.layoutStamp || card.layoutStamp!==card.targetState)return
            if(!bridge.resolvePrevious(JSON.stringify(desk.spaces),desk.spaceIndex,desk.sessionJson(),restore)){
                card.superseded()
                desk.toast("布局已变化或无法保存，未执行恢复")
                return
            }
            var changes=card.changes
            card.superseded()
            if(restore) {
                for(var i=0;i<changes.length;++i)
                    desk.lookup(changes[i].app).layoutMode=changes[i].from
                desk.toast("已恢复操作前的布局")
            } else desk.toast("已保留当前布局")
        }
    }
    visible:changes.length>0 && !!layoutStamp && desk.ready && Window.active && windowActions.recoveryAvailable &&
            !desk.stage && !desk.panel && !desk.inWelcome && !desk.requestedPower && !desk.pinZone &&
            !menu.visible && !tiles.modalOpen && !systemServices.locked && !desk.snapPreview &&
            !desk.banner && !fileOps.busy && !windowActions.hosting
    onVisibleChanged:{
        if(visible&&!reduceMotion)reveal.restart()
        if(!visible && deciding){deciding=false;windowActions.cancelRecovery()}
    }
    width:Math.min(parent.width-32,480)
    height:136
    anchors.horizontalCenter:parent.horizontalCenter
    y:desk.barH+18
    radius:23
    transformOrigin:Item.Top
    ParallelAnimation {
        id:reveal
        NumberAnimation {target:card;property:"scale";from:.965;to:1;duration:225;easing.type:Easing.OutCubic}
        NumberAnimation {target:card;property:"opacity";from:0;to:1;duration:145;easing.type:Easing.OutQuad}
    }
    texture:desk.overlayMap.scene?desk.overlayMap:desk.wallMap
    shade:1.25
    blur:26
    tint:desk.dark?"#ef1d293b":"#eaf5f9ff"

    MouseArea {anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true}
    Rectangle {
        x:18;y:18;width:108;height:100;radius:16
        gradient:Gradient {
            GradientStop {position:0;color:desk.dark?"#42597e":"#b4d0ed"}
            GradientStop {position:1;color:desk.dark?"#263751":"#e1edf9"}
        }
        Repeater {
            model:card.changes
            Rectangle {
                readonly property string mode:modelData.from
                readonly property bool half:mode==="left"||mode==="right"
                readonly property bool free:mode==="free"
                readonly property bool overlap:card.changes.length===2 && !(half &&
                    card.changes[1-index].from===(mode==="left"?"right":"left"))
                width:overlap?58:half?40:free?68:85
                height:overlap?50:free?52:66
                x:overlap?10+index*30:mode==="right"?56:free?20:11
                y:overlap?11+index*28:free?24:17
                radius:7
                color:desk.dark?"#f1213049":"#f6faffff"
                border.color:desk.dark?"#8b9cbfe9":"#57a8bfd5"
                Row {
                    x:6;y:6;spacing:2
                    Repeater {
                        model:["#ff706a","#ffbe46","#50c98a"]
                        Rectangle {width:3;height:3;radius:2;color:modelData}
                    }
                }
                Image {
                    width:20;height:20;anchors.centerIn:parent;anchors.verticalCenterOffset:4
                    anchors.horizontalCenterOffset:parent.overlap&&!index?-8:0
                    source:desk.icon(modelData.app)
                    sourceSize.width:42;sourceSize.height:42
                }
            }
        }
    }
    Caption {x:144;y:19;px:18;strong:true;text:"恢复助手调整前的布局？"}
    Caption {x:144;y:49;px:14;width:parent.width-164;text:card.summary();color:desk.muted}
    Mark {x:144;y:93;size:16;name:"lock";opacity:.75}
    Caption {x:165;y:84;height:34;px:12;text:"助手已断开";color:desk.muted}
    TileButton {
        objectName:"recovery-keep"
        x:parent.width-222;y:84;width:96;height:34;radius:11
        text:"保留当前";base:desk.hover;enabled:!card.deciding;activeFocusOnTab:true
        Keys.onReturnPressed:clicked()
        Keys.onSpacePressed:clicked()
        border.width:activeFocus?2:0;border.color:desk.accent
        onClicked:card.decide(false)
    }
    TileButton {
        objectName:"recovery-restore"
        x:parent.width-114;y:84;width:96;height:34;radius:11
        text:"恢复布局";selected:true;bold:true;enabled:!card.deciding;activeFocusOnTab:true
        Keys.onReturnPressed:clicked()
        Keys.onSpacePressed:clicked()
        border.width:activeFocus?2:0;border.color:desk.dark?"#b2d6ff":"#183d73"
        activeColor:hovered?"#285eaa":"#356bb4"
        onClicked:card.decide(true)
    }
}
