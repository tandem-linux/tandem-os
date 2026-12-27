import QtQuick 2.15
import QtQuick.Window 2.15
import "ChecklistTarget.js" as Target
import "TaskReceipts.js" as Receipts

// History records an observed destination, never a grant or a copy's contents.
// Status belongs only to the current, explicitly opened view.
Item {
    id: history
    visible:false
    readonly property string key:"tandem.deliveries.v1"
    readonly property var channel:desk.inbox.channel
    property string saved:""
    property var records:[]
    property var link:null
    property var owner:null
    // Direct access from a live checklist has no receipt selection. In
    // particular it must never expose the latest unrelated task's actions.
    property var origin:null
    readonly property bool direct:!!origin
    readonly property bool liveOrigin:direct && origin===desk.active && origin.visible &&
        !origin.closing && !origin.minimized && !origin.parked && origin.space===desk.spaceIndex &&
        !!owner && origin.appId===owner.id
    onLiveOriginChanged:if(open && direct && !liveOrigin)close()
    property var pending:null
    property var checks:({})
    readonly property bool open:!!link
    readonly property bool foreground:Window.active && desk.panel==="taskCenter" &&
        desk.inboxEnabled && !systemServices.locked && !desk.tasks.busy

    function validApp(app){
        if(!app || typeof app!=="object" || Array.isArray(app))return false
        // Inbox is implicit for creation, but history must pin it as well.
        if(app.id==="org.example.Inbox")
            return Object.keys(app).length===3 && app.name==="本机待办" &&
                typeof app.binding==="string" && /^[a-f0-9]{64}$/.test(app.binding)
        return Target.valid(app)
    }
    function same(a,b){
        return !!a && !!b && a.id===b.id && a.name===b.name && a.binding===b.binding
    }
    function validRow(row){
        return row && typeof row==="object" && Object.keys(row).length===3 && !!row.listId &&
               Receipts.validLink({taskId:row.taskId,listId:row.listId,id:""}) && validApp(row.app)
    }
    Component.onCompleted:{
        var raw=bridge.read(key,"[]")
        if(raw.length>524288)return
        try{
            var rows=JSON.parse(raw)
            if(!Array.isArray(rows) || rows.length>512 || !rows.every(validRow))return
            records=rows;saved=raw
        }catch(e){} // A damaged history is not a reason to overwrite it.
    }
    function remember(op,listId,app){
        var row={taskId:op,listId:listId,app:app}
        var source=desk.wishes.records[listId]
        if(!validRow(row) || !saved || !source || source.id!==listId || source.taskId!==op ||
           ["created","changed"].indexOf(source.taskStatus)<0 ||
           bridge.read(key,"[]")!==saved)return false
        // A later lookup against an updated installation cannot reassign
        // the first verified delivery to a different application version.
        if(records.some(function(r){return r.taskId===op && r.listId===listId && r.app.id===app.id}))
            return true
        row.app={id:app.id,name:app.name,binding:app.binding}
        var next=[row].concat(records.slice(0,511))
        var raw=JSON.stringify(next)
        if(!bridge.write(key,raw))return false
        saved=raw;records=next
        return true
    }
    function targets(item){
        if(!item || !item.listId)return []
        return records.filter(function(r){return r.taskId===item.taskId && r.listId===item.listId})
                      .map(function(r){return r.app})
    }
    function uniqueSource(){
        // A delivery belongs to the checklist. A paired note may have
        // moved to Trash, leaving a live checklist-only receipt.
        if(!Receipts.validLink(link) || owner.id!==link.listId || owner.taskId!==link.taskId ||
           ["created","changed"].indexOf(owner.taskStatus)<0)return false
        var docs=desk.wishes.records
        return !Object.keys(docs).some(function(id){
            return id!==link.listId && docs[id] && docs[id].taskId===link.taskId
        })
    }
    function current(){
        return foreground && open && !!owner && !!desk.wishes.savedPayload &&
            (direct ? liveOrigin : !!desk.tasks.recent && desk.tasks.recent.taskId===link.taskId &&
             desk.tasks.recent.listId===link.listId && desk.tasks.recent.id===link.id) &&
            owner===desk.wishes.records[link.listId] &&
            !desk.wishes.taskEditors.some(function(e){return e.id===link.listId && !!e.editor}) &&
            bridge.read(desk.wishes.storageKey,"")===desk.wishes.savedPayload &&
            bridge.read(key,"[]")===saved &&
            uniqueSource()
    }
    function forList(row){
        return row && targets({taskId:row.taskId,listId:row.id}).length>0
    }
    function showList(frame,row){
        if(!frame || frame!==desk.active || !row || frame.appId!==row.id ||
           desk.wishes.records[row.id]!==row || !forList(row) ||
           !Window.active || !desk.inboxEnabled || desk.tasks.busy || open ||
           (desk.panel && desk.panel!=="assistant"))return false
        desk.openPanel("taskCenter")
        if(desk.panel!=="taskCenter")return false
        owner=row
        origin=frame
        link={taskId:row.taskId,id:"",listId:row.id}
        if(!current()){invalidate();return false}
        return true
    }
    function show(item){
        if(open || !item || item!==desk.tasks.recent || !targets(item).length)return
        owner=desk.wishes.records[item.listId]
        link={taskId:item.taskId,id:item.id,listId:item.listId}
        if(!current())invalidate()
    }
    function invalidate(){close();desk.toast("清单或记录已变化，请重新核对。")}
    function close(){
        var stop=!!pending,leave=direct && desk.panel==="taskCenter"
        pending=null;checks={};link=null;origin=null;owner=null
        if(stop && channel)channel.stop()
        if(leave)desk.dismiss()
    }
    function lookup(app){
        if(pending || !open || !validApp(app))return
        if(!current())return invalidate()
        if(!targets(link).some(function(a){return same(app,a)}))return
        pending=app
        channel.statusOnly(link.taskId,app)
    }
    function label(app){
        if(same(app,pending))return "正在核对…"
        return checks[JSON.stringify([app.id,app.name,app.binding])] || "尚未核对"
    }
    onForegroundChanged:if(open && !foreground)close()
    function recheck(){if(open && !current())close()}
    Connections {
        target:desk.tasks
        function onRecentChanged(){history.recheck()}
    }
    Connections {
        target:desk.wishes
        function onRecordsChanged(){history.recheck()}
        function onTaskEditorsChanged(){history.recheck()}
        function onSavedPayloadChanged(){history.recheck()}
    }
    Connections {
        target:history.channel
        ignoreUnknownSignals:true
        function onStatusReady(op,app,status,count){
            if(!history.pending || !history.link || history.link.taskId!==op || !history.same(history.pending,app))return
            if(!history.current())return history.close()
            var label="无法核验，请检查应用版本"
            if(status==="created")label="副本存在 · "+count+" 项"
            else if(status==="changed")label="副本已修改"
            else if(status==="undone")label="已归档"
            else if(status==="missing")label="未找到副本"
            var next=Object.assign({},history.checks)
            next[JSON.stringify([app.id,app.name,app.binding])]=label
            history.checks=next;history.pending=null
        }
    }
    Connections {
        target:systemServices
        function onTaskSessionInvalidated(){if(history.open)history.close()}
    }
    Connections {
        target:desk
        function onSpaceIndexChanged(){if(history.open)history.close()}
        function onActiveChanged(){if(history.open)history.close()}
    }
}
