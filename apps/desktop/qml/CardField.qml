import QtQuick
import QtQuick.Controls

TextField {
    id:field
    width:parent.width;height:40
    font.pixelSize:14;color:desk.ink
    placeholderTextColor:desk.muted;leftPadding:12
    maximumLength:2048
    selectByMouse:true
    background:Rectangle {color:desk.paper;radius:11;border.color:field.activeFocus?desk.accent:desk.line}
}
