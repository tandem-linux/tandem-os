import QtQuick 2.15
import QtQuick.Controls 2.15
Button {
    id:b
    property string iconName:""
    property string tip:text
    property bool leading:false
    property bool on:false
    property bool solid:false
    property bool quiet:false
    property bool prominent:false
    property bool compact:false
    property int pixels:13
    property color tint:desk.dark?"#a2c9ff":"#205eae"
    implicitHeight:32
    implicitWidth:text?Math.ceil(label.implicitWidth)+(compact?(iconName?46:26):(iconName?43:21)):32
    focusPolicy:Qt.NoFocus
    hoverEnabled:true
    opacity:enabled?1:.35
    Accessible.name:tip
    ToolTip.visible: hovered&&!desk.panel&&tip!==""&&(!text||label.truncated||tip!==text)
    ToolTip.text:tip
    ToolTip.delay:620
    background:Rectangle {
        radius:b.compact?height/2:Math.min(height/2,10)
        color:b.down?desk.line:b.solid?(b.compact?desk.ink:desk.dark?"#3766aa":"#2465ba"):b.on?(desk.dark?"#2a8bbcff":"#24427ccc"):b.hovered?desk.hover:b.quiet?(desk.dark?"#19aac2e8":"#edf1f6"):"transparent"
    }
    contentItem:Item {
        Mark{id:mark;name:b.iconName?"fm-"+b.iconName:"";visible:!!name;white:b.solid&&!(b.compact&&desk.dark);size:b.compact?15:18;x:b.text?(b.leading||b.compact?12:8):(parent.width-width)/2;anchors.verticalCenter:parent.verticalCenter}
        Caption{id:label;text:b.text;px:b.pixels;strong:b.on||b.prominent;color:b.solid?(b.compact?desk.paper:"white"):b.on||b.prominent?b.tint:b.compact?desk.muted:desk.ink
            visible:!!text;x:mark.visible?mark.x+mark.width+(b.leading?10:b.compact?6:7):6;width:Math.max(0,parent.width-x-6);height:parent.height
            horizontalAlignment:b.leading||mark.visible?Text.AlignLeft:Text.AlignHCenter}
    }
    leftPadding:0;rightPadding:0;topPadding:0;bottomPadding:0
}
