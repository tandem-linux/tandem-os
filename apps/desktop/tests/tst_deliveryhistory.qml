import QtQuick 2.15
import QtTest 1.2
import "../qml"

Item {
    id:desk
    width:600;height:400
    property string panel:"taskCenter"
    property bool inboxEnabled:true
    property var active:null
    function openPanel(key){panel=key}
    function dismiss(){panel=""}
    function frame(){
        return {appId:listId,visible:true,closing:false,minimized:false,parked:false,space:spaceIndex}
    }
    property int spaceIndex:0
    property alias tasks:runner
    property alias wishes:store
    property var inbox:({channel:broker})
    property var library:({ready:true,savedPayload:"yes",entries:[]})
    property var widgets:({isPinned:function(){return false}})
    property string taskId:"12345678-1111-4777-9999-123456789012"
    property string listId:"generated:task-abc-1"
    property var first:({id:"org.example.Inbox",name:"本机待办",binding:"a".repeat(64)})
    property var second:({id:"net.example.Travel",name:"出行备忘",binding:"b".repeat(64)})
    function toast(text){}
    function source(state){
        var docs={}
        docs[listId]={taskId:taskId,id:listId,taskStatus:state,title:"Original private title"}
        return docs
    }
    QtObject {
        id:store
        property var records:({})
        property var taskEditors:[]
        property string savedPayload:"payload"
        property string storageKey:"wishes"
    }
    QtObject {
        id:runner
        property bool busy:false
        property var recent:({id:"",taskId:desk.taskId,listId:desk.listId})
    }
    QtObject {
        id:systemServices
        property bool locked:false
        signal taskSessionInvalidated()
    }
    QtObject {
        id:bridge
        property string raw:"[]"
        function read(key,fallback){return key==="wishes"?"payload":raw}
        function write(key,value){if(key!=="tandem.deliveries.v1")return false;raw=value;return true}
    }
    QtObject {
        id:broker
        property int calls:0
        property int stops:0
        function stop(){stops++}
        function statusOnly(op,app){calls++}
        signal statusReady(string op,var app,string status,int count)
    }
    Component {id:model;DeliveryHistory{}}
    TestCase {
        name:"DeliveryHistory"
        when:windowShown
        property var history
        function init(){
            store.records=source("created");desk.panel="taskCenter"
            bridge.raw="[]";broker.calls=0;broker.stops=0
            history=model.createObject(desk)
            verify(history.remember(taskId,listId,first))
            verify(history.remember(taskId,listId,second))
        }
        function cleanup(){history.close();history.destroy()}
        function test_restart(){
            history.destroy()
            history=model.createObject(desk)
            compare(history.targets(runner.recent).length,2)
            var payload=JSON.parse(bridge.raw)
            compare(Object.keys(payload[0]).sort(),["app","listId","taskId"])
            compare(Object.keys(payload[0].app).sort(),["binding","id","name"])
            verify(bridge.raw.indexOf("Original private title")<0)
            history.show(runner.recent)
            verify(history.open);compare(broker.calls,0)
            history.lookup(first)
            compare(broker.calls,1)
            broker.statusReady(taskId,second,"changed",1)
            verify(history.pending!==null)
            broker.statusReady(taskId,first,"created",2)
            compare(history.label(first),"副本存在 · 2 项")
            compare(history.label(second),"尚未核对")
            history.close()
            compare(history.label(first),"尚未核对")
            compare(JSON.stringify(payload),bridge.raw)
        }
        function test_fromList(){
            desk.panel="assistant"
            desk.active=frame()
            var doc=store.records[listId],last=runner.recent
            // No matching receipt among the 20 most recent tasks.
            runner.recent=null
            verify(history.forList(doc))
            verify(history.showList(desk.active,doc))
            verify(history.direct && history.current())
            compare(desk.panel,"taskCenter")
            compare(broker.calls,0)
            compare(history.targets(history.link).length,2)
            history.lookup(second)
            compare(broker.calls,1)
            desk.active=frame()
            tryCompare(history,"open",false)
            compare(desk.panel,"")
            compare(broker.stops,1)
            compare(runner.recent,null)
            runner.recent=last
            desk.active=null
        }
        function test_directScope(){
            desk.panel=""
            desk.active=frame()
            var doc=store.records[listId]
            verify(!history.showList(frame(),doc))
            verify(!history.showList(desk.active,source("created")[listId]))
            verify(!history.forList({taskId:taskId,id:"generated:task-abc-2"}))
            compare(desk.panel,"")
            store.taskEditors=[{id:listId,editor:desk}]
            verify(!history.showList(desk.active,doc))
            compare(desk.panel,"")
            store.taskEditors=[]
            verify(history.showList(desk.active,doc))
            history.close()
            compare(desk.panel,"")
            store.records=source("changed")
            verify(history.showList(desk.active,store.records[listId]))
            store.records=source("undone")
            verify(!history.open)
            compare(desk.panel,"")
            compare(broker.calls,0)
            desk.active=null
        }
        function test_replacedApp(){
            var changed=Object.assign({},second,{binding:"c".repeat(64)})
            var raw=bridge.raw
            verify(history.remember(taskId,listId,changed))
            verify(!history.remember(taskId,listId,Object.assign({},second,{receipt:"extra"})))
            compare(bridge.raw,raw)
            history.show(runner.recent)
            history.lookup(changed)
            compare(broker.calls,0)
            history.lookup(second)
            broker.statusReady(taskId,second,"error",0)
            verify(history.label(second).indexOf("无法核验")===0)
        }
        function test_takeover(){
            history.show(runner.recent);history.lookup(second)
            store.records=source("changed")
            compare(broker.stops,1);verify(!history.open)
            broker.statusReady(taskId,second,"created",2)
            compare(history.label(second),"尚未核对")
            history.show(runner.recent);history.lookup(second)
            compare(broker.calls,2)
            systemServices.taskSessionInvalidated()
            compare(broker.stops,2);verify(!history.open)
        }
        function test_hiddenPairedNote(){
            desk.library.entries=[{id:"entry-abc-2",type:"note",taskId:taskId,trashed:true}]
            history.show(runner.recent)
            history.lookup(first)
            compare(broker.calls,1)
            var docs=source("created")
            docs["generated:task-abc-2"]={id:"generated:task-abc-2",taskId:taskId,taskStatus:"undone"}
            store.records=docs
            history.show(runner.recent)
            verify(!history.open)
            desk.library.entries=[]
        }
        function test_historyReplaced(){
            history.show(runner.recent)
            history.lookup(second)
            broker.statusReady(taskId,second,"created",2)
            bridge.raw="[]"
            history.lookup(first)
            verify(!history.open)
            compare(broker.calls,1)
            compare(history.label(second),"尚未核对")
        }
        function test_damaged(){
            history.destroy()
            bridge.raw="[{bad"
            history=model.createObject(desk)
            verify(!history.remember(taskId,listId,second))
            compare(bridge.raw,"[{bad")
            compare(history.targets(runner.recent).length,0)
        }
    }
}
