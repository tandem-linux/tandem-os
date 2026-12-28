import QtQuick
import QtQuick.Controls

Item {
    id: editor
    readonly property bool menuOpen:moreMenu.visible
    required property WindowBar windowBar
    property var library: desk.library
    property string currentId: ""
    property bool reviewing: false
    onCurrentIdChanged:{reviewing=false;bodyField.deselect()}
    property string query: ""
    property bool showList: false
    property bool loading: false
    property string savedLabel: "已保存"
    readonly property bool compact: width < 450
    readonly property real windowSidebarWidth: compact ? 0 : sidebar.width
    readonly property var rows: {
        var rev=library ? library.revision : 0
        return library && library.ready ? library.notes(query) : []
    }
    readonly property string activeNoteId: currentId
    readonly property var sources: {
        var doc=library && library.ready ? library.get(currentId) : null
        return doc && Array.isArray(doc.sources) ? doc.sources : []
    }
    signal exportRequested(string key)

    // The assistant may capture the extent of an active selection, never its
    // contents or the note title. Moving either endpoint revokes the ticket,
    // even if the user reselects the very same words afterwards.
    property int selectionEpoch:0
    function selectionTicket(){
        if(!bodyField.activeFocus || bodyField.inputMethodComposing ||
           bodyField.selectionStart===bodyField.selectionEnd)return null
        var ticket={id:currentId,revision:library.revision,epoch:selectionEpoch,
                    start:bodyField.selectionStart,end:bodyField.selectionEnd}
        if(!selectionCurrent(ticket))return null
        // Focus moves to the assistant before panel-dependent bindings settle.
        bodyField.persistentSelection=true
        return ticket
    }
    function releaseSelection(ticket){
        bodyField.persistentSelection=false
        if(selectionCurrent(ticket))bodyField.deselect()
    }
    function selectionCurrent(ticket){
        return !!ticket && !ticket.invalid && !!currentId && !loading && !menuOpen && bodyField.visible &&
            !bodyField.inputMethodComposing && ticket.id===currentId &&
            ticket.revision===library.revision && ticket.epoch===selectionEpoch &&
            ticket.start===bodyField.selectionStart && ticket.end===bodyField.selectionEnd &&
            ticket.start<ticket.end
    }
    function readSelection(ticket){
        if(!selectionCurrent(ticket) || !library.savedPayload ||
           bridge.read(library.storageKey,"")!==library.savedPayload)return null
        var doc=library.get(ticket.id)
        if(!doc || doc.type!=="note" || library.hidden(doc) || doc.text!==bodyField.text)return null
        return doc.text.slice(ticket.start,ticket.end)
    }

    function sync() {
        if(!library || !library.ready)return
        var doc=library.get(currentId)
        if(!doc||doc.type!=="note"||library.hidden(doc)){
            var list=library.notes("")
            doc=list.length ? list[0] : null
            currentId=doc?doc.id:""
        }
        loading=true
        if(doc){
            if(bodyField.text!==(doc.text||""))bodyField.text=doc.text||""
            if(!titleField.activeFocus || titleField.noteId!==doc.id)titleField.text=doc.name
            titleField.noteId=doc.id
            desk.setTitle("notes",doc.name)
        }else{
            titleField.noteId="";titleField.text="";bodyField.text=""
            desk.setTitle("notes","手记")
        }
        loading=false
    }
    function navigate(key) {
        if(!library || !library.ready)return
        if(titleField.activeFocus)saveTitle()
        if(key){var o=library.get(key);if(o&&o.type==="note"&&!library.hidden(o))currentId=key}
        sync();showList=false;savedLabel="已保存"
        if(currentId)bridge.write("tandem.notes.last",currentId)
        if(currentId && library.newlyCreatedNote===currentId){
            library.newlyCreatedNote=""
            Qt.callLater(function(){titleField.forceActiveFocus();titleField.selectAll()})
        }
    }
    Connections {
        target: Qt.application
        function onAboutToQuit() { editor.saveTitle() }
    }
    function saveTitle() {
        if(loading||!titleField.noteId)return
        var o=library.get(titleField.noteId)
        if(!o || library.hidden(o) || o.name===titleField.text.trim())return
        if(!library.rename(o.id,titleField.text)){
            desk.toast(library.error);titleField.text=o.name
        }else{titleField.text=library.get(o.id).name;savedLabel="已保存"}
    }
    function canCommand(key) {
        if(key==="new-note"||key==="search")return true
        return !!currentId&&["rename","delete","export","select-all"].indexOf(key)!==-1
    }
    function command(key) {
        if(!canCommand(key))return false
        if(key==="new-note"){
            var uid=library.createNote("notebook");if(uid)navigate(uid);else desk.toast(library.error)
        } else if(key==="search"){showList=true;Qt.callLater(function(){searchField.forceActiveFocus();searchField.selectAll()})}
        else if(key==="rename"){showList=false;Qt.callLater(function(){titleField.forceActiveFocus();titleField.selectAll()})}
        else if(key==="delete"){if(library.remove(currentId))desk.toast("已移入废纸篓")}
        else if(key==="select-all"){showList=false;reviewing=false;bodyField.forceActiveFocus();bodyField.selectAll()}
        else if(key==="export")exportRequested(currentId)
        return true
    }
    Component.onCompleted: {
        currentId=String(bridge.read("tandem.notes.last","")||"");sync()
    }
    Connections {target: editor.library; function onRevisionChanged(){editor.sync()}}
    Row {
        parent:editor.windowBar.leading
        anchors.verticalCenter:parent.verticalCenter
        visible:editor.visible&&editor.compact
        FileButton {
            objectName:"notes-list";iconName:"side";tip:editor.showList?"返回手记":"手记列表";on:editor.showList
            onClicked:editor.showList=!editor.showList
        }
    }
    Row {
        parent:editor.windowBar.trailing
        anchors.verticalCenter:parent.verticalCenter
        visible:editor.visible
        spacing:8
        Caption {
            anchors.verticalCenter:parent.verticalCenter
            visible:!!editor.currentId&&editor.windowBar.availableWidth>=204&&(!editor.compact||!editor.showList)
            text:editor.savedLabel;px:12;color:desk.muted
        }
        FileButton{id:noteMore;objectName:"notes-more";iconName:"more";tip:"手记操作";onClicked:moreMenu.open()}
    }
    Menu {
        id:moreMenu;parent:noteMore;x:noteMore.width-width;y:noteMore.height+4
        palette.window:desk.paper;palette.text:desk.ink;palette.windowText:desk.ink
        MenuItem{text:"新建手记";onTriggered:editor.command("new-note")}
        MenuItem{text:"重命名";enabled:!!editor.currentId;onTriggered:editor.command("rename")}
        MenuItem{text:"导出文本";enabled:!!editor.currentId;onTriggered:editor.command("export")}
        MenuItem{text:"移入废纸篓";enabled:!!editor.currentId;onTriggered:editor.command("delete")}
    }
    Item {
        id: sidebar
        anchors.left:parent.left;anchors.top:parent.top;anchors.bottom:parent.bottom
        visible: !editor.compact||editor.showList
        width:editor.compact?parent.width:Math.round(Math.max(160,Math.min(208,parent.width*0.28)))
        Text {x:16;y:17;text:"我的手记";font.pixelSize:16;font.bold:true;color:desk.ink}
        FilesButton {anchors.right:parent.right;anchors.rightMargin:12;y:8;compact:true;symbol:"＋";hint:"新建手记";onClicked:editor.command("new-note")}
        TextField {
            id:searchField;x:12;y:48;width:parent.width-24;height:32;placeholderText:"搜索手记"
            color:desk.ink;placeholderTextColor:desk.muted;font.pixelSize:13;selectByMouse:true
            onTextChanged: editor.query=text
            background:Rectangle{radius:8;color:desk.dark?"#263445":"#f8fbff";border.color:searchField.activeFocus?desk.accent:desk.line}
        }
        ListView {
            id:noteList;x:9;y:89;width:parent.width-18;height:Math.max(0,parent.height-y-8);clip:true;spacing:3;model:editor.rows
            ScrollBar.vertical:ScrollBar{}
            delegate:Rectangle {
                id:noteRow
                width:noteList.width;height:58;radius:8
                color:modelData.id===editor.currentId?(desk.dark?"#3a4e69":"#dce8f5"):rowMouse.containsMouse?desk.hover:"transparent"
                Text {x:10;y:8;width:parent.width-20;text:modelData.name;textFormat:Text.PlainText;color:desk.ink;font.pixelSize:14;font.weight:Font.DemiBold;elide:Text.ElideRight}
                Text {x:10;y:32;width:parent.width-20;text:String(modelData.text||"").trim().replace(/\s+/g," ")||"空白手记";textFormat:Text.PlainText;color:desk.muted;font.pixelSize:11;elide:Text.ElideRight}
                MouseArea{id:rowMouse;anchors.fill:parent;hoverEnabled:true;onClicked:editor.navigate(modelData.id)}
            }
            Text{anchors.centerIn:parent;visible:noteList.count===0;text:"没有匹配的手记";font.pixelSize:12;color:desk.muted}
        }
    }
    Item {
        id:paper;anchors.left:sidebar.visible?sidebar.right:parent.left;anchors.right:parent.right;anchors.top:parent.top;anchors.bottom:parent.bottom
        visible:!editor.compact||!editor.showList
        Item{
            visible:!!editor.currentId;anchors.left:parent.left;anchors.right:parent.right;anchors.top:parent.top;anchors.bottom:parent.bottom
            anchors.leftMargin:Math.max(15,Math.min(36,paper.width*0.065));anchors.rightMargin:anchors.leftMargin
            Text{
                id:meta;y:20;width:Math.max(0,parent.width-(reviewToggle.visible?reviewToggle.width+6:0));color:desk.muted;font.pixelSize:11
                text:{var r=editor.library?editor.library.revision:0;var n=editor.library?editor.library.get(editor.currentId):null;return n?Qt.formatDateTime(new Date(n.modified),"M月d日")+" · "+editor.library.parentName(n.parent):""}
                elide:Text.ElideRight
            }
            TaskButton {
                id:reviewToggle;objectName:"note-review";anchors.right:parent.right;y:9;height:32
                visible:editor.sources.length>0
                text:(editor.reviewing?"返回正文":"核对原图")+"  "+checklist.completed+"/"+editor.sources.length
                foreground:desk.dark?"#accfff":"#285e9e"
                onClicked:editor.reviewing=!editor.reviewing
            }
            TextField{
                id:titleField;property string noteId:"";objectName:"noteTitle";anchors.top:meta.bottom;anchors.topMargin:5;width:parent.width;height:47
                padding:0;font.pixelSize:Math.max(22,Math.min(30,width*0.08));font.weight:Font.DemiBold;color:desk.ink
                selectByMouse:true;maximumLength:100;background:null;placeholderText:"手记标题"
                onEditingFinished:editor.saveTitle()
                onAccepted:{editor.saveTitle();if(editor.reviewing)checklist.forceActiveFocus();else bodyField.forceActiveFocus()}
            }
            SourceChecklist {
                id:checklist;noteId:editor.currentId;visible:editor.reviewing
                anchors.top:titleField.bottom;anchors.topMargin:8;anchors.bottom:sourceBar.top;anchors.bottomMargin:12;width:parent.width
            }
            ScrollView{
                visible:!editor.reviewing
                anchors.top:titleField.bottom;anchors.topMargin:8;anchors.bottom:sourceBar.top;anchors.bottomMargin:12;width:parent.width
                clip:true;contentWidth:availableWidth
                TextArea{
                    id:bodyField;objectName:"noteBody";wrapMode:TextEdit.Wrap;selectByMouse:true;textFormat:TextEdit.PlainText
                    onSelectionStartChanged:editor.selectionEpoch++
                    onSelectionEndChanged:editor.selectionEpoch++
                    padding:0;font.pixelSize:15;color:desk.ink;placeholderTextColor:desk.muted;placeholderText:"开始书写…";background:null
                    onTextChanged:{
                        if(!editor.loading && editor.currentId){
                            var o=editor.library.get(editor.currentId)
                            if(o&&o.text!==text)editor.savedLabel=editor.library.saveNote(editor.currentId,text)?"已保存":"保存失败"
                        }
                    }
                }
            }
            Item {
                id:sourceBar
                anchors.bottom:parent.bottom;width:parent.width
                visible:editor.sources.length>0;height:visible?48:0
                Rectangle {width:parent.width;height:1;color:desk.line}
                Caption {id:sourceCount;anchors.verticalCenter:parent.verticalCenter;px:12;color:desk.muted;text:"原图 "+editor.sources.length}
                ListView {
                    id:links
                    anchors.left:sourceCount.right;anchors.leftMargin:10;anchors.right:parent.right
                    y:7;height:40;clip:true;orientation:ListView.Horizontal;spacing:6
                    model:editor.sources
                    ScrollBar.horizontal:ScrollBar{}
                    delegate:Button {
                        id:link
                        objectName:"note-source-"+index
                        width:Math.min(links.width,Math.max(94,Math.min(192,sourceLabel.implicitWidth+22)))
                        height:32;padding:0;hoverEnabled:true
                        Accessible.name:"在文件中定位原图 "+modelData.name
                        background:Rectangle {
                            radius:8;color:link.hovered||link.down?desk.hover:desk.paper
                            border.color:link.visualFocus?desk.accent:desk.line
                        }
                        contentItem:Caption {
                            id:sourceLabel;leftPadding:9;rightPadding:9;px:12
                            text:(index+1)+" · "+modelData.name
                            color:desk.dark?"#accfff":"#285e9e"
                        }
                        onActiveFocusChanged:if(activeFocus)links.positionViewAtIndex(index,ListView.Contain)
                        onClicked:desk.tasks.openSource(modelData)
                    }
                }
            }
        }
        Column{
            anchors.centerIn:parent;visible:!editor.currentId;spacing:10
            Text{anchors.horizontalCenter:parent.horizontalCenter;text:"还没有手记";font.pixelSize:17;font.bold:true;color:desk.ink}
            FilesButton{anchors.horizontalCenter:parent.horizontalCenter;text:"新建手记";subtle:false;onClicked:editor.command("new-note")}
        }
    }
}
