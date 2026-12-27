import QtQuick 2.15
Rectangle {
    id: tile
    property string text: ""
    property string symbol: ""
    property bool selected: false
    property bool bold: false
    property int px: 14
    property int symbolSize: 19
    property alias hovered: area.containsMouse
    property color base: "transparent"
    property color fg: desk.ink
    property color over: desk.hover
    property color activeColor: desk.accent
    signal clicked()
    signal entered()
    implicitWidth: Math.ceil(title.implicitWidth)+(symbol?28:0)+22
    implicitHeight: 32
    radius: 9
    color: selected ? activeColor : area.containsMouse && enabled ? over : base
    opacity: !enabled ? 0.42 : area.pressed ? 0.72 : 1
    Accessible.name: text || symbol
    Accessible.role: Accessible.Button
    Accessible.onPressAction: clicked()
    Row {
        anchors.centerIn: parent; spacing: 7
        Mark {name:tile.symbol;visible:!!tile.symbol;white:tile.selected;size:tile.symbolSize;anchors.verticalCenter:parent.verticalCenter}
        Caption {id:title;text:tile.text;strong:tile.bold;px:tile.px;visible:!!text;color:tile.selected?"white":tile.fg;anchors.verticalCenter:parent.verticalCenter}
    }
    MouseArea {
        id:area;anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
        onClicked:tile.clicked()
        onEntered:tile.entered()
    }
}
