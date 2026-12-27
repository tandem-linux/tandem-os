import QtQuick 2.15
import "MoveFromBar.js" as MoveFromBar
import "file:///project/apps/desktop/qml" as Tandem

// Two independent xdg-toplevels. Only the background process paints scenery
// under the sidebar. The foreground has no backdrop capture or blur code.
Item {
    id: desk
    width: ownDecoration ? 880 : 1280
    height: ownDecoration ? 572 : 800
    readonly property bool dark: night
    property real progress: 0
    readonly property real barHeight: ownDecoration ? bar.height : 0
    readonly property color ink: dark ? "#f3f5ff" : "#1b283b"
    readonly property color paper: dark ? "#222532" : "#f9fbff"
    readonly property color muted: dark ? "#c0ccda" : "#41546c"
    readonly property color accent: dark ? "#9cccff" : "#1468d4"
    readonly property string palette: dark ? "dark" : "light"
    function focusWindow(frame, focus) {}
    function close(frame) {nativeView.close()}
    function minimize(frame) {nativeView.showMinimized()}
    function openMenu(kind, x, y) {}

    Image {
        anchors.fill: parent
        source: ownDecoration ? "" : (desk.palette + ".jpg")
        fillMode: Image.PreserveAspectCrop
        mirror: true
        transformOrigin: Item.Right
        scale: 1 + .24 * desk.progress
    }
    Item {
        id: frame
        anchors.fill: parent
        visible: ownDecoration
        readonly property string appId: "native"
        readonly property string title: "外观"
        readonly property bool front: nativeView.active
        readonly property bool moving: false
        readonly property bool grouped: false
        readonly property real pw: width
        readonly property real availW: width
        readonly property string layoutMode: "free"
        function maximize() {nativeView.showMaximized()}
        function moveFromBar(point, offset) {MoveFromBar.begin(nativeView, bar)}
        function endMove(commit) {}

        Rectangle { width: 230; height: parent.height; color: dark ? "#90161b2a" : "#82eff6ff" }
        Rectangle { x: 230; width: parent.width-x; height: parent.height; color: desk.paper }
        Rectangle { x: 229; width: 1; height: parent.height; color: "#17000000" }
        Tandem.WindowBar {
            id: bar
            width: parent.width
            targetFrame: frame
            sidebarWidth: 230
            Component.onCompleted: console.info("LAB shared WindowBar")
        }
        Column {
            x: 14; y: 82; spacing: 5
            Repeater {
                model: [["settings","通用"],["sun","外观"],["fm-desktop","桌面与程序坞"],["bell","通知"],["keyboard","键盘"],["speaker","声音"]]
                Rectangle {
                    width: 202; height: 39; radius: 11
                    color: index===1 ? (dark ? "#455495ec" : "#28468cec") : "transparent"
                    Image {
                        x: 14; anchors.verticalCenter: parent.verticalCenter
                        width: 19; height: 19; sourceSize: Qt.size(57,57)
                        source: "symbols/"+modelData[0]+"-"+desk.palette+".svg"
                    }
                    Tandem.Caption {
                        x: 45; height: parent.height; px: 15; text: modelData[1]
                        strong: index===1; color: strong ? accent : desk.ink
                    }
                }
            }
        }
        Tandem.Caption { x: 30; y: parent.height-48; height: 20; text: "tandem OS"; px: 14; strong: true; color: desk.muted }
        Item {
            id: content
            x: 257; y: 77; width: parent.width-x-27; height: parent.height-y-35
            readonly property int extra: height-460
            Rectangle {
                width: parent.width; height: 268+content.extra; radius: 16; color: dark ? "#2e3749" : "#e3ebf6"
                Image {
                    anchors.fill: parent
                    source: ownDecoration ? desk.palette + ".jpg" : ""
                    fillMode: Image.PreserveAspectCrop
                }
                Rectangle {
                    anchors.fill: parent; anchors.margins: -13; color: "transparent"
                    border.color: desk.paper; border.width: 13; radius: 27
                }
            }
            Tandem.Caption { y: 283+content.extra; height: 28; text: dark ? "雪峰" : "海岸"; px: 18; strong: true }
            Tandem.Caption { y: 285+content.extra; anchors.right: parent.right; height: 26; text: "随系统外观切换"; color: desk.muted; px: 14 }
            Rectangle { y: 331+content.extra; height: 1; width: parent.width; color: dark ? "#21ffffff" : "#190e2749" }
            Tandem.Caption { y: 362+content.extra; height: 24; text: "颜色模式"; px: 16; strong: true }
            Tandem.Caption { y: 392+content.extra; height: 24; text: "窗口、菜单与桌面背景"; px: 14; color: desk.muted }
            Row {
                anchors.right: parent.right; y: 350+content.extra; spacing: 19
                Repeater {
                    model: ["light","dark"]
                    Item {
                        width: 134; height: 113
                        Rectangle {
                            anchors.horizontalCenter: parent.horizontalCenter
                            height: 88; width: 134; radius: 9
                            border.width: 2; border.color: modelData===desk.palette ? accent : "transparent"
                            color: "transparent"
                            Image {
                                anchors.fill: parent; anchors.margins: 5
                                source: ownDecoration ? modelData+".jpg" : ""
                                fillMode: Image.PreserveAspectCrop
                            }
                            Rectangle {
                                anchors.fill: parent; anchors.margins: 2; color: "transparent"
                                border.color: desk.paper; border.width: 3; radius: 8
                            }
                        }
                        Tandem.Caption {
                            anchors.horizontalCenter: parent.horizontalCenter; y: 92
                            height: 22; text: index===0 ? "浅色" : "深色"; px: 14
                            strong: modelData===desk.palette; color: strong ? desk.accent : desk.muted
                        }
                    }
                }
            }
        }
        Rectangle {
            anchors.fill: parent; color: "transparent"; radius: 22; border.width: 1
            border.color: dark ? "#54f3f8ff" : "#b6ffffff"
        }
    }
}
