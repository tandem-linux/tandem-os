import QtQuick
import QtQuick.Controls
import QtQuick.Window
import "TaskReceipts.js" as Receipts

Glass {
    id: sheet
    objectName: "task-center"
    readonly property var task: desk.tasks
    readonly property string phase: task.phase
    readonly property bool planning: task.planningAllowed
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
    readonly property int suggestions: picking?task.items.filter(function(row){return !!row.hint}).length:0
    readonly property var recent: task.recent
    readonly property bool hasNote: !!recent && !!recent.id
    readonly property bool hasList: !!recent && !!recent.listId
    readonly property bool paired: hasNote && hasList
    readonly property bool partial: !!recent && !!recent.pendingList && !recent.modified
    readonly property bool handoff: hasList && recent.inboxRequested===true && phase==="saved"
    readonly property var plannedApp: handoff?recent.checklistTarget:task.checklistTarget
    readonly property string appName: plannedApp?plannedApp.name:"本机待办"
    readonly property bool shortError: phase==="error" && desk.height<370
    readonly property bool deliveryOpen: !!desk.deliveries && desk.deliveries.open
    readonly property var delivered: deliveryOpen ? desk.deliveries.targets(desk.deliveries.link) :
        hasList && desk.deliveries ? desk.deliveries.targets(recent) : []
    readonly property bool browsing: historyOpen || deliveryOpen
    readonly property bool showReceipt: !browsing && !!recent && (phase==="saved" ||
        inputStage && !boundCount && !task.retryTarget && (!shortError || partial))
    readonly property string output: task.output
    readonly property string outputName: output==="both"?"手记和清单":output==="list"?"清单":"手记"
    readonly property bool choosing: (drafting || picking && desk.height>=370) && !task.searchOnly && !task.resuming && !previewing
    property string undoOutput:"note"
    property bool historyOpen:false
    readonly property var historyRows:historyOpen?Receipts.matching(task.allReceipts,historySearch.text):[]
    onHistoryOpenChanged:if(!historyOpen)historySearch.clear()
    readonly property bool configured: task.manualSelection ? !!desk.taskOrigin && desk.taskSelectionValid :
        fileIndex.online && !!fileIndex.root && !!fileIndex.grantId
    readonly property int boundCount: task.selection.length
    property int pictureIndex:-1
    readonly property var picture:picking && pictureIndex>=0?task.items[pictureIndex]:null
    readonly property bool previewing:!!picture
    property bool opened: false

    width: Math.min(696,desk.width-24)
    readonly property int preferredHeight: {
        if(deliveryOpen)return Math.min(565,176+delivered.length*90)
        if(historyOpen)return Math.min(565,181+task.allReceipts.length*68)
        if(inputStage)return (!planning?245:compact?308:334)+(showReceipt?receipt.height+14:0)+(task.error?42:0)-(boundCount?50:0)
        if(previewing)return 570
        if(picking){
            // Keep the action row stable when models add extra suggestions.
            var rows=task.items.length
            if(suggestions && !task.searchOnly)rows=Math.min(rows,Math.max(2,rows-suggestions))
            return Math.min(598,(compact?170:208)+(choosing?50:0)+Math.max(1,rows)*(compact?105:118))
        }
        if(drafting)return 586
        if(phase==="grant")return compact?320:340
        if(phase==="saved")return receipt.stacked?414:384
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
        if(deliveryOpen){deliveryList.forceActiveFocus();return}
        if(historyOpen){historySearch.forceActiveFocus();return}
        if(inputStage && !planning){
            if(showReceipt)(hasNote?openNote:openList).forceActiveFocus()
            else planningSettings.forceActiveFocus()
            return
        }
        if(shortError && partial && showReceipt){resumeList.forceActiveFocus();return}
        if(inputStage){
            setup.contentY=0
            if((!request.text || task.retryTarget) && task.prompt)request.text=task.prompt
            if(boundCount)submit.forceActiveFocus()
            else if(task.available && configured){
                request.forceActiveFocus()
                if(phase==="idle")request.selectAll()
            }
            else settings.forceActiveFocus()
        }else if(phase==="grant")approve.forceActiveFocus()
        else if(picking){results.currentIndex=0;results.forceActiveFocus()}
        else if(drafting){if(task.resuming || !title.text)title.text=task.title;title.forceActiveFocus()}
        else if(phase==="saved" && showReceipt)(resumeList.visible?resumeList:reviewInbox.visible&&reviewInbox.enabled?reviewInbox:hasNote?openNote:openList).forceActiveFocus()
        else closeButton.forceActiveFocus()
    }
    function receiptState(item){
        if(!item)return ""
        if(item.pendingList && !item.modified)return planning?"手记已保存 · 清单待确认":"补建清单需开启新图片任务"
        var kind=item.id&&item.listId?"手记和清单":item.listId?"清单":"手记"
        if(item.inboxRequested && item.listId)return kind+" · 可核对"+(item.checklistTarget?item.checklistTarget.name:"本机待办")
        return item.modified?"已修改 · 保留"+kind:kind+" · 可撤销创建"
    }
    function hideDeliveries(){
        desk.deliveries.close()
        if(deliveryButton.visible)deliveryButton.forceActiveFocus()
        else initialFocus()
    }
    function showHistory(){
        historyOpen=true
        var selected=recent?historyRows.findIndex(function(r){return r.taskId===sheet.recent.taskId}):0
        historyList.currentIndex=Math.max(0,selected)
        historyList.positionViewAtIndex(historyList.currentIndex,ListView.Contain)
        historySearch.forceActiveFocus()
    }
    function pickReceipt(index){
        var item=historyRows[index]
        if(!historyOpen || !item)return
        if(phase==="error")task.cancel()
        if(item.inboxRequested)task.resumeReceipt(item.taskId)
        else task.selectReceipt(item.taskId)
        historyOpen=false
        Qt.callLater(initialFocus)
    }
    function run(){
        if(visible && planning && inputStage && task.available && configured && request.text.trim()){
            title.clear()
            if(request.text.length>200){task.fail("请将请求缩短到 200 字以内");return}
            task.submit(request.text.trim())
        }
    }
    function restart(){
        if(boundCount){
            desk.dismiss()
            return
        }
        var text=done?"":(task.prompt || request.text)
        task.restartSearch()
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
        task.editSearch()
        request.text=text
        setup.contentY=0
        request.forceActiveFocus()
        request.selectAll()
    }
    function choose(key){
        var untouched=drafting && title.text===task.title
        task.chooseOutput(key)
        if(untouched)title.text=task.title
        if(drafting)draftView.contentItem.contentY=0
    }
    function activate(index){
        if(!picking || index<0 || index>=task.items.length)return
        if(task.searchOnly)task.openSource(task.items[index])
        else task.toggle(index)
    }
    function showPicture(i){
        if(!picking || i<0 || i>=task.items.length)return
        if(!task.current() || !task.validSource(task.items[i])){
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
            if(deliveryOpen)desk.deliveries.close()
            historyOpen=false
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
            next=deliveryButton.visible?deliveryButton:historyButton.visible?historyButton:closeButton
            if(!forward){
                next=deliveryOpen?deliveryList:historyOpen?historyList:actions.nextItemInFocusChain(false)
                if(!browsing){
                    var buttons=actions.children
                    for(var i=buttons.length-1;i>=0;--i){
                        if(buttons[i].visible && buttons[i].enabled){next=buttons[i];break}
                    }
                }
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
            anchors.left:heading.right;anchors.leftMargin:13;anchors.right:deliveryButton.visible?deliveryButton.left:historyButton.visible?historyButton.left:closeButton.left
            visible:width>45
            height:parent.height;px:12;color:desk.muted
            text:sheet.deliveryOpen?"交付记录":sheet.historyOpen?"保存记录":sheet.previewing?"查看原图 · "+(sheet.pictureIndex+1)+" / "+sheet.task.items.length:
                 sheet.inputStage?(!sheet.planning?"保存记录":sheet.boundCount?"整理选图":"本机检索"):sheet.handoff?sheet.appName+" · 需单独核对":
                 sheet.phase==="saved" && sheet.partial?"仅手记已保存":sheet.done?"已完成":sheet.phase==="grant"?"确认范围":
                 sheet.drafting?"确认"+sheet.outputName:sheet.picking?"复核原图":"处理中"
        }
        TaskButton {
            id:deliveryButton;objectName:"task-deliveries"
            anchors.right:historyButton.visible?historyButton.left:closeButton.left;anchors.rightMargin:4
            visible:sheet.deliveryOpen || (sheet.showReceipt && desk.inboxEnabled && sheet.delivered.length>0)
            text:sheet.deliveryOpen?"返回":sheet.compact?"交付":"交付记录 · "+sheet.delivered.length
            subtle:true;foreground:sheet.blue
            onClicked:{
                if(sheet.deliveryOpen)return sheet.hideDeliveries()
                desk.deliveries.show(sheet.recent)
                if(sheet.deliveryOpen){
                    deliveryList.currentIndex=0
                    deliveryList.positionViewAtBeginning()
                    deliveryList.forceActiveFocus()
                }
            }
        }
        TaskButton {
            id:historyButton;objectName:"task-history";anchors.right:closeButton.left;anchors.rightMargin:4
            visible:!sheet.deliveryOpen && !sheet.boundCount && (sheet.inputStage || sheet.phase==="saved") && sheet.task.history.length>1
            text:sheet.historyOpen?"返回":sheet.compact?"历史":"历史记录";subtle:true;foreground:sheet.blue
            onClicked:if(sheet.historyOpen){sheet.historyOpen=false;sheet.initialFocus()}else sheet.showHistory()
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
        property int count:sheet.browsing?1:sheet.task.inboxStep||sheet.handoff?4:sheet.task.searchOnly&&!sheet.inputStage&&!sheet.done?2:3
        property int position:sheet.phase==="saved" && sheet.partial?1:sheet.done?3:sheet.drafting||sheet.phase==="saving"?2:sheet.picking?1:0
        Repeater {
            model:steps.count
            Rectangle {
                width:(steps.width-(steps.count-1)*steps.spacing)/steps.count
                height:3;radius:2;color:index<=steps.position && !(index===3 && sheet.handoff)?desk.accent:desk.line
            }
        }
    }

    Column {
        id:deliveryTitle
        anchors.left:header.left;anchors.right:header.right
        anchors.top:steps.bottom;anchors.topMargin:15;spacing:6
        visible:sheet.deliveryOpen
        Caption {text:sheet.deliveryOpen && desk.deliveries.owner ? desk.deliveries.owner.title : ""
                 strong:true;px:17;width:parent.width}
        Caption {text:"逐个核对已交付的副本。这里只查状态，不会打开或改动内容。"
                 width:parent.width;px:13;wrapMode:Text.Wrap;elide:Text.ElideNone;color:desk.muted}
    }
    ListView {
        id:deliveryList;objectName:"task-delivery-list"
        visible:sheet.deliveryOpen;enabled:visible
        anchors.left:header.left;anchors.right:header.right
        anchors.top:deliveryTitle.bottom;anchors.topMargin:12
        anchors.bottom:parent.bottom;anchors.bottomMargin:sheet.inset
        clip:true;spacing:8;boundsBehavior:Flickable.StopAtBounds
        model:visible?sheet.delivered:[]
        ScrollBar.vertical:ScrollBar{}
        activeFocusOnTab:true;keyNavigationEnabled:true
        // A held Enter may have just submitted the assistant question.
        Keys.onReturnPressed:if(!event.isAutoRepeat && currentItem)desk.deliveries.lookup(currentItem.app)
        Keys.onEnterPressed:if(!event.isAutoRepeat && currentItem)desk.deliveries.lookup(currentItem.app)
        delegate:Rectangle {
            id:deliveryRow
            readonly property var app:modelData
            width:deliveryList.width-6;height:Math.max(82,deliveryInfo.implicitHeight+18);radius:12;color:sheet.field
            border.color:ListView.isCurrentItem && deliveryList.activeFocus?desk.accent:desk.line
            Column {
                id:deliveryInfo;x:14;anchors.verticalCenter:parent.verticalCenter;spacing:3
                width:Math.max(1,checkStatus.x-x-8)
                Caption {width:parent.width;strong:true;text:deliveryRow.app.name
                         wrapMode:Text.WrapAnywhere;elide:Text.ElideNone}
                Caption {width:parent.width;px:12;text:deliveryRow.app.id;color:desk.muted
                         wrapMode:Text.WrapAnywhere;elide:Text.ElideNone}
                Caption {width:parent.width;px:13;objectName:"delivery-status-"+deliveryRow.app.id
                         text:desk.deliveries.label(deliveryRow.app);color:sheet.blue}
            }
            TaskButton {
                id:checkStatus;objectName:"delivery-check-"+deliveryRow.app.id
                anchors.right:parent.right;anchors.rightMargin:12;anchors.verticalCenter:parent.verticalCenter
                text:sheet.compact?"核对":"核对状态";foreground:sheet.blue
                Accessible.name:"核对 "+deliveryRow.app.name+" "+deliveryRow.app.id+" 的副本状态"
                enabled:!desk.deliveries.pending
                onClicked:{
                    deliveryList.currentIndex=index
                    deliveryList.forceActiveFocus()
                    desk.deliveries.lookup(deliveryRow.app)
                }
            }
        }
    }
    TextField {
        id:historySearch;objectName:"task-history-search"
        visible:sheet.historyOpen;enabled:visible
        anchors.left:header.left;anchors.right:header.right
        anchors.top:steps.bottom;anchors.topMargin:sheet.compact?6:12
        height:sheet.compact?32:38;leftPadding:12;rightPadding:countLabel.width+22
        maximumLength:100;font.pixelSize:14;selectByMouse:true;color:desk.ink
        placeholderText:sheet.compact?"搜索标题或日期":"搜索保存的标题或日期，例如 2026-12-28"
        placeholderTextColor:desk.muted;Accessible.name:"搜索保存记录的标题或日期"
        background:Rectangle{radius:10;color:sheet.field;border.color:historySearch.activeFocus?desk.accent:desk.line}
        Caption {
            id:countLabel;anchors.right:parent.right;anchors.rightMargin:11;anchors.verticalCenter:parent.verticalCenter
            color:desk.muted;px:12;text:sheet.historyRows.length+" 项"
        }
        onTextChanged:if(visible){
            historyList.currentIndex=sheet.historyRows.length?0:-1
            historyList.positionViewAtBeginning()
        }
        Keys.onPressed:{
            if(inputMethodComposing || (event.key!==Qt.Key_Down && event.key!==Qt.Key_Up))return
            historyList.forceActiveFocus()
            if(historyList.count)historyList.currentIndex=event.key===Qt.Key_Up?historyList.count-1:0
            event.accepted=true
        }
        onAccepted:if(sheet.historyRows.length)sheet.pickReceipt(Math.max(0,historyList.currentIndex))
    }
    Caption {
        visible:sheet.historyOpen && !sheet.historyRows.length
        anchors.centerIn:historyList;width:historyList.width;horizontalAlignment:Text.AlignHCenter
        color:desk.muted;text:"没有匹配的保存记录"
    }
    ListView {
        id:historyList;objectName:"task-history-list"
        visible:sheet.historyOpen;enabled:visible
        anchors.left:header.left;anchors.right:header.right
        anchors.top:historySearch.bottom;anchors.topMargin:9
        anchors.bottom:parent.bottom;anchors.bottomMargin:sheet.inset
        clip:true;spacing:7;boundsBehavior:Flickable.StopAtBounds
        model:sheet.historyRows
        ScrollBar.vertical:ScrollBar{}
        activeFocusOnTab:true;keyNavigationEnabled:true
        Keys.onReturnPressed:if(!event.isAutoRepeat)sheet.pickReceipt(currentIndex)
        Keys.onEnterPressed:if(!event.isAutoRepeat)sheet.pickReceipt(currentIndex)
        Keys.onSpacePressed:if(!event.isAutoRepeat)sheet.pickReceipt(currentIndex)
        delegate:Rectangle {
            objectName:"task-history-entry-"+index
            width:historyList.width-7;height:60;radius:11
            color:historyHit.containsMouse?desk.hover:sheet.field
            border.color:ListView.isCurrentItem?desk.accent:desk.line
            readonly property string dateText:Receipts.dateLabel(modelData)
            Accessible.name:modelData.name+"，"+dateText+"，"+sheet.receiptState(modelData)
            Accessible.role:Accessible.Button
            Accessible.onPressAction:sheet.pickReceipt(index)
            Column {
                x:13;width:parent.width-58;spacing:2;anchors.verticalCenter:parent.verticalCenter
                Item {
                    width:parent.width;height:22
                    Caption {text:modelData.name;strong:true;width:parent.width-whenSaved.width-6;height:parent.height}
                    Caption {id:whenSaved;anchors.right:parent.right;height:parent.height
                             text:sheet.compact?dateText.slice(5):dateText;color:desk.muted;px:12}
                }
                Caption {text:sheet.receiptState(modelData);color:desk.muted;px:12;width:parent.width}
            }
            Mark {name:"fm-next";anchors.right:parent.right;anchors.rightMargin:12;anchors.verticalCenter:parent.verticalCenter}
            MouseArea {
                id:historyHit;anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
                onClicked:sheet.pickReceipt(index)
            }
        }
    }

    Row {
        id:outputs;visible:sheet.choosing
        anchors.left:header.left;anchors.right:header.right
        anchors.top:steps.bottom;anchors.topMargin:sheet.compact?7:13
        height:sheet.compact?31:36;spacing:5
        Repeater {
            model:["note","list","both"]
            TaskButton {
                objectName:"task-output-"+modelData
                width:Math.floor((outputs.width-2*outputs.spacing)*(index===2?.42:.29))
                height:outputs.height
                primary:sheet.output===modelData
                text:index===0?"仅手记":index===1?"仅清单":"手记和清单"
                Accessible.role:Accessible.RadioButton;Accessible.checked:primary
                onClicked:sheet.choose(modelData)
            }
        }
    }

    Item {
        id:content
        visible:!sheet.browsing
        anchors.left:header.left;anchors.right:header.right
        anchors.top:outputs.visible?outputs.bottom:steps.bottom;anchors.topMargin:sheet.compact?8:15
        anchors.bottom:feedback.visible?feedback.top:receipt.visible?receipt.top:bottom.top
        anchors.bottomMargin:sheet.compact?8:13

        Column {
            objectName:"task-planning-off"
            width:parent.width;anchors.verticalCenter:parent.verticalCenter;spacing:9
            visible:sheet.inputStage && !sheet.planning && parent.height>=38
            Caption {
                text:"新图片任务已关闭";width:parent.width;strong:true;px:sheet.compact?17:20
            }
            Caption {
                width:parent.width;visible:parent.parent.height>=height+38
                px:13;color:desk.muted;wrapMode:Text.Wrap;elide:Text.ElideNone
                text:sheet.recent?"仍可查看已保存的结果，或手动撤销未修改的内容。":"暂无保存记录。可在「账户与登录」重新开启。"
            }
        }
        Flickable {
            id:setup
            anchors.fill:parent;visible:sheet.planning && sheet.inputStage && !(sheet.shortError && sheet.showReceipt);enabled:visible
            clip:true;contentWidth:width;contentHeight:form.height;boundsBehavior:Flickable.StopAtBounds
            ScrollBar.vertical:ScrollBar{}
            Column {
                id:form;width:parent.width;spacing:sheet.compact?9:14
                Caption {
                    width:parent.width;visible:setup.height>114 && !sheet.task.retryTarget;px:sheet.compact?19:23;strong:true
                    text:sheet.boundCount?"来自「文件」的 "+sheet.boundCount+" 张图片":"想找哪些图片？"
                }
                Caption {
                    objectName:"task-retry-target";width:parent.width;visible:!!sheet.task.retryTarget
                    px:14;color:sheet.blue;wrapMode:Text.Wrap;elide:Text.ElideNone
                    text:sheet.task.retryTarget?"仍将单独核对「"+sheet.task.retryTarget.name+"」 · "+sheet.task.retryTarget.id+
                        "\n编辑请求会取消这次应用选择。":""
                }
                TextField {
                    id:request;objectName:"task-prompt";width:parent.width;height:sheet.compact?42:50
                    readOnly:!!sheet.boundCount
                    leftPadding:12;rightPadding:12;verticalAlignment:Text.AlignVCenter
                    font.pixelSize:15;color:desk.ink;selectByMouse:true;maximumLength:201
                    placeholderText:"描述要查找的图片，或整理成手记、清单"
                    placeholderTextColor:desk.muted;Accessible.name:"要完成的任务"
                    background:Rectangle {radius:13;color:sheet.field;border.color:request.activeFocus?desk.accent:desk.line}
                    onTextChanged:if(sheet.inputStage && text!==sheet.task.prompt)sheet.task.editSearch()
                    onAccepted:sheet.run()
                }
                Flow {
                    spacing:6;width:parent.width;visible:!sheet.boundCount && !sheet.shortError
                    TaskButton {
                        objectName:"task-example-both"
                        text:"手记和核对清单";foreground:sheet.blue
                        onClicked:sheet.suggest("找出差旅报销截图，整理成手记和核对清单")
                    }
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
                    text:sheet.task.manualSelection?"仅整理本次选图，无需建立索引。关闭后可在「文件」中重新选图。":
                         !fileIndex.online?fileIndex.status:
                         sheet.boundCount?"仅读取选中的图片。关闭任务后，可回到文件窗口重新选择。":
                         !sheet.configured?"可在「文件」的个人文件夹中直接选图整理。要搜索图片，请先设置「搜索与索引」。":
                        "输入关键词查找图片。加上「整理成手记」或「做成清单」，可选图并预览，确认后才保存。"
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
                    objectName:"task-grant-detail"
                    width:parent.width;color:desk.muted;px:sheet.compact?13:14;lineHeight:1.12;wrapMode:Text.Wrap;elide:Text.ElideNone
                    text:(sheet.task.inboxStep && sheet.plannedApp?"计划交给「"+sheet.appName+"」。":"")+
                        (sheet.task.manualSelection?"只读本次选图，不建立索引。":
                         sheet.boundCount?"不会搜索选区以外的图片。":"仅读取索引和匹配图片，最多 150 条。")+"\n"+
                        (sheet.task.searchOnly?"仅在本机查看搜索结果。":sheet.task.inboxStep?
                         "计划保存"+sheet.outputName+"。"+(sheet.output==="both"?"手记保留原图路径。":"")+
                         (sheet.plannedApp?"单独确认后才会交付标题和未完成项。":"另行确认后，只有清单标题和未完成项会写入本机待办。"):
                         "准备整理成"+sheet.outputName+"，预览时可切换。手记保存原图本机路径，不复制图片。清单只在本机编辑，不发送给模型。")
                }
            }
        }

        Item {
            anchors.fill:parent;visible:sheet.picking && !sheet.previewing;enabled:visible
            Caption {
                id:resultHeading;objectName:"task-result-heading"
                anchors.left:parent.left;anchors.right:selectAll.visible?selectAll.left:parent.right
                height:30;strong:true;px:sheet.compact?15:17
                text:results.count+" 张图片 · "+(sheet.suggestions && !sheet.task.searchOnly?
                    (sheet.compact?"请勾选相关图片":sheet.suggestions+" 张可能相关，请核对后勾选")+
                    (sheet.task.skipped?" · 已跳过 "+sheet.task.skipped+" 张":""):
                    sheet.task.skipped?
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
                        Accessible.name:(row.item.name||"")+(row.item.hint?" · "+row.item.hint:"")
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
                            Row {
                                width:parent.width;spacing:6
                                Caption {
                                    id:hint;objectName:"task-match-hint-"+index
                                    text:row.item.hint||"";visible:!!text
                                    strong:true;px:12;color:desk.dark?"#ffcf8a":"#87460a"
                                }
                                Caption {
                                    width:Math.max(0,parent.width-(hint.visible?hint.width+parent.spacing:0))
                                    color:desk.muted;px:12;elide:Text.ElideMiddle
                                    text:row.item.path?row.item.path.slice(0,row.item.path.lastIndexOf("/")):""
                                }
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
                text:sheet.picture?(sheet.picture.hint?sheet.picture.hint+" · ":"")+sheet.picture.date+"   "+sheet.picture.name:""
                strong:true;elide:Text.ElideMiddle
            }
            Caption {
                id:picturePath;anchors.bottom:parent.bottom;width:parent.width;px:12;color:desk.muted
                text:sheet.picture?sheet.picture.path:"";elide:Text.ElideMiddle
            }
        }

        Column {
            visible:sheet.drafting;enabled:visible;anchors.fill:parent;spacing:sheet.compact?6:10
            Caption {
                objectName:"task-save-detail"
                width:parent.width;px:13;color:desk.muted;visible:parent.height>125
                wrapMode:Text.Wrap;elide:Text.ElideNone
                text:sheet.task.inboxStep?(sheet.task.resuming?"仅补建清单。":sheet.output==="both"?
                     "保存手记和清单，手记保留原图路径。":"本次只保存清单。")+
                     sheet.appName+"只接收标题和未完成项，下一步另行确认。":
                     sheet.task.resuming?"手记已保存。本次仅补建清单，不会重复创建手记。":
                     sheet.output==="both"?"同名保存 1 篇手记和 1 份核对清单。手记保留原图路径，清单只在本机编辑。":
                     sheet.output==="list"?"保存到许愿画室，可在本机勾选和编辑，不会发送给模型。":
                     "可编辑标题 · 保存原图的本机路径，不复制图片"
            }
            TextField {
                id:title;objectName:"task-title";width:parent.width;height:sheet.compact?38:45
                leftPadding:11;rightPadding:11;verticalAlignment:Text.AlignVCenter
                font.pixelSize:17;font.weight:Font.DemiBold;maximumLength:72
                selectByMouse:true;color:desk.ink;placeholderText:sheet.outputName+"标题";placeholderTextColor:desk.muted
                Accessible.name:placeholderText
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
                width:48;height:48
                source:desk.icon(sheet.phase==="undone"?"trash":sheet.hasList&&!sheet.hasNote?"studio":"notes")
            }
            Caption {
                width:parent.width;strong:true;px:sheet.compact?17:21;horizontalAlignment:Text.AlignHCenter
                text:sheet.phase==="searching"?"正在搜索本机索引…":sheet.phase==="saving"?"正在保存"+sheet.outputName+"…":
                     sheet.phase==="undoing"?"正在撤销创建…":
                     sheet.phase==="undone"?(sheet.undoOutput==="both"?"已撤销手记和清单":sheet.undoOutput==="list"?"清单已归档":"已移入废纸篓"):
                     sheet.partial?"手记已保存，清单尚未创建":sheet.paired?"手记和清单已保存":
                     sheet.hasList?"清单已保存到许愿画室":"已保存到「我的手记」"
            }
            Caption {
                width:parent.width;color:desk.muted;px:13;horizontalAlignment:Text.AlignHCenter
                visible:parent.parent.height>75
                wrapMode:Text.Wrap;elide:Text.ElideNone
                text:sheet.phase==="searching"?sheet.task.query:sheet.phase==="undone"?
                        (sheet.undoOutput==="both"?"可在手记废纸篓中还原手记，在许愿画室中恢复清单。":
                         sheet.undoOutput==="list"?"可在许愿画室中恢复清单，原内容未改动。":"原图未改动。你可以在手记废纸篓中还原。"):
                     sheet.phase==="saved"?(sheet.partial?(sheet.planning?"点「补建清单」重新预览。只使用手记已保存的文件名和日期，不再读取原图。":"如需补建清单，请在「账户与登录」开启新图片任务。"):
                        sheet.handoff?(desk.inboxEnabled?(sheet.plannedApp?"下一步核对「"+sheet.appName+"」。确认前不会创建副本。":
                        "可按原任务编号核对待办状态。首次创建前会逐项预览。"):
                        sheet.appName+"暂不可用。可稍后从任务记录继续核对。"):
                        sheet.hasList?"清单仅在本机编辑，手动修改后会保留。":"在手记底部点按原图名称，即可在文件中定位。"):
                     "原图保留在原位置。"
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
        visible:!!text && !sheet.browsing;px:13;color:desk.dark?"#ffc08f":"#a14617"
        text:sheet.task.error;wrapMode:Text.Wrap;maximumLineCount:2
    }
    Rectangle {
        id:receipt;visible:sheet.showReceipt;radius:13;color:sheet.field;border.color:desk.line
        anchors.left:header.left;anchors.right:header.right
        anchors.bottom:bottom.top;anchors.bottomMargin:sheet.compact?8:14
        readonly property bool stacked:width<370 || (sheet.paired || sheet.partial) && width<535
        height:stacked?(sheet.compact?82:96):sheet.compact?52:67
        Column {
            x:12;y:receipt.stacked?7:(parent.height-height)/2;spacing:2
            width:Math.max(1,(receipt.stacked?parent.width:receiptActions.x)-x-7)
            Caption {objectName:"task-receipt-title";text:sheet.recent?sheet.recent.name:"";strong:true;width:parent.width}
            Caption {text:sheet.receiptState(sheet.recent);px:12;color:desk.muted;width:parent.width}
        }
        Row {
            id:receiptActions;anchors.right:parent.right;anchors.rightMargin:7
            y:receipt.stacked?parent.height-height-5:(parent.height-height)/2
            spacing:4
            TaskButton {
                objectName:"task-undo";visible:sheet.task.canUndo
                height:sheet.compact?31:36;subtle:true;foreground:sheet.blue
                text:sheet.paired?(receipt.width<290?"撤销两项":"撤销手记和清单"):sheet.hasList?"撤销清单":"撤销手记"
                onClicked:{
                    sheet.undoOutput=sheet.paired?"both":sheet.hasList?"list":"note"
                    sheet.task.undo()
                }
            }
            TaskButton {
                id:openNote;objectName:"task-open-note";visible:sheet.hasNote
                height:sheet.compact?31:36;primary:sheet.phase==="saved"&&!sheet.partial&&!sheet.handoff
                text:sheet.compact?"看手记":"查看手记"
                onClicked:if(sheet.recent)desk.showApp("notes",sheet.recent.id)
            }
            TaskButton {
                id:openList;objectName:"task-open-list";visible:sheet.hasList
                height:sheet.compact?31:36;primary:sheet.phase==="saved"&&!sheet.hasNote&&!sheet.handoff
                text:sheet.compact?"看清单":"打开清单"
                onClicked:sheet.task.openList()
            }
            TaskButton {
                id:resumeList;objectName:"task-resume-list";visible:sheet.planning && sheet.partial
                height:sheet.compact?31:36;primary:true;text:"补建清单"
                onClicked:sheet.task.continueList()
            }
        }
    }
    Item {
        id:bottom;anchors.left:header.left;anchors.right:header.right;visible:!sheet.previewing && !sheet.browsing
        anchors.bottom:parent.bottom;anchors.bottomMargin:sheet.compact?12:20;height:36
        TaskButton {
            objectName:"task-continue";anchors.horizontalCenter:parent.horizontalCenter
            visible:sheet.inputStage && sheet.showReceipt && sheet.hasList &&
                    sheet.recent.inboxRequested===true && bottom.width>=398
            text:sheet.recent && sheet.recent.checklistTarget?"继续核对应用":"继续核对待办";foreground:sheet.blue
            onClicked:if(sheet.recent)sheet.task.resumeReceipt(sheet.recent.taskId)
        }
        TaskButton {
            id:planningSettings;objectName:"task-open-settings"
            visible:!sheet.planning && sheet.inputStage
            text:"账户与登录…";subtle:true;foreground:sheet.blue
            onClicked:{
                var f=desk.showApp("settings")
                if(f && f.content)f.content.showPlanning()
            }
        }
        TaskButton {
            id:settings;objectName:"task-configure";visible:sheet.planning && sheet.inputStage
            text:sheet.boundCount?"重新选图":"搜索与索引…";subtle:sheet.configured;primary:!sheet.configured
            onClicked:if(sheet.boundCount)desk.dismiss();else sheet.configure()
        }
        TaskButton {
            objectName:"task-cancel";text:"取消";visible:sheet.phase==="grant"||sheet.pending||sheet.drafting&&sheet.task.resuming
            onClicked:desk.dismiss()
        }
        TaskButton {
            objectName:"task-restart";text:sheet.boundCount?"重新选图":sheet.done?"新建任务":"重新查找"
            visible:sheet.planning && (sheet.picking || (sheet.done && !sheet.boundCount))
            onClicked:sheet.restart()
        }
        TaskButton {
            objectName:"task-back";text:"返回选图";visible:sheet.drafting&&!sheet.task.resuming
            onClicked:sheet.task.back()
        }
        Caption {
            anchors.horizontalCenter:parent.horizontalCenter;height:parent.height
            visible:sheet.picking && !sheet.task.searchOnly && parent.width>407
            color:desk.muted;px:13;text:"已选 "+sheet.selectedCount+" 张"
        }
        Row {
            id:actions;anchors.right:parent.right;spacing:8
            TaskButton {
                id:submit;objectName:"task-submit";text:sheet.boundCount?"核对选区":"开始查找";visible:setup.visible
                enabled:sheet.configured && sheet.task.available && !!request.text.trim()
                primary:true;onClicked:sheet.run()
            }
            TaskButton {
                id:approve;objectName:"task-authorize";text:sheet.boundCount?"允许本次读取":"允许本次查找";visible:sheet.phase==="grant"
                primary:true;onClicked:sheet.task.authorize()
            }
            TaskButton {
                objectName:"task-preview";visible:sheet.picking&&!sheet.task.searchOnly
                text:"预览"+sheet.outputName+(bottom.width>407?"":" ("+sheet.selectedCount+")")
                enabled:sheet.selectedCount>0;primary:true;onClicked:sheet.task.preview()
            }
            TaskButton {
                id:save;objectName:"task-save";visible:sheet.drafting
                text:sheet.task.resuming?"确认补建清单":"确认保存"+sheet.outputName
                enabled:!!title.text.trim();primary:true;onClicked:sheet.task.save(title.text.trim())
            }
            TaskButton {
                objectName:"task-remind";text:"稍后提醒"
                visible:sheet.phase==="saved" && !!sheet.recent && desk.assistantEnabled &&
                        typeof calendarSession!=="undefined" && calendarSession.available &&
                        bottom.width>=(sheet.handoff?416:302)
                onClicked:desk.planReminder(sheet.recent)
            }
            TaskButton {
                id:reviewInbox;objectName:"task-review-inbox"
                text:sheet.plannedApp?(bottom.width>=398 && sheet.plannedApp.id==="org.tandem.Markdown"?
                    "核对 Markdown":"核对应用"):(bottom.width<332?"核对待办":"核对本机待办")
                visible:sheet.handoff;enabled:visible && desk.inboxEnabled
                primary:true;onClicked:sheet.task.reviewInbox()
            }
            TaskButton {
                objectName:"task-finish";text:sheet.phase==="saved" && sheet.partial?"关闭":"完成"
                visible:sheet.done||sheet.picking&&sheet.task.searchOnly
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
