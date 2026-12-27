import QtQuick 2.15

// A temporary card is intentionally independent of the persistent photo
// widget and settings. The local process owns all of its display pixels.
Glass {
    id: album
    objectName: "session-album"
    readonly property var photos: windowActions.album || []
    visible: photos.length > 0 && !desk.inWelcome && !systemServices.locked && !desk.panel
    width: 234; height: 174; radius: 22
    x: desk.width - width - 26; y: desk.dockY - height - 24
    property int index: 0
    onPhotosChanged: index=0
    tint: desk.dark ? "#e6222b39" : "#ecf0f6fc"
    texture: desk.wallMap
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        drag.target: album
        readonly property bool moving: drag.active
        onMovingChanged: if(moving)windowActions.albumDragged()
        drag.minimumX: 8; drag.maximumX: desk.width - album.width - 8
        drag.minimumY: desk.barH + 8; drag.maximumY: desk.dockY - album.height - 8
    }
    Caption { x: 15; y: 7; height: 29; text:"临时相册"; strong:true }
    Caption {
        anchors.right: closeButton.left; anchors.rightMargin: 7; y: 7; height: 29
        text:(album.index+1)+" / "+album.photos.length; px:12; color:desk.muted
    }
    TileButton {
        id:closeButton
        objectName:"album-remove";symbol:"close";symbolSize:15;width:27;height:27;radius:14
        anchors.right:parent.right;anchors.rightMargin:9;y:8
        Accessible.name:"移除临时相册"
        onClicked:windowActions.removeAlbum()
    }
    Image {
        x:12; y:42; width:parent.width-24; height:parent.height-y-14
        source:album.photos[album.index] || ""
        fillMode:Image.PreserveAspectFit;cache:false;mipmap:true
        MouseArea {
            anchors.fill:parent;enabled:album.photos.length>1
            Accessible.name:"下一张"
            onClicked:album.index=(album.index+1)%album.photos.length
        }
    }
    Timer {
        interval:6000;repeat:true;running:album.visible&&album.photos.length>1
        onTriggered:album.index=(album.index+1)%album.photos.length
    }
}
