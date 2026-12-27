import QtQuick 2.15

Rectangle {
    property real value: 0
    height:7;radius:3.5;color:desk.line
    Rectangle {
        height:parent.height;radius:parent.radius;width:parent.width*Math.min(1,Math.max(0,parent.value))
        color:desk.accent
        Behavior on width {NumberAnimation {duration:reduceMotion?0:250;easing.type:Easing.OutCubic}}
    }
}
