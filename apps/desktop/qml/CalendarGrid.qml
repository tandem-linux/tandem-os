import QtQuick 2.15
import "WidgetData.js" as Data

Item {
    id: month
    property bool interactive: false
    property var reminders: []
    property date selected: new Date()
    property date today: new Date()
    readonly property int yr: selected.getFullYear()
    readonly property int mo: selected.getMonth()
    readonly property int offset: (new Date(yr,mo,1).getDay()+6)%7
    readonly property int days: new Date(yr,mo+1,0).getDate()
    readonly property int rows: Math.ceil((offset+days)/7)+1
    readonly property bool current: mo===today.getMonth() && yr===today.getFullYear()
    signal picked(date day)
    Repeater {
        model: month.days+7
        Item {
            id: cell
            readonly property int number: index-6
            readonly property int slot: index+(number>0?month.offset:0)
            readonly property bool now: month.current && number===month.today.getDate()
            readonly property bool chosen: month.interactive && number===month.selected.getDate()
            readonly property string key: month.yr+"-"+Data.two(month.mo+1)+"-"+Data.two(number)
            readonly property bool hasTask: number>0 && month.reminders.some(function(t){return t.date===key&&!t.done})
            width: month.width/7; height: month.height/month.rows
            x: (slot%7)*width; y: Math.floor(slot/7)*height
            Rectangle {
                anchors.centerIn: parent; width: month.interactive?28:13; height: width
                radius: width/2; color: cell.now?"#dc5b52":(hit.containsMouse?desk.hover:"transparent")
                border.width: cell.chosen?1.5:0; border.color: desk.accent
                Text {
                    anchors.centerIn: parent
                    font.pixelSize: (month.interactive?14:10)-(cell.number>0?0:1)
                    color: cell.now?"white":(cell.number>0?desk.ink:desk.muted)
                    text: cell.number>0?cell.number:"一二三四五六日"[index]
                }
                Rectangle {
                    width: month.interactive?4:2; height: width; radius: width/2
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.bottom: parent.bottom
                    color: cell.now?"white":desk.accent
                    visible: cell.hasTask
                }
            }
            MouseArea {
                id: hit; anchors.fill: parent; enabled: month.interactive && cell.number>0
                hoverEnabled: enabled
                cursorShape: Qt.PointingHandCursor
                onClicked: month.picked(new Date(month.yr,month.mo,cell.number,12))
            }
        }
    }
}
