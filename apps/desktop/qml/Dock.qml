import QtQuick
Item {
    id: dock
    width:Math.round(desk.clamp(desk.width*(desk.dark ? .5025 : .508),628,830));height:desk.dockH
    y:desk.dockY;x:Math.round((desk.width-width)/2)
    readonly property int gap:Math.round(desk.clamp(desk.width*.014,8,23))
    readonly property int side:Math.round(desk.clamp(desk.width*.0155,14,26))
    readonly property int iconSize:Math.round(desk.clamp(desk.width*.0398,45,64))
    readonly property var current:desk.active||desk.lookup(desk.lastId)||desk.frames[desk.frames.length-1]||null
    readonly property var defaults:["launcher","files","notes","studio","settings"]
    property var entries:{
        var saved=desk.stored("dockOrder",defaults)
        return Array.isArray(saved)&&saved.length===defaults.length&&defaults.every(function(id){return saved.indexOf(id)>=0})?saved:defaults
    }
    property int over:-2
    property int dragging:-1
    property int destination:-1
    property point pointer
    readonly property real pitch:task.visible ? dock.width*.113 : (favorites.width-iconSize-4)/(entries.length-1)
    function store(list){
        entries=list;over=-2
        bridge.write("dockOrder",JSON.stringify(list))
    }
    function reorder(from,to){
        if(from===to||from<0||from>=entries.length||to<0||to>=entries.length)return
        var a=entries.slice()
        a.splice(to,0,a.splice(from,1)[0])
        store(a)
    }
    function arrange(i){
        if(dragging<0||i===dragging)return i
        if(i<dragging&&i>=destination)return i+1
        if(i>dragging&&i<=destination)return i-1
        return i
    }
    function cancelDrag(){dragging=-1;destination=-1}
    function finishDrag(){
        var from=dragging,to=destination
        cancelDrag()
        reorder(from,to)
    }
    function targetFor(id){
        var i=entries.indexOf(id),it=i>=0?icons.itemAt(i):task
        return it?it.mapToItem(desk,it.width/2,it.height/2):Qt.point(desk.width/2,desk.dockY)
    }
    function launch(id){var i=entries.indexOf(id);if(i>=0&&!reduceMotion)icons.itemAt(i).launch()}
    function bounce(id){var i=entries.indexOf(id);if(i>=0&&!reduceMotion)icons.itemAt(i).bounce()}
    Glass {
        desktopSurface:true
        anchors.fill:parent;radius:Math.min(42,height*.48);shade:1.08;polish:desk.dark ? .51 : .80;tint:desk.dark?"#ad18273f":"#a6e5dedd"}
    MouseArea {anchors.fill:parent;onPressed:desk.dismiss()}
    Item {
        id:favorites;x:Math.round(dock.width*.074-dock.iconSize/2);height:parent.height
        width: Math.round((dock.width-2*dock.side-4*dock.gap-2-trash.width)*(task.visible ? .726 : 1))
        Repeater {
            id:icons;model:dock.entries
            delegate:Item {
                id:entry
                x:Math.round(dock.arrange(index)*dock.pitch);anchors.verticalCenter:parent.verticalCenter
                opacity:dock.dragging===index?.13:1
                Behavior on x {enabled:dock.dragging>=0&&!reduceMotion;NumberAnimation{duration:164;easing.type:Easing.OutCubic}}
                width:dock.iconSize;height:width
                readonly property var running:desk.lookup(modelData)
                readonly property var pending:desk.notices.filter(function(row){return row.app===modelData})
                property real hop:0
                property real rise:hit.containsMouse?-5:Math.abs(index-dock.over)===1?-2:0
                Behavior on rise {enabled:!reduceMotion;NumberAnimation{duration:165;easing.type:Easing.OutCubic}}
                function launch(){if(!spring.running)lift.restart()}
                function bounce(){spring.restart()}
                SequentialAnimation {
                    id:lift
                    NumberAnimation {target:entry;property:"hop";to:-13;duration:175;easing.type:Easing.OutQuad}
                    NumberAnimation {target:entry;property:"hop";to:0;duration:265;easing.type:Easing.OutBounce}
                }
                SequentialAnimation {
                    id:spring
                    NumberAnimation {target:entry;property:"hop";to:-24;duration:272;easing.type:Easing.OutCubic}
                    NumberAnimation {target:entry;property:"hop";to:1;duration:212;easing.type:Easing.InQuad}
                    NumberAnimation {target:entry;property:"hop";to:-11;duration:152;easing.type:Easing.OutQuad}
                    NumberAnimation {target:entry;property:"hop";to:0;duration:165;easing.type:Easing.InQuad}
                    NumberAnimation {target:entry;property:"hop";to:-4;duration:122;easing.type:Easing.OutQuad}
                    NumberAnimation {target:entry;property:"hop";to:0;duration:140;easing.type:Easing.InQuad}
                }
                Item {
                    width:entry.width;height:width;y:entry.hop+entry.rise
                    transformOrigin:Item.Bottom
                    scale:hit.pressed ? .965 : hit.containsMouse?1.19:Math.abs(index-dock.over)===1?1.075:1
                    Behavior on scale {enabled:!reduceMotion;NumberAnimation{duration:185;easing.type:Easing.OutCubic}}
                    Image {anchors.fill:parent;source:desk.icon(modelData);sourceSize:Qt.size(dock.iconSize*2,dock.iconSize*2);smooth:true;mipmap:true}
                    Rectangle {
                        visible:entry.pending.length>0;width:12;height:12;radius:6;x:parent.width-width-1;y:2
                        border.color:desk.dark?"#552634":"#fff4eb";border.width:1;color:"#ec4c55"
                    }
                }
                Rectangle {
                    anchors.horizontalCenter:parent.horizontalCenter;y:parent.height+2;height:4
                    visible:!!entry.running && (entry.running.front || entry.running!==dock.current);width:entry.running&&entry.running.front?12:4;radius:2
                    color:entry.running&&entry.running.front?desk.ink:desk.muted
                }
                Rectangle {
                    anchors.horizontalCenter:parent.horizontalCenter;y:-44;radius:8
                    color:desk.dark?"#ec202d42":"#eff6fbff";border.color:desk.line;width:tip.width+20;height:26
                    visible:hit.containsMouse&&dock.dragging<0
                    Caption{id:tip;text:desk.labels[modelData]+(entry.running&&!entry.running.local?" · "+desk.spaces[entry.running.space]:"");anchors.centerIn:parent;px:12}
                }
                MouseArea{
                    id:hit;anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
                    objectName:"dock-"+modelData
                    property point start
                    property bool moved:false
                    acceptedButtons:Qt.LeftButton|Qt.RightButton
                    preventStealing:true
                    onPressed:(mouse)=>{moved=false;start=mapToItem(dock,mouse.x,mouse.y)}
                    onPositionChanged:(mouse)=>{
                        if(!pressed||!(mouse.buttons&Qt.LeftButton))return
                        var p=mapToItem(dock,mouse.x,mouse.y)
                        if(!moved&&Math.abs(p.x-start.x)<9)return
                        moved=true;dock.pointer=p;dock.dragging=index
                        dock.destination=desk.clamp(Math.round((p.x-dock.side-width/2)/dock.pitch),0,dock.entries.length-1)
                    }
                    onReleased:if(moved)dock.finishDrag()
                    onCanceled:dock.cancelDrag()
                    onEntered:dock.over=index
                    onExited:if(dock.over===index)dock.over=-2
                    onClicked:(mouse)=>{
                        if(moved)return
                        if(mouse.button===Qt.RightButton){
                            desk.openMenu("dock:"+modelData,entry.mapToItem(desk,0,0).x-50,dock.y)
                            return
                        }
                        if(entry.pending.length)desk.followAlert(entry.pending[entry.pending.length-1])
                        else desk.showApp(modelData)
                    }
                }
            }
        }
    }
    Image {
        visible:dock.dragging>=0;z:5
        width:dock.iconSize*1.14;height:width;sourceSize:Qt.size(150,150)
        source:visible?desk.icon(dock.entries[dock.dragging]):""
        x:dock.pointer.x-width/2;y:Math.min(-14,dock.pointer.y-height*.65)
    }
    Rectangle {id:sep1;x:task.visible ? Math.round(dock.width*.61) : favorites.x+favorites.width+dock.gap;width:1;height:parent.height*.47;anchors.verticalCenter:parent.verticalCenter;color:desk.line}
    Item {
        id:task;visible:!!dock.current || restoring || paired
        readonly property var channels: desk.previewTasks
        readonly property bool restoring: channels.length===1 && channels[0].minimized
        readonly property bool paired: desk.pairedPreviews
        readonly property bool waiting: channels.some(function(ch){return ch.pending})
        x:sep1.x+dock.gap+1;height:parent.height*.68;anchors.verticalCenter:parent.verticalCenter;width:sep2.x-dock.gap-x
        Rectangle{anchors.fill:parent;radius:12;color:taskHit.containsMouse?desk.hover:"transparent";visible:!task.paired}
        Row{
            visible: !task.paired
            id:taskRow;anchors.verticalCenter:parent.verticalCenter;x:Math.max(0,Math.round(dock.width*.672-task.x-taskIcon.width/2));spacing:16
            Image{id:taskIcon;width:desk.clamp(desk.width*.0234,29,38);height:width;source:desk.icon("window");sourceSize:Qt.size(80,80)}
            Caption{anchors.verticalCenter:parent.verticalCenter;width:Math.min(implicitWidth,Math.max(20,task.width-taskRow.x-taskIcon.width-(!task.restoring&&desk.frames.length>1?49:16)));text:task.restoring?"预览":dock.current?dock.current.title:"";px:16}
            Rectangle{anchors.verticalCenter:parent.verticalCenter;visible:!task.restoring&&desk.frames.length>1;color:desk.hover;width:17;height:17;radius:6
                Caption{anchors.centerIn:parent;text:desk.frames.length;px:11;strong:true}}
        }
        Rectangle{visible:!task.paired;anchors.bottom:parent.bottom;x:taskRow.x+(taskIcon.width-width)/2;width:17;height:3;radius:2;color:desk.dark?"#b9bada":"#5f7d9e"}
        MouseArea{id:taskHit;anchors.fill:parent;hoverEnabled:true
            objectName: task.restoring ? "dock-restore-native" : "dock-current"
            Accessible.role: Accessible.Button
            Accessible.name: task.restoring ? "恢复预览窗口" : "当前任务"
            visible: !task.paired
            enabled: visible && (!task.restoring || desk.canActivatePreview)
            Accessible.onPressAction: if(enabled) activate()
            function activate(){
                if(task.restoring){desk.dismiss();task.channels[0].restore()}
                else if(desk.frames.length>1)desk.openMenu("tasks",dock.x+task.x,dock.y)
                else if(dock.current){desk.dismiss();desk.focusWindow(dock.current,true)}
            }
            onClicked:activate()
        }
        // Slots are assigned when the desktop starts. Closing one window
        // never moves the other hit target into the old one's position.
        Repeater {
            model: task.channels.length===2 ? task.channels : []
            delegate: Item {
                id: slot
                readonly property var channel: modelData
                readonly property string label: (channel.minimized ? "恢复预览 " : "切换到预览 ")+(index+1)
                visible: task.paired && channel.running
                width: task.width/2; x: index*width; height: task.height
                Rectangle {
                    anchors.fill: parent; anchors.margins: 2; radius: 12
                    color: show.containsMouse || show.activeFocus ? desk.hover : "transparent"
                    border.width: show.activeFocus ? 1 : 0; border.color: desk.accent
                }
                Item {
                    anchors.centerIn: parent; width: Math.min(42,slot.width-14); height: width
                    property real rise: show.containsMouse ? -4 : -1
                    anchors.verticalCenterOffset: rise
                    Behavior on rise { enabled: !reduceMotion; NumberAnimation { duration: 145; easing.type: Easing.OutCubic } }
                    Image {
                        anchors.fill: parent; source: desk.icon("window"); sourceSize: Qt.size(100,100)
                        opacity: slot.channel.minimized ? .76 : 1
                    }
                    Rectangle {
                        width: 18; height: 18; radius: 9
                        anchors.right: parent.right; anchors.rightMargin: -3
                        anchors.bottom: parent.bottom; anchors.bottomMargin: 1
                        color: desk.dark ? "#dfecff" : "#2d527c"
                        border.width: 1; border.color: desk.dark ? "#be152132" : "#e9ffffff"
                        Caption {anchors.centerIn: parent; px:11; strong:true; text:index+1; color:desk.dark ? "#15243a" : "white"}
                    }
                }
                Rectangle {
                    width: slot.channel.minimized ? 5 : 14; height: 4; radius: 2
                    anchors.bottom: parent.bottom; anchors.horizontalCenter: parent.horizontalCenter
                    color: desk.dark ? "#c0d5f2" : "#48678b"
                    Behavior on width {enabled:!reduceMotion; NumberAnimation {duration:155;easing.type:Easing.OutCubic}}
                }
                Rectangle {
                    visible: show.containsMouse && !task.waiting
                    anchors.horizontalCenter: parent.horizontalCenter; y:-49
                    height: 28; width: name.implicitWidth+20; radius: 9; color: desk.paper; border.color:desk.line
                    Caption { id:name; anchors.centerIn:parent; text:slot.label; px:12 }
                }
                MouseArea {
                    id: show
                    objectName: "dock-native-"+(index+1)
                    anchors.fill: parent; hoverEnabled: true; activeFocusOnTab:true
                    enabled: slot.visible && desk.canActivatePreview
                    cursorShape: Qt.PointingHandCursor
                    Accessible.role: Accessible.Button
                    Accessible.name: slot.label
                    Accessible.onPressAction: activate()
                    function activate() {
                        if (!enabled) return
                        desk.activatePreview(slot.channel)
                    }
                    Keys.onReturnPressed: activate()
                    Keys.onSpacePressed: activate()
                    onClicked: activate()
                }
            }
        }
    }
    Rectangle {id:sep2;visible:task.visible;x:Math.round(dock.width*.867);width:1;height:parent.height*.47;anchors.verticalCenter:parent.verticalCenter;color:desk.line}
    Image {
        id:trash;anchors.right:parent.right;anchors.rightMargin:Math.round(dock.width*.068-width/2)
        anchors.verticalCenter:parent.verticalCenter;width:desk.clamp(desk.width*.029,36,47);height:width
        source:desk.icon("trash");sourceSize:Qt.size(96,96);scale:trashHit.containsMouse?1.12:1
        Behavior on scale {enabled:!reduceMotion;NumberAnimation{duration:140}}
        MouseArea{
            id:trashHit;objectName:"dock-trash";anchors.fill:parent;hoverEnabled:true
            Accessible.role:Accessible.Button;Accessible.name:"在文件中打开废纸篓"
            Accessible.onPressAction:desk.showApp("files","trash:///")
            onClicked:desk.showApp("files","trash:///")
        }
    }
}
