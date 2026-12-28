import QtQuick
import QtQuick.Controls
import QtQuick.Window

Popup {
    id:review
    required property var planner
    readonly property var channel:typeof calendarFileSession!=="undefined"?calendarFileSession:null
    readonly property bool available:!!channel && channel.available
    property var event:null
    property int index:-1
    property int space:-1
    property bool fromSheet:false
    property bool fromAssistant:false
    property var sourceWindow:null
    property string phase:""
    property string operation:""
    property string path:""
    // The same planner can be in the calendar sheet or a detached card.
    readonly property bool current:!!event && available && !!planner && planner.visible &&
        desk.spaceIndex===space && !desk.panel && !desk.widgets.remindersHidden &&
        (fromSheet ? desk.widgets.modalOpen : !desk.widgets.modalOpen && !!sourceWindow &&
            desk.active===sourceWindow && sourceWindow.visible && !sourceWindow.closing &&
            !sourceWindow.parked && !sourceWindow.minimized && sourceWindow.space===space &&
            sourceWindow.appId===(planner.full?"card:calendar":"card:tasks")) &&
        planner.key===event.date && !!planner.Window.window && planner.Window.window.active &&
        JSON.stringify(project(planner.widgets.tasks[index]))===JSON.stringify(event)
    readonly property bool canShow:["saved","created","undone"].indexOf(phase)>=0
    parent:Overlay.overlay
    z:9100
    modal:true;focus:true;padding:22
    width:Math.min(desk.width-32,480)
    height:Math.min(desk.height-42,body.height+44)
    x:Math.round((desk.width-width)/2);y:Math.round((desk.height-height)/2)
    closePolicy:Popup.CloseOnEscape|Popup.CloseOnPressOutside

    function project(t){
        if(!t)return null
        return {date:t.date,time:t.time || "",text:t.text,id:t.assistantId || "",revision:t.assistantRevision || ""}
    }
    function validSource(){
        if(!current)return false
        if(fromAssistant)return planner.widgets.reminderStatus(event.id,event.revision)==="created"
        return !!planner.widgets.calendarSettings()
    }
    function begin(entry,assistant){
        if(!available || visible)return false
        index=entry.sourceIndex
        space=desk.spaceIndex
        fromSheet=desk.widgets.modalOpen
        fromAssistant=!!assistant
        sourceWindow=fromSheet?null:desk.active
        event=project(entry)
        if(!validSource()){event=null;planner.message="提醒已变化，请重新核对。";return false}
        open()
        return true
    }
    function check(){
        if(!opened || !validSource())return close()
        phase="checking";operation="";path=""
        cancel.forceActiveFocus()
        channel.preview(body,index,event)
    }
    function confirm(){
        if(!opened || guard.running || !operation ||
           (phase!=="draft" && phase!=="created") || !validSource())return close()
        var action=phase==="draft"?"export":"archive"
        phase="writing"
        cancel.forceActiveFocus()
        channel.confirm(operation,action)
    }
    onOpened:check()
    onCurrentChanged:if(!current && visible)close()
    onAboutToHide:if(channel)channel.stop()
    onClosed:{event=null;index=-1;sourceWindow=null;phase="";path="";operation=""}
    Component.onDestruction:if(event && channel)channel.stop()
    Connections {
        target:typeof systemServices!=="undefined"?systemServices:null
        ignoreUnknownSignals:true
        function onTaskSessionInvalidated(){if(review.visible)review.close()}
    }
    Connections {
        target:review.channel
        function onResult(status,id,file){
            if(!review.opened || !review.current)return
            review.operation=id
            if(file)review.path=file
            review.phase=status
            guard.restart()
            cancel.forceActiveFocus()
        }
    }
    Timer {id:guard;interval:550}
    background:Rectangle {radius:22;color:desk.paper;border.color:desk.line}
    contentItem:Item {
        implicitHeight:body.implicitHeight
        Column {
            id:body;width:parent.width;spacing:13
            Caption {
                objectName:"calendar-file-heading";width:parent.width;px:19;strong:true
                text:review.phase==="draft"?"导出日历文件":review.phase==="created"?"已核对导出文件":
                    review.phase==="saved"?"日历文件已保存":review.phase==="undone"?"已归档日历文件":
                    review.phase==="changed"?"日历文件已变化":review.phase==="interrupted"?"上次导出中断":
                    review.phase==="error"?"无法核实导出状态":review.phase==="writing"?"正在写入并核对…":"正在核对日历文件…"
            }
            Flickable {
                width:parent.width;clip:true;boundsBehavior:Flickable.StopAtBounds
                contentWidth:width;contentHeight:details.height
                height:Math.min(contentHeight,Math.max(104,desk.height-202))
                ScrollBar.vertical:ScrollBar{}
                Column {
                    id:details;width:parent.width-12;spacing:9
                    Caption {
                        width:parent.width;color:desk.dark?"#abceff":"#225b9f";strong:true
                        text:!review.event?"":review.event.date+"   "+
                            (review.event.time?review.event.time+" · 本地时间":"全天 · 不设闹钟")
                    }
                    Caption {
                        objectName:"calendar-file-title";width:parent.width;px:17
                        wrapMode:Text.Wrap;elide:Text.ElideNone
                        text:review.event?review.event.text:""
                    }
                    Caption {
                        objectName:"calendar-file-path";width:parent.width;px:13;color:desk.muted
                        visible:!!text;wrapMode:Text.WrapAnywhere;elide:Text.ElideNone;text:review.path
                    }
                    Caption {
                        objectName:"calendar-file-notice";width:parent.width;px:14
                        wrapMode:Text.Wrap;elide:Text.ElideNone
                        text:review.phase==="draft"?"保存为 iCalendar (.ics)，可自行导入其他日历。文件包含上方文字与日期"+
                                (review.event && review.event.time?"、时间和准点提醒。":"。")+"不附带关联任务。":
                            review.phase==="created"?"撤销会把文件移到 archive 文件夹。原提醒和已导入其他日历的副本都会保留。":
                            review.phase==="saved"?"可在其他日历中导入这个文件。导入后可能收到重复提醒。":
                            review.phase==="undone"?"原提醒和已导入的副本不受影响。":
                            review.phase==="changed"?"文件已编辑、移动或被替换。已停止操作。":
                            review.phase==="interrupted"?"请手动检查文件。为保护已有内容，本次不会重新写入或归档。":
                            review.phase==="error"?"请重新打开核对。相同的手动提醒需先区分，确认超时或中断后请检查文件。":""
                    }
                }
            }
            Row {
                anchors.right:parent.right;spacing:8
                TaskButton {
                    id:cancel;objectName:"calendar-file-close";text:review.canShow?"关闭":"取消"
                    onClicked:review.close()
                }
                TaskButton {
                    objectName:"calendar-file-reveal";text:"在文件中显示";visible:review.canShow
                    onClicked:{
                        if(!visible || !review.current)return
                        var file=review.path, origin=review.sourceWindow
                        review.close()
                        desk.widgets.revealCalendarFile(file,origin)
                    }
                }
                TaskButton {
                    objectName:"calendar-file-recheck";text:"核对撤销";visible:review.phase==="saved"
                    onClicked:if(visible)review.check()
                }
                TaskButton {
                    objectName:"calendar-file-confirm";text:review.phase==="draft"?"确认导出":"撤销导出"
                    visible:review.phase==="draft" || review.phase==="created"
                    enabled:visible && !guard.running
                    primary:review.phase==="draft"
                    onClicked:if(enabled)review.confirm()
                }
            }
        }
    }
}
