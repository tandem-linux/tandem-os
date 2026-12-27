import QtQuick 2.15
import QtQuick.Controls 2.15

FocusScope {
    id: view
    y:desk.barH;width:desk.width;height:desk.dockY-y
    property int current:0
    property int editing:-1
    property int hoverSpace:-1
    property var dragged:null
    property point pointer
    readonly property var windows:visible ? desk.localFrames.slice().sort(function(a,b){return b.order-a.order}) : []
    readonly property int page:Math.floor(current/6)
    readonly property var shown:windows.slice(page*6,page*6+6)
    readonly property int cols:Math.max(1,Math.min(shown.length,shown.length===4?2:3))
    readonly property int rows:Math.max(1,Math.ceil(shown.length/cols))
    readonly property real tileW:Math.floor(Math.min(width*.165,175,(width-95)/6-12))
    readonly property real tileH:Math.round(Math.min(height*.166,tileW*.58))
    function begin(){
        editing=-1;current=0;cancelDrag();forceActiveFocus()
        if(!reduceMotion)appear.restart()
    }
    function cancelDrag(){dragged=null;hoverSpace=-1}
    function step(delta){
        if(windows.length)current=(current+delta+windows.length)%windows.length
    }
    function choose(f){
        desk.dismiss()
        if(f)desk.focusWindow(f,true)
    }
    function hitSpace(p){
        for(var i=0;i<desktops.count;i++){
            var item=desktops.itemAt(i),pos=item.mapFromItem(view,p.x,p.y)
            if(item.contains(pos))return i
        }
        return add.visible&&add.contains(add.mapFromItem(view,p.x,p.y))?desktops.count:-1
    }
    function drop(){
        var target=hoverSpace,f=dragged
        cancelDrag()
        if(!f||target<0||target===desk.spaceIndex)return
        if(target===desk.spaces.length)target=desk.addSpace(false)
        desk.moveWindow(f,target,false)
    }
    onVisibleChanged:if(!visible){cancelDrag();editing=-1}
    onWindowsChanged:if(current>=windows.length)current=Math.max(0,windows.length-1)
    onEditingChanged:if(visible&&editing<0)keyboard.forceActiveFocus()
    Item {
        id:keyboard;focus:true
        Keys.onLeftPressed:view.step(-1)
        Keys.onRightPressed:view.step(1)
        Keys.onUpPressed:view.step(-view.cols)
        Keys.onDownPressed:view.step(view.cols)
        Keys.onReturnPressed:view.choose(view.windows[view.current])
        Keys.onEnterPressed:view.choose(view.windows[view.current])
        Keys.onPressed:{
            if(event.key===Qt.Key_PageUp||event.key===Qt.Key_PageDown){
                desk.stepSpace(event.key===Qt.Key_PageDown?1:-1,false);event.accepted=true
            }
        }
    }
    MouseArea {
        anchors.fill:parent;acceptedButtons:Qt.AllButtons;onClicked:desk.dismiss()
        onWheel:{
            if(view.windows.length>6)view.current=wheel.angleDelta.y<0?Math.min(view.windows.length-1,(view.page+1)*6):Math.max(0,(view.page-1)*6)
            wheel.accepted=true
        }
    }
    NumberAnimation {id:appear;target:board;property:"scale";from:.936;to:1;duration:280;easing.type:Easing.OutCubic}
    Row {
        id:strip;anchors.horizontalCenter:parent.horizontalCenter;y:Math.max(17,view.height*.04);spacing:13
        Repeater {
            id:desktops;model:desk.spaces
            delegate:Item {
                id:tile
                readonly property int spaceNo:index
                readonly property bool active:spaceNo===desk.spaceIndex
                readonly property bool hover:tileHit.containsMouse||remove.hovered||nameHit.containsMouse
                width:view.tileW;height:view.tileH+31
                scale:view.hoverSpace===spaceNo?1.05:hover?1.022:1
                Behavior on scale {enabled:!reduceMotion;NumberAnimation{duration:145}}
                Rectangle {
                    id:mini;width:parent.width;height:view.tileH;radius:14
                    color:desk.dark?"#668196ad":"#99eaf3ff"
                    border.color:view.hoverSpace===tile.spaceNo||tile.active?desk.accent:desk.line
                    border.width:view.hoverSpace===tile.spaceNo?4:tile.active?2:1
                    Rectangle {
                        anchors.fill:parent;anchors.margins:5;radius:10
                        gradient:Gradient {
                            GradientStop {position:0;color:desk.dark?"#324467":"#b1d5f5"}
                            GradientStop {position:1;color:desk.dark?"#18273e":"#e5e5ef"}
                        }
                        Repeater {
                            model:view.visible?desk.frames.filter(function(f){return f&&f.space===tile.spaceNo}):[]
                            delegate:Rectangle {
                                z:modelData.order
                                width:Math.min(parent.width*.87,modelData.width*parent.width/desk.width)
                                height:Math.min(parent.height*.87,modelData.height*parent.height/desk.height)
                                x:desk.clamp(modelData.normalX*parent.width/desk.width,3,parent.width-width-3)
                                y:desk.clamp(modelData.normalY*parent.height/desk.height,3,parent.height-height-3)
                                color:desk.paper;radius:4;border.width:1;border.color:desk.line;opacity:modelData.minimized?.52:.91
                                Image {anchors.centerIn:parent;width:Math.min(24,parent.height*.72);height:width;source:desk.icon(desk.art(modelData.appId))}
                            }
                        }
                    }
                }
                MouseArea {
                    id:tileHit;objectName:"space-"+index;anchors.fill:mini;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
                    onClicked:{if(tile.active)desk.dismiss();else desk.switchSpace(tile.spaceNo)}
                    onDoubleClicked:desk.dismiss()
                }
                Caption {
                    y:view.tileH;width:parent.width;height:31;horizontalAlignment:Text.AlignHCenter
                    strong:tile.active;text:modelData;visible:view.editing!==index
                    MouseArea {id:nameHit;objectName:"rename-space-"+index;anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.IBeamCursor
                        onClicked:{view.editing=tile.spaceNo;editName.text=modelData;editName.forceActiveFocus();editName.selectAll()}}
                }
                TextField {
                    id:editName;y:view.tileH+3;width:parent.width;height:25;padding:2
                    visible:view.editing===index;color:desk.ink;font.pixelSize:13;maximumLength:16
                    horizontalAlignment:Text.AlignHCenter;selectByMouse:true
                    background:Rectangle{radius:7;color:desk.paper;border.color:desk.accent}
                    onAccepted:{view.editing=-1;desk.renameSpace(tile.spaceNo,text)}
                    onActiveFocusChanged:if(!activeFocus&&view.editing===tile.spaceNo)view.editing=-1
                }
                TileButton {
                    id:remove;objectName:"remove-space-"+index;x:parent.width-22;y:-6
                    width:26;height:26;radius:13;base:desk.paper;over:desk.dark?"#502e39":"#ffe5e5"
                    visible:desk.spaces.length>1&&!view.dragged&&(tile.hover||tile.active)
                    symbol:"close";Accessible.name:"合并到相邻桌面";onClicked:desk.removeSpace(tile.spaceNo)
                }
            }
        }
        TileButton {
            id:add;objectName:"add-space";visible:desk.spaces.length<desk.spaceLimit
            width:Math.min(68,view.tileW);height:view.tileH;radius:14;symbol:"plus";Accessible.name:"新建桌面"
            selected:view.hoverSpace===desktops.count;base:desk.dark?"#59a7c1db":"#80ffffff";border.color:desk.line
            onClicked:desk.addSpace(true)
        }
    }
    TileButton {
        anchors.right:parent.right;anchors.rightMargin:16;y:12;width:33;height:33
        radius:17;symbol:"close";Accessible.name:"退出任务总览";base:desk.hover;onClicked:desk.dismiss()
    }
    Item {
        id:board
        width:Math.min(view.width*.91,1320);anchors.horizontalCenter:parent.horizontalCenter
        y:strip.y+strip.height+16;height:Math.max(80,view.height-y-48)
        readonly property real cellW:width/view.cols
        readonly property real cellH:height/view.rows
        Repeater {
            model:view.shown
            delegate:Item {
                id:card
                readonly property var win:modelData
                readonly property int row:Math.floor(index/view.cols)
                readonly property int rowCount:Math.min(view.cols,view.shown.length-row*view.cols)
                readonly property bool highlighted:(view.current===view.page*6+index||pick.containsMouse)&&!view.dragged
                x:(index%view.cols+(view.cols-rowCount)/2)*width;y:row*height
                width:board.cellW;height:board.cellH
                opacity:view.dragged===win?.36:1
                Rectangle {
                    id:preview
                    readonly property real factor:card.win?Math.min(.92,(card.width-32)/card.win.width,(card.height-49)/card.win.height):0
                    width:card.win?Math.round(card.win.width*factor)+6:0
                    height:card.win?Math.round(card.win.height*factor)+6:0
                    anchors.centerIn:parent;anchors.verticalCenterOffset:-14;radius:16
                    color:card.highlighted?desk.accent:"transparent"
                    scale:pick.containsMouse&&!view.dragged?1.018:1
                    Behavior on scale {enabled:!reduceMotion;NumberAnimation{duration:155;easing.type:Easing.OutCubic}}
                    Rectangle {anchors.fill:parent;anchors.margins:3;radius:13;color:desk.paper}
                    ShaderEffectSource {
                        anchors.fill:parent;anchors.margins:3;sourceItem:card.win?card.win.preview:null
                        smooth:true;live:true;textureSize:Qt.size(Math.max(1,width),Math.max(1,height))
                    }
                    MouseArea {
                        id:pick;objectName:card.win?"overview-"+card.win.appId:""
                        anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
                        property point initial
                        onPressed:initial=mapToItem(view,mouse.x,mouse.y)
                        onPositionChanged:{
                            if(!pressed)return
                            var p=mapToItem(view,mouse.x,mouse.y)
                            if(!view.dragged&&Math.abs(initial.x-p.x)+Math.abs(initial.y-p.y)<10)return
                            view.pointer=p;view.dragged=card.win;view.hoverSpace=view.hitSpace(p)
                        }
                        onReleased:if(view.dragged)view.drop();else if(containsMouse)view.choose(card.win)
                        onCanceled:view.cancelDrag()
                    }
                    Row {
                        anchors.top:parent.bottom;anchors.topMargin:6;anchors.horizontalCenter:parent.horizontalCenter;spacing:7
                        Image {width:22;height:22;source:card.win?desk.icon(desk.art(card.win.appId)):""}
                        Caption {height:22;strong:card.highlighted;width:Math.min(implicitWidth,card.width-65)
                            text:card.win?card.win.title+(card.win.minimized?"  ·  已最小化":""):""}
                    }
                    TileButton {
                        objectName:card.win?"overview-close-"+card.win.appId:""
                        x:parent.width-22;y:-7;width:28;height:28;radius:14
                        visible:(card.highlighted||hovered)&&!view.dragged;symbol:"close";base:desk.paper;over:desk.dark?"#502e39":"#ffe5e5"
                        Accessible.name:"关闭窗口";onClicked:desk.close(card.win)
                    }
                }
            }
        }
        Column {
            visible:!view.shown.length;anchors.centerIn:parent;spacing:15
            Caption {anchors.horizontalCenter:parent.horizontalCenter;px:21;strong:true;text:"这个桌面还没有窗口"}
            TileButton {anchors.horizontalCenter:parent.horizontalCenter;text:"打开启动器";symbol:"apps";selected:true;height:37;onClicked:desk.openPanel("launcher")}
        }
    }
    Row {
        anchors.bottom:parent.bottom;anchors.bottomMargin:8;anchors.horizontalCenter:parent.horizontalCenter;spacing:8
        TileButton {visible:view.windows.length>6;enabled:view.page>0;symbol:"left";width:30;onClicked:view.current=(view.page-1)*6}
        Caption {height:32;color:desk.muted;px:13
            text:(view.windows.length>6?(view.page+1)+" / "+Math.ceil(view.windows.length/6)+"     ":"")+
                 (view.dragged?"松开以移动窗口":view.editing>=0?"按回车键保存名称":"拖动窗口到上方桌面或 ＋    ·    点按桌面名称可重命名")}
        TileButton {visible:view.windows.length>6;enabled:(view.page+1)*6<view.windows.length;symbol:"right";width:30;onClicked:view.current=(view.page+1)*6}
    }
    Rectangle {
        visible:!!view.dragged;x:view.pointer.x-width/2;y:view.pointer.y-height/2
        radius:13;width:Math.min(210,label.implicitWidth+65);height:48;color:desk.paper;border.color:desk.accent
        Image {x:9;y:9;width:30;height:30;source:view.dragged?desk.icon(desk.art(view.dragged.appId)):""}
        Caption {id:label;x:47;height:48;width:parent.width-56;text:view.dragged?view.dragged.title:""}
    }
}
