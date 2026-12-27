import QtQuick 2.15
import QtQuick.Controls 2.15

Item {
    id:frame
    property string kind:""
    required property WindowBar windowBar
    WidgetsButton {
        parent:frame.windowBar.trailing
        anchors.verticalCenter:parent.verticalCenter
        objectName:"cardPin"
        text:"固定到桌面"
        size:13
        height:32
        onClicked:desk.pinCard(frame.kind)
    }
    objectName:"cardWindow-"+kind
    Flickable {
        anchors.fill:parent;anchors.margins:16
        boundsBehavior:Flickable.StopAtBounds;clip:true
        contentWidth:width;contentHeight:content.implicitHeight+12
        ScrollBar.vertical:ScrollBar{}
        Column {
            id:content
            width:Math.min(520,parent.width-12)
            anchors.horizontalCenter:parent.horizontalCenter
            spacing:15
            CardPanel {kind:frame.kind;width:parent.width}
        }
    }
}
