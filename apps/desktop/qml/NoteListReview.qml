import QtQuick
import QtQuick.Controls
import QtQuick.Window
import "ChecklistTarget.js" as Target

// The editor keeps the note. A ticket contains only the live selection range
// and revision. No text is requested until the user approves this one read.
Column {
    id: review
    property real availableHeight:320
    property var editor:null
    property var ticket:null
    property var request:null
    property bool authorized:false
    signal back(string message)
    readonly property bool showing:!!request
    readonly property bool ready:writer.phase==="ready"
    readonly property var currentEditor:{
        var f=desk.active
        return f && f.appId==="notes" && f.visible && !f.closing && !f.parked &&
            !f.minimized && f.space===desk.spaceIndex && f.content ? f.content.noteEditor : null
    }
    readonly property bool bound:!!ticket && !!editor && editor===currentEditor &&
        editor.selectionCurrent(ticket) && writer.available && desk.panel==="assistant" &&
        desk.assistantEnabled && desk.taskCenterEnabled && !desk.tasks.busy &&
        !!Window.window && Window.window.active
    readonly property string destination:!request || !request.inbox ? "" :
        request.checklistTarget ? request.checklistTarget.name+" · "+request.checklistTarget.id : "本机待办"
    visible:showing
    enabled:visible && bound
    spacing:14

    function capture(){
        editor=currentEditor
        ticket=editor?editor.selectionTicket():null
        if(ticket && !bound)reset()
    }
    function reset(){
        authorized=false
        request=null
        writer.reset()
        var previous=ticket
        ticket=null
        if(editor && previous)editor.releaseSelection(previous)
        editor=null
    }
    function cancel(message){
        if(writer.listId)message="清单已写入，请到任务中心核对结果，避免重复保存。"
        reset()
        back(message || "")
    }
    onBoundChanged:if(!bound && ticket){
        var revoked=ticket
        revoked.invalid=true
        Qt.callLater(function(){
            if(ticket===revoked)cancel("手记选区或窗口已变化，请重新选中文字后打开助手。")
        })
    }
    function offer(intent){
        if(showing || !bound || !intent || intent.kind!=="note-list" ||
           typeof intent.inbox!=="boolean" || (intent.inbox && !desk.inboxEnabled) ||
           (intent.checklistTarget!=null && (!intent.inbox || !Target.valid(intent.checklistTarget))))
            return cancel("手记选区或应用已变化，请重新核对。")
        request={inbox:intent.inbox,checklistTarget:Target.copy(intent.checklistTarget)}
        scroll.contentY=0
        guard.restart()
        closeButton.forceActiveFocus()
    }
    function draft(){
        if(!authorized || !bound || !request || (request.inbox && !desk.inboxEnabled))return null
        var text=editor.readSelection(ticket)
        if(!text || /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\u2028\u2029\u202a-\u202e\u2066-\u2069]/.test(text))return null
        var items=text.split(/\r\n?|\n/).map(function(s){return s.trim()}).filter(function(s){return !!s})
        if(!items.length || items.length>150 ||
           items.some(function(s){return desk.wishes.listText(s,90)!==s}))return null
        // The note's own title is outside the selection.
        var title="手记清单 · "+(items[0].length>28?items[0].slice(0,27).replace(/[\ud800-\udbff]$/,"")+"…":items[0])
        return {title:title,items:items,inbox:request.inbox,checklistTarget:request.checklistTarget}
    }
    function authorize(){
        if(!bound || !showing || authorized || writer.open || guard.running)return
        authorized=true
        var data=draft()
        if(!data)return cancel("请确认手记已保存。请选择 1 至 150 个非空行，每行最多 90 字，不含控制字符。")
        writer.begin(data)
    }
    ListCommit {
        id:writer
        receiving:desk.panel==="assistant" && review.showing
        makeDraft:review.draft
        onPhaseChanged:{
            if(phase==="ready"){scroll.contentY=0;guard.restart()}
            if(phase==="error")review.authorized=false
            if(open)closeButton.forceActiveFocus()
        }
    }
    Timer {id:guard;interval:550}
    Timer {
        interval:120000;running:review.showing
        onTriggered:review.cancel("本次核对已过期，请重新选择手记文字。")
    }
    Flickable {
        id:scroll
        width:parent.width
        height:Math.min(contentHeight,Math.max(68,review.availableHeight-buttons.height-review.spacing))
        clip:true;boundsBehavior:Flickable.StopAtBounds
        contentWidth:width;contentHeight:body.height
        activeFocusOnTab:contentHeight>height
        Keys.onDownPressed:contentY=Math.min(contentHeight-height,contentY+32)
        Keys.onUpPressed:contentY=Math.max(0,contentY-32)
        Keys.onPressed:(event)=>{
            if(event.key===Qt.Key_PageDown)contentY=Math.min(contentHeight-height,contentY+height*.85)
            else if(event.key===Qt.Key_PageUp)contentY=Math.max(0,contentY-height*.85)
            else return
            event.accepted=true
        }
        ScrollBar.vertical:ScrollBar{}
        Column {
            id:body
            width:parent.width-14;spacing:10
            Caption {
                objectName:"note-list-heading"
                width:parent.width;strong:true;px:19;wrapMode:Text.Wrap;elide:Text.ElideNone
                text:review.ready?writer.title:writer.phase==="error"?"本次任务已停止":
                    writer.phase==="saving"?"正在保存清单…":writer.phase==="checking"?"正在准备清单…":"用手记选区新建清单"
            }
            Caption {
                objectName:"note-list-scope"
                width:parent.width;px:14;color:desk.muted;wrapMode:Text.Wrap;elide:Text.ElideNone
                text:writer.error || (review.ready?"共 "+writer.items.length+" 项 · 只保存到许愿画室，保留原手记。":
                    "仅在本机读取选中文字，按非空行拆分。不会读取其他手记或发送给模型。")+
                    (review.destination?"\n交给 "+review.destination+" 前还需单独确认。":"")
            }
            Caption {
                objectName:"note-list-items"
                visible:review.ready;width:parent.width;px:15;lineHeight:1.35
                wrapMode:Text.Wrap;elide:Text.ElideNone
                text:visible?writer.items.map(function(s){return "□  "+s}).join("\n"):""
            }
        }
    }
    Row {
        id:buttons
        anchors.right:parent.right;spacing:10
        TaskButton {
            id:closeButton;objectName:"note-list-cancel"
            text:writer.phase==="error"?"返回":"取消"
            onClicked:review.cancel()
        }
        TaskButton {
            objectName:"note-list-read";text:"允许读取选区";primary:true
            visible:!writer.open;enabled:visible && !guard.running
            onClicked:review.authorize()
        }
        TaskButton {
            objectName:"note-list-save";text:"确认保存清单";primary:true
            visible:review.ready;enabled:visible && !guard.running
            onClicked:if(enabled && review.bound && review.authorized)writer.confirm()
        }
    }
}
