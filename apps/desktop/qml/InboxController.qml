import QtQuick
import QtQuick.Window
import "ChecklistTarget.js" as Target
import "ChecklistDiff.js" as Diff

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
    // Only a fresh catalog can populate readTarget. Neither this capability
    // nor the comparison ever enters a task, a receipt or the wish store.
    property var readTarget:null
    property var comparison:null
    readonly property alias followup:followupControl
    CopyFollowup{id:followupControl;source:control;receiving:desk.panel==="inbox"}
    onComparisonChanged:followupControl.reset()
    readonly property bool comparing:phase==="reading" || phase==="comparing"
    readonly property bool verifiedReader:thirdParty && !!readTarget && checkedTarget===targetId &&
        Target.equal(readTarget,selectedApp) && !!channel && typeof channel.readCopy==="function"
    readonly property bool canReadCopy:foreground && verifiedReader && (phase==="created" || phase==="changed")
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
    function catalogTarget(row){
        if(row && row.read_copy===true && Object.keys(row).length===4)
            return Target.copy({id:row.id,name:row.name,binding:row.binding})
        return Target.copy(row)
    }
    function releaseRequest(){
        phase="idle";checkedTarget="";operation="";title="";items=[];version="";count=0;error="";apps=[]
        readTarget=null;comparison=null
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
           ["draft","created","changed","undone","empty","error","reading","comparing"].indexOf(phase)<0)return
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
        releaseRequest()
        selectedApp=selected.target || {id:selected.id,name:selected.name}
        if(selected.target){
            requestedApp=Target.copy(selected.target)
            if(thirdParty && selected.read_copy===true)readTarget=Target.copy(selected.target)
        }
        checkDocument()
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
        if(!foreground || ["creating","undoing","checking","discovering","choosing","reading"].indexOf(phase)>=0)return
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
    function readCopy(){
        if(!canReadCopy && !(foreground && verifiedReader && phase==="comparing"))return
        var doc=snapshot()
        if(!doc || doc.id!==operation || (phase==="comparing" && JSON.stringify(doc)!==version))
            return fail("原清单已变化，请重新核对。")
        phase="reading";comparison=null;version=JSON.stringify(doc)
        // The independent read replaces any previous permission to undo.
        channel.readCopy(operation,targetId,selectedApp.binding)
    }
    function validateRead(){
        if(!comparing)return false
        if(!foreground || !verifiedReader || JSON.stringify(snapshot())!==version){
            fail("原清单或应用已变化，已关闭副本内容。请重新核对。")
            return false
        }
        return true
    }
    onVerifiedReaderChanged:if(comparing && !verifiedReader)validateRead()
    onForegroundChanged:if(!foreground && listId){
        reset()
        if(desk.panel==="inbox")desk.dismiss()
    }
    Connections {
        target:desk.wishes
        ignoreUnknownSignals:true
        function onRecordsChanged(){control.validateRead()}
        function onDataRevisionChanged(){control.validateRead()}
        function onTaskEditorsChanged(){control.validateRead()}
        function onSavedPayloadChanged(){control.validateRead()}
    }
    // Also catch out-of-process edits, only while this one read is open.
    Timer {interval:1200;repeat:true;running:control.comparing;onTriggered:control.validateRead()}
    Connections {
        target:control.channel
        ignoreUnknownSignals:true
        function onVerifiedDelivery(op,app,status,total){
            if(!control.foreground || !desk.deliveries || control.operation!==op || !app ||
               ["checking","creating","undoing"].indexOf(control.phase)<0 ||
               ["created","changed","undone"].indexOf(status)<0 ||
               app.id!==control.checkedTarget || app.id!==control.targetId ||
               app.name!==control.targetName ||
               (control.requestedApp && !Target.equal(control.requestedApp,app)) ||
               JSON.stringify(control.snapshot())!==control.version)return
            if(!desk.deliveries.remember(op,control.listId,app))
                desk.toast("未能保存交付记录，请从原清单核对应用。")
        }
        function onDiscovered(rows){
            if(!control.foreground || control.phase!=="discovering")return
            if(control.requestedApp){
                var matched=null
                for(var j=0;rows && j<rows.length;j++){
                    var target=control.catalogTarget(rows[j])
                    if(Target.equal(control.requestedApp,target)){
                        matched=target
                        if(control.thirdParty && rows[j].read_copy===true)control.readTarget=target
                        break
                    }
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
                found.push({id:row.id,name:control.appName(row),target:control.catalogTarget(row),
                            read_copy:row.read_copy===true})
            }
            if(!found.length)return control.fail("没有找到可用的应用，请稍后重新切换。")
            control.apps=found
            control.phase="choosing"
        }
        function onCopyReady(op,targetId,binding,title,items){
            if(control.phase!=="reading" || !control.foreground || op!==control.operation ||
               targetId!==control.targetId || binding!==control.selectedApp.binding || !control.validateRead())return
            if(!title || !items || !items.length || items.length>150)
                return control.fail("无法核实副本内容，请重新核对。")
            var doc=JSON.parse(control.version)
            control.comparison=Diff.compare(doc.title,doc.items,title,items)
            control.phase="comparing"
        }
        function onResult(status,total){
            if(!control.foreground)return
            if(control.phase==="discovering"){
                if(status==="error")control.fail("未能读取可用应用，请稍后重新切换。")
                return
            }
            if(control.checkedTarget!==control.targetId)return
            if(control.comparing){
                if(control.phase==="reading" && status==="error")
                    control.fail("未能读取最新副本。请检查应用和副本状态后重新核对。")
                return
            }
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
