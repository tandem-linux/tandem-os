import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Window 2.15

Glass {
    id: sheet
    objectName: "task-center"
    readonly property var task: desk.tasks
    readonly property string phase: task.phase
    readonly property bool inputStage: phase==="idle" || phase==="error"
    readonly property bool picking: phase==="select"
    readonly property bool drafting: phase==="draft"
    readonly property bool done: phase==="saved" || phase==="undone"
    readonly property bool pending: task.busy
    readonly property bool compact: width<510 || desk.height<470
    readonly property int inset: compact?15:26
    readonly property color blue: desk.dark?"#adceff":"#235b99"
    readonly property color field: desk.dark?"#ad121e2e":"#dcffffff"
    readonly property int selectedCount: picking?task.items.filter(function(row){return row.checked}).length:0
    readonly property var recent: task.recent && !desk.library.hidden(task.recent)?task.recent:null
    readonly property bool showReceipt: !!recent && (inputStage && !boundCount || phase==="saved")
    readonly property bool configured: !!fileIndex.root && !!fileIndex.grantId
    readonly property int boundCount: task.selection.length
    property int pictureIndex:-1
    readonly property var picture:picking && pictureIndex>=0?task.items[pictureIndex]:null
    readonly property bool previewing:!!picture
    property bool opened: false

    width: Math.min(696,desk.width-24)
    readonly property int preferredHeight: {
        if(inputStage)return (compact?275:334)+(showReceipt?(compact?60:81):0)+(task.error?42:0)-(boundCount?32:0)
        if(previewing)return 570
        if(picking)return Math.min(570,(compact?170:208)+Math.max(1,task.items.length)*(compact?105:118))
        if(drafting)return 554
        if(phase==="grant")return compact?320:340
        if(phase==="saved")return 384
        return 294
    }
    height: Math.min(desk.height-desk.barH-24,preferredHeight)
    anchors.horizontalCenter:parent.horizontalCenter
    y: desk.barH + Math.max(10,Math.round((desk.height-desk.barH-height)*.38))
    radius: compact?18:25
    texture: desk.overlayMap.scene?desk.overlayMap:desk.wallMap
    tint: desk.dark?"#f11a2534":"#f1f4f8fe"
    shade: 1.4
    blur: 30
    enabled: visible

    function initialFocus() {
        if(!visible)return
        if(inputStage){
            if(!request.text && task.prompt)request.text=task.prompt
            if(boundCount)submit.forceActiveFocus()
            else if(task.available && configured){
                request.forceActiveFocus()
                if(phase==="idle")request.selectAll()
            }
            else settings.forceActiveFocus()
        }else if(phase==="grant")approve.forceActiveFocus()
        else if(picking){results.currentIndex=0;results.forceActiveFocus()}
        else if(drafting){if(!title.text)title.text=task.title;title.forceActiveFocus()}
        else if(phase==="saved")openNote.forceActiveFocus()
        else closeButton.forceActiveFocus()
    }
    function run(){
        if(visible && inputStage && task.available && configured && request.text.trim()){
            title.clear()
            task.submit(request.text.trim())
        }
    }
    function restart(){
        if(boundCount){
            desk.dismiss()
            return
        }
        var text=done?"":(task.prompt || request.text)
        task.cancel()
        request.text=text
        Qt.callLater(initialFocus)
    }
    function configure(){
        var f=desk.showApp("files")
        if(!f || !f.content)return
        if(f.content.overlay){desk.toast("请先完成文件窗口中的操作");return}
        f.content.command("local")
        f.content.command("index")
    }
    function suggest(text){
        request.text=text
        request.forceActiveFocus()
        request.selectAll()
    }
    function activate(index){
        if(!picking || index<0 || index>=task.items.length)return
        if(task.searchOnly)task.openSource(task.items[index])
        else task.toggle(index)
    }
    function showPicture(i){
        if(!picking || i<0 || i>=task.items.length)return
        if(!taskSession.valid(task.items[i])){
            task.fail("原图或目录已变化，请重新查找")
            return
        }
        pictureIndex=i
        previewBox.forceActiveFocus()
    }
    function closePicture(){
        var row=pictureIndex
        pictureIndex=-1
        results.currentIndex=row
        results.positionViewAtIndex(row,ListView.Contain)
        results.forceActiveFocus()
    }
    onPickingChanged:if(!picking)pictureIndex=-1
    onVisibleChanged:{
        if(visible){opened=true;Qt.callLater(initialFocus)}
        else if(opened){
            opened=false
            task.cancel()
            request.clear()
            title.clear()
        }
    }
    onPhaseChanged:if(visible)Qt.callLater(initialFocus)
    // Keep tab traversal in the open panel, including on narrow displays.
    Keys.onPressed:{
        if(event.key!==Qt.Key_Tab && event.key!==Qt.Key_Backtab)return
        var forward=event.key===Qt.Key_Tab && !(event.modifiers & Qt.ShiftModifier)
        var next=Window.activeFocusItem.nextItemInFocusChain(forward),p=next
        while(p && p!==sheet)p=p.parent
        if(!p){
            next=closeButton
            if(!forward){
                var buttons=actions.children
                for(var i=buttons.length-1;i>=0;--i){
                    if(buttons[i].visible && buttons[i].enabled){next=buttons[i];break}
                }
                if(next===closeButton)next=actions.nextItemInFocusChain(false)
            }
        }
        if(next && next.enabled && next.visible)next.forceActiveFocus(Qt.TabFocusReason)
        event.accepted=true
    }
    MouseArea {anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true}

    Item {
        id:header
        x:sheet.inset;y:sheet.compact?9:17;width:parent.width-2*x;height:36
        Mark {id:mark;anchors.verticalCenter:parent.verticalCenter;name:"brand";size:24}
        Caption {id:heading;x:34;height:parent.height;text:"任务中心";px:17;strong:true}
        Caption {
            anchors.left:heading.right;anchors.leftMargin:13;anchors.right:closeButton.left
            height:parent.height;px:12;color:desk.muted
            text:sheet.previewing?"查看原图 · "+(sheet.pictureIndex+1)+" / "+sheet.task.items.length:
                 sheet.inputStage?"本机检索":sheet.done?"已完成":sheet.phase==="grant"?"确认范围":
                 sheet.drafting?"确认手记":sheet.picking?"复核原图":"处理中"
        }
        TaskButton {
            id:closeButton;objectName:"task-close";anchors.right:parent.right
            symbol:"close";text:"关闭任务中心";subtle:true
            onClicked:desk.dismiss()
        }
    }
    Row {
        id:steps
        x:sheet.inset;y:header.y+header.height+(sheet.compact?5:11)
        width:parent.width-2*x;height:3;spacing:5
        property int count:sheet.task.searchOnly&&!sheet.inputStage?2:3
        property int position:sheet.done?3:sheet.drafting||sheet.phase==="saving"?2:sheet.picking?1:0
        Repeater {
            model:steps.count
            Rectangle {
                width:(steps.width-(steps.count-1)*steps.spacing)/steps.count
                height:3;radius:2;color:index<=steps.position?desk.accent:desk.line
            }
        }
    }

    Item {
        id:content
        anchors.left:header.left;anchors.right:header.right
        anchors.top:steps.bottom;anchors.topMargin:sheet.compact?10:18
        anchors.bottom:feedback.visible?feedback.top:receipt.visible?receipt.top:bottom.top
        anchors.bottomMargin:sheet.compact?8:13

        Flickable {
            id:setup
            anchors.fill:parent;visible:sheet.inputStage;enabled:visible
            clip:true;contentWidth:width;contentHeight:form.height;boundsBehavior:Flickable.StopAtBounds
            ScrollBar.vertical:ScrollBar{}
            Column {
                id:form;width:parent.width;spacing:sheet.compact?9:14
                Caption {
                    width:parent.width;visible:setup.height>114;px:sheet.compact?19:23;strong:true
                    text:sheet.boundCount?"来自「文件」的 "+sheet.boundCount+" 张图片":"想找哪些图片？"
                }
                TextField {
                    id:request;objectName:"task-prompt";width:parent.width;height:sheet.compact?42:50
                    readOnly:!!sheet.boundCount
                    leftPadding:12;rightPadding:12;verticalAlignment:Text.AlignVCenter
                    font.pixelSize:15;color:desk.ink;selectByMouse:true;maximumLength:200
                    placeholderText:"描述截图内容，或说明想整理成什么手记"
                    placeholderTextColor:desk.muted;Accessible.name:"要完成的任务"
                    background:Rectangle {radius:13;color:sheet.field;border.color:request.activeFocus?desk.accent:desk.line}
                    onAccepted:sheet.run()
                }
                Row {
                    spacing:6;width:parent.width;visible:!sheet.boundCount
                    TaskButton {
                        objectName:"task-example-note"
                        text:"整理差旅报销手记";foreground:sheet.blue
                        onClicked:sheet.suggest("找出差旅报销相关的截图，按日期整理成手记")
                    }
                    TaskButton {
                        objectName:"task-example-search"
                        text:"查找上周图片";foreground:sheet.blue
                        onClicked:sheet.suggest("查找上周的图片")
                    }
                }
                Caption {
                    width:parent.width;px:13;color:desk.muted;wrapMode:Text.Wrap;elide:Text.ElideNone
                    text:sheet.boundCount?"仅读取选中的图片。关闭任务后，可回到文件窗口重新选择。":
                         !sheet.configured?"先在「搜索与索引」中选择一个文件夹。要查找截图里的文字，请启用「图片文字」。":
                        "输入关键词查找图片。加上「整理成手记」，就能勾选图片并预览草稿。"
                }
            }
        }

        Flickable {
            anchors.fill:parent;visible:sheet.phase==="grant";enabled:visible
            clip:true;contentWidth:width;contentHeight:permission.height;boundsBehavior:Flickable.StopAtBounds
            ScrollBar.vertical:ScrollBar{}
            Column {
                id:permission;width:parent.width;spacing:sheet.compact?8:14
                Caption {
                    width:parent.width;strong:true;px:sheet.compact?16:20;wrapMode:Text.Wrap;elide:Text.ElideNone
                    text:sheet.boundCount?"仅读取选中的 "+sheet.boundCount+" 张图片":"查找「"+sheet.task.query+"」"
                }
                Rectangle {
                    width:parent.width;height:Math.max(sheet.compact?34:47,folder.implicitHeight+12);radius:12;color:sheet.field;border.color:desk.line
                    Mark {name:"fm-folder";size:19;x:13;anchors.verticalCenter:parent.verticalCenter}
                    Caption {id:folder;x:43;width:parent.width-55;height:parent.height;text:sheet.task.rootName;wrapMode:Text.WrapAnywhere;elide:Text.ElideNone}
                }
                Caption {
                    width:parent.width;color:desk.muted;px:sheet.compact?13:14;lineHeight:1.12;wrapMode:Text.Wrap;elide:Text.ElideNone
                    text:(sheet.boundCount?"不会搜索选区以外的图片。":"仅读取索引和匹配图片，最多 150 条。")+"\n"+
                        (sheet.task.searchOnly?"仅在本机查看搜索结果。":"保存手记会记录原图本机路径，不复制图片。")
                }
            }
        }

        Item {
            anchors.fill:parent;visible:sheet.picking && !sheet.previewing;enabled:visible
            Caption {
                id:resultHeading;anchors.left:parent.left;anchors.right:selectAll.visible?selectAll.left:parent.right
                height:30;strong:true;px:sheet.compact?15:17
                text:results.count+" 张图片 · "+(sheet.task.skipped?
                    "已跳过 "+sheet.task.skipped+" 张空文件或超过 32 MiB 的图片":
                    sheet.compact?"点缩略图预览":"按修改日期分组，点击缩略图预览")
            }
            TaskButton {
                id:selectAll;objectName:"task-select-all";visible:!sheet.task.searchOnly && results.count>0
                anchors.right:parent.right;height:30;subtle:true;foreground:sheet.blue
                text:sheet.selectedCount===results.count?"取消全选":"全选"
                onClicked:sheet.task.setAll(sheet.selectedCount!==results.count)
            }
            ListView {
                id:results;objectName:"task-results"
                anchors.top:resultHeading.bottom;anchors.topMargin:8;anchors.bottom:parent.bottom
                width:parent.width;clip:true;spacing:7;boundsBehavior:Flickable.StopAtBounds
                model:sheet.picking?sheet.task.items.length:0
                ScrollBar.vertical:ScrollBar{}
                keyNavigationEnabled:true;activeFocusOnTab:true
                Keys.onSpacePressed:if(!event.isAutoRepeat)sheet.activate(currentIndex)
                Keys.onReturnPressed:if(!event.isAutoRepeat)sheet.showPicture(currentIndex)
                Keys.onEnterPressed:if(!event.isAutoRepeat)sheet.showPicture(currentIndex)
                delegate:Item {
                    id:line
                    width:results.width-8;height:stamp.height+row.height
                    Caption {
                        id:stamp;px:12;strong:true;color:sheet.blue
                        text:row.item.date||"";height:visible?25:0
                        visible:index===0||!sheet.task.items[index-1]||sheet.task.items[index-1].date!==text
                    }
                    Rectangle {
                        id:row;y:stamp.height
                        width:parent.width;height:sheet.compact?74:85;radius:13
                        objectName:"task-item-"+index
                        readonly property var item:sheet.task.items[index] || {}
                        readonly property bool selected:!sheet.task.searchOnly && !!sheet.task.items[index] && !!sheet.task.items[index].checked
                        color:selected?(desk.dark?"#314864":"#e2efff"):hit.containsMouse?desk.hover:sheet.field
                        border.color:results.activeFocus&&line.ListView.isCurrentItem?desk.accent:desk.line
                        border.width:results.activeFocus&&line.ListView.isCurrentItem?2:1
                        Accessible.role:sheet.task.searchOnly?Accessible.Button:Accessible.CheckBox
                        Accessible.name:row.item.name||""
                        Accessible.checked:selected
                        Accessible.onPressAction:sheet.activate(index)
                        Rectangle {
                            id:photo;x:11;anchors.verticalCenter:parent.verticalCenter;z:1
                            width:sheet.compact?62:94;height:parent.height-20;radius:7;color:desk.hover
                            Mark {anchors.centerIn:parent;name:"fm-photo";visible:thumbnail.status!==Image.Ready}
                            Image {
                                id:thumbnail;anchors.fill:parent;asynchronous:true;cache:false
                                fillMode:Image.PreserveAspectFit;sourceSize:Qt.size(220,140)
                                source:row.item.preview||""
                            }
                            Rectangle {
                                anchors.fill:parent;visible:zoom.containsMouse;radius:7;color:"#7220314b"
                                Mark {anchors.centerIn:parent;name:"fm-eye";size:19;white:true}
                            }
                            MouseArea {
                                id:zoom;objectName:"task-thumbnail-"+index
                                anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
                                Accessible.role:Accessible.Button;Accessible.name:"预览 "+(row.item.name||"")
                                Accessible.onPressAction:sheet.showPicture(index)
                                onClicked:sheet.showPicture(index)
                            }
                        }
                        Column {
                            anchors.left:photo.right;anchors.leftMargin:12;anchors.right:choice.left;anchors.rightMargin:8
                            anchors.verticalCenter:parent.verticalCenter;spacing:2
                            Caption {width:parent.width;strong:true;text:row.item.name||"";elide:Text.ElideMiddle}
                            Caption {
                                width:parent.width;color:desk.muted;px:12;elide:Text.ElideMiddle
                                text:row.item.path?row.item.path.slice(0,row.item.path.lastIndexOf("/")):""
                            }
                            Caption {width:parent.width;color:desk.muted;px:12;text:String(row.item.excerpt||"").replace(/\s+/g," ");visible:!!text}
                        }
                        Rectangle {
                            id:choice;anchors.right:parent.right;anchors.rightMargin:14;anchors.verticalCenter:parent.verticalCenter
                            width:22;height:22;radius:7
                            color:row.selected?"#326cb5":"transparent"
                            border.color:row.selected||sheet.task.searchOnly?"transparent":desk.muted
                            Mark {anchors.centerIn:parent;size:16;visible:row.selected||sheet.task.searchOnly;name:row.selected?"check":"fm-next";white:row.selected}
                        }
                        MouseArea {
                            id:hit;anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
                            onClicked:{results.forceActiveFocus();results.currentIndex=index;sheet.activate(index)}
                        }
                    }
                }
            }
            Caption {
                anchors.centerIn:parent;width:parent.width;visible:!results.count;horizontalAlignment:Text.AlignHCenter
                color:desk.muted;wrapMode:Text.Wrap;text:"没有找到匹配的图片，请换个关键词，或检查索引设置。"
            }
        }

        Item {
            id:previewBox;anchors.fill:parent;visible:sheet.previewing;enabled:visible
            Keys.onLeftPressed:sheet.showPicture(sheet.pictureIndex-1)
            Keys.onRightPressed:sheet.showPicture(sheet.pictureIndex+1)
            Keys.onSpacePressed:if(!event.isAutoRepeat)sheet.activate(sheet.pictureIndex)
            Rectangle {
                anchors.top:parent.top;anchors.bottom:pictureName.top;anchors.bottomMargin:8
                width:parent.width;radius:11;color:desk.dark?"#141a24":"#d9e3ef"
                Image {
                    id:largePicture;objectName:"task-picture";anchors.fill:parent
                    source:sheet.picture?sheet.picture.preview:"";sourceSize:Qt.size(640,480)
                    asynchronous:true;cache:false;fillMode:Image.PreserveAspectFit
                }
                Caption {
                    anchors.centerIn:parent
                    visible:largePicture.status!==Image.Ready || largePicture.implicitWidth<=1
                    text:largePicture.status===Image.Loading?"加载中…":"原图暂时无法预览"
                }
            }
            Caption {
                id:pictureName;anchors.bottom:picturePath.top;width:parent.width
                text:sheet.picture?sheet.picture.date+"   "+sheet.picture.name:"";strong:true;elide:Text.ElideMiddle
            }
            Caption {
                id:picturePath;anchors.bottom:parent.bottom;width:parent.width;px:12;color:desk.muted
                text:sheet.picture?sheet.picture.path:"";elide:Text.ElideMiddle
            }
        }

        Column {
            visible:sheet.drafting;enabled:visible;anchors.fill:parent;spacing:10
            Caption {width:parent.width;px:13;color:desk.muted;text:"可编辑标题 · 保存原图的本机路径，不复制图片"}
            TextField {
                id:title;objectName:"task-title";width:parent.width;height:sheet.compact?38:45
                leftPadding:11;rightPadding:11;verticalAlignment:Text.AlignVCenter
                font.pixelSize:17;font.weight:Font.DemiBold;maximumLength:100
                selectByMouse:true;color:desk.ink;placeholderText:"手记标题";placeholderTextColor:desk.muted
                Accessible.name:"手记标题"
                background:Rectangle {radius:10;color:sheet.field;border.color:title.activeFocus?desk.accent:desk.line}
                onAccepted:save.forceActiveFocus()
            }
            ScrollView {
                id:draftView
                width:parent.width;height:Math.max(1,parent.height-y)
                clip:true;contentWidth:availableWidth
                TextArea {
                    objectName:"task-body";text:sheet.task.body;readOnly:true
                    wrapMode:TextEdit.Wrap;textFormat:TextEdit.PlainText;padding:12
                    color:desk.ink;font.pixelSize:15;selectByMouse:true
                    background:Rectangle {radius:10;color:sheet.field;border.color:desk.line}
                }
            }
        }

        Column {
            anchors.centerIn:parent;width:parent.width;spacing:sheet.compact?6:12
            visible:sheet.pending||sheet.done
            Image {
                visible:sheet.done && sheet.height>330
                anchors.horizontalCenter:parent.horizontalCenter
                width:48;height:48;source:desk.icon(sheet.phase==="undone"?"trash":"notes")
            }
            Caption {
                width:parent.width;strong:true;px:sheet.compact?17:21;horizontalAlignment:Text.AlignHCenter
                text:sheet.phase==="searching"?"正在搜索本机索引…":sheet.phase==="saving"?"正在核对原图并保存…":
                     sheet.phase==="undoing"?"正在撤销创建…":sheet.phase==="undone"?"已移入废纸篓":"已保存到「我的手记」"
            }
            Caption {
                width:parent.width;color:desk.muted;px:13;horizontalAlignment:Text.AlignHCenter
                text:sheet.phase==="searching"?sheet.task.query:sheet.phase==="undone"?"原图未改动。你可以在手记废纸篓中还原。":
                     sheet.phase==="saved"?"在手记底部点按原图名称，即可在文件中定位。":"原图保留在原位置。"
            }
            ProgressBar {
                anchors.horizontalCenter:parent.horizontalCenter
                width:Math.min(parent.width,240);visible:sheet.pending
                indeterminate:visible&&!reduceMotion;value:1
            }
        }
    }

    Caption {
        id:feedback;anchors.left:header.left;anchors.right:header.right
        anchors.bottom:receipt.visible?receipt.top:bottom.top;anchors.bottomMargin:9
        visible:!!text;px:13;color:desk.dark?"#ffc08f":"#a14617"
        text:sheet.task.error;wrapMode:Text.Wrap;maximumLineCount:2
    }
    Rectangle {
        id:receipt;visible:sheet.showReceipt;radius:13;color:sheet.field;border.color:desk.line
        anchors.left:header.left;anchors.right:header.right
        anchors.bottom:bottom.top;anchors.bottomMargin:sheet.compact?8:14
        height:sheet.compact?52:67
        Column {
            x:12;width:Math.max(1,receiptActions.x-x-7);anchors.verticalCenter:parent.verticalCenter;spacing:2
            Caption {text:sheet.recent?sheet.recent.name:"";strong:true;width:parent.width}
            Caption {text:sheet.task.canUndo?"最近保存 · 可撤销创建":"已修改 · 保留手记";px:12;color:desk.muted;width:parent.width}
        }
        Row {
            id:receiptActions;anchors.right:parent.right;anchors.rightMargin:8;anchors.verticalCenter:parent.verticalCenter
            spacing:4
            TaskButton {
                objectName:"task-undo";visible:sheet.task.canUndo
                text:sheet.compact?"撤销":"撤销创建";subtle:true;foreground:sheet.blue
                onClicked:sheet.task.undo()
            }
            TaskButton {
                id:openNote;objectName:"task-open-note";text:sheet.compact?"查看":"查看手记";primary:sheet.phase==="saved"
                onClicked:if(sheet.recent)desk.showApp("notes",sheet.recent.id)
            }
        }
    }
    Item {
        id:bottom;anchors.left:header.left;anchors.right:header.right;visible:!sheet.previewing
        anchors.bottom:parent.bottom;anchors.bottomMargin:sheet.compact?12:20;height:36
        TaskButton {
            id:settings;objectName:"task-configure";visible:sheet.inputStage
            text:sheet.boundCount?"重新选图":"搜索与索引…";subtle:sheet.configured;primary:!sheet.configured
            onClicked:if(sheet.boundCount)desk.dismiss();else sheet.configure()
        }
        TaskButton {
            objectName:"task-cancel";text:"取消";visible:sheet.phase==="grant"||sheet.pending
            onClicked:desk.dismiss()
        }
        TaskButton {
            objectName:"task-restart";text:sheet.boundCount?"重新选图":sheet.done?"新建任务":"重新查找"
            visible:sheet.picking || (sheet.done && !sheet.boundCount)
            onClicked:sheet.restart()
        }
        TaskButton {
            objectName:"task-back";text:"返回选图";visible:sheet.drafting
            onClicked:sheet.task.back()
        }
        Caption {
            anchors.horizontalCenter:parent.horizontalCenter;height:parent.height
            visible:sheet.picking && !sheet.task.searchOnly && parent.width>342
            color:desk.muted;px:13;text:"已选 "+sheet.selectedCount+" 张"
        }
        Row {
            id:actions;anchors.right:parent.right;spacing:8
            TaskButton {
                id:submit;objectName:"task-submit";text:sheet.boundCount?"核对选区":"开始查找";visible:sheet.inputStage
                enabled:sheet.configured && sheet.task.available && !!request.text.trim()
                primary:true;onClicked:sheet.run()
            }
            TaskButton {
                id:approve;objectName:"task-authorize";text:sheet.boundCount?"允许本次读取":"允许本次查找";visible:sheet.phase==="grant"
                primary:true;onClicked:sheet.task.authorize()
            }
            TaskButton {
                objectName:"task-preview";text:bottom.width>342?"预览手记":"预览手记 ("+sheet.selectedCount+")";visible:sheet.picking&&!sheet.task.searchOnly
                enabled:sheet.selectedCount>0;primary:true;onClicked:sheet.task.preview()
            }
            TaskButton {
                id:save;objectName:"task-save";text:"确认保存手记";visible:sheet.drafting
                enabled:!!title.text.trim();primary:true;onClicked:sheet.task.save(title.text.trim())
            }
            TaskButton {
                objectName:"task-finish";text:"完成";visible:sheet.done||sheet.picking&&sheet.task.searchOnly
                onClicked:desk.dismiss()
            }
        }
    }
    Row {
        visible:sheet.previewing;anchors.left:bottom.left;anchors.bottom:bottom.bottom;spacing:6
        TaskButton {objectName:"task-list";text:"返回列表";onClicked:sheet.closePicture()}
        TaskButton {
            objectName:"task-prev";symbol:"left";text:"上一张";enabled:sheet.pictureIndex>0
            onClicked:sheet.showPicture(sheet.pictureIndex-1)
        }
        TaskButton {
            objectName:"task-next";symbol:"right";text:"下一张";enabled:sheet.pictureIndex+1<sheet.task.items.length
            onClicked:sheet.showPicture(sheet.pictureIndex+1)
        }
    }
    TaskButton {
        visible:sheet.previewing;anchors.right:bottom.right;anchors.bottom:bottom.bottom
        objectName:"task-check-picture";primary:true
        text:sheet.task.searchOnly?"定位原图":sheet.picture&&sheet.picture.checked?"取消选取":"选取此图"
        onClicked:sheet.activate(sheet.pictureIndex)
    }
}
