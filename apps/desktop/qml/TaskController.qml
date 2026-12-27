import QtQuick 2.15
import QtQuick.Window 2.15
import "TaskPlan.js" as Plan

// The desktop owns every object and gesture. The broker sees only an opaque
// task and revision. No saved reference carries permission to run a new task.
Item {
    id: control
    visible: false
    readonly property bool available: !!taskSession && taskSession.available
    property string phase: "idle"
    readonly property bool busy: phase==="searching" || phase==="saving" || phase==="undoing"
    property string prompt: ""
    property var selection: []
    property string query: ""
    property string rootName: ""
    property string error: ""
    property var items: []
    property int skipped: 0
    property bool searchOnly: true
    property string title: ""
    property string body: ""
    property string noteId: ""
    readonly property var recent: noteId ? desk.library.get(noteId) : desk.library.lastTaskNote()
    readonly property bool canUndo: !!recent && desk.library.taskUndoable(recent.id)
    property string task: ""
    property string revision: ""
    property string grant: ""
    property string indexRevision: ""
    property string directoryKey: ""
    property string searchTag: ""
    property var references: []
    property bool reviewed: false
    property string permit: ""
    readonly property bool foreground: desk.panel==="taskCenter" && desk.taskCenterEnabled
    readonly property bool live: ["grant","searching","select","draft","saving"].indexOf(phase)>=0

    function reset(){
        expiry.stop()
        if(taskSession){
            taskSession.stop()
            taskSession.clearImages()
        }
        permit="";grant="";indexRevision="";directoryKey="";rootName=""
        searchTag="";references=[];items=[];reviewed=false;skipped=0
        task="";revision="";body="";query=""
    }
    function cancel(){
        phase="idle";reset()
        noteId="";error="";prompt="";title=""
        if(desk.panel!=="taskCenter")selection=[]
    }
    function prepare(text,sources){
        if(!foreground)return
        cancel()
        selection=Array.isArray(sources)?JSON.parse(JSON.stringify(sources)):[]
        prompt=selection.length?"把选中的图片按日期整理成手记":String(text || "")
    }
    function fail(message){
        phase="error";reset()
        error=message
    }
    Timer {
        id: expiry
        interval: 5*60*1000
        onTriggered: control.fail("本次访问已过期，请重新查找")
    }
    function current(){
        return foreground && expiry.running && fileIndex.online && !!grant &&
                (!selection.length || (desk.taskOrigin && desk.taskSelectionValid)) &&
                fileIndex.grantId===grant && fileIndex.revision===indexRevision &&
                fileIndex.root===rootName && directoryKey && fileIndex.directoryKey(rootName)===directoryKey
    }
    function submit(text){
        if(!foreground || busy)return
        cancel()
        prompt=text
        var plan=selection.length ? {query:"仅所选 "+selection.length+" 张图片",title:"所选图片 · 整理手记",searchOnly:false}
                                  : Plan.plan(text)
        if(plan.error)return fail(plan.error)
        if(!available)return fail("任务服务尚未安装")
        if(!fileIndex.online || !fileIndex.root || !fileIndex.grantId)
            return fail("请先在文件中设置搜索索引")
        query=plan.query;searchOnly=plan.searchOnly
        title=desk.library.availableName("notebook",plan.title.slice(0,90),"")
        rootName=fileIndex.root
        grant=fileIndex.grantId
        indexRevision=fileIndex.revision
        directoryKey=fileIndex.directoryKey(rootName)
        if(!directoryKey)return fail("无法读取目录，请重新选择索引范围")
        if(selection.length && (!desk.taskOrigin || !desk.taskSelectionValid ||
           text!=="把选中的图片按日期整理成手记" || selection.length>150 ||
           selection.some(function(ref){return ref.root!==rootName || ref.grant!==grant ||
               ref.indexRevision!==indexRevision || ref.directoryKey!==directoryKey || !taskSession.valid(ref)})))
            return fail("文件选区已变化，请关闭任务并从文件窗口重新选择")
        phase="grant"
    }
    function authorize(){
        if(phase!=="grant")return
        expiry.restart()
        if(!current())return fail("索引目录或设置已更改，请重新查找")
        task=taskSession.newId()
        revision=taskSession.newId()
        phase="searching"
        taskSession.request("search",task,revision)
    }
    function toggle(i){
        if(phase!=="select" || searchOnly || !items[i])return
        var next=items.slice()
        next[i]=Object.assign({},next[i],{checked:!next[i].checked})
        items=next
    }
    function setAll(checked){
        if(phase!=="select" || searchOnly)return
        items=items.map(function(i){return Object.assign({},i,{checked:!!checked})})
    }
    function preview(){
        if(phase!=="select" || searchOnly || !reviewed)return
        var proposal=Plan.draft(items)
        if(!proposal.refs.length)return
        if(!current() || !proposal.refs.every(function(ref){return taskSession.valid(ref)}))
            return fail("所选原图或目录已更改，请重新查找")
        body=proposal.body;references=proposal.refs
        error="";phase="draft"
    }
    function back(){
        if(phase==="draft"){body="";references=[];error="";phase="select"}
    }
    function save(name){
        if(phase!=="draft" || !reviewed || !references.length || searchOnly)return
        if(!current())return fail("索引已更改，请重新查找")
        var clean=String(name).trim()
        error=desk.library.checkName("notebook",clean,"")
        if(error)return
        title=clean
        phase="saving";permit="notes.create_draft"
        taskSession.request("create",task,revision)
    }
    function undo(){
        if(!foreground || !canUndo || ["idle","saved","error"].indexOf(phase)<0)return
        var entry=recent
        reset()
        error=""
        task=entry.taskId;noteId=entry.id;revision=taskSession.newId()
        phase="undoing";permit="notes.undo"
        taskSession.request("status",task,revision)
    }
    function openSource(ref){
        if(!ref || !taskSession.valid(ref)){
            desk.toast("原图已更改或索引目录未授权，请重新查找")
            return
        }
        desk.showApp("files","show:"+ref.path)
    }
    function status(){
        var doc=desk.library.get(noteId)
        if(!doc || doc.taskId!==task)return "missing"
        if(doc.taskUndone && doc.trashed)return "undone"
        return desk.library.taskUndoable(noteId)?"created":"changed"
    }
    function dispatch(name,op){
        if(!foreground)return taskSession.answer("cancelled",0)
        if(name==="notes.get_status" && (phase==="saving" || phase==="undoing"))
            return taskSession.answer(status(),0)
        if(name==="notes.undo" && op==="undo" && phase==="undoing" && permit===name){
            permit=""
            var done=status()==="created" && desk.library.undoTaskNote(noteId)
            return taskSession.answer(done?"undone":"changed",0)
        }
        if(!current())return taskSession.answer("stale",0)
        if(name==="index.search" && op==="search" && phase==="searching" && !searchTag && !items.length){
            // A fixed selection is a separate input type. Never widen it
            // into a whole-directory query, even if the index is rebuilding.
            if(selection.length){
                var chosen=[]
                for(var i=0;i<selection.length;i++){
                    var ref=Object.assign({},selection[i])
                    ref.preview=taskSession.thumbnail(ref)
                    if(!ref.preview)return taskSession.answer("stale",0)
                    ref.name=ref.path.split("/").pop()
                    ref.modified=Number(ref.version.split(":")[3])/1000000
                    ref.date=Qt.formatDate(new Date(ref.modified),"yyyy-MM-dd")
                    ref.checked=true
                    chosen.push(ref)
                }
                items=chosen.sort(Plan.byDate)
                return taskSession.answer("ok",items.length)
            }
            searchTag="task-"+revision
            fileIndex.search(searchTag,query,rootName,"","",true)
            return
        }
        if(name==="review.show" && op==="search" && phase==="searching" && items.length && !reviewed){
            reviewed=true
            return taskSession.answer("ok",items.length)
        }
        if(name==="notes.create_draft" && op==="create" && phase==="saving" && !searchOnly && permit===name){
            permit=""
            if(!references.length || !references.every(function(ref){return taskSession.valid(ref)}))
                return taskSession.answer("stale",0)
            noteId=desk.library.createTaskNote(title,body,references,task)
            if(!noteId)error=desk.library.error
            return taskSession.answer(noteId?"created":"failed",0)
        }
        taskSession.answer("denied",0)
    }
    function finish(op,state,count){
        if(op==="search" && phase==="searching" && state==="ok" && reviewed && count===items.length && current()){
            phase="select"
            return
        }
        if(op==="status" && phase==="undoing" && state==="created" && status()==="created" && permit==="notes.undo"){
            taskSession.request("undo",task,revision)
            return
        }
        if(op==="create" && state==="created" && status()==="created" && !permit){
            phase="saved";reset()
            return
        }
        if(op==="undo" && state==="undone" && status()==="undone" && !permit){
            phase="undone";reset()
            return
        }
        if(state==="unknown")return interrupted()
        fail(error || (state==="empty"?(fileIndex.busy?"索引仍在更新，暂时没有匹配的图片":
             "未找到匹配图片。请换用关键词，或在索引设置中开启图片文字"):
             state==="stale"?"所选原图或目录已更改，请重新查找":
             state==="changed"?"手记已更改，已保留你的编辑":"任务未完成，请重新查找"))
    }
    function interrupted(){
        // A reply can be lost after the single durable commit. Consult the
        // original object, never replay a write or advance to a different ID.
        if(!permit && ((phase==="saving" && status()==="created") || (phase==="undoing" && status()==="undone"))){
            phase=phase==="saving"?"saved":"undone"
            reset()
            return
        }
        if(phase!=="idle")fail("任务服务已断开。请核对最近的手记，未自动重试")
    }
    Connections {
        target:taskSession
        function onAction(name,op){control.dispatch(name,op)}
        function onFinished(op,status,count){control.finish(op,status,count)}
        function onLost(){control.interrupted()}
    }
    Connections {
        target:fileIndex
        function onChanged(){
            if(control.live && (!fileIndex.online || fileIndex.grantId!==control.grant ||
               fileIndex.revision!==control.indexRevision || fileIndex.root!==control.rootName))
                control.fail("索引设置已更改，本次访问已结束")
        }
        function onResults(tag,entries,err){
            if(!control.searchTag || tag!==control.searchTag || control.phase!=="searching")return
            control.searchTag=""
            if(!control.current())return taskSession.answer("stale",0)
            if(err){control.error=err;return taskSession.answer("failed",0)}
            var rows=[]
            for(var i=0;i<entries.length;++i){
                var hit=entries[i]
                if(hit.kind!=="photo")continue
                if(!hit.sourceVersion){
                    if(hit.size===0 || hit.size>32*1024*1024){control.skipped++;continue}
                    control.error="无法核对图片版本，请检查索引服务是否已更新"
                    return taskSession.answer("failed",0)
                }
                var ref={name:hit.name,date:Qt.formatDate(new Date(hit.modified),"yyyy-MM-dd"),
                    version:hit.sourceVersion,root:control.rootName,directoryKey:control.directoryKey,path:hit.path}
                ref.preview=taskSession.thumbnail(ref)
                if(!ref.preview)return taskSession.answer("stale",0)
                ref.excerpt=Plan.safeLine(hit.snippet)
                ref.reason=hit.reason
                ref.modified=hit.modified
                ref.checked=true
                rows.push(ref)
            }
            control.items=rows.sort(Plan.byDate)
            if(!rows.length && control.skipped)control.error="匹配的图片为空或超过 32 MiB，请换用较小的图片"
            taskSession.answer(rows.length?"ok":"empty",rows.length)
        }
    }
    onForegroundChanged: if(!foreground && (phase!=="idle" || selection.length))cancel()
    Connections {
        target:desk
        function onSpaceIndexChanged(){if(control.foreground)desk.dismiss()}
    }
    Connections {
        target:systemServices
        function onTaskSessionInvalidated(){if(control.foreground)desk.dismiss()}
    }
    Connections {
        target:control.Window.window
        function onActiveChanged(){
            if(control.foreground && !control.Window.window.active)desk.dismiss()
        }
    }
}
