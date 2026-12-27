import QtQuick 2.15
import QtQuick.Window 2.15
Item {
    id:bar
    width:desk.width;height:desk.barH
    readonly property real slotWidth: desk.clamp(width*(clean ? .0303 : .026),32,clean?48:44)
    readonly property real controlsX: width - status.anchors.rightMargin - clockButton.width - slotWidth/2
    readonly property bool clean: !desk.active && !desk.stage && !center.unread && !center.live.length && !desk.parked.length && desk.frames.length<=1 && desk.panel!=="notifications" && !center.history.length
    Glass {anchors.fill:parent;radius:0;shade:0;rim:0;tint:desk.dark?"#b2131c2e":"#a7f4f4f7"}
    Rectangle {height:1;width:parent.width;y:parent.height-1;color:desk.dark?"#36ffffff":"#a6ffffff"}
    MouseArea {anchors.fill:parent;onClicked:desk.dismiss()}
    readonly property int px:Math.round(desk.clamp(width*.0099,13,16))
    readonly property string app:desk.active?desk.active.appId:""
    // The paired private session contains only the desktop and two preview
    // clients. This presentation hint never authorizes an action.
    readonly property bool previewFront: desk.pairedPreviews && !desk.Window.active &&
        desk.previewTasks.some(function(t){return t.running && !t.minimized})
    readonly property var names:{
        var a=[["desk",desk.appName(app)]]
        if(desk.pairedPreviews) a.push(["previews","窗口"])
        if(bar.clean)return a.concat([["go","前往"],["view","视图"]])
        if(app==="files")a.push(["file","文件操作"],["edit","编辑"])
        else if(app==="notes")a.push(["file","文件"],["edit","编辑"])
        else if(app==="trash")a.push(["file","整理"])
        else if(app==="studio"||desk.generated(app))a.push(["wish","生成"])
        else if(app==="settings")a.push(["viewApp","外观"])
        a.push(["view","视图"])
        if(app==="files"||!app)a.push(["go","前往"])
        if(!desk.pairedPreviews)a.push(["window","窗口"])
        a.push(["help","帮助"])
        return a
    }
    Row{
        id:menus;x:Math.round(bar.width*.0122);height:parent.height;spacing:2
        Rectangle{
            height:parent.height-7;width:logo.width+16;radius:7;anchors.verticalCenter:parent.verticalCenter
            color:brand.containsMouse||menu.key==="brand"?desk.hover:"transparent"
            Row{id:logo;anchors.centerIn:parent;spacing:12
                Mark{name:"brand";size:26}
                Caption{text:"tandem OS";px:Math.round(desk.clamp(desk.width*.0113,16,19));strong:true;font.letterSpacing:-.55;anchors.verticalCenter:parent.verticalCenter}}
            MouseArea{id:brand;objectName:"brand";anchors.fill:parent;hoverEnabled:true
                onClicked:desk.openMenu("brand",parent.mapToItem(desk,0,0).x,bar.height+4)
                onEntered:if(menu.visible&&menu.key!=="brand")desk.openMenu("brand",parent.mapToItem(desk,0,0).x,bar.height+4)}
        }
        Repeater{
            model:bar.names
            delegate:TileButton {
                id:menuButton;objectName:"menu-"+modelData[0];height:bar.height-7;anchors.verticalCenter:parent.verticalCenter
                visible: !stopHost.visible || bar.width>=1200 || index < (bar.width<930 ? 1 : 3)
                px:bar.px;text:index===0&&bar.previewFront?"预览":modelData[1];bold:index===0&&(!bar.clean||bar.previewFront);radius:7
                width:implicitWidth+(bar.width<980?-11:0)
                base:menu.key===modelData[0]?desk.hover:"transparent"
                onClicked:desk.openMenu(modelData[0],mapToItem(desk,0,0).x,bar.height+4)
                onEntered:if(menu.visible)pending.restart()
                Timer{id:pending;interval:85;onTriggered:if(menuButton.hovered&&menu.visible&&menu.key!==modelData[0])menuButton.clicked()}
            }
        }
    }
    TileButton {
        objectName:"task-center-launch"
        anchors.right:status.left;anchors.verticalCenter:parent.verticalCenter
        text:"任务中心";height:bar.height-7;radius:8;px:bar.px
        base:desk.panel==="taskCenter"?desk.hover:"transparent"
        // Reserve the assistant and status controls' existing positions.
        visible:desk.tasks.available && status.x>menus.x+menus.width+width+8
        enabled:desk.taskCenterEnabled
        onClicked:desk.openTasks()
    }
    Row{
        id:status
        anchors.right:parent.right;anchors.rightMargin:Math.round(bar.width*.0122);height:parent.height
        TileButton {
            visible:windowActions.localAvailable===true && !windowActions.hosting && bar.width>=1180
            objectName:"local-assistant"
            anchors.verticalCenter:parent.verticalCenter
            text:"助手";height:bar.height-7;radius:8;px:bar.px
            base:desk.panel==="assistant" ? desk.hover : "transparent"
            enabled:desk.assistantEnabled
            onClicked:if(desk.assistantEnabled)desk.openPanel("assistant")
        }
        WishButton {
            id:stopHost
            objectName:"agent-host-stop"
            visible:windowActions.hosting === true
            anchors.verticalCenter:parent.verticalCenter
            height:bar.height-8
            text:"停止 Agent"
            Accessible.name:"停止 Agent 窗口访问"
            onClicked:windowActions.stopHost()
        }
        Repeater{
            model:bar.clean?["search","wifi","speaker","battery","controls"]:["overview","stage","search","wifi","speaker","battery","bell","controls"]
            delegate:TileButton {
                visible:bar.width>1150||(["controls","search","bell","stage"].indexOf(modelData)>=0&&bar.width>825)||bar.width>960&&modelData==="overview"||modelData==="controls"||modelData==="search"
                objectName:"status-"+modelData;symbol:modelData
                symbolSize:bar.clean?(modelData==="battery"?25:22):19
                width:bar.slotWidth;height:bar.height-(bar.clean?13:7);radius:8;anchors.verticalCenter:parent.verticalCenter
                base:modelData==="controls"&&desk.panel==="controls"?desk.hover:"transparent"
                selected:modelData==="stage"&&desk.stage||modelData==="bell"&&desk.panel==="notifications"||modelData==="overview"&&desk.panel==="overview"
                Rectangle{visible:modelData==="bell"&&center.unread>0;anchors.right:parent.right;anchors.rightMargin:5;y:4;width:7;height:7;radius:4;color:"#e15b53"}
                opacity:modelData==="wifi"&&!desk.wifi||modelData==="speaker"&&(desk.volume<=0||systemServices.muted) ? 0.48 : 1
                onClicked:{
                    if(modelData==="overview")desk.toggleOverview()
                    else if(modelData==="bell")desk.openPanel("notifications")
                    else if(modelData==="stage")desk.toggleStage()
                    else if(modelData==="search")desk.openPanel("search")
                    else if(modelData==="wifi")desk.openWifi()
                    else if(modelData==="battery")desk.openMenu("battery",mapToItem(desk,0,0).x,bar.height+4)
                    else desk.openPanel("controls")
                }
            }
        }
        TileButton {
            id:clockButton
            text:(!bar.clean&&bar.width>1050?Qt.formatDate(desk.today,"M月d日")+" 周"+"日一二三四五六"[desk.today.getDay()]+"   ":"")+Qt.formatTime(desk.today,"hh:mm")
            px:bar.px+(bar.clean?1:0);bold:bar.clean
            width:bar.clean?Math.round(desk.clamp(bar.width*.051,56,81)):implicitWidth
            height:bar.height-7;anchors.verticalCenter:parent.verticalCenter
            onClicked:desk.openMenu("date",mapToItem(desk,0,0).x,bar.height+4)
        }
    }
}
