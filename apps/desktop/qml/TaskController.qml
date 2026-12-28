import QtQuick
import QtQuick.Window
import "TaskPlan.js" as Plan
import "TaskReceipts.js" as Receipts
import "ChecklistTarget.js" as Target

// The desktop owns every object and gesture. The broker sees only an opaque
// task and revision. No saved reference carries permission to run a new task.
Item {
    id: control
    visible: false
    readonly property bool available: !!taskSession && taskSession.available
    // Injected by the login desktop. Keep foreground and undo independent.
    property bool planningAllowed: true
    property string phase: "idle"
    readonly property bool busy: phase==="searching" || phase==="saving" || phase==="undoing"
    property string prompt: ""
    property var selection: []
    readonly property bool manualSelection: selection.length>0 && selection[0].manual===true
    property string selectedOutput: "note"
    property bool selectedInbox:false
    property var selectedTarget:null
    property var checklistTarget:null
    // The assistant passes a local list prompt and a separate destination.
    // Keep only that choice for a retry, never the previous grant or results.
    property var retryTarget:null
    property bool inboxPlanned:false
    readonly property bool inboxStep: inboxPlanned && !searchOnly && output!=="note"
    readonly property string selectionPrompt: "把选中的图片按日期整理成"+
        (selectedOutput==="both"?"手记和核对清单":selectedOutput==="list"?"核对清单":"手记")+
        (selectedInbox?(selectedTarget?"，再单独核对"+selectedTarget.name:"，再把未完成项加入本机待办"):"")
    property string query: ""
    property string rootName: ""
    property string error: ""
    property var items: []
    property int skipped: 0
    property bool searchOnly: true
    property string title: ""
    property string body: ""
    property string noteId: ""
    property string output: "note"
    property bool resuming: false
    property string receiptId: ""
    property var linkedReceipt: null
    property string noteBody: ""
    property var labels: []
    readonly property var allReceipts: Receipts.ordered(desk.library,desk.wishes,desk.widgets)
    readonly property var history: allReceipts.slice(0,20)
    readonly property var recent: linkedReceipt ? Receipts.resolve(desk.library,desk.wishes,desk.widgets,linkedReceipt) :
        receiptId ? allReceipts.find(function(item){return item.taskId===receiptId}) || null : history[0] || null
    onRecentChanged: if(linkedReceipt && phase==="saved" && !recent)
        fail("关联的任务结果已变化，请从历史记录重新选择")
    readonly property bool canUndo: !!recent && !recent.modified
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
    readonly property bool live: !resuming && ["grant","searching","select","draft","saving"].indexOf(phase)>=0

    function reset(){
        expiry.stop()
        if(taskSession){
            taskSession.stop()
            taskSession.clearImages()
        }
        permit="";grant="";indexRevision="";directoryKey="";rootName=""
        searchTag="";references=[];items=[];reviewed=false;skipped=0
        task="";revision="";body="";query="";labels=[];noteBody="";resuming=false;inboxPlanned=false;checklistTarget=null
        retryTarget=null
    }
    function cancel(){
        phase="idle";reset()
        noteId="";receiptId="";linkedReceipt=null;output="note";error="";prompt="";title=""
        if(desk.panel!=="taskCenter"){selection=[];selectedInbox=false;selectedTarget=null}
    }
    function restartSearch(){
        var text=prompt, app=phase==="select" && !selection.length && inboxStep?checklistTarget:null
        cancel()
        if(app){prompt=text;retryTarget=app}
    }
    function editSearch(){
        if(!retryTarget)return
        error="已取消核对「"+retryTarget.name+"」。如需指定应用，请回本机助手重新选择。"
        retryTarget=null
    }
    function prepare(text,sources,wanted,wantsInbox,target){
        if(!planningAllowed || !foreground)return
        cancel()
        selection=Array.isArray(sources)?JSON.parse(JSON.stringify(sources)):[]
        selectedOutput=selection.length && (wanted==="list" || wanted==="both")?wanted:"note"
        selectedInbox=selectedOutput!=="note" && wantsInbox===true
        selectedTarget=selectedInbox?Target.copy(target):null
        if(selection.length && target!=null && !selectedTarget){
            selectedInbox=false
            selection=[]
            return fail("应用信息已失效。请重新选择图片和清单应用。")
        }
        prompt=selection.length?selectionPrompt:String(text || "")
    }
    function fail(message){
        var retry=foreground && !selection.length && !resuming && !noteId &&
            (phase==="idle" || phase==="error" || inboxStep && (phase!=="saving" || listStatus()==="missing"))?
            checklistTarget || retryTarget:null
        // The first write can already be durable. Never send a selected
        // photo batch through a new task to retry the second half.
        var link=phase==="saving" && foreground && task && receiptId===task && noteId &&
                 (output==="both" || resuming)?{taskId:task,id:noteId,listId:""}:null
        phase="error"
        if(link){
            var note=Receipts.resolve(desk.library,desk.wishes,desk.widgets,link)
            if(note && note.pendingList && !note.modified){
                var detail=error
                // Stop the old broker, discard selection and grants, and
                // show only this receipt. The user starts and confirms repair.
                if(selection.length)desk.taskOrigin=null
                if(resumeLinkedReceipt(link))error=detail
                return
            }
        }
        reset()
        retryTarget=retry
        error=message
    }
    Timer {
        id: expiry
        interval: 5*60*1000
        onTriggered: control.fail("本次访问已过期，请重新查找")
    }
    function scopeCurrent(){
        if(selection.length && (!desk.taskOrigin || !desk.taskSelectionValid))return false
        if(manualSelection)return !fileIndex.root ||
            (rootName!==fileIndex.root && !rootName.startsWith(fileIndex.root+"/"))
        return fileIndex.online && !!grant && fileIndex.grantId===grant &&
            fileIndex.revision===indexRevision && fileIndex.root===rootName
    }
    function current(){
        return planningAllowed && foreground && expiry.running && scopeCurrent() && !!directoryKey &&
            fileIndex.directoryKey(rootName)===directoryKey
    }
    function validSource(ref){
        if(!manualSelection)return taskSession.valid(ref)
        // Plan.draft strips transient grants. Only the original in-memory
        // selection may validate a draft, never a saved note or a pathname.
        return selection.some(function(source){
            return source.path===ref.path && source.version===ref.version &&
                source.root===ref.root && source.directoryKey===ref.directoryKey &&
                taskSession.manualValid(source)
        })
    }
    function submit(text,target){
        if(!planningAllowed || !foreground || busy)return
        var requested=selection.length?selectedTarget:target===undefined && text===prompt?retryTarget:target
        cancel()
        prompt=text
        var plan=selection.length ? {query:"仅所选 "+selection.length+" 张图片",output:selectedOutput,inbox:selectedInbox,
                                      title:selectedOutput==="list"?"所选图片 · 核对清单":"所选图片 · 整理手记",searchOnly:false}
                                  : Plan.plan(text)
        if(plan.error)return fail(plan.error)
        // Do not smuggle an application name through the search parser. A
        // live choice travels separately, only with the matching list plan.
        if(requested!=null){
            if(!Target.valid(requested) || plan.output!=="list" || plan.searchOnly!==false ||
               (!selection.length && plan.inbox===true))
                return fail("清单应用或整理方案已变化，请重新选择。")
            checklistTarget=Target.copy(requested)
            if(!desk.inboxEnabled)return fail("清单应用暂不可用，请稍后重试。")
        }
        if(!available)return fail("任务服务尚未安装")
        if(plan.inbox===true && !desk.inboxEnabled)
            return fail("本机待办暂不可用。可以去掉待办这一步，只整理图片。")
        if(!manualSelection && !fileIndex.online)return fail("索引尚未就绪，本次未查找。请稍后重试。")
        if(!manualSelection && (!fileIndex.root || !fileIndex.grantId))
            return fail("请先在文件中设置搜索索引")
        query=plan.query;searchOnly=plan.searchOnly;output=plan.output || "note"
        inboxPlanned=plan.inbox===true || !!checklistTarget
        title=desk.library.availableName("notebook",plan.title.slice(0,64),"")
        rootName=manualSelection?selection[0].root:fileIndex.root
        if(!manualSelection){
            grant=fileIndex.grantId
            indexRevision=fileIndex.revision
        }
        directoryKey=fileIndex.directoryKey(rootName)
        if(!directoryKey)return fail("无法读取目录，请重新选图或检查索引范围")
        if(selection.length && (!scopeCurrent() || text!==selectionPrompt || selection.length>150 ||
           selection.some(function(ref){
               if(ref.root!==rootName || ref.directoryKey!==directoryKey ||
                  (ref.manual===true)!==manualSelection)return true
               return manualSelection ? !taskSession.manualValid(ref) :
                   ref.grant!==grant || ref.indexRevision!==indexRevision || !taskSession.valid(ref)
           })))
            return fail("文件选区已变化，请关闭任务并从文件窗口重新选择")
        phase="grant"
    }
    function authorize(){
        if(!planningAllowed || phase!=="grant")return
        if(checklistTarget && !desk.inboxEnabled)return fail("清单应用暂不可用，请稍后重试。")
        expiry.restart()
        if(!current())return fail(manualSelection?"选区或目录已更改，请重新选图":"索引目录或设置已更改，请重新查找")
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
    function chooseOutput(value){
        if(searchOnly || resuming || ["draft","select"].indexOf(phase)<0 ||
           ["note","list","both"].indexOf(value)<0)return
        output=value
        if(phase==="draft")formatPreview()
    }
    function formatPreview(){
        var checklist=labels.map(function(label){return "□  "+label}).join("\n")
        body=output==="note"?noteBody:output==="list"?checklist:
            noteBody+"\n\n许愿画室 · 核对清单\n"+checklist
    }
    function preview(){
        if(phase!=="select" || searchOnly || !reviewed)return
        var proposal=Plan.draft(items)
        if(!proposal.refs.length)return
        if(!current() || !proposal.refs.every(validSource))
            return fail("所选原图或目录已更改，请重新查找")
        noteBody=proposal.body;references=proposal.refs
        labels=Plan.labels(references)
        formatPreview()
        error="";phase="draft"
    }
    function back(){
        if(phase==="draft" && !resuming){
            body="";noteBody="";references=[];labels=[];error="";phase="select"
        }
    }
    function selectReceipt(id){
        if(!foreground || busy || !allReceipts.some(function(row){return row.taskId===id}))return
        if(phase==="saved")phase="idle"
        receiptId=id;linkedReceipt=null;error="";retryTarget=null
    }
    function resumeLinkedReceipt(link){
        if(!foreground || busy)return false
        cancel()
        selection=[];selectedInbox=false;selectedTarget=null
        // An invalid link keeps the selection empty until an explicit new
        // choice. Never substitute the most recent task for a missing target.
        linkedReceipt=Receipts.validLink(link)?{taskId:link.taskId,id:link.id,listId:link.listId}:({})
        var entry=recent
        if(!entry){
            fail("关联的任务结果已变化，请从历史记录重新选择")
            return false
        }
        receiptId=entry.taskId;output=entry.output;phase="saved"
        return true
    }
    function resumeReceipt(id){
        // Resume at the receipt. A persisted intent never restores an index
        // grant or starts the Inbox provider, even on a partially saved pair.
        if(!foreground || busy || !id)return
        var entry=allReceipts.find(function(row){return row.taskId===id})
        if(!entry)return fail("上次任务已变化，请从历史记录重新选择")
        cancel()
        selection=[];selectedInbox=false;selectedTarget=null
        receiptId=id;output=entry.output;phase="saved"
    }
    function reviewInbox(){
        var item=recent
        if(!foreground || phase!=="saved" || !item || !item.listId ||
           item.inboxRequested!==true || !desk.inboxEnabled)return
        var store=desk.wishes, list=store.taskList(item.taskId)
        if(!list || list.id!==item.listId || list.status!=="created" ||
           store.taskEditors.some(function(e){return e.id===item.listId && !!e.editor}))
            return fail("原清单已变化或正在编辑，请先打开清单核对")
        // Showing the exact A2UI document closes this sheet and revokes the
        // search grant. A new foreground session checks live Inbox state.
        var id=list.id, previousSpace=desk.spaceIndex, record=store.records[id]
        if(!record || !Target.equal(record.taskChecklistTarget,item.checklistTarget))
            return fail("清单应用已变化，请重新核对。")
        var target=Target.copy(item.checklistTarget)
        var existing=desk.lookup(id)
        if(existing && (existing.closing || existing.space!==previousSpace)){
            desk.toast(target?"请回到清单所在的桌面后再核对应用。":"请在清单所在的桌面打开本机待办，重新核对未完成项")
            return
        }
        var window=desk.showApp(id)
        if(!window || window!==desk.active || window.closing || !window.visible || window.minimized ||
           previousSpace!==desk.spaceIndex || store.records[id]!==record || !desk.inboxEnabled ||
           desk.panel || !control.Window.window || !control.Window.window.active){
            desk.toast(target?"请重新打开任务回执，核对所选应用。":"请在当前清单中打开本机待办，重新核对未完成项")
            return
        }
        desk.openInbox(id,target)
    }
    function openList(){
        var item=recent
        if(!foreground || !item || !item.listId || busy)return
        var list=desk.wishes.taskList(item.taskId)
        if(list && list.id===item.listId && list.status!=="undone")desk.showApp(list.id)
    }
    function continueList(){
        var entry=recent
        if(!planningAllowed || !foreground || !entry || busy || !entry.pendingList || entry.modified)return
        var note=desk.library.get(entry.id)
        if(!note || !note.taskWantsList || !desk.library.taskUndoable(note.id) ||
           !Array.isArray(note.sources) || !note.sources.length || desk.wishes.taskList(entry.taskId))return
        // Only the saved names and dates are needed. Never revive a file grant.
        reset()
        resuming=true;task=entry.taskId;noteId=entry.id;receiptId=task
        inboxPlanned=entry.inboxRequested===true
        checklistTarget=Target.copy(entry.checklistTarget)
        revision=taskSession.newId();output="list";title=note.name.slice(0,72)
        searchOnly=false;reviewed=true;error="";labels=Plan.labels(note.sources)
        formatPreview();expiry.restart();phase="draft"
    }
    function validProposal(){
        if(!planningAllowed || !foreground || !reviewed || searchOnly || !expiry.running || !labels.length)return false
        if(resuming){
            var n=desk.library.get(noteId)
            return output==="list" && (!linkedReceipt || (recent && recent.taskId===task && recent.id===noteId &&
                       recent.pendingList && !recent.modified)) &&
                status()==="created" && n.taskWantsList && listStatus()==="missing" &&
                Target.equal(n.taskChecklistTarget,checklistTarget) &&
                JSON.stringify(Plan.labels(n.sources))===JSON.stringify(labels)
        }
        return current() && references.length===labels.length &&
               references.every(validSource)
    }
    function save(name){
        if(!planningAllowed || phase!=="draft" || !reviewed || searchOnly)return
        if(!desk.library.savedPayload || !desk.wishes.savedPayload)
            return fail("本地资料无法读取，已停止写入，请先检查手记和清单资料库")
        if(!validProposal())return fail(resuming?"原手记已更改，请核对手记":"所选原图或目录已更改，请重新查找")
        var clean=String(name).trim()
        error=output==="list"?"":desk.library.checkName("notebook",clean,"")
        if(output!=="note" && !desk.wishes.listText(clean,72))error="请提供 1 至 72 字的单行标题"
        if(error)return
        title=clean;receiptId=task
        phase="saving";permit=output==="list"?"lists.create":"notes.create_draft"
        taskSession.request(resuming?"status":output==="both"?"create_both":output==="list"?"create_list":"create",task,revision)
    }
    function undo(){
        if(!foreground || !canUndo || ["idle","saved","error"].indexOf(phase)<0)return
        var entry=recent
        reset()
        error=""
        task=entry.taskId;receiptId=task;noteId=entry.id;revision=taskSession.newId()
        output=entry.output
        phase="undoing";permit=entry.listId?"lists.undo":"notes.undo"
        taskSession.request(output==="list"?"list_status":"status",task,revision)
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
    function listStatus(){
        var list=desk.wishes.taskList(task)
        return list?list.status:"missing"
    }
    function complete(expected){
        return !permit && ((output==="list" && !resuming) || status()===expected) &&
               (output==="note" || listStatus()===expected)
    }
    function dispatch(name,op){
        if(!foreground)return taskSession.answer("cancelled",0)
        if(phase==="saving" || phase==="undoing"){
            if(name==="notes.get_status")return taskSession.answer(status(),0)
            if(name==="lists.get_status")return taskSession.answer(listStatus(),0)
        }
        if(phase==="undoing" && permit===name){
            if(name==="lists.undo" && op===(output==="both"?"undo_both":"undo_list")){
                permit=""
                if((output==="both" && status()!=="created") || listStatus()!=="created")
                    return taskSession.answer("changed",0)
                var archived=desk.wishes.undoTaskList(task)
                if(!archived)error=desk.wishes.taskListError
                if(archived && output==="both")permit="notes.undo"
                return taskSession.answer(archived?"undone":"changed",0)
            }
            if(name==="notes.undo" && op===(output==="both"?"undo_both":"undo")){
                permit=""
                var done=status()==="created" && (output!=="both" || listStatus()==="undone") &&
                         desk.library.undoTaskNote(noteId)
                return taskSession.answer(done?"undone":"changed",0)
            }
        }
        if(phase==="saving" && permit===name && name==="lists.create" &&
            op===(resuming?"resume_list":output==="both"?"create_both":"create_list")){
            permit=""
            if(!validProposal() || (output==="both" && status()!=="created") || listStatus()!=="missing")
                return taskSession.answer("stale",0)
            var listId=desk.wishes.createTaskList(task,title,labels,inboxStep,inboxStep?checklistTarget:null)
            if(!listId)error=desk.wishes.taskListError
            else if(resuming && linkedReceipt)
                linkedReceipt={taskId:task,id:noteId,listId:listId}
            return taskSession.answer(listId?"created":"failed",0)
        }
        if(!current())return taskSession.answer("stale",0)
        if(name==="index.search" && op==="search" && phase==="searching" && !searchTag && !items.length){
            // A fixed selection is a separate input type. Never widen it
            // into a whole-directory query, even if the index is rebuilding.
            if(selection.length){
                var chosen=[]
                for(var i=0;i<selection.length;i++){
                    var ref=Object.assign({},selection[i])
                    ref.preview=manualSelection?taskSession.manualThumbnail(ref):taskSession.thumbnail(ref)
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
        if(name==="notes.create_draft" && op===(output==="both"?"create_both":"create") &&
           phase==="saving" && output!=="list" && permit===name){
            permit=""
            if(!validProposal())return taskSession.answer("stale",0)
            noteId=desk.library.createTaskNote(title,noteBody,references,task,output==="both",inboxStep,
                                               inboxStep?checklistTarget:null)
            if(noteId && output==="both")permit="lists.create"
            if(!noteId)error=desk.library.error
            return taskSession.answer(noteId?"created":"failed",0)
        }
        taskSession.answer("denied",0)
    }
    function partial(){
        if(output==="both" && status()==="created"){
            if(phase==="saving" && listStatus()==="missing")
                return "手记已保存，清单未创建。可从回执重新预览清单"
            if(phase==="undoing" && listStatus()==="undone")
                return "清单已归档，手记仍保留。可从回执单独撤销手记"
        }
        return ""
    }
    function finish(op,state,count){
        if(op==="search" && phase==="searching" && state==="ok" && reviewed && count===items.length && current()){
            phase="select"
            return
        }
        if(op==="status" && phase==="saving" && resuming && state==="created" && validProposal()){
            taskSession.request("resume_list",task,revision)
            return
        }
        if(phase==="undoing" && state==="created" && foreground){
            if(op==="list_status" && output==="list" && permit==="lists.undo" && listStatus()==="created"){
                taskSession.request("undo_list",task,revision)
                return
            }
            if(op==="status" && output!=="list" && status()==="created" && permit){
                taskSession.request(output==="both"?"undo_both":"undo",task,revision)
                return
            }
        }
        if(phase==="saving" && state==="created" && complete("created")){
            phase="saved";reset()
            return
        }
        if(phase==="undoing" && state==="undone" && complete("undone")){
            phase="undone";reset()
            return
        }
        if(state==="unknown")return interrupted()
        fail(partial() || error || (state==="empty"?(fileIndex.busy?"索引仍在更新，暂时没有匹配的图片":
             "未找到匹配图片。请换用关键词，或在索引设置中开启图片文字"):
             state==="stale"?"所选原图或目录已更改，请重新查找":
             state==="changed"?"任务结果已更改，已保留你的编辑":"任务未完成，请核对结果"))
    }
    function interrupted(){
        // Reconcile the original IDs only. Never reissue a write after EOF.
        if((phase==="saving" && complete("created")) || (phase==="undoing" && complete("undone"))){
            phase=phase==="saving"?"saved":"undone"
            reset()
            return
        }
        if(phase!=="idle")fail(partial() || "任务服务已断开。请核对最近的结果，未自动重试")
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
            if(control.live && !control.scopeCurrent())
                control.fail(control.manualSelection?"选区或目录授权已变化，请重新选图":
                    fileIndex.online?"索引设置已更改，本次访问已结束":"索引连接中断，本次访问已结束")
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
                var match=Plan.reviewMatch(hit.reason)
                ref.hint=match.hint
                ref.checked=match.checked
                rows.push(ref)
            }
            control.items=rows.sort(Plan.byDate)
            if(!rows.length && control.skipped)control.error="匹配的图片为空或超过 32 MiB，请换用较小的图片"
            taskSession.answer(rows.length?"ok":"empty",rows.length)
        }
    }
    onForegroundChanged: if(!foreground && (phase!=="idle" || selection.length || retryTarget))cancel()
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
