import QtQuick 2.15
import QtQuick.Controls 2.15
Item {
    id: grid
    property var apps:[]
    property bool filtering:false
    signal returnFocus()
    signal terminalRequested()
    signal browserRequested()
    property var folders: {
        var data=desk.stored("launcherFolders",[])
        return Array.isArray(data)?data.filter(function(f){return f&&f.id&&f.title&&Array.isArray(f.ids)}):[]
    }
    property string folderId:""
    property int page:0
    property int current:-1
    property var dragged:null
    property int hoverTile:-1
    property point pointer
    property int turn:0
    readonly property int perPage:8
    readonly property var rootTiles:{
        if(!visible)return []
        if(filtering)return apps
        // A folder refers to application IDs. Deleted windows never leave dead tiles.
        var out=[],seen=[],groups={}
        folders.forEach(function(f){
            var members=f.ids.map(function(id){return apps.find(function(a){return a.appId===id})}).filter(Boolean)
            if(members.length<2)return
            var group={folder:f.id,title:f.title,members:members}
            members.forEach(function(m){groups[m.appId]=group})
        })
        apps.forEach(function(a){
            var group=groups[a.appId]
            if(!group)out.push(a)
            else if(seen.indexOf(group.folder)<0){seen.push(group.folder);out.push(group)}
        })
        return out
    }
    readonly property var folder:folderId?rootTiles.find(function(a){return a.folder===folderId})||null:null
    readonly property var entries:folder?folder.members:rootTiles
    readonly property bool compact:entries.length<=4
    readonly property int pages:Math.max(1,Math.ceil(entries.length/perPage))
    readonly property var shown:entries.slice(page*perPage,(page+1)*perPage)
    onPagesChanged:if(page>=pages)page=pages-1
    onVisibleChanged:if(!visible)reset()
    function reset(){
        cancel();folderId="";page=0;current=-1
    }
    function back(){
        var id=folderId
        reset()
        var n=rootTiles.findIndex(function(t){return t.folder===id})
        if(n>=0){page=Math.floor(n/perPage);current=n}
        returnFocus()
    }
    function save(list){
        folders=list
        bridge.write("launcherFolders",JSON.stringify(list))
    }
    function icon(tile){return tile.iconSource || (tile.icon?desk.icon(tile.icon):"")}
    function activate(tile){
        if(!tile)return
        if(tile.folder){
            current=-1;page=0;folderId=tile.folder
            folderName.text=tile.title
            returnFocus()
            if(!reduceMotion)zoom.restart()
        }else if(tile.terminal)terminalRequested()
        else if(tile.browser)browserRequested()
        else desk.showApp(tile.appId,tile.arg)
    }
    function rename(name){
        if(!folder)return
        name=name.trim()
        if(!name){folderName.text=folder.title;return}
        save(folders.map(function(f){return f.id===folderId?{id:f.id,title:name,ids:f.ids}:f}))
    }
    function combine(a,b){
        if(!a||!b||a.folder||a===b||filtering||folder)return
        var list=folders.slice(),id=b.folder||"folder-"+Date.now()
        if(b.folder)list=list.map(function(f){
            return f.id===id?{id:f.id,title:f.title,ids:f.ids.concat([a.appId])}:f
        })
        else list.push({id:id,title:"新建文件夹",ids:[b.appId,a.appId]})
        save(list)
        var item=rootTiles.find(function(t){return t.folder===id})
        if(!item)return
        activate(item)
        if(!b.folder){folderName.forceActiveFocus();folderName.selectAll()}
    }
    function removeMember(appId){
        if(!folder)return
        var keep=appId?folder.members.map(function(m){return m.appId}).filter(function(id){return id!==appId}):[]
        var old=folderId
        if(keep.length<2)back()
        var list=folders.filter(function(f){return f.id!==old})
        if(keep.length>=2)list.push({id:old,title:folder.title,ids:keep})
        save(list)
        current=-1;returnFocus()
    }
    function go(to){
        to=desk.clamp(to,0,pages-1)
        if(page===to)return
        slide.stop();slide.from=to>page?40:-40
        page=to;current=-1
        if(!reduceMotion)slide.start()
    }
    function navigate(key){
        if(key===Qt.Key_Return||key===Qt.Key_Enter){activate(entries[current<0?page*perPage:current]);return true}
        if(key===Qt.Key_PageUp||key===Qt.Key_PageDown){go(page+(key===Qt.Key_PageDown?1:-1));return true}
        var step=key===Qt.Key_Down?4:key===Qt.Key_Up?-4:key===Qt.Key_Left?-1:key===Qt.Key_Right?1:0
        if(!step||!entries.length||filtering&&Math.abs(step)===1)return false
        var i=current<0?page*perPage+(step>0?0:shown.length-1):(current+step+entries.length)%entries.length
        go(Math.floor(i/perPage));current=i
        return true
    }
    function cancel(){turn=0;dragged=null;hoverTile=-1}
    function targetAt(p){
        for(var i=0;i<tiles.count;i++){
            var item=tiles.itemAt(i)
            if(item.contains(item.mapFromItem(grid,p.x,p.y)))return i
        }
        return -1
    }
    Timer {interval:650;repeat:true;running:grid.turn!==0;onTriggered:{grid.hoverTile=-1;grid.go(grid.page+grid.turn)}}
    MouseArea {
        anchors.fill:parent;acceptedButtons:Qt.NoButton
        onWheel:{
            var d=wheel.angleDelta.y||wheel.angleDelta.x
            if(d&&!throttle.running){grid.go(grid.page+(d<0?1:-1));throttle.restart()}
            wheel.accepted=true
        }
        Timer {id:throttle;interval:210}
    }
    Caption {visible:!grid.folder;x:5;height:34;color:desk.muted;px:13
        text:grid.filtering?"匹配的应用和窗口":grid.dragged?"放到另一个图标上创建文件夹":"所有应用"}
    Row {
        visible:!!grid.folder;spacing:6
        TileButton {objectName:"folder-back";symbol:"left";text:"所有应用";px:13;onClicked:grid.back()}
        TextField {
            id:folderName;objectName:"folder-name";width:Math.min(245,grid.width-225);height:32
            font.pixelSize:15;font.bold:true;color:desk.ink;selectByMouse:true;maximumLength:18;padding:5
            selectionColor:desk.accent;selectedTextColor:"white"
            background:Rectangle {radius:8;color:folderName.activeFocus?desk.paper:"transparent";border.color:folderName.activeFocus?desk.accent:desk.line}
            onAccepted:{grid.rename(text);grid.returnFocus()}
            onEditingFinished:if(visible)grid.rename(text)
        }
    }
    TileButton {
        visible:!!grid.folder;anchors.right:parent.right;text:"解散文件夹";px:13
        onClicked:grid.removeMember("")
    }
    Item {
        id:viewport;y:39;width:parent.width;height:parent.height-84;clip:true
        Item {
            id:board;width:parent.width;height:parent.height
            NumberAnimation {id:slide;target:board;property:"x";to:0;duration:180;easing.type:Easing.OutCubic}
            NumberAnimation {id:zoom;target:board;property:"scale";from:.9;to:1;duration:220;easing.type:Easing.OutCubic}
            Repeater {
                id:tiles;model:grid.shown
                delegate:Rectangle {
                    id:tile
                    readonly property var hit:modelData
                    readonly property bool selected:grid.current===grid.page*grid.perPage+index
                    readonly property bool target:grid.dragged&&grid.hoverTile===index&&grid.dragged!==hit
                    x:(index%4)*board.width/4+3;y:Math.floor(index/4)*board.height/2+3
                    width:board.width/4-6;height:board.height/(grid.compact?1:2)-6;radius:17
                    readonly property bool over:area.containsMouse||dragArea.hot===index
                    color:target||selected||over?desk.hover:"transparent"
                    border.color:target?desk.accent:"transparent";border.width:2
                    opacity:grid.dragged===hit?.28:1
                    Accessible.role:Accessible.Button;Accessible.name:hit.title;Accessible.onPressAction:grid.activate(hit)
                    Item {
                        anchors.horizontalCenter:parent.horizontalCenter;y:Math.round((parent.height-height-23)/2)
                        width:Math.min(58,Math.max(30,parent.height-32));height:width
                        scale:tile.target?1.10:area.pressed?.93:tile.over?1.05:1
                        Behavior on scale {enabled:!reduceMotion;NumberAnimation{duration:137}}
                        Image {anchors.fill:parent;source:grid.icon(tile.hit);mipmap:true
                            visible:!tile.hit.terminal && (tile.hit.icon!=="settings"||tile.hit.appId==="settings")}
                        TerminalIcon {width:parent.width;visible:!!tile.hit.terminal}
                        Rectangle {
                            anchors.fill:parent;radius:width*.24;color:desk.dark?"#465c78":"#d3e2f6"
                            visible:tile.hit.icon==="settings"&&tile.hit.appId!=="settings"
                            Mark {anchors.centerIn:parent;size:Math.round(parent.width*.63)
                                name:parent.visible?(tile.hit.appId==="keys"?"keyboard":tile.hit.appId==="guide"?"stage":"brand"):""}
                        }
                        Rectangle {
                            anchors.fill:parent;radius:width*.25;color:desk.dark?"#92a1b6d1":"#acb3cce7";visible:!!tile.hit.folder
                            Grid {anchors.centerIn:parent;columns:2;spacing:3
                                Repeater {model:tile.hit.members?tile.hit.members.slice(0,4):[]
                                    Image {width:Math.round(parent.parent.width*.34);height:width;source:grid.icon(modelData);mipmap:true}
                                }
                            }
                        }
                    }
                    Caption {
                        y:parent.height-25;height:22;width:parent.width-4;x:2
                        text:tile.hit.title;horizontalAlignment:Text.AlignHCenter;px:13
                    }
                    MouseArea {
                        id:area;objectName:tile.hit.folder?"launcher-folder-"+index:"launch-"+tile.hit.appId
                        anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
                        onClicked:grid.activate(tile.hit)
                    }
                    TileButton {
                        visible:!!grid.folder;objectName:"folder-remove-"+tile.hit.appId
                        anchors.right:parent.right;anchors.rightMargin:3;y:3;width:24;height:24;radius:12
                        symbol:"minimize";base:desk.hover;Accessible.name:"移出文件夹";onClicked:grid.removeMember(tile.hit.appId)
                    }
                }
            }
        }
    }
    // Keep the pointer grab outside the repeater when a drag crosses a page.
    MouseArea {
        id:dragArea;anchors.fill:viewport;enabled:!grid.folder&&!grid.filtering
        hoverEnabled:true;cursorShape:hot>=0?Qt.PointingHandCursor:Qt.ArrowCursor
        property int hot:-1
        property point initial
        property var fromTile:null
        onPressed:{
            initial=mapToItem(grid,mouse.x,mouse.y)
            hot=grid.targetAt(initial);fromTile=grid.shown[hot]||null
        }
        onExited:hot=-1
        onPositionChanged:{
            var p=mapToItem(grid,mouse.x,mouse.y)
            hot=grid.targetAt(p)
            if(!pressed||!fromTile||fromTile.folder)return
            if(!grid.dragged&&Math.abs(p.x-initial.x)+Math.abs(p.y-initial.y)<9)return
            grid.dragged=fromTile;grid.pointer=p;grid.hoverTile=hot
            grid.turn=p.x<=14?-1:p.x>=grid.width-14?1:0
        }
        onReleased:{
            var target=grid.shown[grid.targetAt(mapToItem(grid,mouse.x,mouse.y))]
            if(grid.dragged){grid.cancel();grid.combine(fromTile,target)}
            else if(fromTile&&target===fromTile)grid.activate(target)
            fromTile=null
        }
        onCanceled:{grid.cancel();fromTile=null;hot=-1}
    }
    Row {
        anchors.bottom:parent.bottom;anchors.horizontalCenter:parent.horizontalCenter;spacing:10
        TileButton {objectName:"launcher-prev";symbol:"left";width:30;height:31;visible:grid.pages>1;enabled:grid.page>0;onClicked:grid.go(grid.page-1)}
        Caption {height:31;px:12;color:desk.muted
            text:(grid.pages>1?(grid.page+1)+" / "+grid.pages+"     ":"")+(grid.filtering?"按回车键打开":grid.folder?"点按名称可重命名，按 − 移出应用":"将应用拖到一起可创建文件夹")}
        TileButton {objectName:"launcher-next";symbol:"right";width:30;height:31;visible:grid.pages>1;enabled:grid.page+1<grid.pages;onClicked:grid.go(grid.page+1)}
    }
    Image {
        visible:!!grid.dragged;source:grid.dragged?grid.icon(grid.dragged):""
        x:grid.pointer.x-width/2;y:grid.pointer.y-height/2;width:60;height:60;mipmap:true
    }
}
