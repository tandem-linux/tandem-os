// QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software qmltestrunner -input tests/tst_taskreview.qml
// Exercise the real task controller and selection controls without an index,
// model, user files or a write-capable broker.
import QtQuick 2.15
import QtTest 1.2
import "../qml"

Item {
    id: desk
    width: 900; height: 760
    property string panel: "taskCenter"
    property int spaceIndex: 0
    property int barH: 38
    property bool softwareMode: true
    property bool reduceMotion: true
    property bool dark: false
    property bool taskCenterEnabled: true
    property bool taskSelectionValid: true
    property var taskOrigin: desk
    property bool inboxEnabled: false
    property string assetBase: Qt.resolvedUrl("../assets/")
    property color ink: "black"
    property color paper: "white"
    property color accent: "blue"
    property color muted: "gray"
    property color hover: "silver"
    property color line: "silver"
    property var overlayMap: ({scene:false})
    property var wallMap: null
    property var wishes: null
    property var widgets: null
    property var library: ({availableName:function(folder,title){return title}})
    function icon(name){return ""}
    property alias tasks: controller
    QtObject { id:systemServices; signal taskSessionInvalidated() }
    QtObject {
        id: fileIndex
        property bool online: true
        property string root: "/Pictures"
        property string grantId: "grant"
        property string revision: "revision"
        signal changed()
        signal results(string tag,var entries,string error)
        function directoryKey(path){return "folder"}
        function search(tag,query,root,image,version,review){}
    }
    QtObject {
        id: taskSession
        property bool available: true
        signal action(string name,string op)
        signal finished(string op,string status,int count)
        signal lost()
        function newId(){return "id"}
        function answer(status,count){}
        function request(op,task,revision){if(op==="search")action("index.search",op)}
        function clearImages(){}
        function stop(){}
        function thumbnail(ref){return assetBase+"symbols/fm-photo-light.svg"}
        function valid(ref){return true}
    }
    TaskController {id:controller}
    TaskCenter {id:sheet}

    TestCase {
        name:"TaskReview"
        when:windowShown
        function control(name){return findChild(sheet,"task-"+name)}
        function search(reasons,prompt){
            controller.submit(prompt || "找出差旅报销截图，整理成手记和核对清单")
            compare(controller.phase,"grant")
            compare(controller.items.length,0)
            controller.authorize()
            verify(!!controller.searchTag)
            var hits=reasons.map(function(reason,i){
                var name=i+".png"
                return {kind:"photo",path:"/Pictures/"+name,name:name,reason:reason,
                        sourceVersion:"v"+i,modified:1000+i,snippet:"excerpt-"+i}
            })
            fileIndex.results(controller.searchTag,hits,"")
            controller.preview()
            compare(controller.phase,"searching")
            taskSession.action("review.show","search")
            taskSession.finished("search","ok",hits.length)
            tryCompare(controller,"phase","select")
            tryCompare(control("results"),"count",hits.length)
            wait(1)
        }
        function cleanup(){
            controller.prepare("",[])
            fileIndex.revision="revision"
            desk.width=900;desk.dark=false
            wait(1)
        }
        function test_mixed(){
            search(["文件名","图片文字","图文语义"])
            compare(sheet.selectedCount,2)
            compare(sheet.suggestions,1)
            compare(sheet.height,494)
            verify(control("result-heading").text.indexOf("勾选")>=0)
            mouseClick(control("preview"))
            compare(controller.phase,"draft")
            compare(controller.references.length,2)
            compare(controller.labels.length,2)
            verify(controller.body.indexOf("2.png")<0 && controller.body.indexOf("excerpt-2")<0)
            mouseClick(control("back"))
            compare(sheet.selectedCount,2)
            mouseClick(control("select-all"))
            compare(sheet.selectedCount,3)
            mouseClick(control("select-all"))
            compare(sheet.selectedCount,0)
            verify(!control("preview").enabled)
        }
        function test_suggestions_only(){
            desk.width=390;desk.dark=true
            search(["图文语义","图片文字语义"])
            compare(sheet.selectedCount,0)
            verify(!control("preview").enabled)
            controller.preview()
            compare(controller.phase,"select")
            verify(!control("save").visible)
            compare(control("match-hint-0").text,"画面可能相关")
            compare(control("match-hint-1").text,"文字含义相近")
            mouseClick(control("item-1"))
            compare(sheet.selectedCount,1)
            verify(control("preview").enabled)
            mouseClick(control("preview"))
            compare(controller.phase,"draft")
            compare(controller.references.length,1)
            compare(controller.references[0].name,"1.png")
            verify(controller.body.indexOf("excerpt-1")>=0 && controller.body.indexOf("excerpt-0")<0)
            fileIndex.revision="changed"
            fileIndex.changed()
            compare(controller.phase,"error")
            compare(controller.references.length,0)
            verify(!control("save").visible)
        }
        function test_explicit_selection(){
            controller.prepare("",[{path:"/Pictures/chosen.png",root:fileIndex.root,grant:fileIndex.grantId,
                                indexRevision:fileIndex.revision,version:"0:1:10:1000000:0",directoryKey:"folder"}],"list")
            controller.submit(controller.selectionPrompt)
            controller.authorize()
            compare(controller.searchTag,"")
            taskSession.action("review.show","search")
            taskSession.finished("search","ok",1)
            compare(sheet.selectedCount,1)
            compare(sheet.suggestions,0)
            mouseClick(control("preview"))
            compare(controller.references.length,1)
            compare(controller.references[0].name,"chosen.png")
        }
        function test_browse_only(){
            search(["图文语义","文件名"],"找出差旅报销截图")
            verify(controller.searchOnly && !control("select-all").visible && !control("preview").visible)
            controller.setAll(true)
            verify(!controller.items[0].checked)
            controller.preview()
            compare(controller.phase,"select")
            compare(controller.references.length,0)
        }
    }
}
