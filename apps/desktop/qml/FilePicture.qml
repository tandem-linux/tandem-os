import QtQuick 2.15
Item {
    id:art
    property var entry
    readonly property string kind:entry&&entry.kind||"other"
    readonly property string suffix:entry?entry.name.split(".").pop().slice(0,5).toUpperCase():""
    readonly property bool photo:kind==="photo"&&!entry.link
    readonly property bool folder:kind==="folder"
    readonly property bool framed:photo&&height>=72
    readonly property bool sheet:height>=72&&(kind==="doc"||kind==="archive")
    Rectangle {
        visible:rim.visible;anchors.centerIn:parent;anchors.verticalCenterOffset:1
        width:rim.width+3;height:rim.height+3;radius:7;color:desk.dark?"#3c050c19":"#15153054"
    }
    Image{
        id:thumb;anchors.fill:parent;anchors.margins:art.framed?3:0
        fillMode:Image.PreserveAspectFit;mipmap:true;asynchronous:true
        sourceSize:Qt.size(236,190)
        source:art.folder?desk.icon("desktop-folder"):art.photo?fileSupport.image(art.entry.path,art.entry.modified||0):""
    }
    // Follow the painted image, including portrait and panoramic photos.
    Rectangle {
        id:rim;visible:art.framed&&thumb.status===Image.Ready;anchors.centerIn:parent
        width:Math.round(thumb.paintedWidth)+4;height:Math.round(thumb.paintedHeight)+4
        radius:5;color:"transparent";border.width:3;border.color:desk.dark?"#4d5868":"white"
    }
    // Paint the paper outline and folded corner once at thumbnail size.
    Loader{
        active:art.sheet;anchors.centerIn:parent;height:Math.round(parent.height*.94);width:Math.round(height*.78)
        sourceComponent:Component{
            Canvas{
                id:page;antialiasing:true
                readonly property bool dark:desk.dark
                readonly property bool archive:art.kind==="archive"
                readonly property string tone:archive?"#d99129":art.suffix==="PDF"?"#df6657":"#537dc9"
                onDarkChanged:requestPaint()
                onToneChanged:requestPaint()
                onPaint:{
                    var c=getContext("2d")
                    c.clearRect(0,0,width,height)
                    c.save();c.scale(width/60,height/76)
                    c.beginPath();c.moveTo(8,1);c.lineTo(42,1);c.lineTo(59,18);c.lineTo(59,68)
                    c.quadraticCurveTo(59,75,52,75);c.lineTo(8,75);c.quadraticCurveTo(1,75,1,68)
                    c.lineTo(1,8);c.quadraticCurveTo(1,1,8,1);c.closePath()
                    c.fillStyle=dark?"#344154":"#ffffff";c.fill()
                    c.strokeStyle=dark?"#46536a":"#dce0e7";c.lineWidth=1;c.stroke();c.clip()
                    c.fillStyle=dark?"#58667b":"#e2e6ed"
                    c.beginPath();c.moveTo(42,1);c.lineTo(59,18);c.lineTo(48,18)
                    c.quadraticCurveTo(42,18,42,12);c.closePath();c.fill()
                    c.fillStyle=tone;c.fillRect(0,55,60,21)
                    c.strokeStyle=tone;c.lineWidth=2;c.lineCap="round"
                    if(archive){
                        c.strokeRect(18,24,24,6);c.strokeRect(20,30,20,13)
                        c.beginPath();c.moveTo(28,35);c.lineTo(32,35);c.stroke()
                    }else{
                        for(var i=0;i<3;i++){
                            c.beginPath();c.moveTo(20,26+i*7);c.lineTo(i===2?33:40,26+i*7);c.stroke()
                        }
                    }
                    c.restore()
                }
                Caption{anchors.bottom:parent.bottom;width:parent.width;height:parent.height*.28;text:art.suffix;px:11;strong:true;color:"white";horizontalAlignment:Text.AlignHCenter}
            }
        }
    }
    Rectangle{
        visible:!art.sheet&&!art.folder&&(!art.photo||thumb.status!==Image.Ready)
        anchors.centerIn:parent;radius:Math.max(2,height*.095);width:height*.76;height:parent.height*.91
        color:desk.dark?"#364659":"#f6f9ff";border.color:desk.line
        Mark{anchors.centerIn:parent;anchors.verticalCenterOffset:parent.height>38?-6:0;name:"fm-"+art.kind;size:Math.round(parent.width*.60)}
        Rectangle{
            visible:parent.height>38;width:parent.width;height:parent.height*.28;radius:parent.radius;anchors.bottom:parent.bottom
            color:art.kind==="archive"?"#cd8322":art.suffix==="PDF"?"#d65354":art.kind==="audio"?"#9a5aa6":"#4475c2"
            Caption{anchors.fill:parent;text:art.suffix;px:11;strong:true;color:"white";horizontalAlignment:Text.AlignHCenter}
        }
    }
    Caption {visible:!!art.entry&&!!art.entry.link;text:"↗";strong:true;anchors.bottom:parent.bottom;anchors.right:parent.right}
}
