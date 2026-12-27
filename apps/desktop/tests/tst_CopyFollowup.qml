import QtQuick 2.15
import QtTest 1.2
import "../qml"
import "../qml/ChecklistDiff.js" as Diff

// Keep each reply under test control so focus and document changes can
// happen between a user's approval and the actual ACI write callback.
Item {
    id: desk
    width: 100; height: 100
    property string panel: "inbox"
    property string toastText: ""
    property int opens: 0
    function openTasks(query, selection) { ++opens; panel="taskCenter" }
    function toast(message) { toastText=message }
    property QtObject tasks: QtObject {
        property var links: []
        property bool found: true
        function resumeLinkedReceipt(link) { links=links.concat([link]); return found }
    }
    property QtObject wishes: QtObject {
        id: store
        property bool busy: false
        property bool writable: true
        property var record: null
        property var writes: []
        function listText(input,limit) {
            if(typeof input!=="string")return ""
            var text=input.trim()
            return text.length<=limit && !/[\x00-\x1f\x7f-\x9f\u2028\u2029\u202a-\u202e\u2066-\u2069]/.test(text)?text:""
        }
        function taskList(task) { return record && record.task===task ? record : null }
        function createTaskList(task,title,items,inbox,target) {
            writes=writes.concat([{task:task,title:title,items:items.slice(),inbox:inbox,target:target}])
            if(!writable)return ""
            record={id:"new-list",task:task,status:"created"}
            return record.id
        }
    }
    QtObject {
        id: reader
        property string phase: "comparing"
        property bool foreground: true
        property bool verifiedReader: true
        property var selectedApp
        readonly property string targetId: selectedApp ? selectedApp.id : ""
        property var comparison
        property var document
        property string version
        property string error
        function snapshot() { return document }
        function validateRead() { return foreground && verifiedReader && JSON.stringify(snapshot())===version }
        function fail(message) { error=message; phase="error" }
    }
    QtObject {
        id: broker
        property bool available: true
        property int serial: 0
        property int stops: 0
        property var requests: []
        property var reply
        signal action(string name,string op)
        signal finished(string op,string status,int count)
        signal lost()
        function newId() { return "00000000-0000-4000-8000-"+("000000000000"+(++serial)).slice(-12) }
        function request(op,task,rev) { requests=requests.concat([[op,task,rev]]) }
        function answer(status,count) { reply=[status,count] }
        function stop() { ++stops }
    }
    CopyFollowup { id: follow; source: reader; channel: broker }

    TestCase {
        name: "CopyFollowup"
        readonly property string preview: "preview_followup"
        readonly property string create: "create_followup"
        readonly property string getStatus: "lists.get_status"
        readonly property string writeList: "lists.create"
        function init() {
            follow.reset()
            desk.panel="inbox"; desk.opens=0; desk.tasks.links=[]; desk.tasks.found=true; desk.toastText=""
            store.busy=false; store.writable=true; store.record=null; store.writes=[]
            broker.available=true; broker.requests=[]; broker.stops=0; broker.reply=null
            reader.phase="comparing"; reader.foreground=true; reader.verifiedReader=true; reader.error=""
            reader.selectedApp={id:"net.example.Travel",binding:"first"}
            reader.document={id:"original",title:"报销",items:["归档","报销","车票","提醒"]}
            reader.version=JSON.stringify(reader.document)
            reader.comparison=Diff.compare(reader.document.title,reader.document.items,"外部清单",
                ["归档","车票","报销","提醒","复核","收据","复核","提醒"," 退税","加签 ","更新"])
        }
        function call(name,op,expected) {
            broker.reply=null
            broker.action(name,op)
            compare(broker.reply,[expected,0])
        }
        function ready() {
            if(!follow.selected.length)follow.toggle(4)
            follow.start()
            compare(follow.phase,"checking")
            verify(follow.task!==follow.revision)
            compare(broker.requests,[[preview,follow.task,follow.revision]])
            call(getStatus,preview,"missing")
            broker.finished(preview,"ok",0)
            compare(follow.phase,"ready")
            compare(store.writes.length,0)
        }
        function approve() {
            ready()
            follow.confirm()
            compare(follow.phase,"saving")
            compare(broker.requests[1],[create,follow.task,follow.revision])
            call(getStatus,create,"missing")
            compare(store.writes.length,0)
        }
        function test_selectionAndReceipt() {
            verify(reader.comparison.reordered)
            for(var i of [0,1,2,3,8,9,1.5,-1,11]) {
                verify(!follow.eligible(i))
                follow.toggle(i)
            }
            compare(follow.selected,[])
            for(var n of [10,6,5,7,4])follow.toggle(n)
            follow.toggle(4)
            compare(follow.selected,[5,6,7,10])
            follow.toggle(4)
            compare(follow.selected,[4,5,6,7,10])
            var before=JSON.stringify(reader.comparison)
            approve()
            var task=follow.task
            follow.confirm()
            compare(broker.requests.length,2)
            call(writeList,create,"created")
            call(writeList,create,"denied")
            call(getStatus,create,"created")
            compare(store.writes,[{task:task,title:"跟进 · 报销",items:["复核","收据","复核","提醒","更新"],
                                  inbox:false,target:null}])
            broker.finished(create,"created",0)
            compare(follow.phase,"idle")
            compare(follow.selected,[])
            compare(desk.panel,"taskCenter")
            compare(desk.tasks.links,[{taskId:task,id:"",listId:"new-list"}])
            broker.finished(create,"created",0)
            call(writeList,create,"stale")
            compare(desk.opens,1)
            compare(store.writes.length,1)
            compare(JSON.stringify(reader.comparison),before)
            compare(JSON.stringify(reader.document),reader.version)
        }
        function test_rejectChangedSelection() {
            for(var rows of [[8],[9],[4,4],[6,4],[1],[11]]) {
                follow.selected=rows
                compare(follow.draft(),null)
            }
            follow.selected=[4]
            reader.document.items=["已接管"]
            follow.start()
            verify(reader.error.length>0)
            compare(broker.requests.length,0)
            compare(store.writes.length,0)
        }
        function test_invalidated_data() {
            var rows=[]
            for(var reason of ["focus","reader","snapshot","binding","selected","text","whitespace","title","busy","exists"])
                for(var stage of ["before","after"])
                    rows.push({tag:stage+"-"+reason,stage:stage,reason:reason})
            return rows
        }
        function test_invalidated(data) {
            if(data.stage==="before")ready()
            else approve()
            switch(data.reason) {
            case "focus":reader.foreground=false;break
            case "reader":reader.verifiedReader=false;break
            case "snapshot":reader.document.items=["不同"];break
            case "binding":reader.selectedApp={id:reader.targetId,binding:"second"};break
            case "selected":follow.selected=[6];break // identical text, other occurrence
            case "text":reader.comparison.rows[4].copy="新项目";break
            case "whitespace":follow.items=["复核 "];break
            case "title":follow.title+=" ";break
            case "busy":store.busy=true;break
            case "exists":store.record={task:follow.task,status:"created",id:"other"};break
            }
            if(data.stage==="before") {
                follow.confirm()
                compare(broker.requests.length,1)
                compare(follow.phase,"error")
            }
            call(writeList,create,data.stage==="after" && ["busy","exists"].indexOf(data.reason)>=0?"denied":"stale")
            compare(store.writes.length,0)
            compare(desk.opens,0)
        }
        function test_cancelOrExpiry_data() {
            return [{tag:"cancel"},{tag:"lost"},{tag:"expired"},{tag:"wrong-op"},{tag:"bad-count"}]
        }
        function test_cancelOrExpiry(data) {
            approve()
            if(data.tag==="cancel")follow.reset()
            else if(data.tag==="lost")broker.lost()
            else if(data.tag==="expired")broker.finished(create,"stale",0)
            else if(data.tag==="wrong-op")broker.finished(preview,"ok",0)
            else broker.finished(create,"created",1)
            verify(!follow.permitted && broker.stops>0)
            follow.confirm()
            call(writeList,create,"stale")
            broker.finished(create,"created",0)
            compare(store.writes.length,0)
            compare(desk.opens,0)
        }
        function test_wrongActionsAndFailedWrite() {
            follow.toggle(4); follow.start()
            call(writeList,preview,"denied")
            call(writeList,create,"stale")
            call(getStatus,preview,"missing")
            broker.finished(preview,"ok",0)
            follow.confirm()
            call(getStatus,create,"missing")
            call("lists.undo",create,"denied")
            call(writeList,preview,"stale")
            compare(store.writes.length,0)
            store.writable=false
            call(writeList,create,"failed")
            store.writable=true
            call(writeList,create,"denied")
            compare(store.writes.length,1)
            compare(store.record,null)
        }
        function test_lateFailure_data() {
            return [{tag:"lost"},{tag:"unknown"},{tag:"changed"},{tag:"different-list"},{tag:"gone"}]
        }
        function test_lateFailure(data) {
            approve()
            call(writeList,create,"created")
            if(data.tag==="changed")store.record.status="changed"
            if(data.tag==="different-list")store.record.id="other"
            if(data.tag==="gone")store.record=null
            if(data.tag==="lost")broker.lost()
            else if(data.tag==="unknown")broker.finished(create,"unknown",0)
            else {
                call(getStatus,create,"stale")
                broker.finished(create,"created",0)
            }
            compare(follow.phase,"error")
            verify(follow.error.indexOf("请勿重复")>=0)
            follow.confirm()
            call(writeList,create,"stale")
            compare(store.writes.length,1)
            compare(desk.opens,0)
        }
        function test_receiptUnavailable() {
            desk.tasks.found=false
            approve()
            call(writeList,create,"created")
            call(getStatus,create,"created")
            broker.finished(create,"created",0)
            compare(desk.tasks.links.length,1)
            verify(desk.toastText.indexOf("任务中心")>=0)
            compare(store.writes.length,1)
        }
    }
}
