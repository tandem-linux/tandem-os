import QtQuick 2.15
import QtQuick.Controls 2.15

Button {
    id: control
    property bool subtle: true
    property bool checkedState: false
    property bool compact: false
    property bool leftAlign: false
    property string hint: ""
    property string symbol: ""
    property color foreground: desk.ink
    focusPolicy: Qt.StrongFocus
    hoverEnabled: true
    implicitWidth: compact ? 30 : Math.max(32, label.implicitWidth+20)
    implicitHeight: compact ? 30 : 32
    padding: 0
    opacity: enabled ? 1 : 0.40
    ToolTip.visible: hovered&&!desk.panel&&hint.length>0
    ToolTip.delay: 650
    ToolTip.text: hint
    Accessible.name: hint || text
    background: Rectangle {
        radius: 8
        color: control.checkedState ? (desk.dark ? "#3b5069" : "#dde8f6") :
            control.down || control.hovered ? desk.hover : control.subtle ? "transparent" : desk.paper
        border.width: control.visualFocus || !control.subtle ? 1 : 0
        border.color: control.visualFocus ? desk.accent : desk.line
    }
    contentItem: Text {
        id:label
        text: control.symbol && control.text ? control.symbol+"   "+control.text : control.symbol||control.text
        color: control.foreground
        font.pixelSize: control.compact && control.symbol ? 17 : 13
        font.weight: control.checkedState ? Font.DemiBold : Font.Normal
        horizontalAlignment: control.leftAlign ? Text.AlignLeft : Text.AlignHCenter
        leftPadding: control.leftAlign ? 11 : 0
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
}
