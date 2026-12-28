import QtQuick
import QtQuick.Window

Item {
    id: desk
    width:1440; height:810; focus:true
    function clamp(v,lo,hi){return Math.max(lo,Math.min(hi,v))}
    function stored(k,def){try{return JSON.parse(bridge.read(k,JSON.stringify(def)))}catch(e){return def}}
    readonly property color ink: dark?"#eff5ff":"#172638"
    readonly property color line: dark?"#2dc6daf7":"#25445975"
    readonly property color muted: dark?"#bbcbe1":"#536579"
    readonly property color paper: dark?"#1b212d":"#fcfdfe"
    readonly property color accent: dark?"#668cc3":"#4b76a8"
    readonly property color hover: dark?"#20ddedff":"#17345276"
    readonly property int barH: Math.round(clamp(width*.0262,33,42))
    readonly property int dockH: Math.round(clamp(width*(dark ? .0625 : .0543),66,99))
    readonly property int dockY: height-dockH-Math.round(clamp(height*(dark ? .0275 : .035),16,38))
    property string appearance: initialAppearance || bridge.read("appearance","light")
    property bool systemNight:bridge.systemDark()
    readonly property bool dark:appearance==="auto"?systemNight:appearance==="dark"
    property bool stage: stored("stage",false)
    readonly property bool wifi: systemServices.wifi
    readonly property bool bluetooth:systemServices.bluetooth
    readonly property int volume:systemServices.volume
    readonly property int brightness:systemServices.brightness
    readonly property var activities: center.live
    property bool pinZone:false
    property bool inWelcome: startWelcome
    property string requestedPower:""
    readonly property bool loginDesktop:typeof sddmSession!=="undefined" && sddmSession===true
    readonly property bool canLogout:loginDesktop && ready && Window.active && !systemServices.locked &&
        !panel && !tiles.modalOpen && !windowReview.preview && !recovery.deciding &&
        !windowActions.localBusy && !windowActions.pairingPid && !taskRunner.busy && !wishStore.busy && !fileOps.busy &&
        !localFrames.some(function(f){return f.content && f.content.dialogOpen===true})
    onCanLogoutChanged:if(!canLogout && requestedPower==="logout")requestedPower=""
    function requestExit(){
        if(!loginDesktop)return bridge.exitDesktop()
        if(requestedPower || systemServices.locked || !Window.active)return
        // Do not dismiss an approval, interrupt a write or layer two dialogs.
        if(!canLogout)return toast("请先完成或取消当前操作，再注销。")
        dismiss()
        requestedPower="logout"
    }
    function confirmLogout(){
        if(requestedPower!=="logout" || !canLogout)return
        sessionNotices.revokeActions()
        windowActions.stopHost()
        windowActions.invalidate()
        bridge.exitDesktop()
    }
    function welcome(){dismiss();inWelcome=true}
    function askPower(action){dismiss();requestedPower=action}
    function lockScreen(){
        pairing.cancel()
        if(requestedPower==="logout")requestedPower=""
        // Revoke on intent, even if the lock service is absent or fails.
        sessionNotices.revokeActions()
        windowActions.stopHost()
        windowActions.invalidate()
        if(wishStore.networkJob)wishStore.stop()
        dismiss()
        systemServices.lock(dark)
    }
    Connections {
        target:systemServices
        function onFeedback(message){desk.toast(message)}
        function onLockResult(success,message){
            if(success){desk.inWelcome=false;desk.message=""}
            else desk.toast(message)
        }
        function onLockedChanged(){
            sessionNotices.setLocked(systemServices.locked)
            if(systemServices.locked){
                if(wishStore.networkJob)wishStore.stop()
                desk.dismiss();desk.banner=null;desk.requestedPower=""
            }
            else if(desk.ready)entry.reveal()
        }
        function onTaskSessionInvalidated(){
            pairing.cancel()
            if(desk.requestedPower==="logout")desk.requestedPower=""
            sessionNotices.revokeActions()
        }
    }
    property var today:new Date()
    onAppearanceChanged: if(ready)bridge.write("appearance",appearance)
    onStageChanged: if(ready)bridge.write("stage",String(stage))
    Timer {interval:5000;repeat:true;running:true;onTriggered:{desk.today=new Date();desk.systemNight=bridge.systemDark()}}
    property alias wallMap: wallTexture
    property alias sceneMap: baseTexture
    property alias lowerWindows: backgroundWindows
    property alias upperWindows: windowLayer
    property alias overlayMap: contentTexture
    property alias library: repository
    property alias tasks: taskRunner
    property alias wishes: wishStore
    property alias widgets: tiles
    property alias dock: bottom
    readonly property var previewTasks: typeof nativeTasks !== "undefined" ? nativeTasks : []
    readonly property bool pairedPreviews: previewTasks.length===2 &&
        (previewTasks[0].running || previewTasks[1].running)
    readonly property bool canActivatePreview: !systemServices.locked && !inWelcome && !requestedPower &&
        !previewTasks.some(function(channel){return channel.pending})
    function activatePreview(channel) {
        if (!canActivatePreview || !channel.running || previewTasks.indexOf(channel)<0) return
        dismiss()
        channel.activate()
    }
    readonly property real controlsX: top.controlsX
    Library {id:repository}
    TaskController {id:taskRunner;planningAllowed:desk.localPlanning}
    InboxController {id:inboxRunner}
    DeliveryHistory {id:deliveryHistory}
    readonly property alias deliveries: deliveryHistory
    readonly property alias inbox: inboxRunner
    readonly property bool inboxEnabled: taskCenterEnabled && inboxRunner.available
    function openInbox(id,target){
        if(!inboxEnabled || !active || active.appId!==id || !wishStore.isTaskList(id))return
        openPanel("inbox")
        if(panel==="inbox")inboxRunner.begin(id,target)
    }
    WishStore {id:wishStore}
    readonly property var labels: ({files:"文件",notes:"手记",settings:"设置",studio:"许愿画室",about:"关于 tandem OS",keys:"键盘快捷键",guide:"使用台前调度",launcher:"启动器"})
    readonly property var sizes: ({files:[1100,718],notes:[815,530],studio:[765,550],settings:[610,520],about:[475,330],keys:[500,430],guide:[490,320]})
    function generated(id){return id.indexOf("generated:")===0}
    function card(id){return id.indexOf("card:")===0}
    function appName(id){return card(id)?tiles.label(id.slice(5)):generated(id)?"许愿窗口":labels[id]||"桌面"}
    function pinCard(kind){
        var id=generated(kind)?kind:"card:"+kind
        if(!tiles.pin(kind)){toast("无法固定小组件，请检查桌面空间");return false}
        var win=lookup(id)
        if(win)close(win)
        toast("已固定「"+tiles.label(kind)+"」到桌面"+(stage&&parked.length?"  ·  Alt + D 查看":""))
        return true
    }
    function popCard(kind){
        var id=generated(kind)?kind:"card:"+kind
        var win=showApp(id)
        if(win){tiles.unpin(kind);readAlert(id)}
    }
    function followActivity(a){
        if(!a)return
        if(a.id.indexOf("dbus:")===0){if(panel!=="notifications")openPanel("notifications");return}
        showApp(a.id)
    }
    function art(id){return card(id)?"window":generated(id)?"studio":(["guide","keys","about"].indexOf(id)>=0?"settings":id)}
    function icon(name){return assetBase+"icons/"+(dark?"dark/":"")+name+".png"}
    function toggleTheme(){appearance=dark?"light":"dark"}
    property var frames:[]
    property var active:null
    property int serial:0
    property string lastId:""
    property var savedDesktop:[]
    property bool ready:false
    readonly property var renameChannel:typeof renameSession!=="undefined"?renameSession:null
    readonly property bool renameAvailable:!!renameChannel && renameChannel.available
    readonly property bool moveAvailable:renameAvailable && typeof renameChannel.bindDirectory==="function" &&
        typeof renameChannel.previewMove==="function" && typeof renameChannel.latestMove==="function"
    readonly property bool renameEnabled:renameAvailable && ready && Window.active && !systemServices.locked &&
        !inWelcome && !requestedPower && !tiles.modalOpen && !windowActions.hosting &&
        !windowActions.localBusy && !fileOps.busy
    function openRename(source,prefix,undo,move){
        if(!renameEnabled || (move && !moveAvailable))return
        if(!undo && (!source || source!==taskView || !source.renameScope ||
                     !source.renameSelection.length || source.renameSelection.length!==source.selected.length)){
            toast("请在个人文件夹中重新选中 1 至 32 个普通文件")
            return
        }
        openPanel("rename")
        if(panel==="rename")renameSheet.begin(source,prefix,undo,move)
    }
    // This setting only controls new local requests. Retain the task center
    // for existing results, calendar links and explicit undo. A live external
    // window connection retains its own stop control and authorization.
    readonly property bool localPlanning: !loginDesktop || loginPreferences.localPlanning
    readonly property bool planningBusy: !!panel || !!windowActions.localBusy || !!windowActions.pairingPid ||
        windowReview.visible || recovery.deciding || taskRunner.busy || tiles.modalOpen
    readonly property bool canChangePlanning: loginDesktop && ready && Window.active && !systemServices.locked &&
        !inWelcome && !requestedPower && !menu.visible && !planningBusy && !loginPreferences.working
    function changePlanning(allow){
        if(!canChangePlanning || allow===localPlanning || !active || active.appId!=="settings" ||
           !active.content || !active.content.accountOpen)return
        if(!loginPreferences.chooseLocalPlanning(allow))toast("无法保存本机助手设置，请稍后重试")
    }
    readonly property bool assistantInstalled: windowActions.localAvailable===true || taskRunner.available || renameAvailable
    readonly property bool assistantEnabled: localPlanning && assistantInstalled && !windowActions.hosting && !desk.inWelcome && !systemServices.locked && !desk.requestedPower && !tiles.modalOpen
    readonly property bool canPreparePair: panel==="assistant" && ready && assistantEnabled && Window.active &&
        windowActions.localAvailable && windowActions.canHost && !windowActions.localBusy &&
        canActivatePreview && !pairedPreviews && !entry.visible && !menu.visible && !banner && !stage &&
        !pinZone && !snapPreview && !slide.running && !windowReview.visible && !recovery.visible &&
        !recovery.deciding && !taskRunner.busy && !wishStore.busy && !fileOps.busy && !systemServices.deviceBusy
    readonly property bool taskCenterEnabled: taskRunner.available && !inWelcome && !systemServices.locked && !requestedPower && !tiles.modalOpen && !windowActions.hosting && !windowActions.localBusy
    onTaskCenterEnabledChanged:if(!taskCenterEnabled && panel==="taskCenter")dismiss()
    readonly property var taskView: {
        if(!active || active.appId!=="files" || active.closing || !active.visible ||
           active.minimized || active.parked || !active.content)return null
        var fm=active.content
        return !fm.archive && !fm.overlay && fm.view && !fm.view.trash && fm.view.live ? fm.view : null
    }
    property var taskOrigin:null
    readonly property bool taskSelectionValid: !taskOrigin || (!!taskView &&
        taskView===taskOrigin.view && taskView.taskEpoch===taskOrigin.epoch && taskView.taskScopeCurrent())
    onTaskSelectionValidChanged:if(taskOrigin && !taskSelectionValid && panel==="taskCenter"){
        dismiss()
        toast("文件选区或授权已变化，已关闭任务")
    }
    // Dismiss synchronously on invalidation. Release the old view after
    // the validity binding has unwound, never during its own evaluation.
    onPanelChanged:if(panel!=="taskCenter" && taskOrigin)
        Qt.callLater(function(){if(panel!=="taskCenter")taskOrigin=null})
    function openTasks(text,selection,selectedOutput,review,selectedInbox,checklistTarget){
        if(!taskCenterEnabled)return
        if(!localPlanning){
            // The shortcut and linked receipts pass no input. Don't transfer
            // even an implicit query from a foreground Files window.
            if(!text && !(selection && selection.length) && !review && !selectedOutput &&
               !selectedInbox && !checklistTarget)openPanel("taskCenter")
            return
        }
        var source=taskView, refs=selection || []
        if(refs.length && (!source || refs!==source.taskSelection || !source.verifyTaskSelection())){
            toast("图片或授权已变化，请重新选图")
            return
        }
        var prompt=text===undefined?(source?source.query:""):text
        openPanel("taskCenter")
        if(panel!=="taskCenter")return
        taskOrigin=refs.length?{view:source,epoch:source.taskEpoch}:null
        if(panel!=="taskCenter")return
        taskRunner.prepare(prompt,refs,selectedOutput,selectedInbox,checklistTarget)
        // Only transfer an intent. Authorization always needs a second,
        // deliberate action in the foreground task center.
        if(review===true && panel==="taskCenter" && taskRunner.prompt)
            taskRunner.submit(taskRunner.prompt,checklistTarget)
    }
    // Only the view that opened a discovery session may release its rows.
    // A settings window can stay open behind Control Center.
    property QtObject deviceBrowser: null
    function browseDevices(view, page) {
        if (systemServices.locked || systemServices.deviceBusy ||
            (systemServices.devicePage && deviceBrowser !== view)) return
        deviceBrowser = view
        systemServices.browseDevices(page)
    }
    function endDeviceBrowse(view) {
        if (deviceBrowser !== view) return
        deviceBrowser = null
        if (systemServices && systemServices.devicePage) systemServices.releaseDevices()
    }
    property string panel:""
    property int snapPreview:0
    readonly property int spaceLimit:6
    property var spaces: {
        var names=stored("spaceNames",[])
        if(!Array.isArray(names)||!names.length)return ["桌面 1"]
        return names.slice(0,spaceLimit).map(function(n,i){return String(n||("桌面 "+(i+1))).slice(0,16)})
    }
    property int spaceIndex: clamp(parseInt(stored("spaceIndex",0))||0,0,spaces.length-1)
    readonly property var localFrames: frames.filter(function(f){return f&&f.space===spaceIndex})
    readonly property var groupMembers: stage&&active ? localFrames.filter(function(f){return !f.minimized&&f.groupId===active.groupId}) : []
    readonly property var allParked: {
        var result=[], seen=[]
        if(stage&&active)for(var i=0;i<localFrames.length;i++){
            var f=localFrames[i]
            if(f && f.groupId!==active.groupId && seen.indexOf(f.groupId)<0){
                seen.push(f.groupId);result.push(f)
            }
        }
        return result.sort(function(a,b){return b.order-a.order})
    }
    property int railPage:0
    readonly property int perPage:Math.max(1,Math.floor((dockY-barH-95)/101))
    readonly property int pages:Math.max(1,Math.ceil(allParked.length/perPage))
    readonly property var parked:allParked.slice(railPage*perPage,(railPage+1)*perPage)
    onPagesChanged:railPage=Math.min(pages-1,railPage)
    onActiveChanged:{railPage=0;if(fileMenuOpen)menu.hide()}
    readonly property real railW: allParked.length?clamp(width*.12,112,183):0
    property var notices:[]
    property var banner:null
    property string message:""
    function toast(text){message=text;messageTimer.restart()}
    function presentBanner(a){
        if(systemServices.locked||inWelcome||panel==="controls"||panel==="notifications"||panel==="taskCenter"||panel==="rename"||panel==="inbox")return
        if(a.remote && (panel || requestedPower || menu.visible || tiles.modalOpen || windowReview.visible))return
        banner=a;bannerTimer.restart()
    }
    function alert(id,title,text,reminder){
        var a={id:id,title:title,text:text,app:art(id)}
        if(id==="card:calendar" && reminder)a.reminder=reminder
        center.post(a,active&&active.appId===id)
        if(!center.quiet&&panel!=="notifications")presentBanner(a)
        if(!active||active.appId!==id){
            notices=notices.filter(function(t){return t.id!==id}).concat([a])
            if(!center.quiet&&!systemServices.locked)bottom.bounce(a.app)
        }
    }
    function readAlert(id,reminder){
        center.mark(id,reminder)
        notices=notices.filter(function(t){return !center.matches(t,id,reminder)})
        if(banner&&center.matches(banner,id,reminder))banner=null
    }
    function noticeActions(a){return a && a.remote ? center.actionMap[a.id] || null : null}
    function invokeNotice(a,revision,index){
        var action=noticeActions(a)
        if(!action || action.revision!==revision || !ready || !Window.active ||
           systemServices.locked || inWelcome || requestedPower || menu.visible ||
           tiles.modalOpen || windowReview.visible || (panel && panel!=="notifications"))return
        if(sessionNotices.invoke(a.remote,revision,index))readAlert(a.id)
    }
    function planReminder(item){
        if(!item || panel!=="taskCenter" || !assistantEnabled || !Window.active ||
           taskRunner.busy || taskRunner.phase!=="saved" || item!==taskRunner.recent)return
        var link={taskId:item.taskId,id:item.id,listId:item.listId}
        if(!tiles.reminderSource(link)){toast("原任务已变化，请重新选择。");return}
        openPanel("assistant")
        if(!localAgent.planReminder(link)){dismiss();toast("当前无法为这项任务设置提醒。")}
    }
    function followReminder(id,rev,delivered){
        if(!ready || !Window.active || systemServices.locked || inWelcome || requestedPower ||
           tiles.modalOpen || windowReview.visible || menu.visible || (panel && panel!=="notifications"))return
        var target=tiles.reminderDestination(id,rev,delivered)
        if(!target){toast("提醒或原任务已变化，请在日历中查看。");return}
        if(target.calendar){
            dismiss()
            if(!tiles.openReminder(id,rev))toast("请在日历中查看提醒。")
            return
        }
        if(!taskCenterEnabled){toast("任务中心暂不可用，请稍后重试。");return}
        openTasks("",[])
        if(panel==="taskCenter" && !taskRunner.resumeLinkedReceipt(target.link))
            toast("原任务已变化，请重新选择。")
    }
    function followAlert(a){
        if(!a)return
        if(!a.remote && a.id==="card:calendar" && a.reminder){
            readAlert(a.id,a.reminder)
            followReminder(a.reminder.id,a.reminder.revision,true)
            return
        }
        var action=noticeActions(a)
        if(action && action.hasDefault){invokeNotice(a,action.revision,-1);return}
        readAlert(a.id)
        if(a.remote){if(panel!=="notifications")openPanel("notifications");return}
        showApp(a.id)
    }
    function lookup(id){for(var i=0;i<frames.length;++i)if(frames[i]&&frames[i].appId===id)return frames[i];return null}
    function setTitle(id,title){var f=lookup(id);if(f&&title)f.title=title}
    function customize(id){wishes.edit(id)}
    Connections{
        target:fileOps
        function onFinished(ok,message,path){if(message)desk.toast((ok?"":"操作失败 · ")+message.slice(0,80))}
    }
    function command(key){if(active&&active.content&&active.content.command)active.content.command(key)}
    readonly property bool canRevisitLayout: recovery.canRevisit
    function revisitLayout(){recovery.revisit()}
    function forgetActionLayout(){recovery.superseded();bridge.forgetLayout()}
    function toggleOverview(){openPanel("overview")}
    function leaveSpace(){
        windowActions.leaveSpace()
        // Cancel before changing the active space or moving any frames.
        // The first streamed preview otherwise opens on the new desktop.
        if(wishStore.networkJob)wishStore.stop()
    }
    function switchSpace(to){
        if(to<0||to>=spaces.length||to===spaceIndex)return
        leaveSpace()
        var from=spaceIndex
        if(panel!=="overview")dismiss()
        active=null;savedDesktop=[];snapPreview=0
        spaceIndex=to
        nextVisible()
        if(panel==="overview")overview.begin()
        else if(!reduceMotion){
            slide.stop()
            slideX.from=to>from?width*.115:-width*.115
            slide.start()
        }
    }
    function stepSpace(delta,carry){
        if(spaces.length===1){toast("在任务总览中添加桌面（F3）");return}
        var to=(spaceIndex+spaces.length+delta)%spaces.length
        if(carry){if(active)moveWindow(active,to,true)}
        else switchSpace(to)
    }
    function addSpace(enter){
        if(spaces.length>=spaceLimit){toast("最多可用 "+spaceLimit+" 个桌面");return -1}
        var n=1
        while(spaces.indexOf("桌面 "+n)>=0)n++
        spaces=spaces.concat(["桌面 "+n])
        if(enter)switchSpace(spaces.length-1)
        saveSoon()
        return spaces.length-1
    }
    function renameSpace(i,name){
        if(i<0||i>=spaces.length||!name.trim())return
        var names=spaces.slice();names[i]=name.trim().slice(0,16)
        spaces=names;saveSoon()
    }
    function removeSpace(i){
        if(spaces.length<2||i<0||i>=spaces.length)return
        // Deleting desktop zero can change the active desktop with no
        // numeric index change. Revoke before moving any windows across.
        if(i<=spaceIndex+1)leaveSpace()
        if(i===spaceIndex)forgetActionLayout()
        var into=Math.max(0,i-1),names=spaces.slice()
        names.splice(i,1)
        frames.forEach(function(f){
            if(f.space===i)f.space=into
            else if(f.space>i)f.space--
        })
        if(spaceIndex>=i)spaceIndex=Math.max(0,spaceIndex-1)
        spaces=names;savedDesktop=[]
        if(!active||active.space!==spaceIndex)nextVisible()
        if(panel==="overview")overview.begin()
        saveSoon()
    }
    function moveWindow(f,to,follow){
        if(!f||f.closing||to<0||to>=spaces.length||f.space===to)return
        if(f.space===spaceIndex || to===spaceIndex){
            leaveSpace()
            // Rolling back a new preview can close the very frame being moved.
            if(!f||f.closing||frames.indexOf(f)<0)return
        }
        f.groupId=f.appId+"-"+Date.now()
        f.space=to;savedDesktop=[]
        if(f===active)nextVisible()
        if(follow){dismiss();focusWindow(f,true)}
        else if(panel==="overview")overview.begin()
        saveSoon()
    }
    function cycleOverview(){
        if(panel!=="overview")toggleOverview()
        overview.step(1)
    }
    function focusFrame(f){
        // Becoming frontmost can already have focused the file grid or
        // the search field. Moving focus back to AppFrame loses Ctrl+A.
        if(f.appId==="files" && f.content){
            var fm=f.content
            for(var item=Window.activeFocusItem;item && item!==f;item=item.parent)
                if(item.parent===f)return
            if(fm.ready && fm.allow && !fm.dialogOpen && !menu.visible &&
               !systemServices.locked && fm.view && fm.view.live && fm.view.visible){
                fm.view.forceActiveFocus()
                return
            }
        }
        f.forceActiveFocus()
    }
    function focusWindow(f,restore){
        if(!f||f.closing)return
        if(f.space!==spaceIndex)switchSpace(f.space)
        var was=f.minimized
        f.minimized=false
        var changed=f!==active
        active=f;lastId=f.appId
        if(changed)focusFrame(f)
        f.order=++serial
        if(restore&&was)f.restore()
        readAlert(f.appId)
        savedDesktop=[]
        saveSoon()
    }
    function nextVisible(){
        var next=null
        localFrames.forEach(function(f){if(!f.minimized&&!f.closing&&(!next||next.order<f.order))next=f})
        active=next
        if(next)lastId=next.appId
        if(panel==="overview")overview.forceActiveFocus()
        else if(next)focusFrame(next)
        else forceActiveFocus()
        saveSoon()
    }
    // FileManager1 is synchronous. Check every refusal before showApp()
    // can dismiss a prompt, restore a frame or change workspaces.
    function showFileLocations(directory,marks,detail){
        return locateInFiles(directory,Array.prototype.slice.call(marks),false,detail)
    }
    function revealMarkdown(){
        var path=inboxRunner.filePath
        if(panel!=="inbox" || !inboxRunner.foreground || !inboxRunner.markdown ||
           ["created","changed","undone"].indexOf(inboxRunner.phase)<0)return
        if(!path || typeof sessionFiles==="undefined" || !sessionFiles.canReveal(path)){
            toast("找不到这份清单，请重新核对")
            return
        }
        if(!locateInFiles(fileOps.parent(path),[path],true))toast("请先完成文件窗口中的操作，再试一次")
    }
    function locateInFiles(directory,marks,manual,detail){
        if(!ready || !Window.active || !canActivatePreview || entry.visible ||
           panel!==(manual?"inbox":"") || menu.visible || tiles.modalOpen ||
           windowReview.visible || recovery.visible || recovery.deciding ||
           windowActions.hosting || windowActions.localBusy || taskRunner.busy ||
           wishStore.busy || fileOps.busy || systemServices.deviceBusy ||
           pinZone || snapPreview || slide.running || (!manual && (stage || banner)))return false
        for(var i=0;i<localFrames.length;i++){
            var w=localFrames[i]
            if(w.closing || w.moving || (w.minimized?w.visible:w.t!==0))return false
            if(["files","notes"].indexOf(w.appId)>=0 &&
               (!w.content || w.content.dialogOpen))return false
        }
        var f=lookup("files")
        if(f && (f.space!==spaceIndex || f.parked || !f.content ||
                 !f.content.acceptsLocation(manual)))return false
        f=showApp("files")
        if(!f || !f.content || !f.content.ready)return false
        f.content.showLocation(directory,marks,detail)
        return true
    }
    function showApp(id,arg,state){
        dismiss()
        return presentFrame(id,arg,state)
    }
    // A reviewed pair can be opened underneath the assistant in one event.
    function presentFrame(id,arg,state){
        if(id==="launcher"||id==="search"){openPanel(id);return}
        if(!labels[id]&&!generated(id)&&!card(id))return
        var f=lookup(id)
        if(f){focusWindow(f,true);if(arg&&f.content&&f.content.navigate)f.content.navigate(arg);return f}
        var shape=sizes[id]||(card(id)?[474,485]:[580,465])
        var t=card(id)?tiles.label(id.slice(5)):labels[id]||"许愿窗口"
        if(generated(id))for(var b=0;b<wishes.documents.length;b++)if(wishes.documents[b].id===id)t=wishes.documents[b].title
        var w=shape[0],h=shape[1],n=localFrames.length%6,s=state||{}
        var location=state?clamp(parseInt(s.space)||0,0,spaces.length-1):spaceIndex
        f=frameType.createObject(windowLayer,{appId:id,title:t,groupId:s.group||id,space:location,px:s.x!==undefined?s.x:(width-w)/2+n*24,
            py:s.y!==undefined?s.y:barH+(dockY-barH-h)/2-20+n*22,pw:s.w||w,ph:s.h||h,layoutMode:s.mode||"free",
            minimized:!!s.min,centerOnRestore:!!s.min && s.x===undefined,order:++serial})
        if(!f)return
        frames=frames.concat([f])
        if(arg&&f.content&&f.content.navigate)f.content.navigate(arg)
        if(!s.min&&location===spaceIndex){focusWindow(f,false);if(ready){bottom.launch(art(id));f.enter()}}
        if(!ready&&s.order>0){f.order=s.order;serial=Math.max(serial,f.order)}
        saveSoon()
        return f
    }
    function minimize(f){
        if(!f||f.minimized)return
        f.shrink();f.minimized=true
        if(f===active)nextVisible()
        saveSoon()
    }
    function close(f){
        if(!f||f.closing)return
        if(wishStore.networkJob&&wishStore.streamId===f.appId){
            wishStore.stop()
            if(f.closing||frames.indexOf(f)<0)return
        }
        f.retire()
        frames=frames.filter(function(v){return v!==f})
        if(active===f)nextVisible()
        saveSoon()
    }
    function tile(f,mode){if(!f)return;focusWindow(f,false);f.layoutMode=mode;saveSoon()}
    function showDesktop(){
        dismiss()
        if(active){
            savedDesktop=localFrames.filter(function(f){return !f.minimized}).sort(function(a,b){return a.order-b.order})
            savedDesktop.forEach(function(f){f.shrink();f.minimized=true})
            active=null
        }else{
            var list=savedDesktop.length?savedDesktop.slice():localFrames.slice()
            list.forEach(function(f){if(localFrames.indexOf(f)>=0)focusWindow(f,true)})
        }
        saveSoon()
    }
    function group(f){
        if(!active||f===active||f.space!==spaceIndex)return
        var key=f.groupId, base=active.groupId
        localFrames.forEach(function(v){if(v.groupId===key){v.groupId=base;v.minimized=false}})
        focusWindow(f,false)
    }
    function ungroup(){if(active){active.groupId=active.appId+"-"+Date.now();saveSoon()}}
    function toggleStage(){dismiss();stage=!stage;if(stage&&localFrames.length<2)toast("打开其他窗口后，可在侧栏切换")}
    function dismiss(){if(panel)forceActiveFocus();panel="";if(menu.visible)menu.hide()}
    function openPanel(which){
        if(which==="assistant" && !localPlanning)return
        var already=panel===which;dismiss()
        if((banner&&banner.remote)||which==="notifications"||which==="controls"||which==="taskCenter"||which==="inbox"||which==="rename"){bannerTimer.stop();banner=null}
        if(!already){panel=which;if(which==="search"||which==="launcher")finder.begin();else if(which==="overview")overview.begin()}
    }
    function openWifi() {
        if(systemServices.locked || inWelcome || requestedPower || tiles.modalOpen)return
        if(panel==="controls" && controls.detail==="wifi"){dismiss();return}
        if(panel!=="controls")openPanel("controls")
        controls.open("wifi",null)
    }
    readonly property bool fileMenuOpen:menu.key.indexOf("file-")===0
    function openMenu(key,x,y){panel="";menu.present(key,x,y)}
    function saveSoon(){if(ready)saveTimer.restart()}
    function restorableWindow(id){return !generated(id)||wishStore.savedWindows[id]===true}
    function sessionJson(){
        var saved=frames.filter(function(f){return restorableWindow(f.appId)})
        var items=saved.map(function(f){return {id:f.appId,group:f.groupId,space:f.space,order:f.order,x:f.px,y:f.py,w:f.pw,h:f.ph,mode:f.layoutMode,min:f.minimized,front:f===active,arg:f.content&&f.content.locationId?f.content.locationId:""}})
        return JSON.stringify(items)
    }
    function saveSession(){
        if(!ready)return
        if(!bridge.saveDesktop(JSON.stringify(spaces),spaceIndex,sessionJson()))toast("窗口布局未能保存")
    }
    Timer {id:saveTimer;interval:135;onTriggered:desk.saveSession()}
    Connections {target:Qt.application;function onAboutToQuit(){desk.saveSession()}}
    Component.onCompleted:Qt.callLater(loadSession)
    function loadSession(){
        var session=stored("session",[{id:"files",min:true,arg:"local"}]), front="", stale=false
        // Older sessions could have both windows. Keep the Files layout and
        // put its previous folder in Back history when Trash was in front.
        var hasFiles=session.some(function(s){return s&&s.id==="files"})
        var showTrash=false
        for(var i=0;i<session.length;i++){
            var s=session[i]
            if(!s||typeof s.id!=="string"||!restorableWindow(s.id)){stale=true;continue}
            if(s.id==="trash"){
                stale=true
                if(s.front){front="files";showTrash=true}
                if(!hasFiles)showApp("files","trash:///",s)
                hasFiles=true
                continue
            }
            if(s.front)front=s.id
            showApp(s.id,s.arg,s)
        }
        if(showTrash)showApp("files","trash:///")
        else if(front)focusWindow(lookup(front),false)
        ready=true
        recovery.start()
        if(stale)saveSession()
        if(agentWorkspace){
            showApp("files")
            showApp("notes")
        }
    }
    // This binding tracks logical geometry, never animated pixel values. Any
    // intermediate change invalidates the old revision, including focus A→B→A.
    // Keep a private view while the assistant sheet covers the desktop. The
    // normal provider still sees nothing until the sheet has been dismissed.
    readonly property bool trackingRequest:panel==="assistant" || windowActions.localBusy
    property double requestWindowEpoch:0
    property double requestPhotoEpoch:0
    readonly property string requestWindows: {
        if(!(windowActions.enabled || trackingRequest) || !ready || !active || inWelcome || systemServices.locked ||
           pairing.visible || (panel && panel!=="assistant") || menu.visible || tiles.modalOpen || requestedPower || stage || pinZone ||
           snapPreview || fileOps.busy || !Window.active) return ""
        var rows=[],allowed=["files","notes","settings","studio"]
        if(allowed.indexOf(active.appId)<0)return ""
        for(var i=0;i<localFrames.length;i++){
            var f=localFrames[i]
            if(!f||f.closing||f.minimized||f.parked||allowed.indexOf(f.appId)<0)continue
            if(f.moving||f.grouped||f.t!==0||!f.visible||!f.content)return ""
            if(f.appId==="files"&&f.content.overlay)return ""
            rows.push([f.appId,f.layoutMode,f.px,f.py,f.pw,f.ph,f.order])
        }
        return rows.length?JSON.stringify({rows:rows,active:active.appId,space:spaceIndex,w:width,h:height}):""
    }
    onRequestWindowsChanged:if(trackingRequest)requestWindowEpoch++
    readonly property string windowSignature:windowActions.enabled && !panel ? requestWindows : ""
    onWindowSignatureChanged:windowActions.invalidate()
    // Kept entirely on this side of the native bridge. Only the count and
    // an opaque revision can be projected into the photo-enabled connection.
    readonly property string requestPhotos: {
        if(!(windowActions.photoMode || trackingRequest) || !requestWindows || !active || active.appId!=="files")return ""
        var page=active.content
        if(!page || page.archive || page.overlay || !page.view || page.view.trash || page.view.loading)return ""
        var v=page.view, selected=v.selected, photos=[]
        if(!selected.length || selected.length>4)return ""
        if(v.selectionGrant&&(!fileIndex.online||v.selectionGrant!==fileIndex.grantId))return ""
        for(var i=0;i<selected.length;i++){
            const path=selected[i]
            const id=v.photoIds[path]
            if(!v.shown.some(function(r){return r.kind==="photo" && r.path===path && !r.link})
               || !id || fileOps.photoIdentity(path)!==id)return ""
            photos.push({path:path,id:id})
        }
        return JSON.stringify(photos)
    }
    readonly property string requestPhotoSource:requestPhotos&&active&&active.content&&active.content.view ?
                                                   active.content.view.selectionGrant : ""
    onRequestPhotoSourceChanged:if(trackingRequest)requestPhotoEpoch++
    onRequestPhotosChanged:if(trackingRequest)requestPhotoEpoch++
    readonly property string photoInput:windowActions.photoMode && windowSignature ? requestPhotos : ""
    onPhotoInputChanged:windowActions.invalidate()
    function applyWindowLayout(a,mode,b,other,back){
        if(!windowSignature)return false
        var one=lookup(a),two=b?lookup(b):null
        if(!one||(b&&!two)||one===two)return false
        // Persist the result and the one local rollback point together
        // before reporting success or changing either visible frame.
        if(!bridge.commitLayout(JSON.stringify(spaces),spaceIndex,sessionJson(),a,mode,b,other,back)){
            toast("布局未保存，已取消操作")
            return false
        }
        // A paired album can be requested while both windows already occupy
        // their halves. Its undo chip owns no previous layout in that case.
        var moved=one.layoutMode!==mode || (!!two && two.layoutMode!==other)
        windowReview.changedLayout=moved && !back
        if(moved)recovery.superseded()
        // Change only these presets in one GUI event. Do not touch focus, z order,
        // notifications, free geometry, application contents or the current space.
        one.layoutMode=mode
        if(two)two.layoutMode=other
        // Arm only after both presets are final. A manual change and return
        // before saveTimer fires must still invalidate the persisted point.
        if(moved && !back)recovery.watchCurrent(a,b)
        saveSoon()
        return true
    }
    function pointerStart(x,y){
        if(pairing.visible || systemServices.locked || windowReview.hits(x,y))return
        if(recovery.visible && recovery.contains(recovery.mapFromItem(desk,x,y)))return
        if(albumCard.visible && albumCard.contains(albumCard.mapFromItem(desk,x,y)))return
        if(inWelcome||requestedPower||panel||menu.visible||tiles.modalOpen||y<barH||y>=dockY)return
        if(banner && noticeBanner.contains(noticeBanner.mapFromItem(desk,x,y)))return
        var hit=null
        localFrames.forEach(function(f){
            if(f&&!f.minimized&&!f.parked&&f.containsPoint(x,y)&&(!hit||f.order>hit.order))hit=f
        })
        if(hit&&active!==hit)focusWindow(hit,false)
    }
    function snapshot(){
        var rows=frames.map(function(f){return [f.appId,f.title,Math.round(f.x),Math.round(f.y),Math.round(f.width),Math.round(f.height),f.minimized,f.parked,f.layoutMode]})
        var fm=lookup("files")
        return JSON.stringify({album:tiles.albumPhotos.length,files:fm&&fm.content&&fm.content.testState?fm.content.testState():null,welcome:inWelcome,locked:systemServices.locked,deckCount:tiles.stacks.length,power:requestedPower,notifications:center.history.length,historyUnread:center.unread,quiet:center.quiet,jobs:activities.length,service:sessionNotices.active,devices:{battery:systemServices.batteryAvailable,volume:systemServices.volumeAvailable,brightness:systemServices.brightnessAvailable,wifi:systemServices.wifiAvailable,bluetooth:systemServices.bluetoothAvailable,locker:systemServices.lockAvailable},cards:tiles.shown,dark:dark,panel:panel,stage:stage,menu:menu.key,active:active?active.appId:"",frames:rows,spaces:spaces,space:spaceIndex,locations:frames.map(function(f){return f.space}),dockOrder:bottom.entries,group:groupMembers.length,unread:notices.length,alert:banner?banner.text:"",widgets:tiles.modalOpen,toast:message,focus:Window.activeFocusItem?Window.activeFocusItem.objectName:""})
    }
    Component {id:frameType;AppFrame{}}
    Item {
        id: surface;anchors.fill:parent
        Item {
            id: scenery;anchors.fill:parent
            Item {
                id:wall;anchors.fill:parent
                Image {anchors.fill:parent;source:assetBase+"wallpaper-"+(desk.dark?"dark":"light")+".jpg";fillMode:Image.PreserveAspectCrop;smooth:true}
                Rectangle {
                    anchors.fill:parent
                    gradient: Gradient {
                        GradientStop {position:0;color:desk.dark?"#30222429":"#47f2eee8"}
                        GradientStop {position:.5;color:desk.dark?"#2a101623":"#43ebe5e8"}
                        GradientStop {position:1;color:desk.dark?"#24000000":"#45d7cfd1"}
                    }
                }
            }
            MouseArea {anchors.fill:parent;acceptedButtons:Qt.LeftButton|Qt.RightButton
                onClicked:{if(mouse.button===Qt.RightButton)desk.openMenu("context",mouse.x,mouse.y);else desk.forceActiveFocus()}}
            Widgets {id:tiles;anchors.fill:parent;visible:!desk.parked.length}
            Column {
                readonly property int inset:Math.round(desk.clamp(desk.width*.022,18,36))
                x:desk.stage||tiles.cardsVisible?parent.width-width-inset:inset
                y:desk.barH+30;spacing:18
                Repeater {
                    model:[["desktop-folder","设计资料","design"],["home","个人空间","local"]]
                    delegate: Rectangle {
                        width:90;height:96;radius:16;color:shortcut.containsMouse?desk.hover:"transparent"
                        Image {objectName:"desktop-icon-"+modelData[2];anchors.horizontalCenter:parent.horizontalCenter;y:4;width:60;height:60;source:desk.icon(modelData[0]);sourceSize:Qt.size(120,120)}
                        Caption {anchors.horizontalCenter:parent.horizontalCenter;y:60;text:modelData[1];px:16;color:desk.dark?"white":"#142337"
                            style:Text.Raised;styleColor:desk.dark?"#8a091526":"#AAffffff"}
                        MouseArea{id:shortcut;anchors.fill:parent;hoverEnabled:true;onClicked:desk.showApp("files",modelData[2])}
                    }
                }
            }
            // Only the foreground samples this group. Inactive windows use the
            // wallpaper, so the shared blur never reads from its own output.
            Item {
                id:backgroundWindows
                width:parent.width;height:parent.height
                x:windowLayer.x;opacity:windowLayer.opacity
            }
        }
        Item {
            id:windowLayer;width:parent.width;height:parent.height
            ParallelAnimation {
                id:slide
                NumberAnimation {id:slideX;target:windowLayer;property:"x";to:0;duration:315;easing.type:Easing.OutCubic}
                NumberAnimation {target:windowLayer;property:"opacity";from:.22;to:1;duration:245;easing.type:Easing.OutCubic}
            }
        }
        Row {
            visible:desk.pages>1
            x:(desk.railW-width)/2;y:desk.dockY-43;spacing:3
            Repeater {
                model:2
                TileButton {
                    text:index===0?"上一页":"下一页"
                    px:12; width:53;height:27
                    base:desk.dark?"#cf15253b":"#d4f5f8ff"
                    over:desk.dark?"#466180":"#fafcff"
                    onClicked:desk.railPage=(desk.railPage+(index===0?-1:1)+desk.pages)%desk.pages
                }
            }
        }
        Rectangle {
            visible:desk.snapPreview!==0;radius:19;color:"#2fa9c7ef";border.width:2;border.color:"#cde4f1ff"
            x:desk.snapPreview===2?(desk.width+desk.railW)/2+5:desk.railW+10;y:desk.barH+9
            width:desk.snapPreview===3?desk.width-desk.railW-20:(desk.width-desk.railW)/2-15;height:desk.dockY-desk.barH-24
        }
    }
    SceneTexture {id:wallTexture;scene:softwareMode?null:wall;sigma:22}
    // Keep the backdrop alive until a closing or minimizing frame reaches the Dock.
    Timer {id:releaseBackdrop;interval:750}
    Connections {target:desk;function onActiveChanged(){if(!desk.active)releaseBackdrop.restart()}}
    SceneTexture {id:baseTexture;scene:!softwareMode&&(desk.active||releaseBackdrop.running)?scenery:null;sigma:22}
    SceneTexture {id:contentTexture;scene:!softwareMode&&((!!desk.panel&&desk.panel!=="overview")||menu.visible||windowReview.visible||recovery.visible||desk.banner!==null)?surface:null;sigma:26}
    Glass {
        z:110;visible:desk.panel==="overview";anchors.fill:parent
        shade:0;rim:0;radius:0;texture:desk.wallMap
        tint:desk.dark?"#b91b2638":"#9bdbe7f4"
    }
    Dock {id:bottom;z:120}
    SessionAlbum {id:albumCard;z:108}
    MenuBar {id:top;z:140}
    MouseArea {
        anchors.fill:parent;z:150;visible:!!desk.panel||menu.visible
        anchors.topMargin:desk.barH;anchors.bottomMargin:desk.height-desk.dockY
        acceptedButtons:Qt.AllButtons;onPressed:desk.dismiss();onWheel:wheel.accepted=true
    }
    ControlPanel {id:controls;z:160;visible:desk.panel==="controls"}
    LocalAgent {id:localAgent;z:170;visible:desk.panel==="assistant"}
    TaskCenter {id:taskSheet;z:170;visible:desk.panel==="taskCenter"}
    InboxSheet {z:170;visible:desk.panel==="inbox" && !inboxRunner.followup.open}
    CopyFollowupSheet {z:170;visible:desk.panel==="inbox" && inboxRunner.followup.open;control:inboxRunner.followup}
    RenameSheet {id:renameSheet;z:170;visible:desk.panel==="rename"}
    BrowserLinks {id:links}
    readonly property alias browserLinks:links
    Finder {id:finder;z:170;visible:desk.panel==="search"||desk.panel==="launcher"}
    Overview {id:overview;z:170;visible:desk.panel==="overview"}
    ActivityCenter {id:center;z:175}
    DesktopMenu {id:menu;z:180}
    Glass {
        z:155;visible:desk.pinZone;width:258;height:110;radius:24;x:26;y:desk.barH+24
        tint:desk.dark?"#dd112840":"#def4f9ff"
        Mark {anchors.horizontalCenter:parent.horizontalCenter;size:28;name:"widgets";y:19}
        Caption {anchors.horizontalCenter:parent.horizontalCenter;text:"松开以固定为小组件";strong:true;y:60;px:16}
    }
    Timer {id:bannerTimer;interval:5500;onTriggered:desk.banner=null}
    Glass {
        id:noticeBanner
        z:190;visible:!!desk.banner;width:Math.min(335,desk.width-32)
        height:bannerActions.visible?bannerActions.y+bannerActions.height+12:74
        radius:19;x:desk.width-width-16;y:desk.barH+12
        tint:desk.dark?"#e9212c3e":"#def2f6fd";texture:desk.overlayMap
        Image {x:15;y:17;width:40;height:40;source:desk.banner?desk.icon(desk.banner.app):""}
        Column {x:68;y:14;spacing:4;width:parent.width-x-42
            Caption {text:desk.banner?desk.banner.title:"";strong:true;width:parent.width}
            Caption {text:desk.banner?(desk.banner.source?desk.banner.source+" · ":"")+desk.banner.text:"";color:desk.muted;px:13;width:parent.width}
        }
        MouseArea {
            objectName:"banner-body";width:parent.width;height:bannerActions.visible?bannerActions.y:parent.height
            property var pressedNotice:null
            onPressed:pressedNotice=desk.banner
            onCanceled:pressedNotice=null
            onClicked:{if(pressedNotice===desk.banner)desk.followAlert(pressedNotice);pressedNotice=null}
        }
        NoticeActions {
            id:bannerActions;notice:desk.banner;prefix:"banner-action"
            x:14;y:68;width:parent.width-2*x
        }
        TileButton {anchors.right:parent.right;anchors.rightMargin:9;y:8;symbol:"close";width:26;height:26;onClicked:desk.banner=null}
        onVisibleChanged:if(visible&&!reduceMotion)arrive.restart()
        NumberAnimation on scale {id:arrive;from:.93;to:1;duration:245;easing.type:Easing.OutCubic;running:false}
    }
    Timer {id:messageTimer;interval:2500;onTriggered:desk.message=""}
    Rectangle {visible:!!desk.message&&!menu.visible;z:410;color:desk.dark?"#ef1f2c43":"#f2f6faff";radius:14;anchors.horizontalCenter:parent.horizontalCenter;y:desk.dockY-60;height:42;width:Math.min(desk.width-22,toastText.implicitWidth+36)
        Caption{id:toastText;anchors.centerIn:parent;width:parent.width-36;text:desk.message}}
    LayoutRestore {id:recovery;z:295}
    WindowReview {id:windowReview;z:300}
    Welcome {id:entry;anchors.fill:parent;z:400}
    PairingPrompt {
        id:pairing;z:420
        allowed:desk.ready && !desk.inWelcome && !desk.requestedPower && !systemServices.locked &&
                !menu.visible && !tiles.modalOpen && !windowReview.preview && !recovery.deciding &&
                !!desk.deviceBrowser && desk.deviceBrowser.visible && desk.deviceBrowser.page==="bluetooth" &&
                (desk.deviceBrowser.compact ? desk.panel==="controls" && controls.detail==="bluetooth" :
                 !desk.panel && !!desk.active && desk.active.appId==="settings")
    }
    Shortcut {sequence:"Ctrl+Alt+L";onActivated:desk.lockScreen()}
    Shortcut {sequence:"Ctrl+Shift+N";enabled:!desk.active||desk.active.appId!=="files";onActivated:desk.openPanel("notifications")}
    Shortcut {sequence:"Ctrl+Alt+W";onActivated:desk.welcome()}
    Shortcut {sequence:"Ctrl+K";onActivated:desk.openPanel("search")}
    Shortcut {sequence:"Ctrl+Shift+J";enabled:desk.taskCenterEnabled;onActivated:desk.openTasks()}
    Shortcut {sequence:"Ctrl+Shift+K";enabled:desk.assistantEnabled
        onActivated:desk.openPanel("assistant")}
    Shortcut {sequence:"F3";onActivated:desk.toggleOverview()}
    Shortcut {sequence:"Alt+Tab";onActivated:desk.cycleOverview()}
    Shortcut {sequence:"Ctrl+Alt+Left";onActivated:desk.stepSpace(-1,false)}
    Shortcut {sequence:"Ctrl+Alt+Right";onActivated:desk.stepSpace(1,false)}
    Shortcut {sequence:"Ctrl+Alt+Shift+Left";onActivated:desk.stepSpace(-1,true)}
    Shortcut {sequence:"Ctrl+Alt+Shift+Right";onActivated:desk.stepSpace(1,true)}
    Shortcut {sequence:"Alt+L";onActivated:desk.openPanel("launcher")}
    Shortcut {sequence:"Alt+D";onActivated:desk.showDesktop()}
    Shortcut {sequence:"Alt+S";onActivated:desk.toggleStage()}
    Shortcut {sequence:"Alt+Left";onActivated:desk.tile(desk.active,"left")}
    Shortcut {sequence:"Alt+Right";onActivated:desk.tile(desk.active,"right")}
    Shortcut {sequence:"Ctrl+W";onActivated:{
        if(desk.panel==="taskCenter" || desk.panel==="inbox" || desk.panel==="rename" ||
           localAgent.preparingPair || localAgent.noteSelection)desk.dismiss()
        else if(!desk.active||!desk.active.content||!desk.active.content.closeTab||!desk.active.content.closeTab())desk.close(desk.active)
    }}
    Shortcut {sequence:"Ctrl+Q";autoRepeat:false;onActivated:desk.requestExit()}
    Shortcut {sequence:"Ctrl+M";onActivated:desk.minimize(desk.active)}
    Shortcut {sequence:"F11";onActivated:bridge.fullScreen()}
    Shortcut {sequence:"Alt+`";onActivated:if(desk.frames.length)desk.focusWindow(desk.frames[(desk.frames.indexOf(desk.active)+1)%desk.frames.length],true)}
    Shortcut {sequence:"Esc";enabled:!!desk.panel||menu.visible;onActivated:{
        if(desk.panel==="launcher")finder.leaveFolder()
        else if(desk.panel==="controls" && controls.detail)controls.back()
        else if(desk.panel==="taskCenter" && deliveryHistory.open)taskSheet.hideDeliveries()
        else if(desk.panel==="taskCenter" && taskSheet.previewing)taskSheet.closePicture()
        else desk.dismiss()
    }}
}
