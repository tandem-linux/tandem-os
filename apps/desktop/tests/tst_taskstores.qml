// QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software qmltestrunner -input tests/tst_taskstores.qml
// Use both production stores with a private, in-memory settings bridge.
import QtQuick 2.15
import QtTest 1.2
import "../qml"

Item {
    id: desk
    width: 200; height: 100
    property bool ready: false
    property var library
    property var wishes
    function lookup(id){return null}
    function toast(message){}
    property QtObject widgets: QtObject {
        property var shown: []
        function isPinned(id){return false}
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
            bridge.blobs=({})
            bridge.attempts=0
            bridge.writable=true
            loadStores()
        }
        function cleanup(){closeStores()}
        function note(id){
            return library.createTaskNote("出差 "+id,"待整理的票据",refs,id,true)
        }
        function list(id){
            return wishes.createTaskList(id,"核对 "+id,["票据","车次"])
        }
        function createPair(id){
            var noteId=note(id),listId=list(id)
            verify(!!noteId,library.error)
            verify(!!listId,wishes.taskListError)
            return {note:noteId,list:listId}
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
                    {tag:"one damaged entry"},{tag:"duplicate task IDs"},{tag:"mismatched object IDs"}]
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
            }
            var rawNotes=JSON.stringify(notes),rawLists=JSON.stringify(lists)
            if(row.tag==="empty string")rawNotes=rawLists=""
            if(row.tag==="truncated JSON"){rawNotes=rawNotes.slice(0,-1);rawLists=rawLists.slice(0,-1)}
            if(row.tag==="wrong container"){rawNotes="{}";rawLists="[]"}
            bridge.blobs[notesKey]=rawNotes
            bridge.blobs[listsKey]=rawLists
            var writes=bridge.attempts
            loadStores()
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
