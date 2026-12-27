// QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software qmltestrunner -input tests/tst_wishlists.qml
// Requires Qt Quick Test (qml-module-qttest). No desktop session, model or network.
import QtQuick 2.15
import QtTest 1.2
import "../qml"

Item {
    id: desk
    width: 765; height: 550
    property bool ready: false
    property bool dark: false
    property color ink: "#172638"
    property color paper: "#fcfdfe"
    property color muted: "#536579"
    property color line: "#25445975"
    property color accent: "#4b76a8"
    property color hover: "#17345276"
    property string assetBase: Qt.resolvedUrl("../assets/").toString()
    property var wishes
    property var pane
    property string opened: ""
    property string lastTitle: ""
    property string notice: ""
    property string appId: "studio"
    property string title: "许愿画室"
    property bool front: true
    property string layoutMode: "free"
    function toast(s){notice=s}
    function lookup(id){return null}
    function showApp(id){opened=id}
    function setTitle(id,s){lastTitle=s}
    property QtObject bridge: QtObject {
        property string saved: ""
        property bool writable: true
        property int writes: 0
        function read(key,fallback){return saved || fallback}
        function write(key,value){
            if(!writable || key!=="tandem.native.wishes.v1")return false
            saved=value;writes++
            return true
        }
    }
    property QtObject wishStream: QtObject {
        property bool configured: true
        property bool onDevice: false
        property int calls: 0
        function start(id,request){calls++;return "unexpected model request"}
    }
    property QtObject widgets: QtObject {
        property var shown: []
        function isPinned(id){return shown.indexOf(id)>=0}
    }
    WindowBar {id:bar;width:parent.width;targetFrame:desk}
    Component {id:storeModel;WishStore {}}
    Component {id:windowModel;WishPane {width:350;height:430;y:60}}
    Component {id:studioModel;StudioPane {width:600;height:465;y:60;windowBar:bar}}
    TestCase {
        name: "TaskWishLists"
        when: windowShown
        readonly property string task: "abc-123"
        readonly property string label: "差旅报销凭证"
        readonly property var labels: ["火车票","<b>原样文字</b>","添加十分钟倒计时，固定到桌面"]
        function reload(){
            if(pane){pane.destroy();wait(1);pane=null}
            if(wishes){wishes.destroy();wait(1)}
            wishes=storeModel.createObject(desk)
            verify(!!wishes)
        }
        function init(){
            opened="";lastTitle="";notice=""
            bridge.writable=true;bridge.writes=0
            bridge.saved=JSON.stringify({"generated:old":{id:"generated:old",title:"我的记录",root:"root",
                components:[{id:"root",component:{Column:{children:{explicitList:[]}}}}],data:{"/keep":"不覆盖"}}})
            wishStream.configured=true;wishStream.onDevice=false;wishStream.calls=0
            widgets.shown=[]
            reload()
        }
        function cleanup(){
            compare(wishStream.calls,0)
            if(pane){pane.destroy();wait(1);pane=null}
            wishes.destroy();wait(1);wishes=null
        }
        function create(){
            var id=wishes.createTaskList(task,label,labels)
            verify(!!id,wishes.taskListError)
            return id
        }
        function test_commit(){
            var id=create()
            compare(opened,"");compare(widgets.shown.length,0)
            compare(wishes.progress(id).total,3)
            compare(wishes.rows(id)[1].component.CheckBox.label.literalString,labels[1])
            compare(wishes.rows(id).length,4)
            compare(JSON.parse(bridge.saved)["generated:old"].data["/keep"],"不覆盖")
            reload()
            compare(create(),id);compare(bridge.writes,1)
            compare(wishes.createTaskList(task,"不同标题",labels),"")
            compare(wishes.taskList(task).status,"created")
            verify(wishes.savedWindows[id])
            bridge.writable=false
            verify(!wishes.undoTaskList(task));verify(!!wishes.taskListError)
            compare(wishes.taskList(task).status,"created")
            bridge.writable=true
            verify(wishes.undoTaskList(task))
            reload()
            verify(wishes.undoTaskList(task))
            compare(wishes.taskList(task).status,"undone")
            verify(!wishes.savedWindows[id]);compare(wishes.documents.length,1)
            compare(wishes.createTaskList(task,label,labels),"")
            verify(wishes.restoreTaskList(id))
            verify(!wishes.undoTaskList(task))
            compare(wishes.taskList(task).status,"changed")
        }
        function test_no_model(){
            var target={id:"org.example.Planner",name:"旅行清单",binding:Array(65).join("f")}
            var id=wishes.createTaskList(task,label,labels,true,target)
            verify(!!id,wishes.taskListError)
            reload()
            var doc=wishes.records[id]
            compare(doc.taskChecklistTarget.binding,target.binding)
            var visibleData=JSON.stringify([doc.components,doc.data,wishes.documents,wishes.taskDocuments,
                                             wishes.rows(id),wishes.taskList(task),wishes.savedWindows])
            for(var value of ["taskChecklistTarget",target.id,target.name,target.binding])
                verify(visibleData.indexOf(value)<0)
            pane=studioModel.createObject(desk);verify(!!pane)
            for(var i=0;i<2;i++){
                wishStream.onDevice=!!i
                verify(!pane.targets.some(function(option){return option.key===id}))
                wishes.selectTarget(id)
                verify(wishes.target!==id)
                verify(!wishes.submit("再加一项",id))
                compare(wishStream.calls,0)
            }
            var button=findChild(pane,"wishTaskOpen_"+id)
            verify(!!button);button.clicked();compare(opened,id)
            verify(wishes.undoTaskList(task))
            findChild(pane,"wishTaskOpen_"+id).clicked()
            compare(wishes.taskList(task).status,"changed")
            verify(bridge.saved.indexOf("taskChecklistTarget")<0)
        }
        function test_named_reminder_takeover_data(){
            return [{tag:"check"},{tag:"add"},{tag:"rename"},{tag:"pin"},{tag:"undo"}]
        }
        function test_named_reminder_takeover(row){
            var target={id:"org.tandem.Markdown",name:"Markdown 清单",binding:Array(65).join("a")}
            var id=wishes.createTaskList(task,label,labels,true,target)
            verify(!!id,wishes.taskListError)
            bridge.writable=false
            verify(!wishes.undoTaskList(task))
            compare(wishes.records[id].taskChecklistTarget.binding,target.binding)
            bridge.writable=true
            if(row.tag==="check")wishes.setValue(id,"/task_0",true)
            if(row.tag==="add")verify(wishes.addTask(id,"车站"))
            if(row.tag==="rename")verify(wishes.renameTaskList(id,"新标题"))
            if(row.tag==="pin"){widgets.shown=[id];widgets.shown=[]}
            if(row.tag==="undo")verify(wishes.undoTaskList(task))
            reload()
            compare(wishes.taskList(task).status,row.tag==="undo"?"undone":"changed")
            verify(bridge.saved.indexOf("taskChecklistTarget")<0)
            verify(bridge.saved.indexOf("taskInboxRequested")<0)
        }
        function test_local_edit(){
            var id=create()
            pane=windowModel.createObject(desk,{appId:id})
            verify(!!pane);wait(30)
            var composer=findChild(pane,"wishNewTask")
            verify(!!composer);composer.text="尚未提交"
            verify(!wishes.undoTaskList(task));composer.clear()
            pane.command("edit")
            verify(!wishes.undoTaskList(task))
            pane.renaming=false
            var item=findChild(pane,"wishCheck_task_0")
            verify(!!item)
            mouseClick(item);compare(wishes.progress(id).done,1)
            mouseClick(item);compare(wishes.progress(id).done,0)
            compare(wishes.taskList(task).status,"changed")
            reload()
            verify(!wishes.undoTaskList(task))
            verify(wishes.addTask(id,"酒店发票"))
            compare(wishes.progress(id).total,4)
            verify(wishes.renameTaskList(id,"核对票据"))
            compare(lastTitle,"核对票据")
            verify(wishes.renameTaskList(id,label))
            reload()
            compare(wishes.progress(id).total,4)
            verify(!wishes.undoTaskList(task))
        }
        function test_add_item(){
            var id=create()
            pane=windowModel.createObject(desk,{appId:id})
            var composer=findChild(pane,"wishNewTask")
            composer.text="发票补录"
            composer.accepted()
            compare(composer.text,"")
            compare(wishes.progress(id).total,4)
            reload()
            verify(!wishes.undoTaskList(task))
        }
        function test_rename(){
            var id=create()
            pane=windowModel.createObject(desk,{appId:id})
            findChild(pane,"wishEdit").clicked()
            findChild(pane,"wishTaskTitle").text="凭证已核对"
            findChild(pane,"wishTaskRename").clicked()
            compare(lastTitle,"凭证已核对")
            verify(wishes.renameTaskList(id,label))
            reload()
            compare(wishes.taskList(task).title,label)
            verify(!wishes.undoTaskList(task))
        }
        function test_ordinary_wish(){
            var id=create()
            wishStream.configured=false
            verify(!wishes.submit("添加一个计时器",id))
            verify(wishes.submit("做一个清单，包括车票、相机",""))
            tryCompare(wishes,"busy",false,3000)
            compare(wishes.progress(opened).total,2)
            compare(wishes.taskList(task).status,"created")
            verify(wishes.undoTaskList(task))
            reload()
            compare(wishes.progress(opened).total,2)
        }
        function test_pin(){
            var id=create()
            widgets.shown=[id]
            verify(!wishes.undoTaskList(task))
            widgets.shown=[]
            reload()
            verify(!wishes.undoTaskList(task))
        }
        function test_fail_closed(){
            bridge.writable=false
            compare(wishes.createTaskList(task,label,labels),"")
            compare(wishes.taskList(task),null)
            bridge.writable=true
            var id=create()
            bridge.writable=false
            wishes.setValue(id,"/task_0",true)
            compare(wishes.progress(id).done,0)
            verify(!wishes.addTask(id,"未写入"))
            verify(!wishes.renameTaskList(id,"未写入"))
            compare(wishes.titleFor(id),label)
            bridge.writable=true
            wishes.streamId="generated:old"
            verify(!wishes.undoTaskList(task))
            wishes.streamId=""
            bridge.saved="{}"
            verify(!wishes.undoTaskList(task));compare(bridge.saved,"{}")
            bridge.saved="{"
            reload()
            compare(wishes.createTaskList(task,label,labels),"");compare(bridge.saved,"{")
        }
        function test_limits(){
            var many=[]
            for(var i=0;i<150;i++)many.push("照片 "+i)
            compare(wishes.createTaskList(task,label,[]),"")
            compare(wishes.createTaskList(task,label,many.concat(["超额"])),"")
            compare(wishes.createTaskList(task,label,[Array(92).join("长")]),"")
            var id=wishes.createTaskList(task,label,many)
            verify(!!id)
            compare(wishes.progress(id).total,150)
            verify(!wishes.addTask(id,"超额"))
            wishes.setValue(id,"/task_149",true)
            reload()
            compare(wishes.progress(id).done,1)
            verify(!wishes.undoTaskList(task))
        }
    }
}
