import QtQuick 2.15

// A separate surface below the viewer. The viewer has no access to its state.
Rectangle {
    width: 1440; height: 900
    color: "#8793a1"
    property real progress: 0
    readonly property int barHeight: 0
    // Eight-pixel stripes to the left of the title. Fixed throughout.
    Row {
        x: 360; y: 70
        Repeater {
            model: 24
            Rectangle { width: 8; height: 248; color: index % 2 ? "#202020" : "#e0e0e0" }
        }
    }
    // Change only the background behind the centre. The exposed area
    // above the title and the opaque photo below are independent controls.
    Rectangle {
        x: 566; y: 70; width: 308; height: 480
        color: Qt.rgba(parent.progress, parent.progress, parent.progress, 1)
    }
}
