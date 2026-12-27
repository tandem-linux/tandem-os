import QtQuick 2.15
import QtQuick.Controls 2.15
import "WishEngine.js" as Engine

Item {
    id: tile
    property string docId:""
    readonly property var store:desk.wishes
    readonly property bool changing:store.busy&&store.streamId===docId
    readonly property var counts:store.progress(docId)
    objectName:"wishTile-"+docId
    Caption{x:13;y:11;width:Math.max(0,parent.width-102);text:tile.store.titleFor(tile.docId);strong:true;px:15}
    TileButton{x:parent.width-90;y:6;width:51;height:26;px:12;text:"改造";objectName:"editPinned";enabled:!tile.changing;onClicked:tile.store.edit(tile.docId)}
    Rectangle{x:13;y:35;height:3;radius:2;width:parent.width-26;color:desk.line
        Rectangle{height:3;radius:2;color:desk.accent;width:parent.width*(tile.changing?.45:tile.counts.total?tile.counts.done/tile.counts.total:0);Behavior on width{NumberAnimation{duration:130}}}
    }
    Flickable{
        id:scroll;x:10;y:44;width:parent.width-20;height:parent.height-y-10;clip:true;contentWidth:width;contentHeight:cells.height
        boundsBehavior:Flickable.StopAtBounds
        ScrollBar.vertical:ScrollBar{}
        Column{
            id:cells;width:scroll.width;spacing:5
            Repeater {
                model:tile.store.rows(tile.docId)
                delegate:WishCell {
                    appId:tile.docId;componentKey:modelData.id;kind:Engine.typeOf(modelData);embedded:true
                    width:cells.width;height:implicitHeight
                }
            }
        }
    }
}
