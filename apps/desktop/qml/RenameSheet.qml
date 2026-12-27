import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Window 2.15
import "TaskIntent.js" as Intent

Glass {
    id:sheet
    objectName:"rename-sheet"
    readonly property var channel:desk.renameChannel
    property string phase:"idle"
    property var origin:null
    property var undoOrigin:null
    property string operation:""
    property string folder:""
    property var rows:[]
    property int count:0
    property bool partial:false
    property bool revoked:false
    readonly property bool editing:phase==="edit"
    readonly property bool reviewing:phase==="draft" || phase==="reverse"
    readonly property bool writing:phase==="applying" || phase==="undoing"
    readonly property bool pending:writing || phase==="checking" || phase==="latest"
    readonly property bool canRecheck:phase==="applied" || phase==="partial"
    readonly property bool bound:editing || phase==="checking" || phase==="draft"
    readonly property bool checkingUndo:phase==="latest" || phase==="reverse"
    readonly property bool current:!revoked && scopeValid
    readonly property bool scopeValid:!!origin && visible && desk.panel==="rename" && desk.renameEnabled &&
        origin.frame===desk.active && origin.space===desk.spaceIndex &&
        (!origin.frame || (origin.frame.visible && !origin.frame.closing && !origin.frame.minimized && !origin.frame.parked)) &&
        (!checkingUndo || (undoOrigin && undoOrigin.view===desk.taskView && (!undoOrigin.view ||
            (undoOrigin.folder===undoOrigin.view.place && undoOrigin.epoch===undoOrigin.view.renameEpoch &&
             undoOrigin.paths===JSON.stringify(undoOrigin.view.selected))))) &&
        (!bound || (origin.view && origin.view===desk.taskView && origin.view.renameScope &&
         origin.folder===origin.view.place && origin.epoch===origin.view.renameEpoch &&
         origin.refs===origin.view.renameSelection && origin.refs.length===origin.view.selected.length))
    readonly property bool compact:width<480 || desk.height<425
    readonly property int inset:compact?14:23
    readonly property color blue:desk.dark?"#adceff":"#235b99"
    readonly property color field:desk.dark?"#ad121e2e":"#dcffffff"
    readonly property color warning:desk.dark?"#ffc08f":"#a14617"
    readonly property bool prefixValid:Intent.validRenamePrefix(prefix.text)
    readonly property string watchToken:fileSupport.token()
    readonly property string watched:reviewing?folder:""
    onWatchedChanged:if(watchToken)fileSupport.watch(watchToken,watched)
    Component.onDestruction:fileSupport.watch(watchToken,"")
    width:Math.min(638,desk.width-24)
    height:Math.min(editing?335:540,desk.height-desk.barH-24)
    anchors.horizontalCenter:parent.horizontalCenter
    y:desk.barH+Math.max(10,Math.round((desk.height-desk.barH-height)*.38))
    radius:compact?18:25
    texture:desk.overlayMap.scene?desk.overlayMap:desk.wallMap
    tint:desk.dark?"#f11a2534":"#f1f4f8fe"
    shade:1.4;blur:30
    enabled:visible

    function begin(view,text,undo){
        if(!visible || !desk.renameEnabled || (!undo && (!view || !view.renameSelection.length))){
            desk.dismiss()
            return
        }
        origin={frame:desk.active,space:desk.spaceIndex,view:view,folder:view?view.place:"",
                epoch:view?view.renameEpoch:0,refs:undo?[]:view.renameSelection}
        if(undo){latest();return}
        prefix.text=text
        folder=origin.folder
        phase="edit"
        if(!current){desk.dismiss();return}
        if(text)preview()
    }
    function reset(){
        gate.stop()
        phase="idle"
        if(channel)channel.stop()
        origin=null;undoOrigin=null;operation="";folder="";rows=[];count=0;partial=false;revoked=false;prefix.clear()
    }
    function preview(){
        if(!editing || !current || !prefixValid || prefix.inputMethodComposing)return
        phase="checking"
        channel.preview(origin.refs,prefix.text)
    }
    function latest(){
        if(!current || (phase!=="idle" && !canRecheck))return
        // Undo does not require a selection. A pane change must still cancel
        // the review, even if it resolves back to the same folder later.
        var view=desk.taskView
        undoOrigin=view?{view:view,folder:view.place,epoch:view.renameEpoch,paths:JSON.stringify(view.selected)}:{view:null}
        phase="latest";rows=[];count=0;folder=""
        channel.latest()
    }
    function confirm(action){
        if(!current || !reviewing || gate.running || !operation || !rows.length ||
           action!==(phase==="draft"?"apply":"undo"))return
        // The write itself invalidates the selected versions and directory.
        phase=action==="apply"?"applying":"undoing"
        if(origin.view)origin.view.forgetRename()
        channel.confirm(operation,action)
    }
    function result(data){
        if(!current || (!pending && !reviewing))return
        var previous=phase, status=data.status
        if(writing){
            var frame=desk.lookup("files")
            if(frame && frame.content && !frame.content.archive)frame.content.refresh()
        }
        if(previous==="latest" && operation && data.op_id!==operation && status!=="error" && status!=="session"){
            // A different most recent batch needs its own review from the menu.
            channel.stop();phase="changed";return
        }
        folder=data.folder || ""
        count=data.count || 0
        partial=status==="partial"
        var apply=previous==="checking" && status==="draft"
        var undo=previous==="latest" && (status==="applied" || partial)
        if(apply || undo){
            if(!data.op_id || !folder || !data.items || !data.items.length ||
               data.items.length!==(apply?origin.refs.length:count)){
                channel.stop();phase="error";return
            }
            rows=data.items
            operation=data.op_id
            // A double click on preview/recheck is never approval.
            gate.restart()
            phase=apply?"draft":"reverse"
            return
        }
        rows=[]
        if(["applied","partial","undone","conflict","changed","empty","review","session"].indexOf(status)<0)
            status="error"
        phase=status
    }
    Timer {id:gate;interval:400}
    onScopeValidChanged:if(!scopeValid && visible && origin && desk.panel==="rename"){
        // Revoke now, even for A→B→A focus changes. Clear the origin after
        // this binding has unwound so dismissal cannot re-enter it.
        revoked=true
        channel.stop()
        var invalid=origin
        Qt.callLater(function(){
            if(sheet.origin!==invalid || desk.panel!=="rename")return
            desk.dismiss()
            desk.toast("文件选区、窗口或会话已变化，请重新核对")
        })
    }
    onVisibleChanged:if(!visible && origin)reset()
    Connections {
        target:sheet.channel
        function onResult(data){sheet.result(data)}
    }
    Connections {
        target:systemServices
        function onTaskSessionInvalidated(){if(sheet.visible)desk.dismiss()}
    }
    Connections {
        target:fileSupport
        function onUpdated(path){
            if(sheet.visible && sheet.watched && sheet.watched===path){
                desk.dismiss()
                desk.toast("文件夹已变化，请重新核对")
            }
        }
    }
    function focusPage(){
        if(!visible)return
        page.contentY=0
        if(editing)prefix.forceActiveFocus()
        else if(reviewing || page.contentHeight>page.height)page.forceActiveFocus()
        else closeButton.forceActiveFocus()
    }
    onPhaseChanged:if(visible)Qt.callLater(focusPage)
    Keys.onPressed:{
        if(event.key===Qt.Key_Escape){event.accepted=true;desk.dismiss();return}
        if(event.key!==Qt.Key_Tab && event.key!==Qt.Key_Backtab)return
        var buttons=[closeButton,page,prefix,cancelButton,previewButton,applyButton,undoButton,reviewButton,finishButton]
            .filter(function(item){return item.enabled && item.visible && item.activeFocusOnTab})
        var index=buttons.indexOf(Window.activeFocusItem)
        var step=event.key===Qt.Key_Backtab || (event.modifiers & Qt.ShiftModifier)?-1:1
        if(buttons.length)buttons[(index+step+buttons.length)%buttons.length].forceActiveFocus(Qt.TabFocusReason)
        event.accepted=true
    }
    MouseArea {anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true}
    Item {
        id:header
        x:sheet.inset;y:sheet.compact?8:15;width:parent.width-2*x;height:36
        Mark {name:"fm-folder";size:22;anchors.verticalCenter:parent.verticalCenter}
        Caption {
            x:31;width:parent.width-x-40;height:parent.height
            text:"文件 · 批量改名";px:16;strong:true
        }
        TaskButton {
            id:closeButton;objectName:"rename-close";symbol:"close";text:"关闭批量改名"
            anchors.right:parent.right;subtle:true;onClicked:desk.dismiss()
        }
    }
    Rectangle {
        anchors.top:header.bottom;anchors.topMargin:sheet.compact?5:10
        anchors.left:header.left;anchors.right:header.right;height:1;color:desk.line
    }
    Flickable {
        id:page;objectName:"rename-review"
        anchors.left:header.left;anchors.right:header.right
        anchors.top:header.bottom;anchors.topMargin:sheet.inset
        anchors.bottom:footer.top;anchors.bottomMargin:sheet.inset
        clip:true;contentWidth:width;contentHeight:body.height
        boundsBehavior:Flickable.StopAtBounds
        activeFocusOnTab:activeFocus || sheet.reviewing || contentHeight>height
        ScrollBar.vertical:ScrollBar{policy:ScrollBar.AsNeeded}
        function moveBy(delta){contentY=Math.max(0,Math.min(contentHeight-height,contentY+delta))}
        Keys.onPressed:{
            switch(event.key){
            case Qt.Key_Down:moveBy(36);break
            case Qt.Key_Up:moveBy(-36);break
            case Qt.Key_PageDown:moveBy(height*.85);break
            case Qt.Key_PageUp:moveBy(-height*.85);break
            case Qt.Key_Home:contentY=0;break
            case Qt.Key_End:moveBy(contentHeight);break
            default:return
            }
            event.accepted=true
        }
        Column {
            id:body
            width:page.width-8
            y:sheet.reviewing || sheet.editing?0:Math.max(0,(page.height-height)/2)
            spacing:sheet.compact?8:12
            Caption {
                objectName:"rename-status";width:parent.width;strong:true
                px:sheet.compact?17:21;wrapMode:Text.Wrap;elide:Text.ElideNone
                text:{
                    switch(sheet.phase){
                    case "edit":return "为所选 "+(sheet.origin?sheet.origin.refs.length:0)+" 个文件加前缀"
                    case "draft":return "核对 "+sheet.rows.length+" 个文件的新名称"
                    case "reverse":return "撤销上次批量改名 · 恢复 "+sheet.count+" 个原名"
                    case "applying":return "正在批量改名…"
                    case "applied":return "已改名 "+sheet.count+" 个文件"
                    case "partial":return "部分完成 · 仍有 "+sheet.count+" 个文件使用新名称"
                    case "undoing":return "正在恢复原名…"
                    case "undone":return "已撤销批量改名"
                    case "empty":return "没有可撤销的批量改名"
                    case "changed":return "文件或操作记录已变化"
                    case "conflict":return "文件名冲突"
                    case "review":return "需要手动检查文件"
                    case "error":return "暂时无法核实改名状态"
                    case "session":return "无法确认本机登录状态"
                    default:return "正在核对文件…"
                    }
                }
            }
            TextField {
                id:prefix;objectName:"rename-prefix";visible:sheet.editing
                width:parent.width;height:44;padding:10;font.pixelSize:16
                color:desk.ink;selectionColor:desk.accent;selectByMouse:true
                placeholderText:"输入前缀，例如 差旅-";placeholderTextColor:desk.muted
                Accessible.name:"文件名前缀"
                background:Rectangle {
                    color:sheet.field;radius:11
                    border.color:prefix.text && !sheet.prefixValid?sheet.warning:prefix.activeFocus?desk.accent:desk.line
                }
                onAccepted:sheet.preview()
            }
            Caption {
                width:parent.width;px:14;lineHeight:1.12
                wrapMode:Text.Wrap;elide:Text.ElideNone
                color:sheet.phase==="error" || (sheet.editing && !!prefix.text && !sheet.prefixValid)?sheet.warning:desk.muted
                text:{
                    switch(sheet.phase){
                    case "edit":return "输入 1–24 个汉字、英文字母、数字、_ 或 -。前缀直接加在原名前。预览不会改名。"
                    case "draft":return "只修改下方文件的名称，不移动文件，不覆盖同名项。请在 60 秒内确认。"
                    case "reverse":return (sheet.partial?"上次操作仅部分完成。":"")+"只恢复下方文件的原名，不覆盖同名项。请在 60 秒内确认。"
                    case "applied":return "文件内容和位置保持不变。可以在「文件」的更多操作中复核并撤销。"
                    case "partial":return "操作中断，系统不会自动重试。请核对文件夹，再复核需要恢复的名称。"
                    case "undone":return "已恢复本次改名的文件名。"
                    case "changed":return "请核对文件夹后重新选择，或从更多操作重新查看最近一笔改名。"
                    case "conflict":return "目标名称已存在或与其他文件冲突，请先核对文件夹。"
                    case "review":return "无法安全继续。请核对文件夹中的实际名称，系统不会自动重试。"
                    case "error":return "确认可能已过期，或文件和连接已变化。请核对文件夹后再试，系统不会自动重试。"
                    case "session":return "请返回已解锁的本机桌面，重新选择文件后再试。"
                    case "checking":case "latest":return "仅在本机核对，确认后才会修改文件名。"
                    default:return ""
                    }
                }
                visible:!!text
            }
            ProgressBar {
                visible:sheet.pending;width:Math.min(250,parent.width)
                indeterminate:visible&&!reduceMotion;value:1
            }
            Caption {
                objectName:"rename-folder";width:parent.width;px:14;color:desk.muted
                text:sheet.folder;visible:!!text;wrapMode:Text.Wrap;elide:Text.ElideNone
            }
            Rectangle {
                visible:sheet.reviewing;width:parent.width;height:changes.height+24
                color:sheet.field;radius:12;border.color:page.activeFocus?desk.accent:desk.line
                Column {
                    id:changes;x:13;y:12;width:parent.width-2*x;spacing:10
                    readonly property int columnWidth:Math.floor((width-32)/2)
                    Item {
                        width:parent.width;height:22
                        Caption {width:changes.columnWidth;px:14;color:desk.muted;text:"当前名称"}
                        Caption {x:changes.columnWidth+32;width:changes.columnWidth;px:14;color:sheet.blue;strong:true
                            text:sheet.phase==="reverse"?"恢复为":"改为"}
                    }
                    Repeater {
                        model:sheet.reviewing?sheet.rows:[]
                        Item {
                            width:changes.width;height:Math.max(from.implicitHeight,to.implicitHeight)+11
                            Rectangle {width:parent.width;height:1;color:desk.line}
                            Caption {
                                id:from;objectName:"rename-before-"+index
                                y:10;width:changes.columnWidth;px:15;wrapMode:Text.Wrap;elide:Text.ElideNone
                                text:sheet.phase==="reverse"?modelData.after:modelData.before
                            }
                            Caption {x:changes.columnWidth;y:10;width:32;text:"→";horizontalAlignment:Text.AlignHCenter;color:desk.muted}
                            Caption {
                                id:to;objectName:"rename-after-"+index
                                x:changes.columnWidth+32;y:10;width:changes.columnWidth;px:15
                                wrapMode:Text.Wrap;elide:Text.ElideNone;color:sheet.blue;strong:true
                                text:sheet.phase==="reverse"?modelData.before:modelData.after
                            }
                        }
                    }
                }
            }
        }
    }
    Item {
        id:footer;anchors.left:header.left;anchors.right:header.right
        anchors.bottom:parent.bottom;anchors.bottomMargin:sheet.compact?12:18
        height:36
        TaskButton {
            id:cancelButton;visible:sheet.reviewing || sheet.editing || sheet.canRecheck
            text:sheet.canRecheck?"完成":"取消";onClicked:desk.dismiss()
        }
        TaskButton {
            id:previewButton;objectName:"rename-preview";visible:sheet.editing
            enabled:visible && sheet.current && sheet.prefixValid && !prefix.inputMethodComposing
            anchors.right:parent.right;width:156;primary:true;text:"预览新名称"
            onClicked:sheet.preview()
        }
        TaskButton {
            id:applyButton;objectName:"rename-apply";visible:sheet.phase==="draft"
            enabled:visible && sheet.current && !gate.running
            anchors.right:parent.right;width:156;primary:true;text:"确认改名 "+sheet.rows.length+" 项"
            onClicked:sheet.confirm("apply")
        }
        TaskButton {
            id:undoButton;objectName:"rename-undo";visible:sheet.phase==="reverse"
            enabled:visible && sheet.current && !gate.running
            anchors.right:parent.right;width:156;primary:true;text:"确认恢复 "+sheet.count+" 项"
            onClicked:sheet.confirm("undo")
        }
        TaskButton {
            id:reviewButton;objectName:"rename-review-undo";visible:sheet.canRecheck
            anchors.right:parent.right;width:156;foreground:sheet.blue;text:"复核撤销…"
            onClicked:sheet.latest()
        }
        TaskButton {
            id:finishButton;visible:!sheet.editing && !sheet.reviewing && !sheet.canRecheck
            anchors.right:parent.right;text:sheet.pending?"关闭":"完成";onClicked:desk.dismiss()
        }
    }
}
