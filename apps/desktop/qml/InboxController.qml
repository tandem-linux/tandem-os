import QtQuick 2.15
import QtQuick.Window 2.15

// Explicit handoff from a saved local task list. The separate app never
// receives file references, the task prompt, note bodies or the OCR record.
Item {
    id: control
    visible:false
    property string phase:"idle"
    property string listId:""
    property string operation:""
    property string title:""
    property var items:[]
    property int count:0
    property string error:""
    property string version:""
    readonly property var channel:typeof inboxSession!=="undefined"?inboxSession:null
    readonly property bool available:!!channel && channel.available
    readonly property bool foreground:desk.panel==="inbox" && desk.inboxEnabled && !!Window.window &&
        Window.window.active && !!desk.active && desk.active.appId===listId &&
        !desk.active.closing && !desk.active.minimized && desk.active.visible

    function reset(){
        if(channel)channel.stop()
        phase="idle";listId="";operation="";title="";items=[];version="";count=0;error=""
    }
    function fail(message){
        if(channel)channel.stop()
        phase="error";error=message;title="";items=[]
    }
    function begin(id){
        if(!available || desk.panel!=="inbox")return
        listId=id
        refresh()
    }
    function snapshot(){
        var store=desk.wishes, doc=store.records[listId]
        if(!foreground || !doc || !doc.taskId || doc.id!==listId || doc.taskStatus==="undone" ||
           !store.savedPayload || bridge.read(store.storageKey,"")!==store.savedPayload ||
           store.taskEditors.some(function(e){return e.id===listId && !!e.editor}))return null
        var todo=[], rows=store.rows(listId)
        for(var i=0;i<rows.length;i++){
            var check=rows[i].component.CheckBox
            if(!check)continue
            var label=check.label && check.label.literalString
            var completed=check.value && doc.data[check.value.path]
            if(!store.listText(label,90) || typeof completed!=="boolean")return null
            if(!completed)todo.push(label)
        }
        return {id:doc.taskId,title:doc.title,items:todo,modified:doc.modified}
    }
    function refresh(){
        if(!foreground || ["creating","undoing","checking"].indexOf(phase)>=0)return
        channel.stop()
        var doc=snapshot()
        if(!doc)return fail("原清单已变化或正在编辑。请关闭面板，检查清单后再试。")
        operation=doc.id;title=doc.title;items=doc.items;version=JSON.stringify(doc)
        phase="checking";error="";count=0
        channel.check(operation,title,items)
    }
    function create(){
        if(!foreground || phase!=="draft")return
        if(!items.length || JSON.stringify(snapshot())!==version)
            return fail("原清单已变化，请重新核对。")
        phase="creating"
        channel.confirm(operation,"create")
    }
    function undo(){
        if(!foreground || phase!=="created")return
        phase="undoing"
        channel.confirm(operation,"undo")
    }
    onForegroundChanged:if(!foreground && listId){
        reset()
        if(desk.panel==="inbox")desk.dismiss()
    }
    Connections {
        target:control.channel
        function onResult(status,total){
            if(!control.foreground)return
            if(status==="error")return control.fail("连接已结束或确认已过期。请重新核对原任务，系统不会自动重试。")
            if(status==="draft" && JSON.stringify(control.snapshot())!==control.version)
                return control.fail("原清单已变化，请重新核对。")
            control.count=total;control.phase=status
            if(status!=="draft"){control.title="";control.items=[]}
        }
    }
    Connections {
        target:systemServices
        function onTaskSessionInvalidated(){if(desk.panel==="inbox")desk.dismiss()}
    }
    Connections {
        target:desk
        function onSpaceIndexChanged(){if(desk.panel==="inbox")desk.dismiss()}
        function onPanelChanged(){if(desk.panel!=="inbox" && control.listId)control.reset()}
    }
}
