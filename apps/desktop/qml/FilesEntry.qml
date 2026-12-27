import QtQuick 2.15

Item {
    id: card
    property var entry
    property var library
    property bool listMode: false
    property bool trashMode: false
    property bool selected: false
    signal selectItem()
    signal openItem()
    signal showActions()
    signal restoreItem()
    Rectangle {
        anchors.fill:parent;anchors.margins:2;radius:9
        color:card.selected?(desk.dark?"#374c66":"#e0ebf8"):mouse.containsMouse?desk.hover:"transparent"
        border.width:card.selected?1:0;border.color:desk.line
    }
    MouseArea {
        id:mouse;anchors.fill:parent;hoverEnabled:true;acceptedButtons:Qt.LeftButton|Qt.RightButton
        onClicked:{card.selectItem();if(mouse.button===Qt.RightButton)card.showActions()}
        onDoubleClicked:{if(mouse.button===Qt.LeftButton)card.openItem()}
        onPressAndHold:card.showActions()
    }
    Item{
        id:thumb
        x:card.listMode?10:Math.round((parent.width-width)/2)
        y:card.listMode?Math.round((parent.height-height)/2):11
        width:card.listMode?33:(card.entry&&card.entry.type==="image"?67:50)
        height:card.listMode?31:43
        Rectangle{
            visible:card.entry&&card.entry.type==="note";anchors.centerIn:parent
            width:parent.height*.72;height:parent.height*.93;radius:4
            color:desk.dark?"#594d37":"#ffebbc";border.color:desk.dark?"#83704e":"#ddc28d"
            Column{
                x:parent.width*.22;y:parent.height*.36;spacing:3
                Repeater{model:2;Rectangle{width:index===0?thumb.height*.37:thumb.height*.25;height:1.5;color:desk.dark?"#f4d391":"#996f32"}}
            }
        }
        Image{
            anchors.fill:parent;visible:card.entry&&card.entry.type!=="note";asynchronous:false
            source:!card.entry?"":card.entry.type==="image"?card.library.imageUrl(card.entry):card.entry.type==="folder"?desk.icon("desktop-folder"):""
            fillMode:card.entry&&card.entry.type==="image"?Image.PreserveAspectCrop:Image.PreserveAspectFit;clip:true;mipmap:true
        }
    }
    Text{
        id:name;x:card.listMode?54:6;y:card.listMode?7:59
        width:Math.max(0,card.width-x-(card.listMode?(card.trashMode?78:34):6))
        horizontalAlignment:card.listMode?Text.AlignLeft:Text.AlignHCenter
        color:desk.ink;font.pixelSize:13;font.weight:card.trashMode?Font.DemiBold:Font.Normal
        text:card.entry?card.entry.name:"";elide:Text.ElideRight
    }
    Text{
        x:name.x;y:name.y+21;width:name.width;horizontalAlignment:name.horizontalAlignment
        color:desk.muted;font.pixelSize:11;elide:Text.ElideRight
        text:{
            if(!card.entry||!card.library)return ""
            var r=card.library.revision
            if(card.trashMode)return card.library.parentName(card.entry.parent)+" · "+card.library.label(card.entry.type)
            if(card.entry.type==="folder")return card.library.children(card.entry.id,"").length+" 个项目"
            return card.library.label(card.entry.type)+" · "+Qt.formatDateTime(new Date(card.entry.modified),"M月d日")
        }
    }
    FilesButton{
        anchors.right:parent.right;anchors.rightMargin:card.listMode?5:3
        y:card.listMode?Math.round((parent.height-height)/2):3;height:27
        visible:card.trashMode||card.listMode||mouse.containsMouse||card.selected||hovered
        compact:!card.trashMode;symbol:card.trashMode?"":"···";text:card.trashMode?"还原":""
        subtle:!card.trashMode;hint:card.trashMode?"还原":"更多操作"
        onClicked:{card.selectItem();if(card.trashMode)card.restoreItem();else card.showActions()}
    }
}
