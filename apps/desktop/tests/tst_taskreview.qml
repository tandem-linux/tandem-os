// QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software qmltestrunner -input tests/tst_taskreview.qml
// Exercise the real task controller and selection controls without an index,
// model, user files or a write-capable broker.
import QtQuick
import QtTest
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
    property bool ready:false
    property var wishes: listStore.item
    property bool assistantEnabled:false
    property QtObject widgets:QtObject{
        property var shown:[]
        function isPinned(id){return false}
    }
    property var library: noteStore.item || ({availableName:function(folder,title){return title}})
    QtObject {
        id:bridge
        property var blobs:({})
        property bool rejectList:false
        function read(key,fallback){return key in blobs?blobs[key]:fallback}
        function write(key,value){
            if(rejectList && key==="tandem.native.wishes.v1")return false
            blobs[key]=value
            return true
        }
    }
    Loader {id:noteStore;active:false;sourceComponent:Component{Library{}}}
    Loader {id:listStore;active:noteStore.active;sourceComponent:Component{WishStore{}}}
    function icon(name){return ""}
    property alias tasks: controller
    QtObject { id:systemServices; signal taskSessionInvalidated() }
    QtObject {
        id: fileIndex
        property bool online: true
        property string status: "offline"
        property string root: "/Pictures"
        property string grantId: "grant"
        property string revision: "revision"
        signal changed()
        signal results(string tag,var entries,string error)
        property string folderKey:"folder"
        property int searches:0
        function directoryKey(path){return folderKey}
        function search(tag,query,root,image,version,review){searches++}
    }
    QtObject {
        id: taskSession
        property bool available: true
        signal action(string name,string op)
        signal finished(string op,string status,int count)
        signal lost()
        property int serial:0
        property var requests:[]
        property string reply:""
        function newId(){return "00000000-0000-4000-8000-"+("000000000000"+(++serial)).slice(-12)}
        function answer(status,count){reply=status}
        function request(op,task,revision){
            requests=requests.concat([{op:op,task:task,revision:revision}])
            if(op==="search")action("index.search",op)
        }
        function clearImages(){}
        function stop(){}
        function thumbnail(ref){return assetBase+"symbols/fm-photo-light.svg"}
        function valid(ref){return fileIndex.online && !!fileIndex.grantId && !ref.manual &&
                                  ref.root===fileIndex.root}
        property int manualReads:0
        property bool sameFile:true
        function manualValid(ref){
            return sameFile && ref.manual===true && !("grant" in ref) && !("indexRevision" in ref) &&
                   ref.root==="/Home/Trip" && ref.directoryKey===fileIndex.folderKey
        }
        function manualThumbnail(ref){
            if(!manualValid(ref))return ""
            manualReads++
            return thumbnail(ref)
        }
    }
    TaskController {id:controller}
    TaskCenter {id:sheet}

    TestCase {
        name:"TaskReview"
        when:windowShown
        function control(name){return findChild(sheet,"task-"+name)}
        function clickPreview(){
            var button=control("preview")
            verify(button.visible && button.enabled)
            // The mock replies synchronously. Let the footer Row position
            // its newly visible button before QtTest maps the click.
            verify(waitForItemPolished(button.parent))
            mouseClick(button)
        }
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
            desk.panel="taskCenter"
            controller.planningAllowed=true
            controller.prepare("",[])
            control("prompt").clear()
            noteStore.active=false;bridge.blobs=({});bridge.rejectList=false
            taskSession.requests=[];taskSession.reply="";desk.inboxEnabled=false
            fileIndex.revision="revision"
            fileIndex.folderKey="folder";fileIndex.searches=0
            fileIndex.root="/Pictures";fileIndex.grantId="grant";fileIndex.online=true
            taskSession.sameFile=true;taskSession.manualReads=0;desk.taskSelectionValid=true
            desk.width=900;desk.dark=false;desk.taskOrigin=desk
            wait(1)
        }
        readonly property string namedPrompt:"查找差旅报销截图，整理成核对清单"
        readonly property var appChoice:({id:"net.example.Travel",name:"出行备忘",binding:"d".repeat(64)})
        function namedSearch(failure){
            desk.inboxEnabled=true
            var app=Object.assign({},appChoice)
            controller.prepare(namedPrompt,[],undefined,true,app)
            controller.submit(namedPrompt,app)
            app.binding="b".repeat(64)
            compare(controller.phase,"grant")
            compare(controller.checklistTarget,appChoice)
            if(failure==="authorization")fileIndex.revision="new"
            if(failure==="unavailable")desk.inboxEnabled=false
            controller.authorize()
            if(failure==="disconnect")taskSession.lost()
            else if(failure==="empty"){
                fileIndex.results(controller.searchTag,[],"")
                taskSession.finished("search","empty",0)
            }
            compare(controller.phase,"error")
            compare(controller.grant,"")
            compare(controller.permit,"")
            compare(controller.items.length,0)
            compare(controller.checklistTarget,null)
            tryCompare(control("prompt"),"text",namedPrompt)
            var label=control("retry-target")
            verify(label.visible && label.text.includes(appChoice.name) && label.text.includes(appChoice.id))
            verify(!label.text.includes(appChoice.binding))
            verify(!control("review-inbox").visible && !control("save").visible)
        }
        function retry(){
            var button=control("submit")
            verify(button.visible && button.enabled && waitForItemPolished(button.parent))
            mouseClick(button)
        }
        function test_named_search_retry_data(){
            return [{tag:"empty"},{tag:"authorization"},{tag:"disconnect"},{tag:"unavailable"}]
        }
        function test_named_search_retry(data){
            noteStore.active=true
            namedSearch(data.tag)
            var calls=taskSession.requests.length
            compare(calls,data.tag==="authorization" || data.tag==="unavailable"?0:1)
            if(!desk.inboxEnabled){
                retry()
                compare(controller.phase,"error")
                verify(control("retry-target").visible)
                desk.inboxEnabled=true
            }
            retry()
            compare(controller.phase,"grant")
            compare(taskSession.requests.length,calls)
            compare(controller.checklistTarget,appChoice)
            verify(control("grant-detail").text.includes(appChoice.name))
            controller.authorize()
            compare(fileIndex.searches,calls+1)
            if(calls){
                verify(controller.revision!==taskSession.requests[0].revision)
                verify(controller.task!==taskSession.requests[0].task)
            }
            fileIndex.results(controller.searchTag,[{path:"/Pictures/1.png",name:"1.png",modified:1000,
                kind:"photo",sourceVersion:"v1",reason:"文件名"}],"")
            taskSession.action("review.show","search")
            taskSession.finished("search","ok",1)
            clickPreview()
            verify(control("save-detail").text.includes(appChoice.name))
            compare(wishes.taskList(controller.task),null)
            controller.save("行程")
            taskSession.action("lists.create","create_list")
            compare(taskSession.reply,"created")
            taskSession.action("lists.get_status","create_list")
            taskSession.finished("create_list","created",0)
            compare(controller.phase,"saved")
            compare(controller.retryTarget,null)
            compare(controller.recent.checklistTarget,appChoice)
            verify(control("review-inbox").visible)
            compare(taskSession.requests.length,calls+2)
            mouseClick(control("restart"))
            compare(controller.phase,"idle")
            verify(!control("retry-target").visible)
        }
        function test_named_search_dropped_data(){
            return [{tag:"edit"},{tag:"example"},{tag:"close"},{tag:"history"}]
        }
        function test_named_search_dropped(data){
            if(data.tag==="history"){
                noteStore.active=true
                for(var n=0;n<2;n++)verify(!!wishes.createTaskList(taskSession.newId(),"旧清单"+n,["旧内容"]))
            }
            namedSearch("empty")
            if(data.tag==="edit"){
                control("prompt").insert(0,"新")
                control("prompt").remove(0,1)
                compare(control("prompt").text,namedPrompt)
            }else if(data.tag==="example"){
                mouseClick(control("example-both"))
            }else if(data.tag==="history"){
                verify(!sheet.showReceipt && control("history").visible)
                sheet.showHistory()
                sheet.pickReceipt(0)
                verify(sheet.showReceipt && !controller.retryTarget)
            }else{
                desk.panel=""
                compare(controller.prompt,"")
                desk.panel="taskCenter"
                controller.prepare(namedPrompt,[])
            }
            if(data.tag==="edit" || data.tag==="example")verify(controller.error.includes("已取消核对"))
            verify(!control("retry-target").visible)
            retry()
            compare(controller.phase,"grant")
            verify(!controller.inboxStep && !controller.checklistTarget)
            verify(!control("grant-detail").text.includes(appChoice.name))
            compare(taskSession.requests.length,1)
        }
        function test_disabled_entry_and_repeated_requests(){
            controller.planningAllowed=false
            verify(control("planning-off").visible)
            verify(control("open-settings").visible)
            verify(!control("prompt").visible && !control("submit").visible && !control("configure").visible)
            for(var i=0;i<2;i++){
                controller.prepare("截图",[{path:"/fixture.png"}])
                controller.submit("查找全部图片")
                controller.authorize()
                compare(controller.phase,"idle")
                compare(controller.selection.length,0)
                compare(controller.prompt,"")
            }
            compare(fileIndex.searches,0)
            compare(taskSession.manualReads,0)
            controller.planningAllowed=true
            verify(control("prompt").visible && control("submit").visible)
            search(["文件名"])
        }
        function test_mixed(){
            search(["文件名","图片文字","图文语义"])
            compare(sheet.selectedCount,2)
            compare(sheet.suggestions,1)
            compare(sheet.height,494)
            verify(control("result-heading").text.indexOf("勾选")>=0)
            clickPreview()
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
            clickPreview()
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
            clickPreview()
            compare(controller.references.length,1)
            compare(controller.references[0].name,"chosen.png")
        }
        function manualRef(){
            return {manual:true,path:"/Home/Trip/one.png",root:"/Home/Trip",
                    version:"0:1:10:1000000:0",directoryKey:"folder"}
        }
        function prepareManual(){
            fileIndex.root="";fileIndex.grantId="";fileIndex.online=false
            controller.prepare("",[manualRef()],"both")
            controller.submit(controller.selectionPrompt)
            compare(controller.phase,"grant")
            verify(control("grant-detail").text.indexOf("不建立索引")>=0)
            compare(taskSession.manualReads,0)
            compare(controller.grant,"")
            compare(controller.indexRevision,"")
        }
        function test_manual_review(){
            prepareManual()
            // An unrelated index coming online cannot change the selection.
            fileIndex.online=true;fileIndex.root="/Pictures";fileIndex.grantId="other"
            fileIndex.changed()
            compare(controller.phase,"grant")
            controller.authorize()
            compare(taskSession.manualReads,1)
            compare(fileIndex.searches,0)
            compare(controller.searchTag,"")
            taskSession.action("review.show","search")
            taskSession.finished("search","ok",1)
            compare(sheet.selectedCount,1)
            sheet.showPicture(0)
            verify(sheet.previewing)
            sheet.closePicture()
            clickPreview()
            compare(controller.phase,"draft")
            verify(controller.validProposal())
            var saved=controller.references[0]
            compare(saved.name,"one.png")
            for(var key of ["manual","indexRevision","grant","preview"])verify(!(key in saved))
            verify(!taskSession.valid(saved) && !taskSession.manualValid(saved))
            verify(!controller.validSource(Object.assign({},saved,{path:"/Home/Trip/two.png"})))
            taskSession.sameFile=false
            verify(!controller.validProposal())
            taskSession.sameFile=true;desk.taskSelectionValid=false
            verify(!controller.validProposal())
        }
        function test_interrupted_pair_data(){
            return [{tag:"write-rejected"},{tag:"disconnect"},{tag:"lost-after-commit"},
                    {tag:"note-taken-over"},{tag:"source-revoked"},{tag:"repair-rejected"},
                    {tag:"edited-during-repair"}]
        }
        function test_interrupted_pair(data){
            // Actual stores and review controls, isolated persistence. The
            // broker callbacks stop at a known boundary between the writes.
            noteStore.active=true
            verify(!!library.ready && !!wishes.savedPayload)
            prepareManual()
            controller.authorize()
            taskSession.action("review.show","search")
            taskSession.finished("search","ok",1)
            clickPreview()
            var id=controller.task, oldRevision=controller.revision
            controller.save("行程")
            compare(controller.phase,"saving")
            taskSession.action("notes.create_draft","create_both")
            compare(taskSession.reply,"created")
            var note=controller.noteId, original=bridge.blobs[library.storageKey]
            verify(!!note && library.taskUndoable(note))
            taskSession.action("notes.get_status","create_both")
            compare(taskSession.reply,"created")
            if(data.tag==="lost-after-commit"){
                taskSession.action("lists.create","create_both")
                compare(taskSession.reply,"created")
                taskSession.lost()
                compare(controller.phase,"saved")
                compare(controller.recent.output,"both")
                verify(!control("resume-list").visible && control("open-list").visible)
                return
            }
            if(data.tag==="note-taken-over"){
                verify(library.rename(note,"用户改名"))
                taskSession.lost()
                verify(!control("resume-list").visible)
                controller.continueList()
                compare(controller.permit,"")
                compare(library.get(note).name,"用户改名")
                compare(wishes.taskList(id),null)
                return
            }
            // A newer receipt must never win over the original task ID.
            wait(2)
            var other=taskSession.newId()
            verify(!!wishes.createTaskList(other,"后来保存",["其他"]))
            if(data.tag==="write-rejected"){
                bridge.rejectList=true
                taskSession.action("lists.create","create_both")
                compare(taskSession.reply,"failed")
                taskSession.finished("create_both","failed",0)
                compare(controller.error,wishes.taskListError)
                verify(!!controller.error)
            }else if(data.tag==="source-revoked"){
                fileIndex.root="/Home";fileIndex.changed()
            }else taskSession.lost()
            compare(controller.phase,"saved")
            compare(controller.history[0].taskId,other)
            compare(controller.recent.taskId,id)
            compare(controller.recent.id,note)
            verify(sheet.partial && control("resume-list").visible && control("open-note").visible)
            compare(control("finish").text,"关闭")
            verify(!control("submit").visible && !control("open-list").visible && !control("save").visible)
            compare(controller.permit,"")
            compare(controller.grant,"")
            compare(desk.taskOrigin,null)
            compare(controller.selection.length,0)
            compare(controller.references.length,0)
            compare(controller.items.length,0)
            compare(wishes.taskList(id),null)
            bridge.rejectList=false
            taskSession.action("lists.create","create_both")
            compare(taskSession.reply,"stale")
            compare(wishes.taskList(id),null)
            desk.taskSelectionValid=false;taskSession.sameFile=false
            tryVerify(function(){return control("resume-list").activeFocus})
            mouseClick(control("resume-list"))
            compare(controller.phase,"draft")
            verify(controller.resuming && controller.body.indexOf("one.png")>=0)
            verify(!control("back").visible && !control("review-inbox").visible)
            compare(controller.task,id)
            verify(controller.revision!==oldRevision)
            compare(taskSession.requests.length,2)
            compare(wishes.taskList(id),null)
            tryCompare(control("title"),"activeFocus",true)
            compare(control("title").text,"行程")
            compare(control("save").text,"确认补建清单")
            verify(control("save").enabled && waitForItemPolished(control("save").parent))
            if(data.tag==="edited-during-repair"){
                verify(library.rename(note,"保留我的标题"))
                mouseClick(control("save"))
                compare(taskSession.requests.length,2)
                compare(controller.permit,"")
                verify(!control("resume-list").visible)
                compare(library.get(note).name,"保留我的标题")
                compare(wishes.taskList(id),null)
                return
            }
            mouseClick(control("save"))
            compare(taskSession.requests.length,3)
            compare(taskSession.requests[2].op,"status")
            taskSession.action("notes.get_status","status")
            taskSession.finished("status","created",0)
            compare(taskSession.requests[3].op,"resume_list")
            taskSession.action("lists.get_status","resume_list")
            compare(taskSession.reply,"missing")
            taskSession.action("notes.get_status","resume_list")
            compare(taskSession.reply,"created")
            bridge.rejectList=data.tag==="repair-rejected"
            taskSession.action("lists.create","resume_list")
            if(bridge.rejectList){
                compare(taskSession.reply,"failed")
                taskSession.finished("resume_list","failed",0)
                compare(controller.phase,"saved")
                compare(controller.error,wishes.taskListError)
                compare(controller.recent.taskId,id)
                verify(sheet.partial && control("resume-list").visible)
                compare(controller.permit,"")
                compare(taskSession.requests.length,4)
                compare(wishes.taskList(id),null)
                compare(bridge.blobs[library.storageKey],original)
                controller.selectReceipt(other)
                compare(controller.error,"")
                return
            }
            compare(taskSession.reply,"created")
            taskSession.action("lists.get_status","resume_list")
            taskSession.finished("resume_list","created",0)
            compare(controller.phase,"saved")
            compare(control("finish").text,"完成")
            compare(controller.recent.output,"both")
            compare(controller.recent.id,note)
            compare(controller.recent.listId,wishes.taskList(id).id)
            verify(!control("resume-list").visible)
            compare(bridge.blobs[library.storageKey],original)
            compare(wishes.taskList(other).title,"后来保存")
            verify(taskSession.requests.every(function(r){return r.task===id}))
            compare(taskSession.manualReads,1)
            compare(fileIndex.searches,0)
        }
        function test_manual_revoke_before_read(){
            prepareManual()
            fileIndex.folderKey="replacement"
            controller.authorize()
            compare(controller.phase,"error")
            compare(taskSession.manualReads,0)
            compare(fileIndex.searches,0)
        }
        function test_manual_scope_changed(){
            prepareManual()
            fileIndex.root="/Home";fileIndex.changed()
            compare(controller.phase,"error")
            controller.authorize()
            compare(taskSession.manualReads,0)
        }
        function test_no_downgrade(){
            var indexed={path:"/Pictures/one.png",root:fileIndex.root,grant:fileIndex.grantId,
                         indexRevision:fileIndex.revision,version:"0:1:10:1000000:0",directoryKey:"folder"}
            controller.prepare("",[manualRef(),indexed])
            controller.submit(controller.selectionPrompt)
            compare(controller.phase,"error")
            controller.prepare("",[indexed])
            controller.submit(controller.selectionPrompt)
            compare(controller.phase,"grant")
            fileIndex.online=false;fileIndex.root="";fileIndex.grantId="";fileIndex.changed()
            compare(controller.phase,"error")
            controller.submit(controller.selectionPrompt)
            compare(controller.phase,"error")
            controller.authorize()
            compare(taskSession.manualReads,0)
            compare(fileIndex.searches,0)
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
