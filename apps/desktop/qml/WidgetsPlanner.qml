import QtQuick
import QtQuick.Controls
import "WidgetData.js" as Data
import "ReminderSchedule.js" as Reminders

Column {
    id: planner
    property var widgets
    property bool full: true
    property date chosen: widgets.today
    readonly property string key: Data.key(chosen)
    property bool timed: false
    property string message: ""
    property string selectedReminder: ""
    visible: !widgets.remindersHidden
    onKeyChanged: { message="";selectedReminder="" }
    // ListView creates its own value wrappers. Preserve the original index so
    // two identical reminders on the same date can still be edited separately.
    readonly property var entries: widgets.remindersHidden?[]:widgets.tasks.map(function(t,i) {
        return {date:t.date, text:t.text, done:t.done, sourceIndex:i,
                assistantId:t.assistantId||"", assistantRevision:t.assistantRevision||"",
                time:Reminders.validTime(t.time)?t.time:"", notified:!!t.notified,linked:!!t.link}
    }).filter(function(t){return t.date===planner.key})
    spacing: 12
    CalendarFileReview {id:exportSheet;planner:planner}
    function revealReminder(task,reviewFile) {
        var parts=task.date.split("-")
        chosen=new Date(+parts[0],+parts[1]-1,+parts[2],12)
        var index=entries.findIndex(function(t){
            return t.assistantId===task.assistantId && t.assistantRevision===task.assistantRevision
        })
        if(index<0)return false
        selectedReminder=task.assistantId
        Qt.callLater(function(){
            if(selectedReminder===task.assistantId)list.positionViewAtIndex(index,ListView.Center)
        })
        return !reviewFile || exportSheet.begin(entries[index],true)
    }
    function add() {
        var text = field.text.trim()
        if (!text.length) { field.forceActiveFocus(); return }
        var next={date:key,text:text,done:false}
        if (timed) {
            if (!Reminders.validTime(clock.text)) message="请填写 00:00 至 23:59 之间的时间"
            else if (key+" "+clock.text<Reminders.minute(new Date())) message="请选择当前或以后的时间"
            else next.time=clock.text
            if (!next.time) { clock.forceActiveFocus();clock.selectAll();return }
        }
        if (!widgets.saveTasks(widgets.tasks.concat([next]))) {
            message="未能保存提醒，请稍后重试"
            return
        }
        timed=false
        message=""
        field.clear()
        field.forceActiveFocus()
        Qt.callLater(function(){ list.positionViewAtEnd() })
    }
    function change(item,remove) {
        var tasks=widgets.tasks.slice(), idx=item.sourceIndex
        var original=tasks[idx]
        if(!original || original.date!==item.date || original.text!==item.text || original.done!==item.done ||
                (original.time||"")!==item.time || (original.assistantId||"")!==item.assistantId ||
                (original.assistantRevision||"")!==item.assistantRevision)return
        if(remove) tasks.splice(idx,1)
        else {
            tasks[idx]=Object.assign({},original,{done:!item.done})
            if(original.assistantId)tasks[idx].assistantChanged=true
        }
        message=widgets.saveTasks(tasks,remove?original:null)?"":"未能保存提醒，请稍后重试"
    }
    Item {
        width: parent.width; height: 30; visible: planner.full
        WidgetsButton {
            id: back; width: 30; height: 30; radius: 15; text: "‹"; size: 22; accessibleName:"上个月"
            onClicked: planner.chosen=new Date(planner.chosen.getFullYear(),planner.chosen.getMonth()-1,1,12)
        }
        Text {
            x: 44; anchors.verticalCenter: parent.verticalCenter; color: desk.ink; font.pixelSize: 16; font.weight: Font.DemiBold
            text: planner.chosen.getFullYear()+" 年 "+(planner.chosen.getMonth()+1)+" 月"
        }
        WidgetsButton {
            anchors.right: forward.left; anchors.rightMargin: 10; text:"今天"; height:30; size:13
            onClicked:planner.chosen=planner.widgets.today
        }
        WidgetsButton {
            id: forward; anchors.right: parent.right; width: 30; height: 30; radius: 15; text: "›"; size: 22; accessibleName:"下个月"
            onClicked: planner.chosen=new Date(planner.chosen.getFullYear(),planner.chosen.getMonth()+1,1,12)
        }
    }
    CalendarGrid {
        width: parent.width; height: rows*32; visible: planner.full
        interactive:true; selected: planner.chosen; today: planner.widgets.today; reminders: planner.widgets.tasks
        onPicked: planner.chosen=day
    }
    Item {
        width:parent.width;height:32
        Text {
            anchors.verticalCenter:parent.verticalCenter
            width:(clock.visible?clock.x:toggle.x)-6
            color: desk.ink; font.pixelSize: 15; font.weight: Font.DemiBold
            text:(planner.chosen.getMonth()+1)+"月"+planner.chosen.getDate()+"日"+(width>=158?" · 提醒事项":"")
        }
        TextField {
            id:clock;objectName:"widgetReminderTime"
            anchors.right:toggle.left;anchors.rightMargin:8
            visible:planner.timed;width:74;height:32
            inputMask:"99:99;_";inputMethodHints:Qt.ImhDigitsOnly
            color:desk.ink;font.pixelSize:15;font.weight:Font.Medium
            horizontalAlignment:TextInput.AlignHCenter
            Accessible.name:"本地提醒时间，24 小时制"
            background:Rectangle { radius:10;color:desk.paper;border.color:clock.activeFocus?desk.accent:desk.line }
            onTextEdited:planner.message=""
            onAccepted:planner.add()
        }
        WidgetsButton {
            id:toggle;objectName:"widgetReminderToggle";anchors.right:parent.right
            text:planner.timed?"取消时间":"设置时间";width:80;height:32;size:13
            onClicked:{
                planner.message=""
                planner.timed=!planner.timed
                if (planner.timed) {
                    clock.text=Reminders.suggested(planner.key,new Date())
                    clock.forceActiveFocus()
                    clock.selectAll()
                } else field.forceActiveFocus()
            }
        }
    }
    Text {
        objectName:"widgetReminderMessage";visible:!!text;text:planner.message
        width:parent.width;wrapMode:Text.Wrap;font.pixelSize:13;color:desk.dark?"#ffb2a4":"#a5362d"
    }
    ListView {
        id: list
        model: planner.entries
        width: parent.width; height: Math.min(count,4)*34; visible: count>0
        clip:true; boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { }
        delegate: Item {
            id: row
            property var entry: modelData
            width: list.width; height:34
            Rectangle {
                visible:!!planner.selectedReminder && row.entry.assistantId===planner.selectedReminder
                objectName:visible?"widgetReminderTarget":""
                anchors.fill:parent;radius:9;color:desk.accent;opacity:desk.dark ? .28 : .13
            }
            Rectangle {
                anchors.verticalCenter: parent.verticalCenter; x:2
                width:17; height:17; radius:8.5; border.color: desk.accent; color: row.entry.done?desk.accent:"transparent"
                Text { anchors.centerIn: parent; text: "✓"; color: desk.dark?desk.paper:"white"; font.pixelSize:12; visible:row.entry.done }
            }
            Text {
                x:28; width: Math.max(0,parent.width-65-(when.visible?55:0)-resume.width-fileButton.width); anchors.verticalCenter: parent.verticalCenter
                text: row.entry.text; textFormat: Text.PlainText
                elide: Text.ElideRight; color: row.entry.done?desk.muted:desk.ink; font.pixelSize:14; font.strikeout:row.entry.done
            }
            Text {
                id:when;objectName:"widgetReminderAt-"+index
                x:parent.width-85-resume.width-fileButton.width;width:48;anchors.verticalCenter:parent.verticalCenter
                visible:!!text;text:row.entry.time;color:row.entry.done||row.entry.notified?desk.muted:desk.accent
                horizontalAlignment:Text.AlignRight;font.pixelSize:13;font.weight:Font.Medium
            }
            MouseArea {
                objectName:"widgetReminderDone-"+index
                anchors.fill: parent; anchors.rightMargin: 33+resume.width+fileButton.width; cursorShape: Qt.PointingHandCursor
                onClicked: planner.change(row.entry,false)
            }
            WidgetsButton {
                id:fileButton;objectName:"widgetReminderExport-"+index
                visible:exportSheet.available
                x:parent.width-33-resume.width-width;y:2;width:visible?54:0;height:30;radius:10
                flat:true;text:"导出";size:13;accessibleName:"核对日历文件 "+row.entry.text
                onClicked:if(visible)exportSheet.begin(row.entry)
            }
            WidgetsButton {
                id:resume
                objectName:"widgetReminderResume-"+index
                visible:row.entry.linked
                x:parent.width-33-width;y:2;width:visible?54:0;height:30;radius:10
                text:"继续";size:13;accessibleName:"继续任务 "+row.entry.text
                onClicked:planner.widgets.resumeTask(row.entry.assistantId,row.entry.assistantRevision)
            }
            WidgetsButton {
                objectName:"widgetReminderDelete-"+index
                x: parent.width-31; y:2; width:30; height:30; radius:15
                flat:true; text:"×"; size:19; accessibleName:"删除提醒 "+row.entry.text
                onClicked: planner.change(row.entry,true)
            }
        }
    }
    Row {
        width: parent.width; spacing: 10
        TextField {
            id: field
            objectName: "widgetAddReminder"
            width: parent.width-72; height:38; maximumLength:140; placeholderText:"添加提醒事项"
            color: desk.ink; placeholderTextColor:desk.muted; leftPadding:12; font.pixelSize:14
            background:Rectangle {radius:11; color:desk.paper; border.color:field.activeFocus?desk.accent:desk.line }
            onAccepted: planner.add()
        }
        WidgetsButton { objectName:"widgetReminderAdd";primary:true; text:"添加"; width:62; height:38; onClicked:planner.add() }
    }
}
