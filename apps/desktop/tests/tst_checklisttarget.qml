// Exercise the real controller against a delayed catalog and an in-memory
// document. No filesystem, ACI manager or desktop process is required.
import QtQuick 2.15
import QtQuick.Window 2.15
import QtTest 1.2
import "../qml"

Item {
    id: desk
    width:240;height:180
    property string panel:""
    property bool inboxEnabled:true
    property int spaceIndex:0
    property var active:({appId:"saved",visible:true,space:0})
    property QtObject bridge:QtObject {
        function read(key,fallback){return "test"}
    }
    property QtObject wishes:QtObject {
        property string storageKey:"doc"
        property string savedPayload:"test"
        property var taskEditors:[]
        property var records:({saved:{id:"saved",taskId:"test-id",title:"行程",modified:1,
                                     taskStatus:"created",data:{first:false,second:true}}})
        function listText(text,cap){return text.length>0 && text.length<=cap}
        function rows(id){
            return ["first","second"].map(function(label){
                return {component:{CheckBox:{label:{literalString:label},value:{path:label}}}}
            })
        }
    }
    property QtObject systemServices:QtObject {
        signal taskSessionInvalidated()
    }
    property QtObject inboxSession:QtObject {
        property bool available:true
        property int lookups:0
        property string statusTarget:""
        property string write:""
        signal discovered(var rows)
        signal result(string status,int count)
        function stop(){}
        function discoverApps(){lookups++}
        function checkTarget(op,title,items,id){statusTarget=id}
        function confirm(op,action){write=action}
    }
    function dismiss(){panel=""}
    function toast(text){}
    InboxController {id:controller}
    TestCase {
        name:"ChecklistTarget"
        when:windowShown
        readonly property var original:({id:"net.example.Travel",name:"出行备忘",binding:"a".repeat(64)})
        readonly property var inbox:({id:"org.example.Inbox",name:"本机待办",binding:"b".repeat(64)})
        function init(){
            desk.inboxSession.lookups=0
            desk.inboxSession.statusTarget=""
            desk.inboxSession.write=""
            desk.panel="inbox"
            controller.begin("saved",original)
            compare(controller.phase,"discovering")
            compare(desk.inboxSession.lookups,1)
            compare(desk.inboxSession.statusTarget,"")
            compare(controller.operation,"")
        }
        function cleanup(){desk.dismiss();controller.reset()}
        function test_drift_data(){
            return [
                {tag:"removed",rows:[inbox]},
                {tag:"renamed",rows:[inbox,Object.assign({},original,{name:"新名称"})]},
                {tag:"upgraded",rows:[inbox,Object.assign({},original,{binding:"c".repeat(64)})]},
                {tag:"same-label",rows:[inbox,Object.assign({},original,{id:"net.example.Other"})]}
            ]
        }
        function test_drift(data){
            desk.inboxSession.discovered(data.rows)
            compare(controller.phase,"error")
            controller.create()
            controller.undo()
            controller.refresh()
            compare(controller.phase,"discovering")
            compare(desk.inboxSession.lookups,2)
            desk.inboxSession.discovered(data.rows)
            compare(controller.phase,"error")
            compare(desk.inboxSession.statusTarget,"")
            compare(desk.inboxSession.write,"")
            controller.switchApps()
            desk.inboxSession.discovered([inbox])
            compare(controller.phase,"choosing")
            compare(desk.inboxSession.statusTarget,"")
            controller.chooseApp(inbox.id)
            compare(desk.inboxSession.statusTarget,inbox.id)
            compare(desk.inboxSession.write,"")
        }
        function test_lock_during_lookup(){
            desk.systemServices.taskSessionInvalidated()
            desk.inboxSession.discovered([original])
            compare(desk.panel,"")
            compare(controller.phase,"idle")
            compare(desk.inboxSession.statusTarget,"")
        }
        function test_exact_choice_needs_new_approval(){
            desk.inboxSession.discovered([inbox,original])
            compare(desk.inboxSession.statusTarget,original.id)
            compare(controller.phase,"checking")
            compare(controller.items,["first"])
            controller.create()
            compare(desk.inboxSession.write,"")
            desk.inboxSession.result("draft",1)
            compare(controller.phase,"draft")
            compare(desk.inboxSession.write,"")
            controller.create()
            compare(desk.inboxSession.write,"create")
        }
    }
}
