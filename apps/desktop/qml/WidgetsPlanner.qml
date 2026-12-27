import QtQuick 2.15
import QtQuick.Controls 2.15
import "WidgetData.js" as Data

Column {
    id: planner
    property var widgets
    property bool full: true
    property date chosen: widgets.today
    readonly property string key: Data.key(chosen)
    // ListView creates its own value wrappers. Preserve the original index so
    // two identical reminders on the same date can still be edited separately.
    readonly property var entries: widgets.tasks.map(function(t,i) {
        return {date:t.date, text:t.text, done:t.done, sourceIndex:i}
    }).filter(function(t){return t.date===planner.key})
    spacing: 12
    function add() {
        var text = field.text.trim()
        if (!text.length) return
        widgets.tasks=widgets.tasks.concat([{date:key,text:text,done:false}])
        widgets.persist()
        field.clear()
        field.forceActiveFocus()
        Qt.callLater(function(){ list.positionViewAtEnd() })
    }
    function change(item,remove) {
        var tasks=widgets.tasks.slice(), idx=item.sourceIndex
        if(idx<0||idx>=tasks.length)return
        if(remove) tasks.splice(idx,1)
        else tasks[idx]={date:item.date,text:item.text,done:!item.done}
        widgets.tasks=tasks
        widgets.persist()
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
    Text {
        color: desk.ink; font.pixelSize: 15; font.weight: Font.DemiBold
        text:(planner.chosen.getMonth()+1)+"月"+planner.chosen.getDate()+"日 · 提醒事项"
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
                anchors.verticalCenter: parent.verticalCenter; x:2
                width:17; height:17; radius:8.5; border.color: desk.accent; color: row.entry.done?desk.accent:"transparent"
                Text { anchors.centerIn: parent; text: "✓"; color: desk.dark?desk.paper:"white"; font.pixelSize:12; visible:row.entry.done }
            }
            Text {
                x:28; width: parent.width-65; anchors.verticalCenter: parent.verticalCenter
                text: row.entry.text; textFormat: Text.PlainText
                elide: Text.ElideRight; color: row.entry.done?desk.muted:desk.ink; font.pixelSize:14; font.strikeout:row.entry.done
            }
            MouseArea {
                anchors.fill: parent; anchors.rightMargin: 33; cursorShape: Qt.PointingHandCursor
                onClicked: planner.change(row.entry,false)
            }
            WidgetsButton {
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
        WidgetsButton { primary:true; text:"添加"; width:62; height:38; onClicked:planner.add() }
    }
}
