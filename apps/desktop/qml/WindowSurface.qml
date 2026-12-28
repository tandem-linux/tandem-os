import QtQuick

// One continuous glass sheet behind the title bar and sidebar. Fade the
// content surface into the bar without blurring controls, text or thumbnails.
Item {
    id: surface
    required property Item targetFrame
    required property real sidebarWidth
    required property real barHeight
    readonly property bool active: targetFrame.front
    readonly property real corner: targetFrame.corner

    readonly property bool standalone: sidebarWidth === 0
    Glass {
        anchors.fill: parent
        radius: surface.corner
        // The paper is fully opaque below the toolbar. Exclude its rounded
        // margins and never cull through a translucent or shrinking sheet.
        covered: surface.targetFrame.t === 0 && surface.targetFrame.sizeFactor === 1 && desk.paper.a === 1
                 ? Qt.rect(surface.sidebarWidth + 2, surface.barHeight + 2,
                           width - surface.sidebarWidth - 4, height - surface.barHeight - surface.corner - 4)
                 : Qt.rect(0, 0, 0, 0)
        offsetX: surface.targetFrame.x
        offsetY: surface.targetFrame.y
        texture: surface.targetFrame.backdrop
        tint: desk.dark ? (surface.active ? "#9c202a3c" : "#bd232c3e")
                        : (surface.active ? "#9eeaf4ff" : "#c6e8eff9")
        shade: surface.targetFrame.parked ? .38 : surface.active ? (desk.dark ? 1.53 : 1.68) : .76
        blur: 22
        polish: surface.active ? (desk.dark ? .53 : .04) : .14
    }

    // Extend only the inner corners past the divider. Qt's software renderer
    // also gets round outer corners without a shader or per-page masks.
    Item {
        x: surface.sidebarWidth
        width: parent.width - x
        y: surface.standalone ? surface.barHeight : 0
        height: Math.max(0, parent.height - y)
        clip: true
        Rectangle {
            x: surface.sidebarWidth ? -surface.corner : 0
            width: parent.width - x
            y: surface.standalone ? -surface.corner : 0
            height: parent.height - y
            radius: surface.corner
            color: surface.standalone ? (desk.dark ? "#1c212b" : "#f6f7fa") : desk.paper
            gradient: surface.standalone ? null : sidebarGradient
        }
        Gradient {
            id: sidebarGradient
            GradientStop { position: 0; color: Qt.rgba(desk.paper.r, desk.paper.g, desk.paper.b, .88) }
            GradientStop { position: Math.min(1, surface.barHeight / Math.max(1, surface.height))
                color: desk.paper }
        }
        Rectangle {
            visible: surface.standalone
            width: parent.width; height: 1
            color: desk.dark ? "#2bffffff" : "#29283951"
        }
    }
    Rectangle {
        visible: surface.sidebarWidth > 0
        x: surface.sidebarWidth - 1; y: 1
        width: 1; height: parent.height - 2
        color: desk.line
    }
}
