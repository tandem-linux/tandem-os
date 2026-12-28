import QtQuick
import QtTest
import "../qml"

Item {
    id:desk
    width:560;height:440
    property string panel:"assistant"
    property bool assistantEnabled:true
    property bool taskCenterEnabled:true
    property bool inboxEnabled:true
    property int spaceIndex:0
    property var active:frame
    property var tasks:({busy:false})
    property alias wishes:store
    property bool dark:false
    property color ink:"black"
    property color muted:"gray"
    property color line:"gray"
    property color paper:"white"
    property color hover:"lightgray"
    QtObject {
        id:frame
        property string appId:"notes"
        property int space:0
        property bool visible:true
        property bool parked:false
        property bool minimized:false
        property bool closing:false
        property var content:({noteEditor:editor})
    }
    QtObject {
        id:editor
        property int revision:0
        property int reads:0
        property string text:""
        function selectionTicket(){return {rev:revision}}
        function selectionCurrent(ticket){return !ticket.invalid && ticket.rev===revision}
        function readSelection(ticket){++reads;return selectionCurrent(ticket)?text:null}
        function releaseSelection(ticket){}
    }
    QtObject {
        id:store
        property bool busy:false
        property var writes:[]
        function listText(text,limit){return text.length<=limit?text:""}
        function taskList(task){return writes.length?{id:"list",status:"created"}:null}
        function createTaskList(task,title,items,inbox,target){
            writes=writes.concat([{title:title,items:items,inbox:inbox,target:target}])
            return "list"
        }
    }
    QtObject {
        id:followupSession
        property bool available:true
        property int idCount:0
        property var requests:[]
        property string reply:""
        signal action(string name,string op)
        signal finished(string op,string status,int count)
        signal lost()
        function newId(){return "id-"+(++idCount)}
        function request(op,task,rev){requests=requests.concat([[op,task,rev]])}
        function answer(status,count){reply=status}
        function stop(){}
    }
    NoteListReview {id:review;width:508}
    TestCase {
        name:"NoteListReview"
        when:windowShown
        readonly property var app:({id:"org.tandem.Markdown",name:"Markdown 清单",binding:"b".repeat(64)})
        readonly property string create:"create_followup"
        function init(){
            review.reset()
            frame.minimized=false;editor.revision=1;editor.reads=0
            editor.text=" 火车票  \n\n酒店 🧳\n火车票"
            store.writes=[];followupSession.requests=[];followupSession.reply=""
            review.capture()
            verify(review.bound)
            review.offer({kind:"note-list",inbox:true,checklistTarget:app})
            verify(review.showing)
            compare(editor.reads,0)
        }
        function cleanup(){review.reset()}
        function clickButton(name){
            var button=findChild(review,"note-list-"+name)
            tryCompare(button,"enabled",true)
            button.clicked()
        }
        function approve(){
            clickButton("read")
            compare(followupSession.requests.length,1)
            followupSession.action("lists.get_status","preview_followup")
            compare(followupSession.reply,"missing")
            followupSession.finished("preview_followup","ok",0)
            verify(review.ready)
            compare(store.writes.length,0)
            clickButton("save")
            compare(followupSession.requests.length,2)
            compare(followupSession.requests[0].slice(1),followupSession.requests[1].slice(1))
        }
        function test_noImplicitRead(){
            compare(review.draft(),null)
            review.cancel()
            compare(editor.reads,0)
            compare(followupSession.requests,[])
        }
        function test_changedBeforeRead(){
            editor.revision++
            tryCompare(review,"showing",false)
            review.authorize()
            compare(editor.reads,0)
            compare(followupSession.requests,[])
        }
        function test_invalidSelection_data(){
            return [{tag:"empty",text:" \n "},{tag:"long",text:"a\n"+"x".repeat(91)},
                    {tag:"many",text:"a\n".repeat(151)},{tag:"controls",text:"a\nb\u202ec"}]
        }
        function test_invalidSelection(row){
            editor.text=row.text
            clickButton("read")
            verify(!review.showing)
            compare(followupSession.requests,[])
            compare(store.writes,[])
        }
        function test_changedAfterSaveApproval_data(){
            return [{tag:"revision"},{tag:"foreground"},{tag:"text"},{tag:"target"}]
        }
        function test_changedAfterSaveApproval(row){
            approve()
            if(row.tag==="revision")editor.revision++
            if(row.tag==="foreground"){frame.minimized=true;frame.minimized=false}
            if(row.tag==="text")editor.text="替换"
            if(row.tag==="target")review.request.checklistTarget.binding="a".repeat(64)
            followupSession.action("lists.create",create)
            compare(store.writes,[])
        }
        function test_onceAndLost(){
            approve()
            followupSession.action("lists.get_status",create)
            compare(followupSession.reply,"missing")
            followupSession.action("lists.create",create)
            compare(followupSession.reply,"created")
            followupSession.action("lists.create",create)
            compare(followupSession.reply,"denied")
            followupSession.lost()
            verify(!review.ready)
            verify(findChild(review,"note-list-scope").text.indexOf("请勿重复")>=0)
            followupSession.action("lists.create",create)
            compare(store.writes,[{title:"手记清单 · 火车票",items:["火车票","酒店 🧳","火车票"],inbox:true,target:app}])
        }
    }
}
