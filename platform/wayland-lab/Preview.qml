import QtQuick 2.15
import QtQuick.Controls 2.15
import "file:///desktop/qml" as Tandem

Tandem.NativeFrame {
    id: preview
    view: nativeView
    dark: night
    readonly property url assets: "file:///desktop/assets/"
    controller: nativeTask
    width: 908; height: 580
    property int photo: previewSlot ? previewSlot-1 : night ? 0 : 1
    property bool crop: true
    caption: (photo === 0 ? "海岸" : "雪峰") + ".jpg" + (previewSlot ? "   ·   预览 " + previewSlot : "")
    focus: true
    function nextImage() { photo = 1-photo; crop = true }
    Keys.onLeftPressed: nextImage()
    Keys.onRightPressed: nextImage()
    Keys.onSpacePressed: crop = !crop
    Keys.onEscapePressed: nativeView.close()
    onPhotoChanged: console.info("PREVIEW image", photo)
    Connections {
        target: nativeTask
        // This read-only, disposable viewer has no unsaved edits. If the
        // owner loses its channel, don't strand it in Sway's scratchpad.
        function onChannelLost() { nativeView.close() }
        function onChanged() {
            if (!nativeTask.pending)
                console.info("PREVIEW state", !nativeTask.running ? "off" : nativeTask.minimized ? "hidden" : nativeTask.maximized ? "zoom" : "normal")
        }
    }
    component Arrow: AbstractButton {
        required property bool forward
        anchors.verticalCenter: parent.verticalCenter
        width: 34; height: 32; hoverEnabled: true
        Accessible.name: forward ? "下一张" : "上一张"
        onClicked: preview.nextImage()
        background: Rectangle { radius: 9; color: parent.hovered || parent.down ? preview.hover : "transparent" }
        contentItem: Item {
            Image {
                width: 21; height: 21; anchors.centerIn: parent; sourceSize: Qt.size(42,42)
                source: preview.assets + "symbols/fm-" + (forward ? "next-" : "back-") + (night ? "dark" : "light") + ".svg"
            }
        }
    }
    Row {
        parent: preview.trailing
        height: parent.height
        Arrow { forward: false }
        Arrow { forward: true }
    }
    Item {
        parent: preview.content
        anchors.fill: parent
        Image {
            id: picture
            width: parent.width; height: parent.height-28
            source: preview.assets + "wallpaper-" + (preview.photo === 0 ? "light" : "dark") + ".jpg"
            fillMode: preview.crop ? Image.PreserveAspectCrop : Image.PreserveAspectFit
            smooth: true; clip: true
            MouseArea { anchors.fill: parent; onDoubleClicked: preview.crop = !preview.crop }
        }
        Text {
            x: 21; y: picture.height+13; font.pixelSize: 13
            text: (preview.photo+1) + " / 2"; color: preview.muted
        }
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            y: picture.height+13; font.pixelSize: 13
            text: picture.sourceSize.width+" × "+picture.sourceSize.height+"   ·   JPEG"
            color: preview.muted
        }
        AbstractButton {
            anchors.right: parent.right; anchors.rightMargin: 16
            y: picture.height+6; height: 30; width: 72; hoverEnabled: true
            Accessible.name: label.text
            background: Rectangle {radius: 9; color: parent.hovered ? preview.hover : "transparent"}
            contentItem: Text {
                id: label
                verticalAlignment: Text.AlignVCenter; horizontalAlignment: Text.AlignHCenter
                text: preview.crop ? "适合窗口" : "填满窗口"
                color: preview.accent; font.pixelSize: 13
            }
            onClicked: preview.crop = !preview.crop
        }
    }
}
