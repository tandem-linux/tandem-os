import QtQuick 2.15

Rectangle {
    height:width
    radius:width*.23
    gradient:Gradient {
        GradientStop {position:0;color:"#30445d"}
        GradientStop {position:1;color:"#142235"}
    }
    border.color:"#667e97b0"
    Text {
        anchors.centerIn:parent
        font.family:"monospace";font.pixelSize:Math.max(1,Math.round(parent.width*.5));font.bold:true
        color:"#d9f6ed";text:">_"
    }
}
