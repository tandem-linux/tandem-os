import QtQuick 2.15
import QtQuick.Controls 2.15

AbstractButton {
    id: button
    property bool primary: false
    implicitWidth: Math.max(38, label.implicitWidth+24)
    implicitHeight: 34
    padding: 0
    activeFocusOnTab: true
    hoverEnabled: true
    Accessible.name: text
    background: Rectangle {
        radius: 8
        color: button.primary ? (desk.dark ? "#b9bde5" : "#4c588c") : button.hovered ? (desk.dark ? "#384455" : "#e6ebf3") : desk.hover
        opacity: button.enabled ? (button.pressed ? .82 : 1) : .48
        border.width: button.visualFocus ? 2 : 0
        border.color: desk.accent
    }
    contentItem: Text {
        id: label; text: button.text
        font.pixelSize:13; font.weight:button.primary?Font.DemiBold:Font.Medium
        color:button.primary ? (desk.dark ? "#20273c" : "#ffffff") : desk.ink
        horizontalAlignment:Text.AlignHCenter;verticalAlignment:Text.AlignVCenter
        elide:Text.ElideRight
    }
}
