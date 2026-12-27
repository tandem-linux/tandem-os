import QtQuick 2.15

Rectangle {
    id: base
    property string text
    property bool primary: false
    property bool flat: false
    property bool selected: false
    property int size: 14
    property int alignment: Text.AlignHCenter
    property string accessibleName: text
    property real reserve: 0
    signal clicked()
    color: primary ? (mouseArea.containsMouse ? "#4c7db6" : "#436a97") : (mouseArea.containsMouse || selected ? (desk.dark?"#33a8caf1":"#20517baa") : flat ? "transparent" : desk.hover)
    radius: 10; implicitHeight: 34; implicitWidth: label.implicitWidth+26
    activeFocusOnTab: true
    border.color: desk.accent; border.width: activeFocus?1:0
    Accessible.name: accessibleName; Accessible.role: Accessible.Button
    Accessible.onPressAction: clicked()
    Keys.onReturnPressed: clicked()
    Keys.onSpacePressed: clicked()
    Text {
        id: label
        anchors.fill: parent; leftPadding: base.alignment===Text.AlignLeft?12:0
        color: base.primary?"white":desk.ink; text: base.text; font.pixelSize: base.size
        horizontalAlignment: base.alignment; verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText;elide: Text.ElideRight
        rightPadding: base.reserve+(base.alignment===Text.AlignLeft?12:0)
    }
    MouseArea { id:mouseArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: base.clicked() }
}
