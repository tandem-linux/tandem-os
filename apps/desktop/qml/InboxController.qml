import QtQuick 2.15
import QtQuick.Window 2.15
import "ChecklistTarget.js" as Target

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
    readonly property string inboxId:"org.example.Inbox"
    readonly property string markdownId:"org.tandem.Markdown"
    readonly property var defaultApp:({id:inboxId,name:"本机待办"})
    property var selectedApp:defaultApp
    property var requestedApp:null
    readonly property string targetId:selectedApp.id
    readonly property string targetName:selectedApp.name
    property string checkedTarget:""
    property var apps:[]
    readonly property bool markdown:targetId===markdownId
    readonly property bool thirdParty:!markdown && targetId!==inboxId
    readonly property string filePath:markdown && operation && channel && typeof channel.markdownPath==="function" ?
        channel.markdownPath(operation,phase==="undone"):""
    readonly property var channel:typeof inboxSession!=="undefined"?inboxSession:null
    readonly property bool available:!!channel && channel.available
    readonly property bool canSwitch:available && typeof channel.discoverApps==="function" &&
        typeof channel.checkTarget==="function"
    readonly property bool foreground:desk.panel==="inbox" && desk.inboxEnabled && !!Window.window &&
        Window.window.active && !!desk.active && desk.active.appId===listId &&
        !desk.active.closing && !desk.active.minimized && desk.active.visible &&
        !desk.active.parked && desk.active.space===desk.spaceIndex

    function appName(app){
        if(app.id===inboxId)return defaultApp.name
        if(app.id===markdownId)return "Markdown 清单"
        return app.name
    }
    function releaseRequest(){
        phase="idle";checkedTarget="";operation="";title="";items=[];version="";count=0;error="";apps=[]
        if(channel)channel.stop()
    }
    function reset(){
        releaseRequest()
        listId="";selectedApp=defaultApp;requestedApp=null
    }
    function fail(message){
        releaseRequest()
        error=message;phase="error"
    }
    function begin(id,requested){
        if(!available || desk.panel!=="inbox")return
        reset()
        listId=id
        if(requested!==undefined && requested!==null){
            if(!Target.valid(requested)){
                reset()
                desk.dismiss()
                desk.toast("应用信息已变化，请重新选择清单应用。")
                return
            }
            requestedApp=Target.copy(requested)
            selectedApp=requestedApp
        }
        refresh()
    }
    function switchApps(){
        if(!foreground || !canSwitch ||
           ["draft","created","changed","undone","empty","error"].indexOf(phase)<0)return
        // Discovery has no document payload and cannot continue a prior approval.
        releaseRequest()
        requestedApp=null
        phase="discovering"
        channel.discoverApps()
    }
    function chooseApp(id){
        if(!foreground || phase!=="choosing")return
        var selected=apps.find(function(app){return app.id===id})
        if(!selected)return
        selectedApp=selected
        phase="idle"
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
        if(!foreground || ["creating","undoing","checking","discovering","choosing"].indexOf(phase)>=0)return
        releaseRequest()
        // A saved target is only a hint. Match a fresh catalog, even after a
        // restart, before sending the selected provider an ID for status.
        if(requestedApp){
            if(!canSwitch)return fail("当前无法核对清单应用。")
            phase="discovering"
            channel.discoverApps()
            return
        }
        checkDocument()
    }
    function checkDocument(){
        if(!foreground)return
        var doc=snapshot()
        if(!doc)return fail("原清单已变化或正在编辑。请关闭面板，检查清单后再试。")
        operation=doc.id;title=doc.title;items=doc.items;version=JSON.stringify(doc)
        if(markdown && !filePath)return fail("无法确认 Markdown 文件位置，请重新核对。")
        checkedTarget=targetId;phase="checking"
        if(typeof channel.checkTarget==="function")channel.checkTarget(operation,title,items,targetId)
        else if(targetId===inboxId)channel.check(operation,title,items)
        else fail("当前应用不可用，请重新选择。")
    }
    function create(){
        if(!foreground || phase!=="draft" || checkedTarget!==targetId)return
        if(!items.length || JSON.stringify(snapshot())!==version)
            return fail("原清单已变化，请重新核对。")
        phase="creating"
        channel.confirm(operation,"create")
    }
    function undo(){
        if(!foreground || phase!=="created" || checkedTarget!==targetId)return
        phase="undoing"
        channel.confirm(operation,"undo")
    }
    onForegroundChanged:if(!foreground && listId){
        reset()
        if(desk.panel==="inbox")desk.dismiss()
    }
    Connections {
        target:control.channel
        ignoreUnknownSignals:true
        function onDiscovered(rows){
            if(!control.foreground || control.phase!=="discovering")return
            if(control.requestedApp){
                var matched=false
                for(var j=0;rows && j<rows.length;j++){
                    if(Target.equal(control.requestedApp,rows[j])){matched=true;break}
                }
                if(!matched)return control.fail("所选应用已更新或无法使用。请切换应用并重新核对。")
                control.checkDocument()
                return
            }
            // Keep the displayed label with the selected ID. Only the ID
            // determines which action and which confirmation text to use.
            var found=[]
            for(var i=0;rows && i<rows.length;i++){
                var row=rows[i]
                if(!row || typeof row.id!=="string" || !row.id ||
                   typeof row.name!=="string" || !row.name.trim())continue
                if(found.some(function(app){return app.id===row.id}))continue
                found.push({id:row.id,name:control.appName(row)})
            }
            if(!found.length)return control.fail("没有找到可用的应用，请稍后重新切换。")
            control.apps=found
            control.phase="choosing"
        }
        function onResult(status,total){
            if(!control.foreground)return
            if(control.phase==="discovering"){
                if(status==="error")control.fail("未能读取可用应用，请稍后重新切换。")
                return
            }
            if(control.checkedTarget!==control.targetId)return
            if(status==="error")return control.fail("连接已结束或确认已过期。请重新核对原任务，系统不会自动重试。")
            if(["checking","creating","undoing"].indexOf(control.phase)<0)return
            if((status==="draft" && control.phase!=="checking") ||
               (status==="created" && control.phase==="undoing"))
                return control.fail("应用返回的状态不符合本次请求，请重新核对。")
            if(status==="draft" && JSON.stringify(control.snapshot())!==control.version)
                return control.fail("原清单已变化，请重新核对。")
            control.count=total;control.phase=status
            if(status!=="draft"){control.title="";control.items=[];control.version=""}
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
