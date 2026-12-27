import QtQuick 2.15
import QtQuick.Controls 2.15

Button {
    id: button
    property bool primary: false
    property bool subtle: false
    property string symbol: ""
    property color foreground: primary ? "white" : desk.ink
    implicitWidth: symbol ? 34 : Math.max(64,label.implicitWidth+26)
    implicitHeight: 36
    padding: 0
    focusPolicy: Qt.StrongFocus
    hoverEnabled: true
    opacity: !enabled ? .46 : down ? .72 : 1
    Accessible.name: text
    Keys.onReturnPressed: if(!event.isAutoRepeat)clicked()
    Keys.onEnterPressed: if(!event.isAutoRepeat)clicked()
    background: Rectangle {
        radius: 11
        color: button.primary ? (button.hovered?"#225ca8":"#326cb5") :
               button.hovered ? desk.hover : button.subtle ? "transparent" : desk.paper
        border.width: button.visualFocus ? 2 : button.subtle || button.primary ? 0 : 1
        border.color: button.visualFocus ? (desk.dark?"#c3e4ff":"#163f71") : desk.line
    }
    contentItem: Item {
        Caption {
            id: label;anchors.fill:parent
            text:button.text;visible:!button.symbol
            horizontalAlignment:Text.AlignHCenter
            px:14;strong:button.primary;color:button.foreground
        }
        Mark {visible:!!button.symbol;anchors.centerIn:parent;size:17;name:button.symbol}
    }
}
