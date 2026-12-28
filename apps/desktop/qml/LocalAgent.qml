import QtQuick
import QtQuick.Controls
import QtQuick.Window
import "TaskIntent.js" as Intent
import "TaskPlan.js" as Plan
import "TaskGoal.js" as Goal
import "PairLaunch.js" as Pair
import "ChecklistTarget.js" as Target

Glass {
    id: sheet
    objectName: "local-assistant-sheet"
    anchors.horizontalCenter: parent.horizontalCenter
    y: desk.barH + Math.round(desk.clamp(desk.height*.072, 16, 72))
    width: Math.min(556, desk.width-32)
    height: busy ? 214 : reminder.showing ? reminder.y+reminder.height+20 :
            audio.showing ? audio.y+audio.height+20 :
            notes.showing ? notes.y+notes.height+20 :
            proposal ? options.y + options.height + 18 : hint.y + hint.height + 20
    radius: 26
    blur: 28
    shade: 1.4
    texture: desk.overlayMap.scene ? desk.overlayMap : desk.wallMap
    tint: desk.dark ? "#ed192330" : "#e9f5f9ff"
    enabled: visible

    readonly property bool busy: windowActions.localBusy === true
    readonly property int pid: busy ? windowActions.pairingPid : 0
    readonly property string task: windowActions.localTask || ""
    readonly property bool photos: task==="album" || task==="split-album"
    readonly property color blue: desk.dark ? "#accfff" : "#285e9e"
    property bool granted: false
    property int reviewed: 0
    property string feedback: ""
    readonly property bool modelReady: windowActions.localAvailable===true
    readonly property bool imageReady: desk.tasks.available
    readonly property bool canSubmit: desk.localPlanning && (audio.available || reminder.available ||
        desk.renameEnabled || desk.taskCenterEnabled || (modelReady && windowActions.canHost))
    property var origin: null
    property double epoch: -1
    property double renameEpoch: -1
    property var listOrigin:null
    property var listRecord:null
    property string lastTask:""
    property var proposal:null
    readonly property bool noteSelection:notes.bound
    property var appLookup:null
    readonly property var checklistChannel:desk.inbox.channel
    readonly property bool indexOnline: typeof fileIndex!=="undefined" && !!fileIndex && fileIndex.online
    readonly property bool indexReady: indexOnline && !!fileIndex.root && !!fileIndex.grantId
    function sameList(){
        return !!listOrigin && listOrigin===currentList() &&
           desk.wishes.records[listOrigin.appId]===listRecord &&
           !desk.wishes.taskEditors.some(function(e){return e.id===sheet.listOrigin.appId && !!e.editor})
    }
    // No paths, OCR results or task contents enter the planner. Only a live
    // view can provide the references, after the user has picked an output.
    function propose(apps){
        return Goal.propose(field.text,{
            images:desk.taskCenterEnabled,index:indexReady,indexOnline:indexOnline,inbox:desk.inboxEnabled,
            apps:apps,manual:manualSelection,noteSelection:notes.bound,
            selected:bound && origin.taskScopeCurrent()?origin.taskSelection.length:0,
            hasSelection:!!origin && !!origin.selected.length,currentList:sameList()
        },Intent.route,Plan.plan)
    }
    function offerGoal(){
        if(!desk.localPlanning || !visible || busy || desk.panel!=="assistant" || field.text.length>160)return false
        if(appLookup)return true
        var pair=Pair.preview(field.text,desk,Date.now())
        if(pair){
            if(!modelReady){
                feedback="准备分屏需要先安装本机模型。"
                return true
            }
            feedback=pair.error || ""
            if(!pair.error)proposal=pair
            return true
        }
        if(Goal.asksDeliveries(field.text)){
            if(!Window.active || !sameList())
                feedback="请先打开要查看的清单，完成编辑后再打开助手。"
            else if(!desk.deliveries.forList(listRecord))
                feedback="这份清单还没有保存的交付记录。"
            else if(!desk.deliveries.showList(listOrigin,listRecord))
                feedback="清单或记录已变化，请重新核对。"
            return true
        }
        if(Goal.needsApps(field.text)){
            if(!desk.inboxEnabled || !desk.inbox.canSwitch || !Window.active){
                feedback="当前无法查找清单应用。请稍后再试。"
                return true
            }
            // No request text or document is sent when inspecting packages.
            appLookup={text:field.text,focus:desk.active,space:desk.spaceIndex,
                       grant:indexReady?fileIndex.grantId:"",revision:indexReady?fileIndex.revision:"",
                       selected:bound,hasList:sameList(),noteSelection:notes.bound}
            feedback="正在核对已安装的清单应用…"
            checklistChannel.discoverApps()
            return true
        }
        return showPlan(null)
    }
    function cancelLookup(){
        if(!appLookup)return
        appLookup=null
        checklistChannel.stop()
    }
    readonly property bool lookupCurrent:!appLookup || (visible && !busy && Window.active &&
        desk.panel==="assistant" && desk.inboxEnabled && desk.active===appLookup.focus &&
        desk.spaceIndex===appLookup.space && appLookup.text===field.text &&
        appLookup.grant===(indexReady?fileIndex.grantId:"") &&
        appLookup.revision===(indexReady?fileIndex.revision:"") &&
        appLookup.selected===bound && appLookup.hasList===sameList() && appLookup.noteSelection===notes.bound)
    onLookupCurrentChanged:{
        if(!lookupCurrent && appLookup){
            var revoked=appLookup
            revoked.invalid=true
            Qt.callLater(function(){
                if(revoked===sheet.appLookup){sheet.cancelLookup();sheet.staleGoal()}
            })
        }
    }
    Connections {
        target:sheet.checklistChannel
        ignoreUnknownSignals:true
        function onDiscovered(rows){
            if(!sheet.appLookup)return
            if(sheet.appLookup.invalid || !sheet.lookupCurrent){
                sheet.cancelLookup()
                return sheet.staleGoal()
            }
            sheet.appLookup=null
            var apps=[]
            for(var i=0;rows && i<rows.length;i++){
                var row=rows[i]
                if(row.id==="org.example.Inbox" && row.name==="本机待办")
                    apps.push({id:row.id,name:row.name,binding:row.binding})
                else {
                    var app={id:row.id,name:row.name,binding:row.binding}
                    if(!Target.valid(app))continue
                    // Only this proposal sees the capability. TaskGoal projects the saved identity.
                    if(row.read_copy===true)app.read_copy=true
                    apps.push(app)
                }
            }
            if(!sheet.showPlan(apps))sheet.staleGoal()
        }
        function onResult(status,total){
            if(!sheet.appLookup)return
            sheet.cancelLookup()
            sheet.feedback="未能核对应用，请重新分析。"
        }
    }
    function showPlan(apps){
        var result=propose(apps)
        if(!result)return false
        feedback=""
        if(!result.choices.length){
            proposal=null
            feedback=result.question
            return true
        }
        var kind=result.choices[0].intent.kind
        proposal={text:field.text,plan:result,kind:kind,apps:apps,focus:desk.active,space:desk.spaceIndex,
                  grant:indexReady?fileIndex.grantId:"",revision:indexReady?fileIndex.revision:""}
        return true
    }
    readonly property bool preparingPair: !!proposal && proposal.kind==="prepare-pair"
    Timer {
        interval:30000;running:sheet.preparingPair
        onTriggered:if(sheet.preparingPair)sheet.staleGoal()
    }
    Connections {
        target:systemServices
        function onTaskSessionInvalidated(){
            if(sheet.preparingPair)sheet.staleGoal()
            if(notes.ticket)notes.cancel("本次授权已结束，请重新选择手记文字。")
        }
    }
    readonly property bool planCurrent: !proposal || (proposal.kind==="prepare-pair" ?
        Pair.current(proposal,desk) : desk.taskCenterEnabled && !busy && Window.active &&
        desk.active===proposal.focus && desk.spaceIndex===proposal.space &&
        (proposal.kind==="note-list" ? notes.bound :
         proposal.kind==="inbox-current" ? sameList() :
         proposal.kind==="selection" && manualSelection ? origin.taskScopeCurrent() :
         indexReady && proposal.grant===fileIndex.grantId && proposal.revision===fileIndex.revision &&
         (proposal.kind==="search" || (bound && origin.taskScopeCurrent()))))
    function staleGoal(){
        feedback=preparingPair ? "窗口或选图已变化，或预览已过期。请重新分析。" :
            "选区、清单或可用服务已变化，请重新打开助手。"
        proposal=null
    }
    onPlanCurrentChanged:{
        if(!planCurrent && visible && proposal){
            // Revoke immediately, even if focus comes back before the next
            // event. Clear outside the binding that reads the same proposal.
            var revoked=proposal
            revoked.invalid=true
            Qt.callLater(function(){if(sheet.proposal===revoked)sheet.staleGoal()})
        }
    }
    function chooseGoal(id){
        if(!desk.localPlanning || !proposal || !visible || busy || desk.panel!=="assistant")return
        if(proposal.invalid || !planCurrent || field.text!==proposal.text)return staleGoal()
        if(preparingPair){
            if(id!=="open-pair")return
            var accepted=proposal
            proposal=null
            var ready=Pair.confirm(accepted,desk,fileOps,Date.now())
            field.forceActiveFocus()
            if(!ready || !visible || !desk.canPreparePair){
                feedback="窗口或选图已变化，未申请分屏。请重新分析。"
                return
            }
            windowActions.askPreparedPair(accepted.action.photos)
            return
        }
        var candidate=proposal.plan.choices.find(function(c){return c.id===id})
        var current=propose(proposal.apps)
        var choice=current && current.choices.find(function(c){return c.id===id})
        if(!choice || !candidate || JSON.stringify(choice)!==JSON.stringify(candidate))return staleGoal()
        var intent=choice.intent
        proposal=null
        if(intent.kind==="note-list")notes.offer(intent)
        else if(intent.kind==="inbox-current")continueTask(intent)
        else if(intent.kind==="selection")forSelection(intent.output,true,intent.inbox,intent.checklistTarget)
        else if(intent.kind==="search")desk.openTasks(intent.prompt,[],undefined,true,intent.inbox,intent.checklistTarget)
    }
    function latest(){
        var history=desk.tasks.history
        return history.length?history[0].taskId:""
    }
    function currentList(){
        var f=desk.active
        if(!f || !desk.inboxEnabled || !desk.wishes.isTaskList(f.appId) || f.closing ||
           !f.visible || f.minimized || f.parked || f.space!==desk.spaceIndex)return null
        var row=desk.wishes.records[f.appId]
        return row.taskStatus==="undone"?null:f
    }
    function continueTask(intent){
        if(intent.kind==="resume-task"){
            if(!desk.taskCenterEnabled || !lastTask || latest()!==lastTask){
                feedback="没有可继续的上次任务，请打开任务中心查看保存记录。"
                return
            }
            var id=lastTask
            desk.openTasks("",[])
            if(desk.panel==="taskCenter")desk.tasks.resumeReceipt(id)
            return
        }
        if(!sameList()){
            feedback="请先打开要核对的任务清单，完成编辑后再打开助手。"
            return
        }
        desk.openInbox(listOrigin.appId,intent.checklistTarget)
    }
    readonly property bool renameBound: !!origin && desk.taskView===origin && origin.renameScope &&
                                        origin.renameEpoch===renameEpoch && !!origin.renameSelection.length
    readonly property bool bound: !!origin && desk.taskView===origin && origin.taskEpoch===epoch &&
                                   !!origin.taskSelection.length
    // Keep a selection request scoped even if the folder or its selection
    // changed. forSelection validates the original references at submit time.
    readonly property bool hasFileSelection: !!origin && !!origin.selected.length
    readonly property string pictureSource: hasFileSelection ? "把选中的图片" : "找出差旅报销截图，"
    readonly property bool manualSelection: bound && !!origin && !!origin.taskSelection[0] &&
                                            origin.taskSelection[0].manual===true
    readonly property bool supported: desk.active && ["files","notes","settings","studio"].indexOf(desk.active.appId)>=0
    function suggest(text){
        field.text=text
        feedback=""
        field.forceActiveFocus()
        field.selectAll()
    }
    function planReminder(link){
        if(!visible || !reminder.available || !desk.widgets.reminderSource(link))return false
        reminder.selectedSource=link
        suggest("明天早上九点提醒我继续这项任务")
        return true
    }
    function forSelection(output,review,inbox,target){
        if(!bound || !origin.verifyTaskSelection()){
            feedback="请先在「文件」的个人文件夹中直接选中图片，再打开助手。本次没有搜索其他图片。"
            return
        }
        desk.openTasks("",origin.taskSelection,output,review,inbox,target)
    }
    function fileAction(intent){
        var moving=intent.kind==="move" || intent.kind==="move-undo"
        if(!desk.renameEnabled || (moving && !desk.moveAvailable)){
            feedback=moving?"当前无法移动文件，请检查本机文件服务。":"当前无法批量改名，请先结束其他操作。"
            return
        }
        var undo=intent.kind==="rename-undo" || intent.kind==="move-undo"
        if(!undo && !renameBound){
            feedback="请在「文件」中打开个人目录下的同一个文件夹，重新选中 1 至 32 个普通文件。不能选择隐藏文件、链接或搜索结果。"
            return
        }
        desk.openRename(origin,intent.prefix || "",undo,moving?(undo?"history":intent.destination):"")
    }
    function parseRequest(){
        // Keep one extra character in the field so pasting an overlong mixed
        // request cannot silently truncate it into a valid command.
        if(field.text.length>160)return {kind:"reject",error:"请将请求缩短到 160 字以内"}
        return Intent.route(field.text,Plan.plan)
    }
    function submit(){
        if(visible && desk.panel==="assistant" && !busy && canSubmit && field.text.trim()){
            if(proposal || appLookup || reminder.showing || audio.showing || notes.showing ||
               reminder.offer(field.text) || audio.offer(field.text) || offerGoal())return
            var intent=parseRequest()
            if(intent.kind==="reject"){feedback=intent.error;return}
            if(intent.kind==="inbox-current" || intent.kind==="resume-task"){continueTask(intent);return}
            if(["rename","rename-undo","move","move-undo"].indexOf(intent.kind)>=0){fileAction(intent);return}
            if(intent.kind==="search" || intent.kind==="selection"){
                if(!desk.taskCenterEnabled){feedback="任务中心暂不可用，请先结束其他连接";return}
                if(intent.kind==="selection")forSelection(intent.output,true,intent.inbox)
                else desk.openTasks(intent.prompt,[],undefined,true)
                return
            }
            if(intent.kind!=="window" || !modelReady || !windowActions.canHost){
                feedback=modelReady ? windowActions.hostStatus : "窗口助手需要安装本机模型，请使用下方可离线运行的任务。"
                return
            }
            if(!supported || desk.stage){
                feedback=desk.stage ? "请关闭台前调度后再试" : "请先打开文件、手记、设置或许愿画室"
                return
            }
            feedback=""
            windowActions.askLocal(field.text)
        }
    }
    onVisibleChanged: {
        cancelLookup()
        reminder.reset()
        audio.reset()
        notes.reset()
        proposal=null
        if(visible){
            notes.capture()
            listOrigin=currentList()
            listRecord=listOrigin?desk.wishes.records[listOrigin.appId]:null
            lastTask=latest()
            reminder.lastSource=lastTask?reminder.reference(desk.tasks.history[0]):null
            origin=desk.taskView
            epoch=origin?origin.taskEpoch:-1
            renameEpoch=origin?origin.renameEpoch:-1
            granted=false; feedback=""; field.clear()
            field.forceActiveFocus()
        }else{
            listOrigin=null;listRecord=null;lastTask=""
            reminder.lastSource=null
            reminder.selectedSource=null
            origin=null;epoch=-1;renameEpoch=-1
            if(busy && !granted)windowActions.stopHost()
            field.clear()
        }
    }
    onBusyChanged: {
        if(visible && !busy && !granted){
            if(!feedback)feedback=windowActions.hostStatus
            field.forceActiveFocus()
        }
    }
    onPidChanged: { reviewed=0; gate.stop(); if(visible && pid>0)gate.restart() }
    Timer {id:gate;interval:700;onTriggered:if(sheet.visible)sheet.reviewed=sheet.pid}
    Connections {
        target: windowActions
        function onLocalNotice(message){
            if(sheet.visible)sheet.feedback=message
            else desk.toast(message)
        }
    }
    MouseArea {anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true}
    Row {
        x:24; y:20; height:26; spacing:10
        Mark {name:"brand";size:24;anchors.verticalCenter:parent.verticalCenter}
        Caption {text:"本机助手";strong:true;px:17;height:parent.height}
        Caption {visible:sheet.width>=378;text:notes.showing?"手记选区":audio.showing?"默认音频输出":reminder.showing?"本机日历":sheet.pid>0 ? "申请连接" :
            sheet.preparingPair || sheet.task?"窗口布局":sheet.modelReady?"Qwen3  ·  离线":"离线任务";px:13;color:desk.muted;height:parent.height}
    }
    // The fallback editor uses the same selection guard as direct dispatch.
    TaskButton {
        objectName:"local-assistant-tasks"
        visible:desk.tasks.available && !sheet.busy && !sheet.proposal && !reminder.showing && !audio.showing && !notes.showing && sheet.width>=380
        enabled:desk.taskCenterEnabled
        x:sheet.width-width-60;y:16;height:32;subtle:true;foreground:sheet.blue
        text:!field.text.trim() && sheet.bound?"整理选图":"任务中心"
        onClicked:{
            if(!desk.localPlanning || !visible || sheet.proposal || sheet.appLookup || reminder.offer(field.text) ||
               audio.offer(field.text) || sheet.offerGoal())return
            if(!field.text.trim()){
                if(sheet.origin && sheet.epoch>=0 && sheet.bound)sheet.forSelection("note",false)
                else desk.openTasks()
                return
            }
            var intent=sheet.parseRequest()
            if(["rename","rename-undo","move","move-undo"].indexOf(intent.kind)>=0)sheet.fileAction(intent)
            else if(intent.kind==="selection")sheet.forSelection(intent.output,false,intent.inbox)
            else if(intent.kind==="inbox-current" || intent.kind==="resume-task")sheet.continueTask(intent)
            else if(intent.kind==="reject")sheet.feedback=intent.error
            else desk.openTasks(intent.kind==="search"?intent.prompt:field.text.trim(),[])
        }
    }
    TileButton {
        objectName:"local-assistant-close"
        x:parent.width-52; y:17; height:32; width:32; radius:16
        symbol:"close";symbolSize:16;Accessible.name:"取消"
        onClicked:desk.dismiss()
    }
    VolumeReview {
        id:audio
        x:22;y:62;width:parent.width-44
        onHint:sheet.feedback=message
        onBack:field.forceActiveFocus()
    }
    ReminderReview {
        id:reminder
        x:22;y:62;width:parent.width-44
        onHint:sheet.feedback=message
        onBack:{if(clearText)field.clear();field.forceActiveFocus()}
    }
    NoteListReview {
        id:notes
        x:22;y:62;width:parent.width-44
        availableHeight:Math.min(450,desk.height-sheet.y-y-36)
        onBack:(message)=>{
            if(!sheet.visible)return
            sheet.feedback=message || "如需重新整理，请回到手记重新选择文字。"
            field.forceActiveFocus()
        }
    }
    Item {
        anchors.fill:parent
        visible:!sheet.busy && !reminder.showing && !audio.showing && !notes.showing
        enabled:visible
        Rectangle {
            x:22;y:60;width:parent.width-44;height:54;radius:16
            color:desk.dark ? "#940f1725" : "#cfffffff"
            border.color:field.activeFocus ? desk.accent : desk.line
            TextField {
                id:field
                objectName:"local-assistant-input"
                x:14;width:parent.width-108;height:parent.height
                font.pixelSize:16; padding:0; maximumLength:161;selectByMouse:true
                color:desk.ink;selectionColor:desk.accent;placeholderTextColor:desk.muted
                background:null
                placeholderText:notes.bound ? "把手记选中的文字整理成清单" : sheet.renameBound || (!sheet.imageReady && desk.renameAvailable) ?
                    "给选中的文件加上前缀「差旅-」" : sheet.imageReady ?
                    (sheet.modelReady?"查找图片、整理手记，或调整窗口":"查找图片、整理手记或清单"):"想怎么整理桌面？"
                Accessible.name:placeholderText
                onAccepted:sheet.submit()
                onTextChanged:{sheet.cancelLookup();sheet.proposal=null;sheet.feedback=""}
            }
            TileButton {
                objectName:"local-assistant-submit"
                x:parent.width-82;y:8;width:74;height:38;radius:11
                text:"分析";bold:true;selected:true;activeColor:hovered ? "#245eac" : "#356eb6"
                enabled:sheet.canSubmit && !!field.text.trim() && !sheet.proposal && !sheet.appLookup
                onClicked:sheet.submit()
            }
        }
        GoalReview {
            id:options
            x:22;y:126;width:parent.width-44
            availableHeight:desk.height-sheet.y-y-36
            plan:sheet.proposal?sheet.proposal.plan:null
            onPicked:choiceId=>sheet.chooseGoal(choiceId)
            onBack:{sheet.proposal=null;field.forceActiveFocus()}
        }
        Row {
            id:windowSuggestions
            x:22;y:126;spacing:8;visible:sheet.modelReady && !sheet.proposal
            Repeater {
                model:[["查看窗口","看看当前窗口"],["左右分屏",desk.lookup("notes")?"把文件和手记并排显示":"打开文件和手记，左右分屏"],
                       ["临时相册","把选中的照片做成相册"],["分屏和相册","把文件和手记左右分屏，用选中的照片做一个临时相册"]]
                TileButton {
                    height:31;radius:11;px:13;text:modelData[0];fg:sheet.blue
                    width:Math.min(implicitWidth,(sheet.width-68)/4)
                    base:desk.dark ? "#19b9d9ff" : "#12436cb0";over:desk.hover
                    onClicked:sheet.suggest(modelData[1])
                }
            }
        }
        Flow {
            id:taskSuggestions
            x:22;y:windowSuggestions.visible?164:126;spacing:8;visible:sheet.imageReady && !sheet.proposal
            width:parent.width-44
            Repeater {
                model:(notes.bound?[["选区转清单","把手记选中的文字整理成清单","note-list"]]:
                       [["手记和清单",sheet.pictureSource+"整理成手记和核对清单","both"],
                       ["查找上周图片","查找上周的图片","search"],
                       sheet.hasFileSelection?["整理选图","把选中的图片整理成核对清单","selected"]:
                                   ["整理成清单","找出差旅报销截图，整理成核对清单","list"]])
                    .concat(desk.inboxEnabled?[["本机待办",notes.bound?"把手记选中的文字加入本机待办":
                        sheet.listOrigin?"把当前清单的未完成项加入本机待办":
                        sheet.pictureSource+"整理成手记和核对清单，再把未完成项加入本机待办","inbox"]]:[])
                    .concat(sheet.lastTask?[["继续上次任务","继续上次任务","resume"]]:[])
                    .concat(!notes.bound && (sheet.bound || desk.inboxEnabled)?[["先看方案",
                        sheet.origin && sheet.origin.selected.length?"帮我整理一下":sheet.listOrigin?"把未完成项加入本机待办":
                        "把差旅报销截图加入本机待办","plan"]]:[])
                    .concat(desk.inboxEnabled && desk.inbox.canSwitch?[["清单应用",
                        notes.bound?"把手记选中的文字交给清单应用":
                        sheet.listOrigin?"把当前清单交给清单应用":
                        sheet.origin && sheet.origin.selected.length?"把选中的图片交给清单应用":
                        "把差旅报销截图交给清单应用","apps"]]:[])
                    .concat(reminder.available?[["定时提醒","明天早上九点提醒我交报销单","reminder"]]:[])
                    .concat(reminder.hasRecent?[["上次提醒","查看上次提醒","last-reminder"]]:[])
                    .concat(audio.available && systemServices.volumeReviewAvailable?[["调节音量","把音量调到 30%","volume"]]:[])
                TileButton {
                    objectName:"local-task-"+modelData[2]
                    height:31;radius:11;px:sheet.width<380?12:13;text:modelData[0];fg:sheet.blue
                    width:Math.min(implicitWidth,(sheet.width-60)/3)
                    base:desk.dark ? "#19b9d9ff" : "#12436cb0";over:desk.hover
                    onClicked:sheet.suggest(modelData[1])
                }
            }
        }
        Flow {
            id:renameSuggestions
            width:parent.width-44
            x:22;y:taskSuggestions.y+(taskSuggestions.visible?taskSuggestions.height+7:0)
            spacing:8;visible:desk.renameAvailable && !sheet.proposal
            Repeater {
                model:[["local-rename","所选文件加前缀","给选中的文件加上前缀「差旅-」"],
                       ["local-rename-undo","撤销上次批量改名","撤销上次批量改名"]]
                      .concat(desk.moveAvailable?[
                        sheet.origin && sheet.origin.host.otherPane?
                            ["local-move","移到另一栏","把选中的文件移到另一栏"]:
                            ["local-move","移到文稿","把选中的文件移到文稿"],
                        ["local-move-undo","撤销上次移动","撤销上次移动"]]:[])
                TileButton {
                    objectName:modelData[0]
                    height:31;radius:11;px:sheet.width<380?12:13;text:modelData[1];fg:sheet.blue
                    width:Math.min(implicitWidth,(sheet.width-52)/2)
                    base:desk.dark ? "#19b9d9ff" : "#12436cb0";over:desk.hover
                    onClicked:sheet.suggest(modelData[2])
                }
            }
        }
        Caption {
            id:hint
            visible:!sheet.proposal
            objectName:"local-assistant-hint"
            x:24;y:renameSuggestions.y+(renameSuggestions.visible?renameSuggestions.height+13:6);px:13;height:Math.max(24,implicitHeight);color:desk.muted;width:parent.width-48
            elide:Text.ElideNone;wrapMode:Text.Wrap
            text:sheet.feedback || (audio.available && /^(把|将)?(系统|默认输出|输出)?音量/.test(field.text)?
                "先核对默认输出和音量，确认后再调整。静音状态保持不变。":
                reminder.available && /提醒我|上次提醒/.test(field.text)?
                "先核对日期、时间和内容，确认后才会写入本机日历。":
                sheet.modelReady && Pair.request(field.text,!!desk.lookup("notes"))?
                "先核对要打开的窗口。分屏和相册还需单独授权与确认。":
                notes.bound && (!field.text || /手记/.test(field.text))?
                "仅使用手记中选中的文字，每个非空行生成一项。读取、保存和交付分别确认。":
                Goal.needsApps(field.text)?
                "先核对可用应用，写入前还会逐项预览。"+(/(?:交给|保存为) *清单应用。?$/.test(field.text.trim())?
                    "想对照内容，可以把目标改为“能核对副本的清单应用”。":
                    "也可以说“把差旅报销截图保存为 Markdown 清单”。"):
                /本机待办/.test(field.text)?
                "本机待办会单独核对清单标题和未完成项，确认后才会创建。":
                field.text==="继续上次任务"?"打开最近一次保存的任务回执。不会重新读取图片或自动执行。":
                desk.moveAvailable && /移[动到至]/.test(field.text)?
                "可选文稿、图片、下载、桌面或另一栏。先核对文件和两个文件夹，确认后才会移动。":
                desk.renameAvailable && (/前缀|改名/.test(field.text) || (!sheet.imageReady && !sheet.modelReady)) ?
                "改名只在本机处理。先核对每个文件名，确认后才会修改。":
                sheet.imageReady ?
                (sheet.bound?"整理选图只读取选中的 "+sheet.origin.taskSelection.length+" 张图片，读取前会请你确认。":
                sheet.hasFileSelection?"请在「文件」的个人文件夹中只选图片，再打开助手。":
                !sheet.indexReady?"先在「文件」中选中图片即可整理。要查找其他图片，请先设置索引。":
                "图片任务由本机解析，读取前需授权，保存前可预览。")+
                (sheet.modelReady?"窗口指令只把这句话交给离线模型。":""):
                !windowActions.canHost ? windowActions.hostStatus :
                "可以说“打开文件和手记，左右分屏”。相册需先选中 1 至 4 张照片。")
        }
    }
    Item {
        anchors.fill:parent
        visible:sheet.busy
        enabled:visible
        Caption {
            x:24;y:61;width:parent.width-48;height:29;strong:true;px:19
            text:!sheet.task ? "正在本机分析…" : sheet.task==="status" ? "查看当前窗口" :
                 sheet.task==="split" ? "文件在左，手记在右" : sheet.task==="album" ? "用已选照片创建临时相册" : "文件在左，手记在右，同时创建临时相册"
        }
        Caption {
            x:24;y:95;width:parent.width-48;height:46
            elide:Text.ElideNone;wrapMode:Text.Wrap;color:desk.muted;px:14;lineHeight:1.15
            text:!sheet.task ? "首次加载模型需要几秒钟。你可以随时取消。" :
                 sheet.task==="status" ? "仅读取自有窗口的应用名、布局和当前焦点，查询后断开。" :
                 sheet.photos ? "助手只读窗口布局和选图数量。照片仅在本机预览。\n确认后才会应用，断开即移除相册。" :
                 "助手可查看自有窗口布局。稍后会显示分屏预览，确认后才会调整窗口。"
        }
        // Leave the compositor idle between ticks while the CPU runs inference.
        Timer {
            id:elapsed
            property int seconds:0
            running:sheet.visible && sheet.busy && !sheet.task
            interval:1000;repeat:true
            onRunningChanged:seconds=0
            onTriggered:seconds++
        }
        Caption {
            x:24;y:155;height:36;px:13;color:sheet.blue;width:parent.width-(sheet.pid>0 ? 252 : 136)
            text:sheet.pid>0 ? "本机进程  " + sheet.pid + "  ·  已核对" : sheet.task ? "正在核对进程…" :
                 "模型只读取这句话" + (elapsed.seconds>0 ? "  ·  已等待 " + elapsed.seconds + " 秒" : "")
        }
        TileButton {
            x:parent.width-(sheet.pid>0 ? 220 : 104);y:155;height:36;width:80;radius:12
            text:"取消";base:desk.hover;onClicked:desk.dismiss()
        }
        TileButton {
            x:parent.width-128;y:155;height:36;width:104;radius:12
            visible:sheet.pid>0;enabled:visible && sheet.reviewed===sheet.pid
            text:"允许本次";bold:true;selected:true;activeColor:hovered ? "#245eac" : "#356eb6"
            onClicked:{
                if(!sheet.visible || !enabled || sheet.pid<=0 || sheet.reviewed!==sheet.pid)return
                sheet.granted=true
                windowActions.approvePeer(sheet.reviewed)
                if(windowActions.localBusy)desk.dismiss()
                else sheet.granted=false
            }
        }
    }
}
