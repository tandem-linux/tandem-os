import QtQuick 2.15

// Independent tiled client. Eight logical pixel stripes cross the floating
// title. Uniform margins let the test measure the shadow against known grey.
Rectangle {
    width: 1440; height: 900
    readonly property int barHeight: 0
    color: "#8793a1"
    Row {
        x: parent.width / 2 - 238
        height: parent.height
        Repeater {
            model: 18
            Rectangle { width: 8; height: parent.height; color: index % 2 ? "#202020" : "#e0e0e0" }
        }
    }
}
