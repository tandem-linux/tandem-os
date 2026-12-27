import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Window 2.15
import "MoveFromBar.js" as MoveFromBar
import "../../apps/desktop/qml" as Tandem

// A thin adapter for the in-process window bar. No desktop IPC, screenshots,
// artificial backdrop texture or attempt to read pixels from another client.
Rectangle {
    id: desk
    width: 552
    height: 390
    readonly property bool dark: false
    readonly property color accent: "#3274da"
    readonly property color ink: "#192536"
    readonly property color muted: "#677589"
    readonly property real barHeight: titleBar.height
    color: ownDecoration ? "#eaf4ff" : "#ffffff"

    function focusWindow(frame, focus) { /* focus belongs to the compositor */ }
    function close(frame) { nativeView.close() }
    function minimize(frame) { nativeView.showMinimized() }
    function openMenu(kind, x, y) {
        controls.x = Math.max(0, Math.min(width - controls.width, x))
        controls.y = y
        controls.open()
    }

    Item {
        id: frame
        anchors.fill: parent
        readonly property string appId: "native"
        readonly property string title: "设计资料"
        readonly property bool moving: false
        readonly property bool grouped: false
        readonly property bool front: nativeView.active
        readonly property real pw: width
        readonly property real availW: width
        readonly property string layoutMode: nativeView.visibility === Window.Maximized ? "max" : "free"
        function maximize() {
            if (layoutMode === "max") nativeView.showNormal()
            else nativeView.showMaximized()
        }
        function moveFromBar(point, offset) { MoveFromBar.begin(nativeView, titleBar.item) }
        function endMove(commit) {}
    }
    Loader {
        id: titleBar
        width: parent.width
        active: ownDecoration
        sourceComponent: Tandem.WindowBar {
            width: parent.width
            targetFrame: frame
            Component.onCompleted: console.info("LAB shared WindowBar")
        }
    }
    Rectangle {
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; top: titleBar.bottom }
        color: "#f6f7fa"
        Text {
            anchors.centerIn: parent
            color: desk.ink
            font.pixelSize: 18
            text: (ownDecoration ? "Tandem" : "Qt") + "    " + desk.width + " × " + desk.height
        }
    }
    Menu {
        id: controls
        MenuItem { text: frame.layoutMode === "max" ? "还原" : "最大化"; onTriggered: frame.maximize() }
        MenuItem { text: "最小化"; onTriggered: desk.minimize(frame) }
        MenuItem { text: "关闭"; onTriggered: desk.close(frame) }
    }
}
