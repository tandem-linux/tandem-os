import QtQuick
Item {
    id: pane
    property real radius: 24
    property real pointerX: -1
    property bool desktopSurface: false
    property rect covered: Qt.rect(0, 0, 0, 0)
    property color tint: desk.dark ? "#a518263e" : "#a1eef5fc"
    property real shade: 1
    property real blur: 18
    property real rim: 1
    property real polish: radius>=20 ? .52 : .32
    property var texture: desk.wallMap
    property point pos: { x; y; width; height; desk.width; desk.height; return mapToItem(desk,0,0) }
    property real offsetX: pos.x
    property real offsetY: pos.y
    property bool darkMode: desk.dark
    readonly property real pad: shade>0 ? 58 : 0
    // Sample a downscaled scene, not this panel's descendants. The independent
    // texture prevents a feedback loop and leaves all labels and glyphs sharp.
    ShaderEffect {
        visible: !softwareMode
        x:-pane.pad; y:-pane.pad; width:pane.width+2*pane.pad; height:pane.height+2*pane.pad
        property var source: pane.texture
        property var unfiltered: pane.texture ? pane.texture.raw : null
        property size extent: Qt.size(pane.width,pane.height)
        property size displaySize: Qt.size(desk.width,desk.height)
        property point origin: Qt.point(pane.offsetX,pane.offsetY)
        property real pad: pane.pad
        property real radius: pane.radius
        property real pointer: pane.pointerX
        property real sigma: pane.blur * .64
        property color tint: pane.tint
        property real power: pane.shade*(pane.darkMode ? 1.32 : .90)
        property real edge: pane.rim
        property real finish: pane.polish
        property real night: pane.darkMode ? 1 : 0
        property rect covered: pane.covered
        fragmentShader: Qt.resolvedUrl("shaders/glass.frag.qsb")
    }
    Repeater {
        model: softwareMode && pane.shade>0 ? 7 : 0
        Rectangle {x:-2-index*2; y:-index*1.45+1; width:pane.width+4+4*index; height:pane.height+4+4*index
            radius:pane.radius+index*2; color:"#0b192c"; opacity:pane.shade*(7-index)*.0045}
    }
    Loader {
        active: softwareMode && pane.desktopSurface && pane.visible
        x:0;y:-15;width:pane.width;height:pane.height+15
        sourceComponent: GlassFallback {
            night:pane.darkMode;corner:pane.radius;pointer:pane.pointerX
        }
    }
    Rectangle {
        visible:softwareMode && !pane.desktopSurface;anchors.fill:parent; radius:pane.radius
        color:Qt.tint(pane.darkMode?"#20365b":"#ced7e6",pane.tint)
        border.width:pane.rim; border.color:pane.darkMode?"#5cffffff":"#c0ffffff"
    }
}
