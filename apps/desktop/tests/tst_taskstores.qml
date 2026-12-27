// QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software qmltestrunner -input tests/tst_taskstores.qml
// Use both production stores with a private, in-memory settings bridge.
import QtQuick 2.15
import QtTest 1.2
import "../qml"
import "../qml/TaskReceipts.js" as Receipts
import "../qml/ChecklistTarget.js" as Targets

Item {
    id: desk
    width: 200; height: 100
    property bool ready: false
    property var library
    property var wishes
    function lookup(id){return null}
    function toast(message){}
    function setTitle(id,title){}
    property QtObject widgets: QtObject {
        property var shown: []
        function isPinned(id){return shown.indexOf(id)>=0}
    }
    property QtObject bridge: QtObject {
        property var blobs: ({})
        property int attempts: 0
        property bool writable: true
        function read(key,fallback){
            // An absent key and a stored empty string are different conditions.
            return Object.prototype.hasOwnProperty.call(blobs,key) ? blobs[key] : fallback
        }
        function write(key,value){
            attempts++
            if(!writable)return false
            blobs[key]=value
            return true
        }
    }
    Component {id:noteStore;Library {}}
    Component {id:listStore;WishStore {}}
    Component {id:receiptController;TaskController {}}
    property string panel: "taskCenter"
    property bool taskCenterEnabled: true
    property int spaceIndex: 0
    function dismiss(){panel=""}
    property QtObject systemServices: QtObject {signal taskSessionInvalidated()}
    property QtObject fileIndex: QtObject {
        signal changed()
        signal results(string tag,var entries,string err)
    }
    property QtObject taskSession: QtObject {
        property bool available: true
        property int calls: 0
        property string operation: ""
        property string reply: ""
        signal action(string name,string op)
        signal finished(string op,string status,int count)
        signal lost()
        function stop(){}
        function clearImages(){}
        function newId(){return "6713d731-7020-47e9-928f-1bb178e2bfae"}
        function request(op,task,revision){calls++;operation=op}
        function answer(status,count){reply=status}
    }

    TestCase {
        name: "TaskStores"
        when: windowShown
        readonly property string notesKey: "tandem.files.v1"
        readonly property string listsKey: "tandem.native.wishes.v1"
        readonly property string task: "task-123"
        readonly property var refs: [{name:"票据.png",date:"2026-09-01",path:"/fixture/票据.png"}]

        function closeStores(){
            if(library)library.destroy()
            if(wishes)wishes.destroy()
            wait(1)
            library=null
            wishes=null
        }
        function loadStores(){
            library=noteStore.createObject(desk)
            wishes=listStore.createObject(desk)
            verify(!!library && !!wishes)
            wait(1)
        }
        function reload(){
            closeStores()
            loadStores()
        }
        function init(){
            panel="taskCenter"
            taskSession.calls=0
            bridge.blobs=({})
            bridge.attempts=0
            bridge.writable=true
            widgets.shown=[]
            loadStores()
        }
        function cleanup(){closeStores()}
        function note(id){
            return library.createTaskNote("出差 "+id,"待整理的票据",refs,id,true)
        }
        function list(id){
            return wishes.createTaskList(id,"核对 "+id,["票据","车次"])
        }
        function requestNote(id,requested,target){
            return library.createTaskNote("出差 "+id,"待整理的票据",refs,id,true,requested,target)
        }
        function requestList(id,requested,target){
            return wishes.createTaskList(id,"核对 "+id,["票据","车次"],requested,target)
        }
        function markdown(){
            return {id:"org.tandem.Markdown",name:"Markdown 清单",binding:Array(65).join("a")}
        }
        function provider(){
            return {id:"org.example.Planner2",name:"旅行 🗓",binding:Array(65).join("b")}
        }
        function receipt(id){
            return Receipts.collect(library,wishes,widgets).find(function(row){return row.taskId===id})
        }
        function absent(doc,key){
            verify(!Object.prototype.hasOwnProperty.call(doc,key),"Unexpected field "+key)
        }
        function createPair(id){
            var noteId=note(id),listId=list(id)
            verify(!!noteId,library.error)
            verify(!!listId,wishes.taskListError)
            return {note:noteId,list:listId}
        }
        function uuid(i){
            return "acbd1234-5901-4136-84a2-"+("000000000000"+i).slice(-12)
        }
        function resolve(link){
            return Receipts.resolve(library,wishes,widgets,link)
        }
        function test_history_search_identity(){
            var id=uuid(1),source=wishes.createTaskList(id,"报销 2026 Q4",["专属清单正文"],true,provider())
            verify(!!source)
            wait(6)
            for(var n=2;n<=22;n++)verify(!!wishes.createTaskList(uuid(n),"日常 "+n,["报销 2026 Q4"]))
            reload()
            var ctl=createTemporaryObject(receiptController,desk),writes=bridge.attempts
            compare(ctl.history.length,20)
            compare(ctl.allReceipts.length,22)
            verify(!receipt(id))
            var current=ctl.recent.taskId,rows=Receipts.matching(ctl.allReceipts,"  q4   报销 ")
            compare(rows.length,1)
            compare(rows[0].listId,source)
            var label=Receipts.dateLabel(rows[0])
            verify(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/.test(label))
            compare(Receipts.matching(ctl.allReceipts,label+" Q4").length,1)
            compare(Receipts.matching(ctl.allReceipts,"专属清单正文").length,0)
            compare(Receipts.matching(ctl.allReceipts,"旅行").length,0)
            compare(Receipts.matching(ctl.allReceipts,"  ").length,22)
            ctl.resumeReceipt(rows[0].taskId)
            compare(ctl.recent.taskId,id)
            compare(ctl.recent.listId,source)
            compare(ctl.history[0].taskId,current)
            compare(bridge.attempts,writes)
            compare(taskSession.calls,0)
            verify(wishes.renameTaskList(source,"本机已接管"))
            compare(Receipts.matching(ctl.allReceipts,"Q4").length,0)
            compare(ctl.recent.name,"本机已接管")
            verify(!ctl.canUndo)
            ctl.cancel()
            compare(ctl.recent.taskId,current)
            ctl.selectReceipt(id)
            compare(ctl.recent.listId,source)
            ctl.undo()
            compare(taskSession.calls,0)
        }
        function test_linked_receipt_shape_and_identity(){
            var id=uuid(1), ids=createPair(id)
            var link={taskId:id,id:ids.note,listId:ids.list}
            verify(Receipts.validLink(link))
            compare(resolve(link),receipt(id))
            for(var bad of [null,[],{}, {taskId:id,id:ids.note},
                Object.assign({},link,{inboxRequested:true}),Object.assign({},link,{id:null}),
                Object.assign({},link,{taskId:id.toUpperCase()}),Object.assign({},link,{taskId:"task-1"}),
                Object.assign({},link,{id:"notebook"}),Object.assign({},link,{listId:"generated:other"}),
                {taskId:id,id:"",listId:""}]){
                verify(!Receipts.validLink(bad))
                compare(resolve(bad),null)
            }
            var other=createPair(uuid(2))
            for(var mismatch of [{id:""},{listId:""},{taskId:uuid(2)},{id:other.note},{listId:other.list}]){
                compare(resolve(Object.assign({},link,mismatch)),null)
            }
            var rows=library.entries, docs=wishes.records
            library.entries=rows.concat([Object.assign({},library.get(ids.note),{id:"duplicate",trashed:true})])
            compare(resolve(link),null)
            library.entries=rows
            wishes.records=Object.assign({},docs,{duplicate:Object.assign({},docs[ids.list],{id:"duplicate",taskStatus:"undone"})})
            compare(resolve(link),null)
            wishes.records=docs
            verify(!!resolve(link))
            verify(library.undoTaskNote(ids.note))
            compare(resolve(link),null)
            verify(library.restore(ids.note))
            compare(resolve(link),null)
        }
        function test_linked_receipt_partial_and_manual_changes(){
            var id=uuid(3), link={taskId:id,id:requestNote(id,true,provider()),listId:""}
            compare(resolve(link),receipt(id))
            verify(resolve(link).pendingList)
            var listId=requestList(id,true,provider())
            verify(!!listId)
            compare(resolve(link),null)
            link.listId=listId
            compare(resolve(link),receipt(id))
            verify(!!resolve(link).checklistTarget)
            verify(library.saveNote(link.id,"接管后的手记"))
            verify(wishes.renameTaskList(listId,"接管后的清单"))
            reload()
            compare(resolve(link),receipt(id))
            verify(resolve(link).modified)
            verify(!resolve(link).inboxRequested)
            verify(library.remove(link.id))
            compare(resolve(link),null)
        }
        function test_linked_receipt_outside_recent_history(){
            var id=uuid(4), link={taskId:id,id:"",listId:wishes.createTaskList(id,"同名",["原项"],true,provider())}
            verify(!!link.listId)
            wait(5)
            for(var i=5;i<25;i++)verify(!!wishes.createTaskList(uuid(i),"同名",["其他"]))
            reload()
            var ctl=createTemporaryObject(receiptController,desk), writes=bridge.attempts
            compare(ctl.history.length,20)
            verify(!receipt(id))
            var latest=ctl.recent.taskId
            ctl.grant="expired";ctl.permit="lists.undo";ctl.selection=[{}]
            verify(ctl.resumeLinkedReceipt(link))
            compare(ctl.recent,resolve(link))
            compare(ctl.phase,"saved")
            compare(ctl.output,"list")
            compare(ctl.history.length,20)
            compare(ctl.history[0].taskId,latest)
            compare(ctl.grant,"")
            compare(ctl.permit,"")
            compare(ctl.selection.length,0)
            link.taskId=latest
            compare(ctl.recent.taskId,id)
            compare(bridge.attempts,writes)
            verify(wishes.renameTaskList(link.listId,"手动接管"))
            compare(ctl.recent.name,"手动接管")
            verify(!ctl.canUndo)
            ctl.undo()
            compare(taskSession.calls,0)
            verify(!ctl.resumeLinkedReceipt(link))
            compare(ctl.phase,"error")
            compare(ctl.recent,null)
            verify(!ctl.resumeLinkedReceipt(null))
            compare(ctl.recent,null)
            ctl.resumeReceipt(latest)
            compare(ctl.recent.taskId,latest)
            compare(ctl.phase,"saved")
            compare(taskSession.calls,0)
        }
        function test_planning_off_keeps_receipts_and_manual_undo(){
            var id=uuid(29), link={taskId:id,id:note(id),listId:""}
            var other=createPair(uuid(30))
            var ctl=createTemporaryObject(receiptController,desk,{planningAllowed:false})
            var writes=bridge.attempts
            compare(ctl.history.length,2)
            verify(ctl.resumeLinkedReceipt(link))
            verify(ctl.recent.pendingList)
            ctl.continueList()
            ctl.submit("查找上周图片")
            ctl.save("不应创建清单")
            compare(ctl.phase,"saved")
            compare(ctl.recent.id,link.id)
            compare(bridge.attempts,writes)
            compare(taskSession.calls,0)
            verify(ctl.canUndo)
            ctl.undo()
            compare(taskSession.operation,"status")
            ctl.finish("status","created",0)
            compare(taskSession.operation,"undo")
            ctl.dispatch("notes.undo","undo")
            compare(taskSession.reply,"undone")
            ctl.finish("undo","undone",0)
            compare(ctl.phase,"undone")
            verify(library.get(link.id).trashed)
            verify(!library.get(other.note).trashed)
            compare(ctl.history.length,1)
        }
        function test_linked_partial_only_advances_on_explicit_save(){
            var id=uuid(28), link={taskId:id,id:note(id),listId:""}
            var ctl=createTemporaryObject(receiptController,desk), writes=bridge.attempts
            verify(ctl.resumeLinkedReceipt(link))
            verify(ctl.recent.pendingList)
            ctl.continueList()
            compare(ctl.phase,"draft")
            compare(ctl.permit,"")
            compare(taskSession.calls,0)
            compare(bridge.attempts,writes)
            // Simulate approval and dispatch from the broker. Only the open
            // view should follow the newly completed pair, never the old link.
            ctl.save("新清单")
            compare(taskSession.operation,"status")
            ctl.finish("status","created",0)
            compare(taskSession.operation,"resume_list")
            ctl.dispatch("lists.create","resume_list")
            compare(taskSession.reply,"created")
            ctl.finish("resume_list","created",0)
            compare(ctl.phase,"saved")
            compare(ctl.recent,receipt(id))
            compare(ctl.recent.output,"both")
            compare(link.listId,"")
            compare(resolve(link),null)
        }
        function test_linked_receipt_disappears_while_open(){
            var id=uuid(26), pair=createPair(id)
            var link={taskId:id,id:pair.note,listId:pair.list}
            verify(!!list(uuid(27)))
            var ctl=createTemporaryObject(receiptController,desk)
            panel=""
            verify(!ctl.resumeLinkedReceipt(link))
            panel="taskCenter"
            verify(ctl.resumeLinkedReceipt(link))
            compare(ctl.output,"both")
            verify(wishes.undoTaskList(id))
            compare(resolve(link),null)
            compare(ctl.recent,null)
            compare(ctl.phase,"error")
            verify(!ctl.canUndo)
            ctl.selectReceipt(uuid(27))
            compare(ctl.recent.taskId,uuid(27))
            compare(taskSession.calls,0)
        }
        function test_fresh_store_and_round_trip(){
            verify(library.folderOK("notebook"))
            compare(wishes.documents.length,0)
            var ids=createPair(task), writes=bridge.attempts
            var notes=JSON.parse(bridge.blobs[notesKey])
            verify(notes.some(function(n){return n.id==="notebook"}))
            verify(notes.some(function(n){return n.id===ids.note && n.taskReceipt===n.id && n.taskWantsList}))
            compare(JSON.parse(bridge.blobs[listsKey])[ids.list].taskId,task)
            reload()
            compare(library.get(ids.note).text,"待整理的票据")
            compare(library.get(ids.note).sources[0].name,refs[0].name)
            compare(wishes.progress(ids.list).total,2)
            compare(note(task),ids.note)
            compare(list(task),ids.list)
            compare(bridge.attempts,writes)
            verify(wishes.undoTaskList(task))
            verify(library.undoTaskNote(ids.note))
            reload()
            verify(library.get(ids.note).trashed && library.get(ids.note).taskUndone)
            compare(wishes.taskList(task).status,"undone")
            compare(note(task),"")
            compare(list(task),"")
            createPair("after-undo")
        }
        function test_manual_takeover_survives_reload(){
            var ids=createPair(task)
            verify(library.saveNote(ids.note,"手动修改"))
            wishes.setValue(ids.list,"/task_0",true)
            reload()
            compare(library.get(ids.note).text,"手动修改")
            verify(!library.taskUndoable(ids.note))
            compare(wishes.taskList(task).status,"changed")
            verify(!wishes.undoTaskList(task))
            verify(!library.undoTaskNote(ids.note))
            createPair("after-edit")
            reload()
            compare(library.get(ids.note).text,"手动修改")
            compare(wishes.progress(ids.list).done,1)
        }
        function test_legacy_and_declined_reminders_are_absent(){
            var ids=createPair(task)
            var second=requestList("declined",false)
            verify(!!second)
            reload()
            var writes=bridge.attempts
            compare(note(task),ids.note)
            compare(list(task),ids.list)
            compare(requestNote(task,false),ids.note)
            compare(requestList(task,false),ids.list)
            compare(list("declined"),second)
            compare(requestNote(task,true),"")
            compare(requestList(task,true),"")
            absent(library.get(ids.note),"taskInboxRequested")
            absent(wishes.records[ids.list],"taskInboxRequested")
            absent(wishes.records[second],"taskInboxRequested")
            absent(receipt(task),"inboxRequested")
            absent(receipt("declined"),"inboxRequested")
            compare(bridge.attempts,writes)
        }
        function test_opted_in_standalone_list_is_only_a_reminder(){
            var id=requestList(task,true)
            verify(!!id)
            var stored=JSON.parse(bridge.blobs[listsKey])[id],writes=bridge.attempts
            verify(stored.taskInboxRequested===true)
            absent(stored.data,"taskInboxRequested")
            verify(JSON.stringify(stored.components).indexOf("taskInboxRequested")<0)
            reload()
            var entry=receipt(task)
            compare(entry.output,"list")
            compare(entry.listId,id)
            verify(entry.inboxRequested===true)
            compare(Object.keys(entry).sort().join(","),
                    "created,id,inboxRequested,listId,modified,name,output,pendingList,taskId")
            compare(requestList(task,true),id)
            compare(requestList(task,false),"")
            compare(list(task),"")
            compare(bridge.attempts,writes)
            // A failed edit must not publish an in-memory change of intent.
            bridge.writable=false
            wishes.setValue(id,"/task_0",true)
            verify(receipt(task).inboxRequested===true)
            bridge.writable=true
            widgets.shown=[id]
            absent(receipt(task),"inboxRequested")
            widgets.shown=[]
            reload()
            absent(receipt(task),"inboxRequested")
            absent(wishes.records[id],"taskInboxRequested")
        }
        function test_continuation_prefers_last_completed_pair_after_restart(){
            verify(!!requestNote("old",true))
            wait(5)
            verify(!!list("between"))
            compare(Receipts.collect(library,wishes,widgets)[0].taskId,"between")
            wait(5)
            verify(!!requestList("old",true))
            reload()
            var latest=Receipts.collect(library,wishes,widgets)[0]
            compare(latest.taskId,"old")
            compare(latest.output,"both")
            compare(latest.inboxRequested,true)
        }
        function test_opted_in_partial_save_resumes_after_restart(){
            var key=requestNote(task,true)
            verify(!!key)
            bridge.writable=false
            compare(requestList(task,true),"")
            verify(!wishes.taskList(task))
            bridge.writable=true
            reload()
            var writes=bridge.attempts,entry=receipt(task)
            compare(entry.output,"note")
            verify(entry.pendingList && !entry.modified && entry.inboxRequested===true)
            verify(library.get(key).taskInboxRequested===true)
            compare(requestNote(task,true),key)
            compare(requestNote(task,false),"")
            compare(note(task),"")
            compare(bridge.attempts,writes)
            var id=requestList(task,entry.inboxRequested===true)
            verify(!!id)
            reload()
            entry=receipt(task)
            compare(entry.output,"both")
            compare(entry.id,key)
            compare(entry.listId,id)
            verify(!entry.pendingList && entry.inboxRequested===true)
            // The checklist now owns the choice independently of the note.
            verify(library.saveNote(key,"接管手记"))
            reload()
            absent(library.get(key),"taskInboxRequested")
            verify(receipt(task).inboxRequested===true)
            wishes.setValue(id,"/task_0",true)
            wishes.setValue(id,"/task_0",false)
            reload()
            verify(receipt(task).modified)
            absent(receipt(task),"inboxRequested")
            absent(wishes.records[id],"taskInboxRequested")
        }
        function test_list_choice_and_undo_supersede_partial_note_data(){
            return [{tag:"accept",requested:true},{tag:"decline",requested:false}]
        }
        function test_list_choice_and_undo_supersede_partial_note(row){
            var key=requestNote(task,true)
            verify(!!key)
            reload()
            verify(receipt(task).pendingList && receipt(task).inboxRequested===true)
            var id=requestList(task,row.requested)
            verify(!!id)
            reload()
            compare(receipt(task).inboxRequested===true,row.requested)
            verify(wishes.undoTaskList(task))
            reload()
            verify(!receipt(task).pendingList)
            absent(receipt(task),"inboxRequested")
            absent(wishes.records[id],"taskInboxRequested")
            verify(wishes.restoreTaskList(id))
            reload()
            absent(receipt(task),"inboxRequested")
        }
        function test_partial_note_takeover_or_copy_cannot_reuse_request(){
            var key=requestNote(task,true)
            verify(!!key)
            verify(library.copy(key,"copy"))
            var copy=library.paste("home")
            verify(!!copy)
            absent(library.get(copy),"taskInboxRequested")
            absent(library.get(copy),"taskId")
            verify(receipt(task).inboxRequested===true)
            verify(library.saveNote(key,"接管"))
            verify(library.saveNote(key,"待整理的票据"))
            reload()
            verify(receipt(task).modified)
            absent(receipt(task),"inboxRequested")
            absent(library.get(key),"taskInboxRequested")
            var other=requestNote("undone",true)
            verify(!!other && library.undoTaskNote(other))
            reload()
            verify(!receipt("undone"))
            absent(library.get(other),"taskInboxRequested")
        }
        function test_invalid_reminder_parameters_do_not_write(){
            var writes=bridge.attempts
            compare(library.createTaskNote("手记","内容",refs,task,false,true),"")
            for(var bad of ["true",1,null,{}]){
                compare(requestNote(task,bad),"")
                compare(requestList(task,bad),"")
            }
            compare(bridge.attempts,writes)
            verify(!receipt(task))
        }
        function test_named_reminder_is_detached_and_survives_partial_save(){
            var target=provider(),key=requestNote(task,true,target)
            verify(!!key,library.error)
            target.name="换名"
            verify(Targets.equal(library.get(key).taskChecklistTarget,provider()))
            bridge.writable=false
            compare(requestList(task,true,provider()),"")
            bridge.writable=true
            reload()
            var entry=receipt(task),writes=bridge.attempts
            verify(entry.pendingList && entry.inboxRequested===true)
            verify(Targets.equal(entry.checklistTarget,provider()))
            entry.checklistTarget.binding=markdown().binding
            verify(Targets.equal(receipt(task).checklistTarget,provider()))
            compare(requestNote(task,true,provider()),key)
            compare(requestNote(task,true,entry.checklistTarget),"")
            compare(requestNote(task,true,null),"")
            compare(bridge.attempts,writes)
            var selected=receipt(task).checklistTarget,id=requestList(task,true,selected)
            verify(!!id,wishes.taskListError)
            selected.id="org.other.App"
            verify(Targets.equal(wishes.records[id].taskChecklistTarget,provider()))
            reload()
            writes=bridge.attempts
            entry=receipt(task)
            verify(!entry.pendingList && entry.inboxRequested===true)
            compare(entry.output,"both")
            verify(Targets.equal(entry.checklistTarget,provider()))
            compare(requestList(task,true,provider()),id)
            compare(requestList(task,true),"")
            compare(requestList(task,true,markdown()),"")
            compare(requestList(task,true,target),"")
            compare(bridge.attempts,writes)
            verify(library.copy(key,"copy"))
            var duplicate=library.paste("home")
            verify(!!duplicate)
            absent(library.get(duplicate),"taskChecklistTarget")
            verify(library.saveNote(key,"手动接管手记"))
            reload()
            absent(library.get(key),"taskChecklistTarget")
            verify(Targets.equal(receipt(task).checklistTarget,provider()))
            verify(wishes.undoTaskList(task))
            reload()
            absent(wishes.records[id],"taskChecklistTarget")
            absent(receipt(task),"checklistTarget")
            absent(receipt(task),"inboxRequested")
        }
        function test_named_reminders_require_matching_destinations(){
            var update=Object.assign(provider(),{binding:markdown().binding})
            var pairs=[[provider(),update],[markdown(),provider()],[null,provider()],[markdown(),null]]
            pairs.forEach(function(pair,n){
                var id="conflict-"+n
                verify(!!requestNote(id,true,pair[0]))
                verify(!!requestList(id,true,pair[1]))
            })
            var key=requestNote(task,true,markdown())
            verify(!!key && Targets.equal(receipt(task).checklistTarget,markdown()))
            verify(library.undoTaskNote(key))
            reload()
            absent(library.get(key),"taskChecklistTarget")
            pairs.forEach(function(pair,n){
                var entry=receipt("conflict-"+n)
                compare(entry.output,"both")
                absent(entry,"inboxRequested")
                absent(entry,"checklistTarget")
            })
        }
        function test_invalid_destinations_cannot_be_written(){
            var writes=bridge.attempts, bad=[false,1,"",[],{}, {id:"org.example.Planner",name:"旅行"}]
            verify(Targets.valid(markdown()))
            verify(Targets.valid(provider()))
            verify(Targets.equal(null,undefined))
            verify(!Targets.valid(null) && !Targets.valid(undefined))
            var longest=Object.assign(provider(),{id:"a.b."+Array(77).join("c"),name:Array(25).join("🗓")})
            verify(Targets.valid(longest))
            for(var id of ["org.example.Inbox","org.tandem.Other","a.b","a.b.3","a.b.c-d","a.b.c\n",longest.id+"d"])
                bad.push(Object.assign(provider(),{id:id}))
            for(var name of ["本机待办","Markdown 清单",""," 前","后 ","<b>","旅行\n清单","a\u00a0b","a\u202eb",
                             "\u0378","\ud800","\ue000",longest.name+"x",1])
                bad.push(Object.assign(provider(),{name:name}))
            bad.push(Object.assign(markdown(),{name:"Markdown"}))
            bad.push(Object.assign(provider(),{extra:true}))
            for(var hash of [undefined,0,"",provider().binding.slice(1),provider().binding.toUpperCase(),Array(65).join("x")])
                bad.push(Object.assign(provider(),{binding:hash}))
            for(var value of bad){
                verify(!Targets.valid(value) && !Targets.equal(value,value))
                compare(Targets.copy(value),null)
                compare(requestNote(task,true,value),"")
                compare(requestList(task,true,value),"")
            }
            for(var flag of [false,undefined]){
                compare(requestNote(task,flag,provider()),"")
                compare(requestList(task,flag,provider()),"")
            }
            compare(bridge.attempts,writes)
            verify(!receipt(task))
            verify(!!requestNote(task,true,null) && !!requestList(task,true,null))
            absent(receipt(task),"checklistTarget")
            verify(receipt(task).inboxRequested===true)
        }
        function test_write_failure_does_not_publish(){
            var before=JSON.stringify(bridge.blobs)
            bridge.writable=false
            compare(note(task),"")
            compare(list(task),"")
            compare(JSON.stringify(bridge.blobs),before)
            verify(!library.entries.some(function(n){return n.taskId===task}))
            verify(!wishes.taskList(task))
            bridge.writable=true
            createPair(task)
        }
        function test_invalid_storage_data(){
            return [{tag:"empty string"},{tag:"truncated JSON"},{tag:"wrong container"},
                    {tag:"one damaged entry"},{tag:"duplicate task IDs"},{tag:"mismatched object IDs"},
                    {tag:"malformed reminder"},{tag:"inconsistent reminder"},
                    {tag:"unrequested target"},{tag:"invalid binding"},{tag:"null target"}]
        }
        function test_invalid_storage(row){
            var ids=createPair(task)
            closeStores()
            var notes=JSON.parse(bridge.blobs[notesKey]), lists=JSON.parse(bridge.blobs[listsKey])
            var saved=notes.find(function(n){return n.id===ids.note})
            if(row.tag==="one damaged entry"){
                notes.push({id:"broken"})
                lists["generated:broken"]={id:"generated:broken"}
            }else if(row.tag==="duplicate task IDs"){
                notes.push(Object.assign({},saved,{id:"another-note",taskReceipt:"another-note",name:"另一份"}))
                lists["generated:another"]=Object.assign({},lists[ids.list],{id:"generated:another"})
            }else if(row.tag==="mismatched object IDs"){
                saved.taskReceipt="other-note"
                lists[ids.list].id="generated:other"
            }else if(row.tag==="malformed reminder"){
                saved.taskInboxRequested="true"
                lists[ids.list].taskInboxRequested=1
            }else if(row.tag==="inconsistent reminder"){
                saved.taskInboxRequested=true
                saved.taskWantsList=false
                lists[ids.list].taskInboxRequested=true
                lists[ids.list].taskStatus="changed"
            }else if(row.tag==="unrequested target"){
                saved.taskChecklistTarget=lists[ids.list].taskChecklistTarget=provider()
            }else if(row.tag==="invalid binding" || row.tag==="null target"){
                saved.taskInboxRequested=lists[ids.list].taskInboxRequested=true
                saved.taskChecklistTarget=lists[ids.list].taskChecklistTarget=
                    row.tag==="null target" ? null : Object.assign(markdown(),{binding:"invalid"})
            }
            var rawNotes=JSON.stringify(notes),rawLists=JSON.stringify(lists)
            if(row.tag==="empty string")rawNotes=rawLists=""
            if(row.tag==="truncated JSON"){rawNotes=rawNotes.slice(0,-1);rawLists=rawLists.slice(0,-1)}
            if(row.tag==="wrong container"){rawNotes="{}";rawLists="[]"}
            bridge.blobs[notesKey]=rawNotes
            bridge.blobs[listsKey]=rawLists
            var writes=bridge.attempts
            loadStores()
            verify(!receipt(task))
            compare(bridge.blobs[notesKey],rawNotes)
            compare(bridge.blobs[listsKey],rawLists)
            // Use a different task to distinguish a read-only store from a duplicate check.
            compare(note("new-task"),"")
            compare(list("new-task"),"")
            verify(!library.undoTaskNote(ids.note))
            verify(!wishes.undoTaskList(task))
            closeStores()
            compare(bridge.blobs[notesKey],rawNotes)
            compare(bridge.blobs[listsKey],rawLists)
            compare(bridge.attempts,writes)
        }
        function test_newer_data_blocks_stale_write_and_undo(){
            var ids=createPair(task)
            var notes=JSON.parse(bridge.blobs[notesKey]),lists=JSON.parse(bridge.blobs[listsKey])
            notes.push({id:"external",parent:"notebook",name:"另一份手记",type:"note",text:"保留",modified:1})
            lists["generated:external"]={id:"generated:external",title:"另一份清单",root:"root",
                components:[{id:"root",component:{Column:{children:{explicitList:[]}}}}],data:{"/keep":"保留"}}
            var rawNotes=JSON.stringify(notes),rawLists=JSON.stringify(lists),writes=bridge.attempts
            bridge.blobs[notesKey]=rawNotes
            bridge.blobs[listsKey]=rawLists
            compare(note("stale"),"")
            compare(list("stale"),"")
            verify(!library.undoTaskNote(ids.note))
            verify(!wishes.undoTaskList(task))
            compare(bridge.attempts,writes)
            compare(bridge.blobs[notesKey],rawNotes)
            compare(bridge.blobs[listsKey],rawLists)
            reload()
            verify(library.taskUndoable(ids.note))
            compare(wishes.taskList(task).status,"created")
            createPair("refreshed")
            reload()
            compare(library.get("external").text,"保留")
            compare(wishes.value("generated:external","/keep",""),"保留")
        }
    }
}
