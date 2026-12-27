import QtQuick 2.15
import "WidgetData.js" as Data

Item {
    id: face
    property int zone: 0
    property date now: new Date()
    property var parts: Data.zoneTime(now,zone)
    Rectangle {
        anchors.centerIn: parent
        anchors.verticalCenterOffset: 2
        width: dial.width+4
        height: width
        radius: height/2
        color: "#10233550"
    }
    Rectangle {
        id: dial
        anchors.centerIn: parent
        width: parent.width-22; height: width; radius: width/2
        color: desk.paper
        Repeater {
            model: 12
            Text {
                property real angle: (index+1)*Math.PI/6
                x: dial.width*(0.5+Math.sin(angle)*.407)-width/2
                y: dial.height*(0.5-Math.cos(angle)*.407)-height/2
                text: index+1; color: desk.ink; font.pixelSize: 12; font.weight: Font.DemiBold
            }
        }
        Repeater {
            model: 3
            Rectangle {
                x: dial.width/2-width/2
                y: dial.height/2-height
                width: [3.6,2.6,1.4][index]
                height: dial.height*[.25,.36,.43][index]
                radius: width/2
                color: index===2?"#f26c40":desk.ink
                transformOrigin: Item.Bottom
                rotation: [(face.parts[0]%12)*30+face.parts[1]/2,
                    face.parts[1]*6+face.parts[2]/10,face.parts[2]*6][index]
            }
        }
        Rectangle { anchors.centerIn: parent; width: 6; height: 6; radius: 3; border.width: 1; border.color: dial.color; color: "#f26c40" }
    }
}
