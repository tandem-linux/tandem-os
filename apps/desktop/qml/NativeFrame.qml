import QtQuick 2.15
import QtQuick.Window 2.15

// CSD for a self-owned Wayland toplevel. The view supplies content and a
// title. Without a managed task the commands remain standard xdg-shell calls.
Item {
    id: desk
    required property var view
    required property bool dark
    required property string caption
    property var controller: null
    property bool motion: true
    // Only opt in when the compositor actually supplies blur, clipping and
    // shadows. A transparent shadow margin would blur outside the frame.
    property bool compositorGlass: false
    readonly property bool managed: !!controller && controller.running
    readonly property bool zoomed: managed ? controller.maximized : view.visibility === Window.Maximized
    readonly property color ink: dark ? "#eff5ff" : "#192537"
    readonly property color muted: dark ? "#acbad0" : "#5e7085"
    readonly property color accent: dark ? "#95c5ff" : "#2165bf"
    readonly property color line: dark ? "#30e4efff" : "#1d273746"
    readonly property color hover: dark ? "#18ffffff" : "#11001f41"
    readonly property color paper: dark ? "#1d222c" : "#f8fafd"
    readonly property alias barHeight: bar.height
    readonly property alias content: body
    readonly property alias trailing: bar.trailing
    readonly property real inset: zoomed || compositorGlass ? 0 : 16
    readonly property real radius: zoomed && !compositorGlass ? 15 : 22
    // The compositor owns the actual move. Only the application's own
    // transparent surface contracts. Keep the last frame invisible until
    // the paired Dock gets an independently verified restore response.
    property bool awaitingHide: false
    property bool leaving: false
    readonly property bool busy: leaving || awaitingHide || reveal.running || (managed && controller.pending)
    transformOrigin: Item.Bottom
    ParallelAnimation {
        id: shrink
        NumberAnimation {target: desk; property: "scale"; to: .17; duration: 245; easing.type: Easing.InCubic}
        SequentialAnimation {
            PauseAnimation {duration: 85}
            NumberAnimation {target: desk; property: "opacity"; to: 0; duration: 160; easing.type: Easing.InQuad}
        }
        onFinished: {
            if (desk.managed) desk.controller.minimize()
            else desk.appear()
        }
    }
    ParallelAnimation {
        id: reveal
        NumberAnimation {target: desk; property: "scale"; to: 1; duration: 300; easing.type: Easing.OutCubic}
        NumberAnimation {target: desk; property: "opacity"; to: 1; duration: 135; easing.type: Easing.OutQuad}
    }
    ParallelAnimation {
        id: depart
        NumberAnimation {target: desk; property: "scale"; to: .957; duration: 142; easing.type: Easing.InQuad}
        NumberAnimation {target: desk; property: "opacity"; to: 0; duration: 142; easing.type: Easing.InQuad}
        onFinished: if (!desk.view.close()) {
            desk.leaving = false
            reveal.start()
        }
    }
    function appear() {
        shrink.stop()
        awaitingHide = false
        if (motion) reveal.start()
        else { scale = 1; opacity = 1 }
    }
    Connections {
        target: desk.controller
        function onChanged() {
            if (desk.awaitingHide && !desk.controller.pending && !desk.controller.minimized) desk.appear()
        }
    }
    function focusWindow(target, flag) {}
    function close(target) {
        if (busy) return
        if (!motion) { view.close(); return }
        leaving = true
        depart.start()
    }
    function minimize(target) {
        if (busy) return
        popup.visible = false
        if (!managed) { view.showMinimized(); return }
        awaitingHide = true
        if (motion) shrink.start()
        else controller.minimize()
    }
    function openMenu(kind, x, y) { popup.visible = !popup.visible }

    // Draw the shadow within the transparent margins. This also works with
    // Qt's software scene graph and compositors without a blur protocol.
    Repeater {
        model: desk.inset === 0 ? 0 : 13
        Rectangle {
            anchors.fill: frame
            anchors.margins: -index
            anchors.topMargin: 4-index
            anchors.bottomMargin: -4-index
            radius: desk.radius + index
            color: "#061328"
            opacity: (frame.front ? .062 : .038) * Math.pow(1-index/13,1.7)
        }
    }
    Item {
        id: frame
        enabled: !desk.busy
        anchors.fill: parent
        anchors.margins: desk.inset
        readonly property string appId: "native"
        readonly property string title: desk.caption
        readonly property bool front: desk.view.active
        readonly property bool moving: false
        readonly property bool grouped: desk.zoomed
        readonly property real pw: width
        readonly property real availW: width
        readonly property string layoutMode: desk.zoomed ? "max" : "free"
        function maximize() {
            if (desk.busy) return
            popup.visible = false
            if (desk.managed) desk.controller.zoom()
            else if (desk.zoomed) desk.view.showNormal()
            else desk.view.showMaximized()
        }
        function moveFromBar(point, offset) {
            if (desk.view.startSystemMove()) {
                bar.enabled = false
                Qt.callLater(function() { if (bar) bar.enabled = true })
            }
        }
        function endMove(commit) {}
        Rectangle {
            anchors.fill: parent
            radius: desk.radius
            gradient: Gradient {
                GradientStop {
                    position: 0
                    color: desk.compositorGlass ? (desk.dark ? "#b6192332" : "#aff7fcff") :
                                                  (desk.dark ? "#ee252d3c" : "#f2f8fcff")
                }
                GradientStop {
                    position: Math.min(.5, bar.height / Math.max(1,frame.height))
                    color: desk.compositorGlass ? (desk.dark ? "#a5172130" : "#92edf6ff") :
                                                  (desk.dark ? "#ed222938" : "#e9edf3fa")
                }
                GradientStop {position: 1; color: desk.paper}
            }
            border.width: 1
            border.color: desk.dark ? "#5db7c8e1" : "#d8ffffff"
        }
        WindowBar {
            id: bar
            width: parent.width
            targetFrame: frame
        }
        Item {
            id: body
            x: 1; y: bar.height
            width: parent.width-2
            height: parent.height-y-18
            clip: true
        }
        Rectangle { y: bar.height-1; x: 1; width: parent.width-2; height: 1; color: desk.line }
    }
    MouseArea {
        anchors.fill: parent
        visible: popup.visible
        onPressed: popup.visible = false
    }
    Rectangle {
        id: popup
        visible: false
        x: frame.x + frame.width - width - 14
        y: frame.y + bar.height - 5
        width: 150; height: 78; radius: 14
        color: desk.paper; border.color: desk.line
        Column {
            anchors.centerIn: parent; spacing: 2
            TileButton { width: 138; text: desk.zoomed ? "还原" : "最大化"; onClicked: frame.maximize() }
            TileButton { width: 138; text: "最小化"; onClicked: desk.minimize(frame) }
        }
    }
}
