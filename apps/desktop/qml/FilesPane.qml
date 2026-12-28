import QtQuick
import QtQuick.Controls

FocusScope {
    id: pane
    required property WindowBar windowBar
    signal returnToDisk()
    property string appId: "files"
    property var library: desk.library
    readonly property bool isNotes:appId==="notes"
    readonly property var noteEditor:isNotes && !dialogOpen ? noteLoader.item : null
    readonly property bool isTrash:!isNotes&&place==="legacy-trash"
    property string place:"home"
    property string selection:""
    property string query:""
    property string viewStyle:"grid"
    property var backStack:[]
    property var nextStack:[]
    readonly property bool small:width<455
    readonly property real windowSidebarWidth: noteLoader.item ? noteLoader.item.windowSidebarWidth : side.visible ? side.width : 0
    readonly property var folderObject:{var rev=library?library.revision:0;return library?library.get(place):null}
    readonly property bool preview:!isTrash&&!isNotes&&folderObject&&folderObject.type==="image"
    readonly property string heading:isTrash?"手记废纸篓":place==="recent"?"最近使用":folderObject?folderObject.name:"个人空间"
    readonly property var rows:{
        var r=library?library.revision:0
        if(!library||!library.ready||isNotes||preview)return []
        return isTrash?library.trash():library.children(place,query)
    }
    readonly property var current:{var r=library?library.revision:0;return !library?null:preview?folderObject:library.get(selection)}
    readonly property bool hasExtension:!isTrash&&desk.wishes&&desk.wishes.extensionExists(appId)
    readonly property bool showExtension:hasExtension&&desk.wishes.extensionVisible(appId)
    property string dialogMode:""
    readonly property bool dialogOpen:!!dialogMode || createMenu.visible || contextMenu.visible ||
        (!!noteLoader.item && noteLoader.item.menuOpen)
    property string dialogKey:""
    property string dialogParent:"home"
    property string errorText:""
    property string queuedNote:""
    readonly property string locationId:isNotes?(noteLoader.item?noteLoader.item.activeNoteId:""):place
    onLocationIdChanged:if(desk.ready&&typeof desk.saveSoon==="function")desk.saveSoon()

    function reconcile() {
        if(!library||!library.ready||isNotes)return
        if(!isTrash&&place!=="home"&&place!=="recent"&&(!library.get(place)||library.hidden(library.get(place))))place="home"
        if(!rows.some(function(o){return o.id===selection}))selection=isTrash&&rows.length?rows[0].id:""
        desk.setTitle(appId,heading)
    }
    Component.onCompleted:{viewStyle=String(bridge.read("tandem.files.layout","grid"))==="list"?"list":"grid";Qt.callLater(reconcile)}
    Connections{target:pane.library;function onRevisionChanged(){pane.reconcile()}}
    function go(key,remember) {
        if(!key||!library)return
        if(key!=="home"&&key!=="recent"&&key!=="legacy-trash"){
            var obj=library.get(key)
            if(!obj||library.hidden(obj))key="home"
            else if(obj.type==="note"){desk.showApp("notes",key);return}
        }
        if(place!==key && remember!==false){backStack=backStack.concat([place]);nextStack=[]}
        place=key;selection="";query="";fileSearch.text="";reconcile()
    }
    function navigate(key) {
        if(isNotes){if(noteLoader.item)noteLoader.item.navigate(key||"");else queuedNote=key||""}
        else go(key||"home",true)
    }
    function destination(){return place==="recent"?"home":place}
    function showDialog(mode,key) {
        contextMenu.close();createMenu.close()
        dialogMode=mode;dialogKey=key||"";dialogParent=destination();errorText=""
        if(mode==="empty-trash"){cancelButton.forceActiveFocus();return}
        nameInput.text=mode==="rename"&&library.get(dialogKey)?library.get(dialogKey).name:library.availableName(dialogParent,"未命名文件夹","")
        Qt.callLater(function(){nameInput.forceActiveFocus();nameInput.selectAll()})
    }
    function finishDialog() {
        var ok=false
        if(dialogMode==="new-folder"){var uid=library.createFolder(dialogParent,nameInput.text);if(uid){selection=uid;ok=true}}
        else if(dialogMode==="rename")ok=library.rename(dialogKey,nameInput.text)
        else if(dialogMode==="empty-trash")ok=library.emptyTrash()
        if(ok){dialogMode="";pane.forceActiveFocus()}else errorText=library.error||"操作失败"
    }
    function canCommand(key) {
        if(dialogMode||!library||!library.ready)return false
        if(isNotes)return noteLoader.item?noteLoader.item.canCommand(key):false
        if(key==="back")return backStack.length>0||!!folderObject
        if(key==="forward")return nextStack.length>0
        if(isTrash)return (key==="empty-trash"&&rows.length>0)||(key==="restore"&&!!current)
        switch(key){
        case "new-folder":case "new-note":case "import":case "search":return !preview
        case "grid":case "list":return !preview&&viewStyle!==key
        case "open":return !!current&&!preview
        case "rename":case "delete":case "cut":case "copy":return !!current&&!library.hidden(current)
        case "paste":return !preview&&library.canPaste(destination())
        case "export":return current&&current.type==="image"
        default:return false
        }
    }
    function exportNote(key) {
        var item=library.get(key)
        if(item&&typeof bridge.exportTextFile==="function"&&bridge.exportTextFile(item.name,item.text||""))desk.toast("已导出文本")
    }
    function command(key) {
        if(!canCommand(key))return false
        if(isNotes)return noteLoader.item.command(key)
        var obj=current,uid
        if(key==="empty-trash"||key==="rename"||key==="new-folder")showDialog(key,obj?obj.id:"")
        else if(key==="restore"){if(library.restore(obj.id))desk.toast("已还原到原位置")}
        else if(key==="open")go(obj.id)
        else if(key==="delete"){if(library.remove(obj.id))desk.toast("已移入废纸篓")}
        else if(key==="new-note"){uid=library.createNote(destination());if(uid)desk.showApp("notes",uid);else desk.toast(library.error)}
        else if(key==="copy"||key==="cut"){library.copy(obj.id,key);desk.toast(key==="copy"?"已复制，可在文件夹中粘贴":"已剪切，可在目标文件夹粘贴")}
        else if(key==="paste"){uid=library.paste(destination());if(uid){selection=uid;desk.toast("已粘贴到当前文件夹")}else desk.toast(library.error)}
        else if(key==="back"){
            nextStack=nextStack.concat([place])
            if(backStack.length){var back=backStack[backStack.length-1];backStack=backStack.slice(0,-1);go(back,false)}
            else go(folderObject.parent,false)
        }else if(key==="forward"){
            var next=nextStack[nextStack.length-1];nextStack=nextStack.slice(0,-1);backStack=backStack.concat([place]);go(next,false)
        }else if(key==="grid"||key==="list"){viewStyle=key;bridge.write("tandem.files.layout",key)}
        else if(key==="search"){fileSearch.forceActiveFocus();fileSearch.selectAll()}
        else if(key==="export"&&typeof bridge.exportImageFile==="function"){if(bridge.exportImageFile(obj.name,library.imageUrl(obj)))desk.toast("已导出图像")}
        else if(key==="import"&&typeof bridge.importTextFile==="function"){
            var result=bridge.importTextFile()
            if(result&&result.name){uid=library.createNote(destination(),result.name.replace(/\.(txt|md)$/i,""),result.text||"")
                if(uid){library.newlyCreatedNote="";selection=uid;desk.toast("已导入手记")}else desk.toast(library.error)}
        }
        return true
    }
    Keys.onPressed: {
        if(dialogMode){if(event.key===Qt.Key_Escape){dialogMode="";event.accepted=true}return}
        if(isNotes||fileSearch.activeFocus)return
        var cmd=""
        if(event.modifiers & (Qt.ControlModifier|Qt.MetaModifier)){
            if(event.key===Qt.Key_C)cmd="copy"
            if(event.key===Qt.Key_X)cmd="cut"
            if(event.key===Qt.Key_V)cmd="paste"
            if(event.key===Qt.Key_F)cmd="search"
        }else{
            var cols=filesGrid.listing?1:Math.max(1,Math.round(filesGrid.width/filesGrid.cellWidth))
            var delta=event.key===Qt.Key_Right?1:event.key===Qt.Key_Left?-1:event.key===Qt.Key_Down?cols:event.key===Qt.Key_Up?-cols:0
            if(delta&&rows.length&&!preview){
                var old=rows.findIndex(function(o){return o.id===selection})
                var at=old<0?(delta>0?0:rows.length-1):Math.min(rows.length-1,Math.max(0,old+delta))
                selection=rows[at].id;filesGrid.currentIndex=at;filesGrid.positionViewAtIndex(at,GridView.Contain);event.accepted=true;return
            }
            if(event.key===Qt.Key_F2)cmd="rename"
            if(event.key===Qt.Key_Delete)cmd="delete"
            if(event.key===Qt.Key_Return||event.key===Qt.Key_Enter)cmd=isTrash?"restore":"open"
            if(event.key===Qt.Key_Backspace)cmd="back"
        }
        if(cmd&&command(cmd))event.accepted=true
    }
    Row {
        id:navigation
        parent:pane.windowBar.leading
        anchors.verticalCenter:parent.verticalCenter
        visible:pane.visible&&!pane.isNotes
        enabled:!pane.dialogMode
        FileButton{iconName:"back";tip:"后退";visible:pane.windowBar.availableWidth>=180;enabled:pane.canCommand("back");onClicked:pane.command("back")}
        FileButton{iconName:"next";tip:"前进";visible:pane.windowBar.availableWidth>=240;enabled:pane.canCommand("forward");onClicked:pane.command("forward")}
        FileButton{iconName:"home";tip:"个人空间";visible:pane.small&&pane.windowBar.availableWidth>=280;onClicked:pane.go("home")}
    }
    Row {
        parent:pane.windowBar.trailing
        anchors.verticalCenter:parent.verticalCenter
        visible:pane.visible&&!pane.isNotes&&!pane.isTrash
        enabled:!pane.dialogMode
        TextField{
            id:fileSearch;objectName:"library-search";visible:!pane.preview
            width:Math.max(34,Math.min(154,pane.windowBar.availableWidth-navigation.width-96));height:32
            leftPadding:width>=84?30:6;rightPadding:6;placeholderText:width>=120?"搜索此处":"搜索";placeholderTextColor:desk.muted;color:desk.ink;font.pixelSize:13;selectByMouse:true
            onTextEdited:{pane.query=text;pane.reconcile()}
            Keys.onEscapePressed:{clear();pane.query="";pane.forceActiveFocus()}
            Mark{x:9;y:8;size:16;name:"fm-search";visible:fileSearch.width>=84}
            background:Rectangle{radius:11;color:desk.dark?"#19aac2e8":"#edf1f6";border.color:fileSearch.activeFocus?desk.accent:"transparent"}
        }
        FilesButton{visible:pane.preview;text:"导出图像";onClicked:pane.command("export")}
    }
    Item{
        id:primary;anchors.fill:parent
        Loader{
            id:noteLoader;anchors.fill:parent;anchors.bottomMargin:rail.height;active:pane.isNotes
            sourceComponent:NotesEditor {windowBar:pane.windowBar;library:pane.library;onExportRequested:pane.exportNote(key)}
            onLoaded:{if(pane.queuedNote){item.navigate(pane.queuedNote);pane.queuedNote=""}}
        }
        Item{
            id:side;visible:!pane.isNotes&&!pane.small
            anchors.left:parent.left;anchors.top:parent.top;anchors.bottom:parent.bottom;width:Math.round(Math.min(190,Math.max(136,parent.width*.22)))
            Flickable{
                anchors.fill:parent;anchors.margins:8;anchors.bottomMargin:45;contentHeight:sideCol.height;clip:true
                Column{
                    id:sideCol;width:parent.width;spacing:2
                    Repeater{
                        model:[{key:"header",title:"位置"},{key:"home",title:"个人空间",symbol:"⌂"},{key:"recent",title:"最近使用",symbol:"◷"},{key:"header",title:"收藏"},
                               {key:"design",title:"设计资料",symbol:"▧"},{key:"notebook",title:"我的手记",symbol:"▤"},{key:"gallery",title:"桌面壁纸",symbol:"▣"}]
                        Item{
                            width:sideCol.width
                            readonly property var info:{var r=pane.library?pane.library.revision:0;return pane.library?pane.library.get(modelData.key):null}
                            visible:modelData.key==="header"||modelData.key==="home"||modelData.key==="recent"||!!(info&&!pane.library.hidden(info))
                            height:visible?(modelData.key==="header"?34:34):0
                            Text{visible:modelData.key==="header";x:10;anchors.bottom:parent.bottom;anchors.bottomMargin:6;text:modelData.title;color:desk.muted;font.pixelSize:11;font.weight:Font.DemiBold}
                            FilesButton{visible:modelData.key!=="header";anchors.fill:parent;leftAlign:true;symbol:modelData.symbol||"";text:parent.info?parent.info.name:modelData.title;checkedState:pane.place===modelData.key;onClicked:pane.go(modelData.key)}
                        }
                    }
                }
            }
            FilesButton{x:8;anchors.bottom:parent.bottom;anchors.bottomMargin:9;width:parent.width-16;leftAlign:true;symbol:"⌫";text:"手记废纸篓";checkedState:pane.isTrash;onClicked:pane.go("legacy-trash")}
        }
        Item{
            id:main;visible:!pane.isNotes;anchors.left:side.visible?side.right:parent.left;anchors.right:parent.right;anchors.top:parent.top;anchors.bottom:parent.bottom;anchors.bottomMargin:rail.height
            Item{
                id:section;width:parent.width;height:46
                FileButton{
                    objectName:"fm-return";x:12;anchors.verticalCenter:parent.verticalCenter
                    iconName:"drive";tip:pane.isTrash?"系统废纸篓":"本机文件";text:controls.x-x>=118?tip:""
                    onClicked:pane.returnToDisk()
                }
                Row{
                    id:controls;visible:!pane.preview;anchors.right:parent.right;anchors.rightMargin:13;anchors.verticalCenter:parent.verticalCenter;spacing:4
                    FileButton{visible:!pane.isTrash;iconName:pane.viewStyle==="grid"?"list":"grid";tip:pane.viewStyle==="grid"?"列表视图":"图标视图";onClicked:pane.command(pane.viewStyle==="grid"?"list":"grid")}
                    FilesButton{visible:!pane.isTrash&&!!pane.library&&!!pane.library.clipboardId;text:"粘贴";enabled:pane.canCommand("paste");onClicked:pane.command("paste")}
                    FilesButton{visible:!pane.isTrash;subtle:false;text:"＋ 新建";onClicked:createMenu.popup()}
                    FilesButton{visible:pane.isTrash;text:"清空";subtle:false;enabled:pane.canCommand("empty-trash");onClicked:pane.command("empty-trash")}
                }
                Rectangle{anchors.bottom:parent.bottom;width:parent.width;height:1;color:desk.line}
            }
            Rectangle{id:foot;visible:!pane.preview&&!pane.isTrash;anchors.bottom:parent.bottom;width:parent.width;height:visible?28:0;color:"transparent"
                Rectangle{width:parent.width;height:1;color:desk.line}
                Text{x:18;anchors.verticalCenter:parent.verticalCenter;text:pane.rows.length+" 个项目";color:desk.muted;font.pixelSize:11}
            }
            GridView{
                id:filesGrid;objectName:"filesGrid";visible:!pane.preview;anchors.top:section.bottom;anchors.bottom:foot.top;anchors.left:parent.left;anchors.right:parent.right
                anchors.leftMargin:9;anchors.rightMargin:9;clip:true;model:pane.rows
                property bool listing:pane.isTrash||pane.viewStyle==="list"
                cellWidth:listing?Math.max(1,width):(width/Math.max(1,Math.floor(width/115)))
                cellHeight:listing?52:108;keyNavigationEnabled:true
                ScrollBar.vertical:ScrollBar{}
                delegate:FilesEntry{
                    width:filesGrid.cellWidth;height:filesGrid.cellHeight;entry:modelData;library:pane.library;listMode:filesGrid.listing;trashMode:pane.isTrash;selected:pane.selection===modelData.id
                    onSelectItem:{pane.selection=entry.id;filesGrid.currentIndex=index;pane.forceActiveFocus()}
                    onOpenItem:{pane.selection=entry.id;if(!pane.isTrash)pane.command("open")}
                    onShowActions:{pane.selection=entry.id;contextMenu.popup()}
                    onRestoreItem:{pane.selection=entry.id;pane.command("restore")}
                }
            }
            Column{
                visible:!pane.preview&&pane.rows.length===0;anchors.centerIn:filesGrid;width:Math.max(0,filesGrid.width-20);spacing:7
                Image{anchors.horizontalCenter:parent.horizontalCenter;width:40;height:40;source:desk.icon(pane.isTrash?"trash":"desktop-folder");fillMode:Image.PreserveAspectFit;mipmap:true;opacity:.75}
                Text{width:parent.width;horizontalAlignment:Text.AlignHCenter;text:pane.isTrash?"废纸篓为空":pane.query?"没有匹配的项目":"文件夹为空";color:desk.ink;font.pixelSize:15;font.weight:Font.DemiBold}
                Text{width:parent.width;horizontalAlignment:Text.AlignHCenter;wrapMode:Text.Wrap;text:pane.isTrash?"移入废纸篓的项目会显示在这里。":pane.query?"试试其他名称。":"可以在这里新建文件夹或手记。";color:desk.muted;font.pixelSize:12}
            }
            Image{
                id:previewImage;visible:pane.preview;anchors.left:parent.left;anchors.right:parent.right;anchors.top:section.bottom;anchors.bottom:parent.bottom;anchors.margins:14
                source:pane.preview?pane.library.imageUrl(pane.folderObject):"";fillMode:Image.PreserveAspectFit;mipmap:true;asynchronous:true
            }
        }
    }
    Item {
        id:rail;visible:!pane.isTrash;anchors.left:parent.left;anchors.leftMargin:pane.windowSidebarWidth;anchors.right:parent.right;anchors.bottom:parent.bottom
        height:!visible?0:pane.showExtension?Math.min(pane.height*.43,Math.max(145,pane.height*.40)):32
        Rectangle{width:parent.width;height:1;color:desk.line}
        Text{x:13;anchors.top:parent.top;anchors.topMargin:8;text:"窗口扩展";color:desk.muted;font.pixelSize:11;visible:rail.width>=260}
        Row{anchors.right:parent.right;anchors.rightMargin:9;spacing:6
            FilesButton{visible:pane.hasExtension;height:31;text:pane.showExtension?"收起":"展开";onClicked:desk.wishes.toggleExtension(pane.appId)}
            FilesButton{height:31;text:pane.hasExtension?"编辑扩展":"自定义窗口";foreground:desk.accent;onClicked:desk.customize(pane.appId)}
        }
        Loader{anchors.left:parent.left;anchors.right:parent.right;anchors.bottom:parent.bottom;anchors.top:parent.top;anchors.topMargin:32;active:pane.showExtension&&rail.visible
            onActiveChanged:{if(active)setSource("WishPane.qml",{appId:pane.appId})}
            Component.onCompleted:{if(active)setSource("WishPane.qml",{appId:pane.appId})}
        }
    }
    Menu{
        id:createMenu;objectName:"filesCreateMenu";palette.window:desk.paper;palette.text:desk.ink;palette.windowText:desk.ink
        MenuItem{text:"新建文件夹";onTriggered:pane.command("new-folder")}
        MenuItem{text:"新建手记";onTriggered:pane.command("new-note")}
        MenuItem{text:"导入文本…";onTriggered:pane.command("import")}
    }
    Menu{
        id:contextMenu;objectName:"filesContextMenu";palette.window:desk.paper;palette.text:desk.ink;palette.windowText:desk.ink
        Repeater{model:pane.isTrash?[{n:"还原所选项目",k:"restore"}]:[{n:"打开",k:"open"},{n:"重命名",k:"rename"},{n:"复制",k:"copy"},{n:"剪切",k:"cut"},{n:"移入废纸篓",k:"delete"}]
            MenuItem{text:modelData.n;enabled:pane.canCommand(modelData.k);onTriggered:pane.command(modelData.k)}
        }
    }
    Rectangle{
        id:shade;anchors.fill:parent;z:20;visible:!!pane.dialogMode;color:"#52374658"
        MouseArea{anchors.fill:parent;onClicked:pane.dialogMode=""}
        Rectangle{
            width:Math.min(325,parent.width-24);height:158;radius:14;anchors.centerIn:parent;color:desk.paper;border.color:desk.line
            MouseArea{anchors.fill:parent}
            Text{x:19;y:17;text:pane.dialogMode==="empty-trash"?"清空手记废纸篓？":pane.dialogMode==="rename"?"重命名":"新建文件夹";font.pixelSize:18;font.bold:true;color:desk.ink}
            Text{visible:pane.dialogMode==="empty-trash";x:19;y:55;text:"这些项目将被永久删除。";color:desk.muted;font.pixelSize:13}
            TextField{id:nameInput;objectName:"fileNameInput";visible:pane.dialogMode!=="empty-trash";x:19;y:47;width:parent.width-38;height:33;maximumLength:100;selectByMouse:true;color:desk.ink
                background:Rectangle{radius:7;color:desk.paper;border.color:nameInput.activeFocus?desk.accent:desk.line}
                onAccepted:pane.finishDialog();Keys.onEscapePressed:pane.dialogMode=""
            }
            Text{x:19;y:87;text:pane.errorText;color:desk.dark?"#ffb7b4":"#9c373b";font.pixelSize:12}
            Row{anchors.right:parent.right;anchors.bottom:parent.bottom;anchors.margins:14;spacing:8
                FilesButton{id:cancelButton;text:"取消";subtle:false;onClicked:pane.dialogMode=""}
                FilesButton{text:pane.dialogMode==="empty-trash"?"清空":pane.dialogMode==="new-folder"?"创建":"保存";subtle:false;foreground:desk.accent;onClicked:pane.finishDialog()}
            }
        }
    }
}
