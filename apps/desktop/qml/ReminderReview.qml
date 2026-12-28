import QtQuick
import QtQuick.Window
import "ReminderIntent.js" as Intent
import "ReminderSchedule.js" as Schedule
import "ReminderStore.js" as Store

// One private calendar process per proposal. Only the two opaque references
// go over the pipe. The desktop resolves them in this foreground view.
Column {
    id: review
    objectName:"reminder-review"
    spacing:14
    visible:showing
    enabled:visible && foreground
    signal hint(string message)
    signal back(bool clearText)
    readonly property var channel:typeof calendarSession!=="undefined"?calendarSession:null
    readonly property bool available:!!channel && channel.available &&
        !!desk.widgets && typeof desk.widgets.createReminder==="function"
    readonly property bool fileAvailable:typeof calendarFileSession!=="undefined" && !!calendarFileSession &&
        calendarFileSession.available
    property bool fileRequested:false
    readonly property bool hasRecent:available && desk.panel==="assistant" && !!desk.widgets.latestReminder()
    readonly property bool foreground:available && desk.ready && desk.panel==="assistant" &&
        desk.assistantEnabled && !windowActions.localBusy && !!Window.window && Window.window.active
    readonly property bool showing:phase!==""
    readonly property bool pending:!!operation
    readonly property bool approving:phase==="draft" || phase==="undo"
    property string phase:""
    property string operation:""
    property string refId:""
    property string revision:""
    property var record:null
    property var lastSource:null
    property var selectedSource:null
    property var proposalSource:null
    function reference(entry){
        return entry?{taskId:entry.taskId,id:entry.id,listId:entry.listId}:null
    }
    function sameSource(){
        if(!record || !record.link)return true
        var source=desk.widgets.reminderSource(record.link)
        return source && Store.label(source)===record.text &&
            proposalSource && source.modified===proposalSource.modified &&
            source.created===proposalSource.created
    }
    property string message:""
    property int space:-1
    property double started:0
    property int offset:0
    property bool approved:false
    property string observed:""
    property bool checked:false
    readonly property bool current:foreground && space===desk.spaceIndex
    onCurrentChanged:if(showing && !current){
        reset()
        if(desk.panel==="assistant")desk.dismiss()
    }
    function reset(){
        phase="";operation="";approved=false;observed="";checked=false
        refId="";revision="";record=null;proposalSource=null;message="";space=-1;fileRequested=false
        if(channel)channel.stop()
    }
    function close(clear){
        reset()
        back(clear)
    }
    function fail(reason){
        operation="";approved=false
        phase="error";message=reason
        channel.stop()
    }
    function fresh(){
        var now=new Date(), stamp=Schedule.minute(now)
        return current && record && now.getTimezoneOffset()===offset &&
            now.getTime()>=started && now.getTime()-started<120000 &&
            stamp.slice(0,10)===Schedule.minute(new Date(started)).slice(0,10) &&
            record.date+" "+record.time>stamp
    }
    function send(op){
        if(!current || pending)return
        operation=op;observed="";checked=false
        channel.request(op,refId,revision)
    }
    function offer(text){
        if(showing)return true
        var now=new Date(), recent=/^(?:请)?(查看|撤销)(?:上次|上一条)(?:创建的|设置的|的)?(?:日历|定时)?提醒[。！!]?$/.exec(text.trim())
        var draft=recent?null:Intent.parse(text,now)
        if(!recent && !draft)return false
        if(!foreground || text.length>160 || (draft && draft.error)){
            hint(!foreground?"当前无法连接本机日历，请稍后再试。":text.length>160?"请将请求缩短到 160 字以内。":draft.error)
            return true
        }
        var saved=recent?desk.widgets.latestReminder():null
        if(recent && !saved){hint("没有可查看的助手提醒。");return true}
        if(draft && draft.fileRequested){
            if(!fileAvailable){hint("当前无法导出日历文件。如只需提醒，请单独设置。");return true}
            // Never put the next step or an approval in the calendar row.
            draft={date:draft.date,time:draft.time,text:draft.text}
            fileRequested=true
        }else fileRequested=false
        if(draft){
            var target=/^继续(上次|上一次|这项|当前)(?:的)?任务$/.exec(draft.text.replace(/\s/g,""))
            if(target){
                var latest=target[1]==="上次" || target[1]==="上一次"
                var link=latest?lastSource:selectedSource
                if(!link || !desk.taskCenterEnabled ||
                   (latest && !Store.sameSource(link,reference(desk.tasks.history[0])))){
                    hint(latest?"没有可确认的上次任务，请从任务中心选择结果。":"请从任务结果点「稍后提醒」，再设置时间。")
                    return true
                }
                var source=desk.widgets.reminderSource(link)
                if(!source){hint("原任务已变化，请在任务中心重新选择。");return true}
                draft.link=link
                draft.text=Store.label(source)
                if(!Store.validRecord(draft)){hint("任务标题过长或含换行，请先修改标题。");return true}
                proposalSource=source
            }
        }
        refId=recent?saved.id:channel.newId()
        revision=recent?saved.revision:channel.newId()
        record=recent?{date:saved.date,time:saved.time,text:saved.text}:draft
        started=now.getTime();offset=now.getTimezoneOffset();space=desk.spaceIndex
        phase=recent?(recent[1]==="撤销"?"checkUndo":"checking"):"preparing"
        send(recent?"reminder_status":"preview_reminder")
        return true
    }
    function confirm(){
        if(!approving || !current || pending)return
        if(!fresh())return fail("时间已变化或确认已过期，请重新核对。")
        var undo=phase==="undo"
        if(!undo && !sameSource())return fail("原任务已变化，请重新核对。")
        approved=true
        phase=undo?"removing":"saving"
        send(undo?"undo_reminder":"create_reminder")
    }
    function lookupUndo(){
        if(!current || pending || phase!=="created")return
        started=Date.now();offset=new Date().getTimezoneOffset()
        phase="checkUndo"
        send("reminder_status")
    }
    function openCalendar(reviewFile){
        if(!current || pending || (phase!=="created" && phase!=="changed"))return
        if(reviewFile && (phase!=="created" || !fileAvailable || !record))return
        var id=refId, rev=revision
        var snapshot=reviewFile?{date:record.date,time:record.time,text:record.text}:null
        desk.dismiss()
        if(!desk.widgets.openReminder(id,rev,snapshot))desk.toast("提醒已变化，请打开日历查看。")
    }
    function handle(action,op){
        if(!current || !pending || op!==operation || checked || action.slice(0,9)!=="calendar.")
            return fail("日历会话已结束，请重新核对。")
        var widgets=desk.widgets, status="stale"
        if(action==="calendar.get_status" && (op==="reminder_status" || observed==="created" || observed==="undone")){
            status=widgets.reminderStatus(refId,revision)
            checked=true
        }else if(action==="calendar.preview_reminder" && op==="preview_reminder" && !observed){
            if(fresh() && sameSource() && widgets.reminderStatus(refId,revision)==="missing")status="ok"
        }else if(approved && !observed && action==="calendar."+op){
            approved=false
            if(fresh()){
                if(op==="create_reminder" && phase==="saving" && sameSource() && widgets.reminderStatus(refId,revision)==="missing")
                    status=widgets.createReminder(refId,revision,record)
                else if(op==="undo_reminder" && phase==="removing" && widgets.reminderStatus(refId,revision)==="created")
                    status=widgets.undoReminder(refId,revision)
            }
        }else return fail("日历请求与本次确认不一致。")
        observed=status
        channel.answer(status,["ok","created","changed"].indexOf(status)>=0?1:0)
    }
    function finish(op,status,count){
        if(!current || !pending || op!==operation)return reset()
        operation="";approved=false
        if(status==="unknown")return fail("结果尚未确认，请先查看日历，不要重复提交。")
        if(status!==observed || count!==(["ok","created","changed"].indexOf(status)>=0?1:0))
            return fail("未能核实日历结果，请在日历中检查。")
        if(op==="preview_reminder" && status==="ok" && fresh())phase="draft"
        else if(checked && status==="created")phase=phase==="checkUndo"?"undo":"created"
        else if(checked && status==="changed")phase="changed"
        else if(checked && status==="undone")phase="undone"
        else return fail("提醒已变化或无法保存，请重新核对。")
        if(phase==="changed" || phase==="undone")channel.stop()
    }
    Connections {
        target:systemServices
        function onTaskSessionInvalidated(){
            if(review.showing){review.reset();desk.dismiss()}
        }
    }
    Connections {
        target:review.channel
        function onAction(name,op){review.handle(name,op)}
        function onFinished(op,status,count){review.finish(op,status,count)}
        function onLost(){
            if(!review.showing)return
            review.fail(review.phase==="saving" || review.phase==="removing" ?
                "日历连接已断开，请先打开日历检查保存结果。":
                "无法确认本机登录状态或连接日历，请解锁后重试。")
        }
    }
    Timer {
        running:review.approving
        interval:1000;repeat:true
        onTriggered:if(!review.fresh())review.fail("确认已过期，请重新核对时间。")
    }
    Rectangle {
        width:parent.width;height:summary.height+32;radius:18
        color:desk.dark?"#55121d30":"#caffffff"
        border.color:desk.line
        Column {
            id:summary;x:18;y:16;width:parent.width-36;spacing:9
            Caption {
                objectName:"reminder-time";width:parent.width
                color:desk.dark?"#abceff":"#225b9f";px:16;strong:true
                text:review.record?review.record.date+"    "+review.record.time+"   ·   本地时间":""
            }
            Caption {
                objectName:"reminder-content";width:parent.width;px:20;strong:true
                elide:Text.ElideNone;wrapMode:Text.Wrap
                text:review.record?review.record.text:""
            }
        }
    }
    Caption {
        objectName:"reminder-state"
        width:parent.width;color:desk.muted;px:14;elide:Text.ElideNone;wrapMode:Text.Wrap
        text:review.phase==="error"?review.message:
             review.phase==="saving"?"正在保存并核对提醒…":
             review.phase==="removing"?"正在撤销并核对结果…":
             review.phase==="undo"?"从日历移除这条提醒？移除后将不再通知。":
             review.phase==="draft" && review.record && review.record.link?"确认后将添加日历提醒。到时点通知可查看这项任务。":
             review.phase==="draft"?"确认后将在本机日历添加一条提醒。":
             review.phase==="created"?"已保存在本机日历。":
             review.phase==="changed"?"提醒已被修改或已到期，请在日历中查看。":
             review.phase==="undone"?"已撤销这条提醒。":"正在核对本机日历…"
    }
    Caption {
        objectName:"reminder-file-next"
        visible:review.fileRequested && (review.phase==="draft" || review.phase==="created")
        width:parent.width;color:desk.muted;px:14;elide:Text.ElideNone;wrapMode:Text.Wrap
        text:review.phase==="draft"?"导出日历文件需要另行确认。":
            "还没有导出。点「导出日历文件」核对内容和位置。"
    }
    Item {
        width:parent.width;height:actions.y+36
        TaskButton {
            objectName:"reminder-cancel"
            text:review.phase==="draft"?"修改":review.approving || review.pending?"取消":"完成"
            onClicked:{
                if(review.phase==="draft" || review.phase==="error")review.close(false)
                else desk.dismiss()
            }
        }
        Row {
            id:actions
            y:width+72>parent.width?42:0
            anchors.right:parent.right;spacing:8
            TaskButton {
                objectName:"reminder-export";visible:review.phase==="created" && review.fileAvailable
                text:review.fileRequested?"导出日历文件":"日历文件";primary:review.fileRequested
                onClicked:if(visible)review.openCalendar(true)
            }
            TaskButton {
                visible:review.phase==="created";objectName:"reminder-request-undo"
                text:"撤销";subtle:true
                onClicked:review.lookupUndo()
            }
            TaskButton {
                visible:review.phase==="created" || review.phase==="changed"
                objectName:"reminder-open";text:"查看日历";primary:!review.fileRequested || review.phase!=="created"
                onClicked:review.openCalendar(false)
            }
            TaskButton {
                visible:review.approving
                objectName:"reminder-confirm";text:review.phase==="undo"?"确认撤销":"确认添加"
                primary:true
                onClicked:review.confirm()
            }
        }
    }
}
