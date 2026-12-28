import QtQuick
import QtQuick.Controls
import "WidgetData.js" as Data
import "ReminderSchedule.js" as Reminders
import "ReminderStore.js" as Store
import "TaskReceipts.js" as Receipts

Item {
    id: widgets
    readonly property var labels: ({"weather":"天气","calendar":"日历","clock":"时钟","tasks":"提醒事项","note":"速记",
        "battery":"电池","media":"正在播放","photos":"照片","world":"世界时钟","cpu":"CPU","gpu":"GPU","memory":"内存",
        "storage":"存储空间","focus":"专注计时","recent":"最近文件","news":"新闻订阅","home":"智能家庭",
        "shortcuts":"快捷指令","wish":"AI 许愿","clipboard":"剪贴板","activity":"实时活动"})
    readonly property var types: Object.keys(labels)
    readonly property var catalogue: types.concat(desk.wishes.documents.map(function(item){return item.id}))
    property var shown: ["weather","calendar","clock"]
    // Visibility is independent of pinning. Hiding cards keeps positions and stacks.
    property bool showDesktopCards: false
    readonly property bool cardsVisible: showDesktopCards && shown.length>0
    onShowDesktopCardsChanged: persist()
    property var positions: ({})
    property var stacks: []
    property var tasks: []
    property string savedWidgets: ""
    property bool storageValid: false
    property string checkedMinute: ""
    onTasksChanged: checkedMinute=""
    readonly property bool remindersHidden: systemServices.locked || desk.inWelcome || !!desk.requestedPower
    onRemindersHiddenChanged: {
        if (remindersHidden && (section==="calendar" || section==="tasks")) dismiss()
    }
    property string note: ""
    property int zone: 0
    property var world: [1,4,6]
    property int photo: 0
    property string albumQuery:""
    property var albumPhotos:[]
    property int albumSerial:0
    property string albumScope:""
    property string albumGrantId:""
    readonly property var photoList:albumQuery?albumPhotos:widgetBackend.photos
    readonly property string indexScope:fileIndex.grantId+":"+fileIndex.root
    readonly property bool indexOnline:fileIndex.online
    readonly property string indexIssue:!indexOnline?fileIndex.status:
        fileIndex.root&&!fileIndex.grantId?"请重新授权索引目录":""
    property string albumNotice:""
    readonly property string albumStatus:albumQuery?(indexIssue||albumNotice||"暂无匹配的图片"):""
    function albumAuthorized(){
        return !!albumGrantId&&albumGrantId===fileIndex.grantId&&!!albumScope&&albumScope===fileIndex.root
    }
    function clearIndexResults(){
        ++recentSerial;diskRecent=[];recentNotice=""
        ++albumSerial;albumPhotos=[];albumNotice=""
        if(albumQuery)photo=0
    }
    // A disconnected service may still have the same grant. Keep the query
    // until its next handshake, but never keep displaying cached matches.
    onIndexOnlineChanged:if(ready&&!indexOnline)clearIndexResults()
    onIndexScopeChanged:if(ready){
        clearIndexResults()
        if(albumQuery&&!albumAuthorized())useAlbum("")
        latest()
    }
    function useAlbum(query){
        if(query&&(!fileIndex.online||!fileIndex.root||!fileIndex.grantId))return false
        albumSerial++;albumQuery=query;albumScope=query?fileIndex.root:"";albumPhotos=[];photo=0
        albumGrantId=query?fileIndex.grantId:""
        if(query)loadAlbum()
        persist()
        return true
    }
    function loadAlbum(){
        if(albumQuery&&fileIndex.online&&albumAuthorized()){
            albumNotice="正在查找图片…"
            fileIndex.search("album-"+(++albumSerial),albumQuery,"","")
        }
    }
    property bool slides: true
    property string feed: ""
    property var actions: ["切换外观","台前调度","打开速记"]
    readonly property var choices: ["切换外观","台前调度","打开速记","显示桌面","开始专注","新建许愿","搜索","打开文件"]
    property int focusMinutes: 25
    property double focusEnd: 0
    property int pausedTime: 0
    readonly property int remaining: focusEnd ? Math.max(0,Math.ceil((focusEnd-now.getTime())/1000)) : pausedTime||focusMinutes*60
    readonly property string countdown: Data.two(Math.floor(remaining/60))+":"+Data.two(remaining%60)
    readonly property var focusActivity: (focusEnd||pausedTime) ? ({id:"card:focus",title:pausedTime?"专注已暂停":"专注中",
        text:countdown,progress:Math.max(0,1-remaining/(focusMinutes*60))}) : null
    property var diskRecent:[]
    property int recentSerial:0
    property string recentNotice:""
    readonly property string recentStatus:(fileIndex.root&&(indexIssue||recentNotice))||"暂无最近文件"
    readonly property var recent: {desk.library.revision;return fileIndex.root?diskRecent:desk.library.children("recent","").slice(0,10)}
    readonly property bool wantRecent: isPinned("recent")||!!desk.lookup("card:recent")
    function latest(){
        if(wantRecent&&fileIndex.online&&fileIndex.root&&fileIndex.grantId){
            recentNotice="正在读取最近文件…"
            fileIndex.search("widget-recent-"+(++recentSerial),"","","")
        }
    }
    onWantRecentChanged:if(ready)latest()
    Connections {
        target:fileIndex
        function onRefreshed(){widgets.latest();if(widgets.albumQuery)widgets.loadAlbum()}
        function onResults(tag,entries,err){
            if(!fileIndex.online||!fileIndex.root||!fileIndex.grantId)return
            if(tag==="album-"+widgets.albumSerial&&widgets.albumQuery&&widgets.albumAuthorized()){
                widgets.albumNotice=err||""
                widgets.albumPhotos=err?[]:entries.filter(function(r){
                    return r.kind==="photo"&&!r.link&&/\.(jpe?g|png|bmp|gif|webp)$/i.test(r.name)
                }).map(function(r){return fileSupport.image(r.path,r.modified)})
                if(widgets.photo>=widgets.albumPhotos.length)widgets.photo=0
            }
            if(tag==="widget-recent-"+widgets.recentSerial){
                widgets.recentNotice=err||""
                widgets.diskRecent=err?[]:entries.filter(function(e){return e.kind!=="folder"}).slice(0,10)
            }
        }
    }
    property date now: new Date()
    property date today: new Date()
    readonly property var outstanding: remindersHidden?[]:tasks.filter(function(t){
        return t.date===Data.key(today) && !t.done
    }).map(function(t){
        return Reminders.validTime(t.time)?Object.assign({},t,{title:t.time+"  "+t.text}):t
    })
    readonly property string nextReminder: {
        if(remindersHidden)return ""
        var d=Data.key(today),next=null
        tasks.forEach(function(t){
            if(t.done||t.date<d||t.notified)return
            if(!next||t.date<next.date||(t.date===next.date && Reminders.validTime(t.time) &&
                    (!Reminders.validTime(next.time)||t.time<next.time)))next=t
        })
        return next ? (next.date===d?"今天":next.date.slice(5))+
                (Reminders.validTime(next.time)?" "+next.time:"")+" · "+next.text : ""
    }
    readonly property alias weather: weatherData
    readonly property bool hasWeather: !!weatherData.report.time
    readonly property string weatherSummary: weatherData.city+(hasWeather?" "+Math.round(weatherData.report.temp)+"° · "+Data.condition(weatherData.report.code)[0]:" · "+noWeather)
    readonly property string noWeather: weatherData.busy?"正在获取预报":(widgetBackend.offline?"离线 · 暂无预报":"天气暂不可用")
    property string section: ""
    property string contextTile: ""
    readonly property bool modalOpen: sheet.visible
    readonly property int inset: width<600?12:26
    readonly property int topInset: desk.barH + inset
    readonly property int usableBottom: height - desk.dockH - Math.max(16,height*.035) - 16
    readonly property int usableWidth: width-inset*2
    readonly property int rows: Math.max(1,Math.floor((usableBottom-topInset+14)/163))
    property bool ready: false
    property int page: 0
    property int pages: 1
    property int sensorViews: 0
    property int weatherViews: 0
    property string dragOver: ""
    readonly property bool monitoring: sensorViews>0||isPinned("cpu")||isPinned("gpu")||isPinned("memory")||isPinned("storage")
    onMonitoringChanged: {
        widgetBackend.monitor(monitoring)
    }
    function generated(k){return k.indexOf("generated:")===0}
    function label(k){return generated(k)?desk.wishes.titleFor(k):labels[k]||""}
    function edit() { showDesktopCards=true; open("edit") }
    function toggleDesktopCards() {
        if(!shown.length)edit()
        else showDesktopCards=!showDesktopCards
    }
    function calendar() { open("calendar") }
    function dismiss() { sheet.close() }
    function open(kind) {
        if(generated(kind)){dismiss();desk.popCard(kind);return}
        section=kind
        sheet.open()
        scroller.contentY=0
    }
    function currentSettings() {
        if(!ready || !storageValid || bridge.read("widgets","")!==savedWidgets)return null
        return savedWidgets ? JSON.parse(savedWidgets) : {}
    }
    function persist() {
        // Ordinary edits (e.g. typing in a note) do not need synchronous I/O.
        // Keep the stored calendar intact, including its deletion receipts.
        var state=currentSettings()
        if(!state)return false
        var next=JSON.stringify(Object.assign(state,{showDesktopCards:showDesktopCards,shown:shown,positions:positions,tasks:state.tasks||[],note:note,zone:zone,city:weatherData.city,
            stacks:stacks,world:world,folder:widgetBackend.folder,albumQuery:albumQuery,albumScope:albumScope,albumGrantId:albumGrantId,slides:slides,feed:feed,actions:actions,
            focusMinutes:focusMinutes,focusEnd:focusEnd,pausedTime:pausedTime}))
        if(!bridge.write("widgets",next))return false
        savedWidgets=next
        return true
    }
    function calendarSettings() {
        if(!desk.ready || remindersHidden)return null
        var state=currentSettings()
        return state && JSON.stringify(state.tasks||[])===JSON.stringify(tasks) ? state : null
    }
    function saveTasks(next,removed) {
        var state=calendarSettings()
        if(!state)return false
        state.tasks=next
        if(removed && removed.assistantId) {
            state.reminderReceipts=(state.reminderReceipts||[]).concat([{
                id:removed.assistantId,revision:removed.assistantRevision
            }]).slice(-64)
        }
        if(!Store.valid(state))return false
        var payload=JSON.stringify(state)
        if(!bridge.commitWidgets(savedWidgets,payload))return false
        savedWidgets=payload
        tasks=next
        return true
    }
    function reminderStatus(id,rev) {
        if(!Store.uuid(id)||!Store.uuid(rev))return "stale"
        var state=calendarSettings()
        if(!state)return "stale"
        var task=tasks.find(function(t){return t.assistantId===id})
        if(task)return task.assistantRevision===rev ? Store.status(task) : "stale"
        var removed=(state.reminderReceipts||[]).find(function(r){return r.id===id})
        return !removed?"missing":removed.revision===rev?"undone":"stale"
    }
    function reminderSource(link) {
        var lib=desk.library, wishes=desk.wishes
        if(!Receipts.validLink(link) || remindersHidden || !lib || !wishes ||
           !lib.savedPayload || bridge.read(lib.storageKey,"")!==lib.savedPayload ||
           !wishes.savedPayload || bridge.read(wishes.storageKey,"{}")!==wishes.savedPayload)return null
        return Receipts.resolve(lib,wishes,widgets,link)
    }
    function createReminder(id,rev,record) {
        if(!Store.validRecord(record))return "stale"
        var status=reminderStatus(id,rev)
        if(status==="created"||status==="changed") {
            var old=tasks.find(function(t){return t.assistantId===id})
            return old.date===record.date && old.time===record.time && old.text===record.text &&
                   Store.sameSource(old.link,record.link) ? status : "stale"
        }
        if(status!=="missing")return status
        if(!Store.future(record))return "stale"
        var task={date:record.date,time:record.time,text:record.text,done:false,assistantId:id,assistantRevision:rev}
        if(record.link){
            var source=reminderSource(record.link)
            if(!source || Store.label(source)!==record.text)return "stale"
            task.link=Object.assign({},record.link)
        }
        task.assistantDigest=Store.digest(task)
        return saveTasks(tasks.concat([task]))?"created":"stale"
    }
    function undoReminder(id,rev) {
        var status=reminderStatus(id,rev)
        if(status!=="created")return status
        var index=tasks.findIndex(function(t){return t.assistantId===id && t.assistantRevision===rev})
        var next=tasks.slice()
        if(index<0)return "stale"
        var removed=next.splice(index,1)[0]
        return saveTasks(next,removed)?"undone":"stale"
    }
    function latestReminder() {
        if(!calendarSettings())return null
        for(var i=tasks.length-1;i>=0;--i) {
            var t=tasks[i]
            if(t.assistantId)return {id:t.assistantId,revision:t.assistantRevision,date:t.date,
                                    time:t.time,text:t.text,status:Store.status(t)}
        }
        return null
    }
    // Resolve both a notification and a calendar click through the current
    // row. History carries no task IDs, saved permissions or executable action.
    function reminderDestination(id,rev,delivered) {
        var status=reminderStatus(id,rev)
        if(status!=="created" && status!=="changed")return null
        var task=tasks.find(function(t){return t.assistantId===id})
        if(!task || (delivered && !task.notified) || task.assistantDigest!==Store.digest(task))return null
        if(!task.link)return {calendar:true}
        if(!reminderSource(task.link))return null
        return {link:task.link}
    }
    function resumeTask(id,rev) {
        if(remindersHidden || !sheet.visible || (section!=="calendar" && section!=="tasks"))return
        var space=desk.spaceIndex
        dismiss()
        Qt.callLater(function(){
            if(!sheet.visible && !desk.panel && space===desk.spaceIndex)desk.followReminder(id,rev,false)
        })
    }
    function revealCalendarFile(path,origin) {
        if(remindersHidden || !path)return
        if(origin){
            if(sheet.visible || desk.active!==origin || ["card:calendar","card:tasks"].indexOf(origin.appId)<0)return
        }else if(!sheet.visible || (section!=="calendar" && section!=="tasks"))return
        var space=desk.spaceIndex
        if(!origin)dismiss()
        Qt.callLater(function(){
            if(sheet.visible || desk.panel || space!==desk.spaceIndex || remindersHidden ||
               (origin && desk.active!==origin))return
            if(!sessionFiles.canReveal(path) || !desk.locateInFiles(fileOps.parent(path),[path],false,false))
                desk.toast("无法定位日历文件，请检查文件窗口和保存位置。")
        })
    }
    function openReminder(id,rev,fileSnapshot) {
        var status=reminderStatus(id,rev)
        if(status!=="created" && status!=="changed")return false
        var task=tasks.find(function(t){return t.assistantId===id})
        if(fileSnapshot && (status!=="created" || task.date!==fileSnapshot.date ||
                task.time!==fileSnapshot.time || task.text!==fileSnapshot.text))return false
        calendar()
        var planner=sheetLoader.item && sheetLoader.item.item
        if(!planner || !planner.revealReminder(task,!!fileSnapshot))return false
        Qt.callLater(function(){
            if(section==="calendar" && sheet.visible)scroller.contentY=Math.max(0,scroller.contentHeight-scroller.height)
        })
        return true
    }
    function checkReminders(at) {
        if(!ready || !desk.ready || remindersHidden || !tasks.length)return
        var stamp=Reminders.minute(at)
        if(checkedMinute===stamp)return
        var pending=Reminders.collect(tasks,stamp)
        // Save before posting so a normal logout/restart cannot replay a
        // notification, even if the user has cleared the notification center.
        if(pending.due.length && saveTasks(pending.tasks)){
            pending.due.forEach(function(t){
                var date=t.date===stamp.slice(0,10)?"":t.date.slice(5)+" "
                var ref=t.assistantId ? {id:t.assistantId,revision:t.assistantRevision} : null
                desk.alert("card:calendar","日历提醒 · "+date+t.time,t.text,ref)
            })
        }
        checkedMinute=stamp
    }
    function setFocus(minutes){
        focusMinutes=minutes; focusEnd=pausedTime=0; persist()
    }
    function toggleFocus(){
        now=new Date()
        if(focusEnd){pausedTime=remaining;focusEnd=0}
        else {focusEnd=now.getTime()+(pausedTime||focusMinutes*60)*1000;pausedTime=0}
        persist()
    }
    function run(action){
        dismiss()
        switch(action){
        case "切换外观":desk.toggleTheme(); break
        case "台前调度":desk.toggleStage(); break
        case "打开速记":open("note");break
        case "显示桌面":desk.showDesktop();break
        case "开始专注":if(!focusEnd)toggleFocus();open("focus");break
        case "新建许愿":desk.wishes.edit("");break
        case "搜索":desk.openPanel("search");break
        case "打开文件":desk.showApp("files");break
        }
    }
    function openRecent(item){dismiss();if(item.path){desk.showApp("files","show:"+item.path);return}desk.showApp(item.type==="note"?"notes":"files",item.id)}
    function nextPhoto(delta){var n=photoList.length;photo=n?(photo+n+delta)%n:0}
    function toggleChoice(field,key){
        var list=widgets[field].slice(),i=list.indexOf(key)
        if(i>=0)list.splice(i,1)
        else {if(list.length>=3)list.shift();list.push(key)}
        widgets[field]=list;persist()
    }
    function isPinned(k){return shown.indexOf(k)>=0}
    function toggle(k){if(isPinned(k))unpin(k);else pin(k)}
    function pin(k){
        if(!generated(k)&&types.indexOf(k)<0)return false
        if(!isPinned(k)){
            shown=shown.concat([k])
            if(k==="news"&&feed)widgetBackend.subscribe(feed)
        }
        showDesktopCards=true
        Qt.callLater(reveal,k)
        persist()
        return true
    }
    function unpin(k){
        if(!isPinned(k))return false
        detach(k);delete positions[k]
        shown=shown.filter(function(t){return k!==t})
        if(k==="clipboard")widgetBackend.record(false)
        Qt.callLater(arrange)
        persist()
        return true
    }
    function deck(k){
        for(var i=0;i<stacks.length;i++)if(stacks[i].items.indexOf(k)>=0)return stacks[i]
        return null
    }
    function keyOf(k){var d=deck(k);return d?d.items[0]:k}
    function stack(a,b){
        if(!isPinned(a)||!isPinned(b)||keyOf(a)===keyOf(b))return false
        var x=deck(a),y=deck(b),key=keyOf(a),drop=keyOf(b)
        var members=(x?x.items:[a]).concat(y?y.items:[b])
        if(positions[drop])positions[key]=positions[drop]
        delete positions[drop]
        stacks=stacks.filter(function(d){return d!==x&&d!==y}).concat([{items:members,at:members.indexOf(a),smart:true}])
        Qt.callLater(reveal,key)
        persist();return true
    }
    function split(k){
        var d=deck(k);if(!d)return false
        stacks=stacks.filter(function(s){return s!==d});persist();Qt.callLater(arrange);return true
    }
    function detach(k){
        var d=deck(k);if(!d)return
        if(d.items.length===2){split(k);return}
        var before=d.items[0],top=d.items[d.at],list=d.items.filter(function(t){return t!==k})
        if(before===k&&positions[k]){positions[list[0]]=positions[k];delete positions[k]}
        replaceDeck(d,{items:list,smart:d.smart,at:Math.max(0,list.indexOf(top))})
        persist();Qt.callLater(arrange)
    }
    function replaceDeck(d,value){
        var copy=stacks.slice(),i=copy.indexOf(d)
        if(i>=0){copy[i]=value;stacks=copy}
    }
    function moveUp(k){
        var d=deck(k),list=d.items.slice(),i=list.indexOf(k)
        if(i<=0)return
        list.splice(i-1,0,list.splice(i,1)[0])
        if(i===1&&positions[d.items[0]]){positions[k]=positions[d.items[0]];delete positions[d.items[0]]}
        replaceDeck(d,{items:list,smart:d.smart,at:list.indexOf(d.items[d.at])})
        persist();Qt.callLater(arrange)
    }
    function cycle(k,step){
        var d=deck(k)
        if(!d)return false
        replaceDeck(d,{items:d.items,smart:d.smart,at:(d.at+step+d.items.length)%d.items.length,hold:Date.now()+30000})
        return true
    }
    function smartRotate(){
        if(modalOpen||!visible)return
        var priority=desk.activities.length?"activity":systemServices.mediaPlaying?"media":outstanding.length?"tasks":""
        var copy=stacks.slice(),dirty=false
        for(var i=0;i<copy.length;i++){
            var d=copy[i],tile=findTile(d.items[0])
            if(!d.smart||!tile||!tile.visible||tile.hovered||d.hold>Date.now())continue
            var p=d.items.indexOf(priority)
            var at=p>=0&&priority!==d.previous?p:(d.at+1)%d.items.length
            copy[i]={items:d.items,at:at,smart:true,previous:priority}
            dirty=true
        }
        if(dirty)stacks=copy
    }
    function findTile(k){
        for(var i=0;i<tiles.count;i++)if(tiles.itemAt(i)&&tiles.itemAt(i).key===k)return tiles.itemAt(i)
        return null
    }
    function reveal(k){
        arrange()
        var t=findTile(keyOf(k))
        if(t)page=t.page
    }
    function targetFor(c){
        for(var i=0;i<tiles.count;i++){
            var t=tiles.itemAt(i)
            if(t&&t!==c&&t.visible&&Math.abs(t.x+t.width/2-c.x-c.width/2)<t.width*.33&&Math.abs(t.y+t.height/2-c.y-c.height/2)<t.height*.34)return t
        }
        return null
    }
    // Preserve manual placements, then page through a column-major grid.
    function arrange(priority) {
        if (!ready || !width || !height) return
        var occupied=[],pending=[],last=0
        function fits(card,x,y,p) {
            for(var k=0;k<occupied.length;k++){
                var t=occupied[k]
                if(t.page===p&&x<t.x+t.width+6&&x+card.width+6>t.x&&y<t.y+t.height+6&&y+card.height+6>t.y)return false
            }
            return true
        }
        function place(card,x,y,p){card.x=x;card.y=y;card.page=p;last=Math.max(last,p);occupied.push(card)}
        var order=shown.slice(),index=order.indexOf(priority)
        if(index>0) order.unshift(order.splice(index,1)[0])
        for(var i=0;i<order.length;i++){
            var key=order[i],card=findTile(key)
            if(!card||key!==keyOf(key))continue
            var saved=positions[key]
            if(saved&&isFinite(saved.x)&&isFinite(saved.y)){
                var x=Math.max(inset,Math.min(width-inset-card.width,saved.x))
                var y=Math.max(topInset,Math.min(usableBottom-card.height,saved.y))
                var p=Math.min(occupied.length,Math.max(0,Math.floor(saved.page||0)))
                if(fits(card,x,y,p)){place(card,x,y,p);continue}
            }
            pending.push(card)
        }
        for(var n=0;n<pending.length;n++){
            var tile=pending[n],found=false
            for(var pg=0;pg<=last+1&&!found;pg++){
                for(var col=0;col<Math.max(1,Math.floor((usableWidth+14)/294))&&!found;col++){
                    for(var r=0;r<rows&&!found;r++){
                        for(var h=0;h<(tile.width<200?2:1);h++){
                            var px=inset+294*col+147*h,py=topInset+163*r
                            if(fits(tile,px,py,pg)){place(tile,px,py,pg);found=true;break}
                        }
                    }
                }
            }
        }
        pages=last+1;page=Math.min(page,last)
    }
    onUsableWidthChanged: Qt.callLater(arrange)
    onTopInsetChanged: Qt.callLater(arrange)
    onUsableBottomChanged: Qt.callLater(arrange)
    onRowsChanged: Qt.callLater(arrange)
    // Loader can release this instance before a queued arrange() runs.
    // Stop at the ready guard before looking up any of its delegates.
    Component.onDestruction: ready=false
    Component.onCompleted: {
        var state
        savedWidgets=bridge.read("widgets","")
        try {
            state=savedWidgets ? JSON.parse(savedWidgets) : {}
            storageValid=Store.valid(state)
        } catch(e){}
        if(state) {
            if(Array.isArray(state.shown)) shown=state.shown.filter(function(k,i){return typeof k==="string"&&(types.indexOf(k)>=0||generated(k))&&state.shown.indexOf(k)===i})
            // Older profiles stored a pin list and always displayed it.
            showDesktopCards=typeof state.showDesktopCards==="boolean"?state.showDesktopCards:Array.isArray(state.shown)
            if(Array.isArray(state.tasks)) tasks=state.tasks.filter(function(t){return t&&typeof t.text==="string"&&typeof t.date==="string"})
            if(state.positions&&typeof state.positions==="object")positions=state.positions
            if(typeof state.note==="string")note=state.note
            if(Number.isInteger(state.zone)&&state.zone>=0&&state.zone<Data.zones.length)zone=state.zone
            if(Data.cities.indexOf(state.city)>=0)weatherData.city=state.city
            if(Array.isArray(state.actions))actions=state.actions.filter(function(a){return choices.indexOf(a)!==-1}).slice(0,3)
            if(Array.isArray(state.world))world=state.world.filter(function(z){return Number.isInteger(z)&&z>=0&&z<Data.zones.length}).slice(0,3)
            if(state.focusMinutes>0&&state.focusMinutes<=120)focusMinutes=state.focusMinutes
            if(state.focusEnd>Date.now()&&state.focusEnd<=Date.now()+7200000)focusEnd=state.focusEnd
            else if(state.pausedTime>0&&state.pausedTime<=focusMinutes*60)pausedTime=state.pausedTime
            if(typeof state.folder==="string")widgetBackend.loadPhotos(state.folder)
            if(state.albumScope===fileIndex.root&&fileIndex.root&&fileIndex.grantId&&state.albumGrantId===fileIndex.grantId
                    &&typeof state.albumQuery==="string"&&state.albumQuery){
                albumScope=state.albumScope;albumGrantId=state.albumGrantId;albumQuery=state.albumQuery;loadAlbum()
            }
            slides=state.slides!==false
            if(typeof state.feed==="string"&&state.feed&&widgetBackend.publicFeed(state.feed)){feed=state.feed;if(feed&&isPinned("news"))widgetBackend.subscribe(feed)}
            var used=[],valid=[]
            if(Array.isArray(state.stacks))state.stacks.forEach(function(d){
                if(!d||!Array.isArray(d.items))return
                var parts=d.items.filter(function(k,i){return isPinned(k)&&used.indexOf(k)<0&&d.items.indexOf(k)===i})
                if(parts.length>1){used=used.concat(parts);valid.push({items:parts,smart:d.smart!==false,at:parts[d.at]?d.at:0})}
            })
            stacks=valid
        }
        ready=true
        if(state&&state.albumQuery&&!albumQuery)persist()
        Qt.callLater(arrange)
        latest()
    }
    Timer {
        interval:1000; running:true; repeat:true
        onTriggered:{
            widgets.now=new Date()
            if(Data.key(widgets.now)!==Data.key(widgets.today)){widgets.today=widgets.now;widgets.loadAlbum()}
            widgets.checkReminders(widgets.now)
            if(widgets.focusEnd&&Date.now()>=widgets.focusEnd){
                widgets.setFocus(widgets.focusMinutes)
                desk.alert("card:focus","专注完成",widgets.focusMinutes+" 分钟已结束，休息一下吧。")
            }
        }
    }
    Timer {interval:15000;repeat:true;running:widgets.stacks.length>0;onTriggered:widgets.smartRotate()}
    Timer {interval:30000;repeat:true;running:widgets.slides&&widgets.isPinned("photos")&&widgets.photoList.length>1;onTriggered:widgets.nextPhoto(1)}
    Timer {interval:900000;repeat:true;running:widgets.isPinned("news")&&!!widgets.feed;onTriggered:if(!widgetBackend.loading)widgetBackend.subscribe(widgets.feed)}
    Timer {interval:60000;repeat:true;running:widgets.isPinned("home")&&widgetBackend.home.configured;onTriggered:if(!widgetBackend.home.busy)widgetBackend.refreshHome()}
    Connections {
        target:widgetBackend
        function onPhotosChanged(){if(widgets.ready&&widgets.albumQuery)widgets.useAlbum("");widgets.photo=0;widgets.persist()}
    }
    WeatherStore {
        id:weatherData
        observing: widgets.ready && (widgets.weatherViews>0 ||
            (widgets.isPinned("weather") && (desk.inWelcome || (widgets.showDesktopCards && widgets.visible))))
        onObservingChanged: {
            if(!widgets.ready)return
            if(observing)weatherData.update(false)
            else weatherData.cancel()
        }
    }

    Repeater {
        id:tiles
        model:widgets.shown
        Item {
            id:card
            property int page: 0
            readonly property string key:modelData
            readonly property var deck:widgets.deck(key)
            readonly property bool stacked:!!deck
            readonly property string kind:stacked?deck.items[deck.at]:key
            readonly property bool hovered: hover.hovered
            objectName:visible?"widget-"+kind:""
            visible:widgets.showDesktopCards && widgets.page===page && widgets.keyOf(key)===key
            width: !stacked&&(kind==="clock"||kind==="calendar")?133:280
            height:width<200?133:149
            scale:area.drag.active ? 1.035 : widgets.dragOver===key?1.04:1
            rotation: area.drag.active ? -1 : 0
            z:area.drag.active?5:hovered?2:0
            Behavior on scale {NumberAnimation {duration:reduceMotion?0:150}}
            Behavior on rotation {NumberAnimation {duration:reduceMotion?0:150}}
            Accessible.name:widgets.label(kind)
            Accessible.role:Accessible.Button
            Accessible.onPressAction:widgets.open(kind)
            activeFocusOnTab:true
            Keys.onReturnPressed:widgets.open(kind)
            Keys.onSpacePressed:widgets.open(kind)
            Keys.onLeftPressed:widgets.cycle(key,-1)
            Keys.onRightPressed:widgets.cycle(key,1)
            Keys.onMenuPressed:{widgets.contextTile=kind;widgets.open("context")}
            Rectangle {
                visible:card.stacked
                x:10;y:9;width:parent.width-20;height:parent.height-2;radius:23
                color:desk.dark?"#70223045":"#88eff6fd";border.color:desk.line
            }
            Glass {
                anchors.fill:parent;radius:25; shade:.84
                tint: desk.dark?"#a0172237":"#adedf4fb"
                offsetX:card.x;offsetY:card.y
            }
            HoverHandler {id:hover}
            MouseArea {
                id:area
                anchors.fill:parent
                acceptedButtons:Qt.LeftButton|Qt.RightButton
                cursorShape:drag.active?Qt.ClosedHandCursor:Qt.PointingHandCursor
                drag.target:card;drag.threshold:6
                drag.minimumX:widgets.inset;drag.minimumY:widgets.topInset
                drag.maximumX:widgets.width-widgets.inset-card.width
                drag.maximumY:widgets.usableBottom-card.height
                onWheel:{
                    if(card.stacked)widgets.cycle(card.key,wheel.angleDelta.y>0?-1:1)
                    else wheel.accepted=false
                }
                onClicked:{
                    if(mouse.button===Qt.RightButton){
                        widgets.contextTile=card.kind;widgets.open("context")
                    }else widgets.open(card.kind)
                }
                onPositionChanged:{
                    if(!drag.active)return
                    var target=widgets.targetFor(card)
                    widgets.dragOver=target?target.key:""
                }
                onReleased:{
                    if(drag.active){
                        var target=widgets.targetFor(card)
                        widgets.dragOver=""
                        if(target){
                            widgets.positions[target.key]={x:target.x,y:target.y,page:target.page}
                            widgets.stack(card.kind,target.kind)
                        }else{
                            widgets.positions[card.key]={x:card.x,y:card.y,page:card.page}
                            widgets.arrange(card.key);widgets.persist()
                        }
                    }
                }
                onCanceled:{widgets.dragOver="";widgets.arrange()}
            }
            Loader {
                id:face
                anchors.fill:parent
                active:card.visible
                sourceComponent:Component{CardFace{kind:card.kind;hovered:card.hovered}}
            }
            NumberAnimation {id:flip;target:face;property:"opacity";from:.2;to:1;duration:210;easing.type:Easing.OutCubic}
            onKindChanged: if(widgets.ready&&stacked&&!reduceMotion)flip.restart()
            Rectangle {
                visible:card.activeFocus||widgets.dragOver===card.key
                anchors.fill:parent;radius:25;border.width:2;border.color:desk.accent;color:"transparent"
            }
            Rectangle {
                visible:card.stacked;anchors.right:parent.right;anchors.rightMargin:5;anchors.verticalCenter:parent.verticalCenter
                width:8;height:Math.min(82,card.deck?card.deck.items.length*7+6:0);radius:4;color:"#48304157"
                Rectangle{
                    width:4;height:4;x:2;radius:2;color:"white"
                    y:card.deck?4+(parent.height-12)*card.deck.at/(card.deck.items.length-1):4
                    Behavior on y{NumberAnimation{duration:reduceMotion?0:155}}
                }
            }
            Rectangle {
                anchors.right:parent.right;anchors.rightMargin:8;y:-12
                visible:card.hovered&&!area.drag.active
                width:tools.width+4;height:28;radius:14;color:desk.dark?"#ec293546":"#eff5f8ff";border.color:desk.line
                Row {
                    id:tools;x:2;y:2;spacing:1
                    WidgetsButton {objectName:"stackPrev";visible:card.stacked;width:25;height:24;flat:true;radius:12;text:"‹";size:19;accessibleName:"上一张";onClicked:widgets.cycle(card.key,-1)}
                    WidgetsButton {objectName:"stackNext";visible:card.stacked;width:25;height:24;flat:true;radius:12;text:"›";size:19;accessibleName:"下一张";onClicked:widgets.cycle(card.key,1)}
                    WidgetsButton {objectName:"options-"+card.kind;width:29;height:24;flat:true;radius:12;text:"•••";size:10;accessibleName:"更多操作";onClicked:{widgets.contextTile=card.kind;widgets.open("context")}}
                }
            }
        }
    }
    Rectangle {
        visible:widgets.showDesktopCards && widgets.pages>1
        anchors.horizontalCenter:parent.horizontalCenter;y:desk.barH+1
        color:desk.dark?"#c6223045":"#ccf0f6fc";radius:12;width:pageControls.width+6;height:24
        Row {
            id:pageControls;anchors.centerIn:parent;spacing:4
            WidgetsButton {objectName:"widgetsPreviousPage";width:30;height:22;flat:true;text:"‹";size:18;onClicked:widgets.page=(widgets.page+widgets.pages-1)%widgets.pages}
            CardText {text:(widgets.page+1)+" / "+widgets.pages;anchors.verticalCenter:parent.verticalCenter;font.pixelSize:12}
            WidgetsButton {objectName:"widgetsNextPage";width:30;height:22;flat:true;text:"›";size:18;onClicked:widgets.page=(widgets.page+1)%widgets.pages}
        }
    }

    Popup {
        id:sheet
        objectName:"widgetsSheet"
        parent:Overlay.overlay
        z:9000
        x:Math.round((widgets.width-width)/2);y:Math.round((widgets.height-height)/2)
        width:Math.min(widgets.width-26,widgets.section==="edit"?566:418)
        height:Math.min(widgets.height-44,46+bodyColumn.implicitHeight)
        padding:22
        focus:true;modal:true
        closePolicy:Popup.CloseOnEscape|Popup.CloseOnPressOutside
        Overlay.modal:Rectangle {color:"#290f172b"}
        enter:Transition {
            enabled:!reduceMotion
            NumberAnimation{property:"scale";from:.96;to:1;duration:170;easing.type:Easing.OutCubic}
            NumberAnimation{property:"opacity";from:0;to:1;duration:150}
        }
        background:Glass {
            radius:27;shade:1.15
            tint:desk.dark?"#ee202c40":"#edf5f9ff"
            offsetX:sheet.x;offsetY:sheet.y
        }
        contentItem:Flickable {
            id:scroller
            clip:true;contentWidth:width;contentHeight:bodyColumn.implicitHeight
            ScrollBar.vertical:ScrollBar {
                policy:widgets.section==="context"?ScrollBar.AlwaysOff:ScrollBar.AsNeeded
            }
            boundsBehavior:Flickable.StopAtBounds
            Column {
                id:bodyColumn
                width:scroller.width;spacing:15
                Item {
                    width:parent.width;height:34
                    CardText {
                        anchors.verticalCenter:parent.verticalCenter
                        width:parent.width-50
                        font.weight:Font.DemiBold;font.pixelSize:21
                        text:widgets.section==="edit"?"编辑小组件":widgets.section==="stackEdit"?"编辑叠放":widgets.section==="stackPicker"?"选择要叠放的小组件":widgets.label(widgets.section==="context"?widgets.contextTile:widgets.section)
                    }
                    WidgetsButton {
                        objectName:"widgetsClose";anchors.right:parent.right;width:34;radius:17;text:"×";size:21;accessibleName:"关闭"
                        onClicked:sheet.close()
                    }
                }
                Loader {
                    id:sheetLoader
                    width:parent.width
                    active:widgets.section!==""
                    sourceComponent:["edit","context","stackEdit","stackPicker"].indexOf(widgets.section)>=0?editor:panel
                }
            }
        }
        onClosed:widgets.section=""
    }
    Component {id:editor;CardEditor{}}
    Component {id:panel;CardPanel{kind:widgets.section}}
}
