import QtQuick 2.15
import QtQuick.Controls 2.15

// The app supplies actions, never a draggable area or its own window controls.
// The two rows measure only visible children, including on a page switch.
Item {
    id: bar
    required property Item targetFrame
    property real sidebarWidth: 0
    property string title: targetFrame.title
    readonly property alias leading: beforeTitle
    readonly property alias trailing: afterTitle
    readonly property real start: Math.max(86, sidebarWidth) + 18
    readonly property real availableWidth: Math.max(0, layoutAction.x - start - 6)
    readonly property bool compact: width < 560 || targetFrame.height < 370
    // NativeFrame also uses this bar, without a desktop panel.
    readonly property bool panelOpen: typeof desk.panel !== "undefined" && !!desk.panel
    height: compact ? 50 : sidebarWidth ? 68 : 54
    objectName: targetFrame.appId + "-titlebar"

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        property point down
        property point offset
        onPressed: {
            down = mapToItem(desk, mouse.x, mouse.y)
            offset = Qt.point(mouse.x, mouse.y)
            if (mouse.button === Qt.RightButton) {
                desk.focusWindow(bar.targetFrame, false)
                desk.openMenu("window", down.x, down.y)
            }
        }
        onPositionChanged: {
            if (!pressed || !(mouse.buttons & Qt.LeftButton) || bar.targetFrame.grouped) return
            const point = mapToItem(desk, mouse.x, mouse.y)
            if (!bar.targetFrame.moving && Math.abs(point.x-down.x) + Math.abs(point.y-down.y) < 5) return
            if (bar.targetFrame.layoutMode !== "free")
                offset = Qt.point(offset.x * Math.min(bar.targetFrame.pw, bar.targetFrame.availW) / bar.width, offset.y)
            bar.targetFrame.moveFromBar(point, offset)
        }
        onReleased: if (bar.targetFrame.moving) bar.targetFrame.endMove(true)
        onCanceled: if (bar.targetFrame.moving) bar.targetFrame.endMove(false)
        onDoubleClicked: if (mouse.button === Qt.LeftButton) bar.targetFrame.maximize()
    }

    Row {
        id: lights
        x: 17.5
        anchors.verticalCenter: parent.verticalCenter
        // A wider hit area than the visible dots. Hovering any light reveals all three commands.
        readonly property bool reveal: hover.hovered || closeButton.visualFocus || minimizeButton.visualFocus || zoomButton.visualFocus
        HoverHandler { id: hover }
        component Light: AbstractButton {
            required property string operation
            required property color fill
            required property string label
            objectName: bar.targetFrame.appId + "-" + operation
            width: 21.5
            height: 32
            hoverEnabled: true
            Accessible.name: label
            ToolTip.visible: hovered && !bar.panelOpen
            ToolTip.delay: 650
            ToolTip.text: label
            background: Rectangle {
                anchors.centerIn: parent
                width: 13; height: 13; radius: 6.5
                color: parent.down ? Qt.darker(parent.fill, 1.15)
                      : bar.targetFrame.front || lights.reveal ? parent.fill
                      : desk.dark ? "#667183" : "#a9b2bf"
                antialiasing: true
                border.width: parent.visualFocus ? 2 : .45
                border.color: parent.visualFocus ? desk.accent : "#17171a23"
            }
            contentItem: Item {
                visible: lights.reveal
                Item {
                    width: 8; height: 8; anchors.centerIn: parent
                    rotation: operation === "close" ? 45 : 0
                    Rectangle { anchors.centerIn: parent; width: 8; height: 1.4; radius: 0.7; color: "#a4161d28" }
                    Rectangle { anchors.centerIn: parent; visible: operation !== "minimize"
                        width: 1.4; height: 8; radius: 0.7; color: "#a4161d28" }
                }
            }
        }
        Light { id: closeButton; operation: "close"; fill: "#ff645d"; label: "关闭"; onClicked: desk.close(bar.targetFrame) }
        Light { id: minimizeButton; operation: "minimize"; fill: "#ffbe40"; label: "最小化"; onClicked: desk.minimize(bar.targetFrame) }
        Light { id: zoomButton; operation: "maximize"; fill: "#4fca86"
            label: bar.targetFrame.layoutMode === "max" ? "还原" : "最大化"
            onClicked: bar.targetFrame.maximize()
        }
    }
    Row { id: beforeTitle; x: bar.start; height: bar.height }
    Row { id: afterTitle; x: layoutAction.x - 6 - width; height: bar.height }
    AbstractButton {
        id: layoutAction
        objectName: bar.targetFrame.appId + "-layout"
        width: 36; height: 34
        x: bar.width - width - 15
        anchors.verticalCenter: parent.verticalCenter
        hoverEnabled: true
        Accessible.name: "窗口布局"
        ToolTip.visible: hovered && !bar.panelOpen
        ToolTip.delay: 600
        ToolTip.text: "窗口布局"
        background: Rectangle {
            radius: 10
            color: layoutAction.hovered || layoutAction.down ? (desk.dark ? "#21ffffff" : "#16142743") : "transparent"
            border.width: layoutAction.visualFocus ? 2 : 0
            border.color: desk.accent
        }
        contentItem: Item {
            Image {
                anchors.centerIn: parent
                width: 23; height: 19
                sourceSize: Qt.size(92,76)
                source: desk.dark ? "layout-dark.svg" : "layout-light.svg"
                opacity: bar.targetFrame.front || layoutAction.hovered ? 1 : .55
            }
        }
        onClicked: {
            desk.focusWindow(bar.targetFrame, false)
            const p = mapToItem(desk, width, height + 6)
            desk.openMenu("layout", p.x, p.y)
        }
    }
    Caption {
        objectName: bar.targetFrame.appId + "-title"
        // Centre on the window, not the gap between the two toolbars.
        // A sidebar keeps its navigation heading at the start of the content.
        readonly property real leftBound: beforeTitle.x + beforeTitle.width + (beforeTitle.width ? 8 : 0)
        readonly property real rightBound: afterTitle.x - 8
        width: Math.max(0, Math.min(implicitWidth, rightBound - leftBound))
        x: bar.sidebarWidth ? leftBound :
           Math.max(leftBound, Math.min(rightBound - width, Math.round((bar.width - width) / 2)))
        height: bar.height
        text: bar.title
        px: bar.compact ? 16 : bar.sidebarWidth ? 19 : 17
        strong: true
        color: bar.targetFrame.front ? desk.ink : desk.muted
    }
}
