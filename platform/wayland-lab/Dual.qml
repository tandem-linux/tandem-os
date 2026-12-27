import QtQuick 2.15
import QtQuick.Window 2.15
import "MoveFromBar.js" as MoveFromBar
import "file:///project/apps/desktop/qml" as Tandem

// Each client is its own xdg-toplevel. The shared title logic comes from
// production. This sample supplies a real fullscreen action in its menu.
Rectangle {
    id: desk
    width: 670; height: 414
    readonly property bool dark: night
    readonly property color paper: dark ? "#202535" : "#f7f9fd"
    readonly property color ink: dark ? "#f4f7ff" : "#192539"
    readonly property color accent: dark ? "#9dc9ff" : "#1562cf"
    readonly property color muted: dark ? "#a4b0c9" : "#52637a"
    readonly property real barHeight: bar.height
    readonly property bool secondary: Screen.devicePixelRatio > 1
    // In the drag test, keep each preview's identity even on the other
    // monitor. The older DPI fixture leaves previewSlot unset.
    readonly property bool mountain: previewSlot ? previewSlot === 2 : secondary
    readonly property bool full: nativeView.visibility === Window.FullScreen
    color: paper
    function focusWindow(frame, focus) {}
    function close(frame) {nativeView.close()}
    function minimize(frame) {console.info("LAB minimize"); nativeView.showMinimized()}
    function openMenu(kind, x, y) {
        menu.visible = !menu.visible
        console.info("LAB layout", menu.visible)
    }
    Item {
        id: frame
        anchors.fill: parent
        readonly property string appId: "native"
        readonly property string title: desk.mountain ? "雪峰" : "海岸"
        readonly property bool front: nativeView.active
        readonly property bool moving: false
        readonly property bool grouped: false
        readonly property real pw: width
        readonly property real availW: width
        readonly property string layoutMode: nativeView.visibility === Window.Maximized ? "max" : "free"
        function maximize() {
            console.info("LAB zoom",layoutMode)
            if (layoutMode === "free") nativeView.showMaximized()
            else nativeView.showNormal()
        }
        function moveFromBar(point, offset) {MoveFromBar.begin(nativeView, bar)}
        function endMove(commit) {}
    }
    Tandem.WindowBar {
        id: bar
        width: parent.width
        targetFrame: frame
        Component.onCompleted: console.info("LAB shared WindowBar")
    }
    Image {
        y: bar.height; width: parent.width; height: parent.height-y-47
        source: desk.mountain ? "dark.jpg" : "light.jpg"
        fillMode: Image.PreserveAspectCrop
    }
    Tandem.Caption {
        x: 22; y: parent.height-47; height: 47
        text: previewSlot ? (parent.width < 560 ? "Super + 拖动" : "按住 Super 拖动标题栏") : "tandem OS"
        px: 14; strong: true
    }
    Tandem.Caption {
        anchors.right: parent.right; anchors.rightMargin: 22; y: parent.height-47; height: 47
        text: (desk.secondary ? "显示器 2" : "显示器 1") + "    " + desk.width + " × " + desk.height + "    缓冲区 " + desk.Screen.devicePixelRatio + "×"
        color: desk.muted; px: 14
    }
    Rectangle {
        id: menu
        visible: false
        x: parent.width-166; y: 55; width: 155; height: 46; radius: 12
        color: desk.paper; border.width: 1; border.color: "#307088a3"
        Tandem.Caption {
            anchors.centerIn: parent; text: desk.full ? "退出全屏" : "进入全屏"; px: 15
        }
        MouseArea {
            anchors.fill: parent
            onClicked: {
                menu.visible=false
                if (desk.full) nativeView.showNormal()
                else nativeView.showFullScreen()
            }
        }
    }
}
