import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Layouts 1.15
import "WishEngine.js" as Engine

Item {
    id: pane
    property string appId: ""
    property WindowBar windowBar
    readonly property var store:desk.wishes
    readonly property bool embedded:store.controlled(appId)
    readonly property bool streaming:store.busy&&store.streamId===appId
    readonly property bool localList:store.isTaskList(appId)
    property bool renaming:false
    readonly property var counts:store.progress(appId)
    property bool ready:false
    objectName:"wishPane_"+appId
    function command(key){
        if(key==="edit"||key==="customize"){edit();return true}
        if(key==="stop"||key==="cancel"){if(streaming)store.stop();return true}
        return false
    }
    function edit(){
        if(!localList){store.edit(appId);return}
        renaming=true
        scroll.contentY=0
        titleField.text=store.titleFor(appId)
        titleField.forceActiveFocus();titleField.selectAll()
    }
    function saveTitle(){
        if(store.renameTaskList(appId,titleField.text))renaming=false
        else desk.toast(store.taskListError)
    }
    onRenamingChanged:store.trackTaskEdit(pane,appId,renaming)
    Component.onDestruction:if(renaming && store)store.trackTaskEdit(pane,appId,false)
    function sync(){
        if(!ready)return
        var rows=store.rows(appId)
        for(var i=0;i<rows.length;i++){
            var p=rows[i],t=Engine.typeOf(p)
            if(i<keys.count&&keys.get(i).cid===p.id){if(keys.get(i).ctype!==t)keys.setProperty(i,"ctype",t);continue}
            var j=i+1;for(;j<keys.count;j++)if(keys.get(j).cid===p.id)break
            if(j<keys.count)keys.move(j,i,1)
            else keys.insert(i,{cid:p.id,ctype:t})
        }
        if(keys.count>rows.length)keys.remove(rows.length,keys.count-rows.length)
    }
    onAppIdChanged:sync()
    Component.onCompleted:{ready=true;sync()}
    Connections{target:store;function onSchemaRevisionChanged(){pane.sync()}}
    ListModel{id:keys}
    Rectangle{visible:pane.embedded;anchors.fill:parent;color:desk.paper}
    // Embedded extensions keep their actions in the host page. A standalone
    // generated window can use the bar when both commands fit beside the title.
    Row {
        id:actions
        readonly property bool inBar:pane.windowBar && pane.windowBar.availableWidth >= 310
        parent:inBar ? pane.windowBar.trailing : progress
        anchors.verticalCenter:parent.verticalCenter
        x:inBar ? 0 : progress.width-width
        visible:!pane.embedded||pane.streaming
        spacing:8
        WishButton {
            objectName:"pinWish";visible:!pane.embedded&&!pane.streaming;implicitHeight:31
            text:"固定到桌面"
            onClicked:desk.pinCard(pane.appId)
        }
        WishButton {
            objectName:"wishEdit";text:pane.streaming?"停止生成":pane.localList?"改标题":"改造窗口";implicitHeight:31
            onClicked:{if(pane.streaming)store.stop();else pane.edit()}
        }
    }
    Flickable {
        id:scroll;anchors.fill:parent;clip:true;contentWidth:width;contentHeight:content.y+content.height+(pane.embedded?10:22);boundsBehavior:Flickable.StopAtBounds
        ScrollBar.vertical:ScrollBar{policy:ScrollBar.AsNeeded}
        Column {
            id:content;x:pane.embedded?14:Math.min(30,Math.max(15,scroll.width*.045));y:pane.embedded?9:18;width:Math.max(0,scroll.width-2*x);spacing:pane.embedded?8:13
            RowLayout {
                visible:pane.renaming;width:parent.width;spacing:6
                TextField {
                    id:titleField;objectName:"wishTaskTitle";Layout.fillWidth:true;Layout.minimumWidth:25
                    maximumLength:72;selectByMouse:true;font.pixelSize:14;color:desk.ink
                    Accessible.name:"清单标题"
                    background:Rectangle{color:desk.paper;radius:7;border.color:titleField.activeFocus?desk.accent:desk.line}
                    onAccepted:pane.saveTitle()
                    Keys.onEscapePressed:pane.renaming=false
                }
                WishButton {text:"取消";onClicked:pane.renaming=false}
                WishButton {objectName:"wishTaskRename";primary:true;text:"保存";onClicked:pane.saveTitle()}
            }
            GridLayout {
                id:deliveryActions
                visible:pane.localList;width:parent.width;columnSpacing:8;rowSpacing:8
                columns:width<166?1:width<310?2:3
                Caption {
                    Layout.columnSpan:deliveryActions.columns===2?2:1
                    Layout.fillWidth:true;Layout.minimumWidth:0;color:desk.muted;px:12
                    wrapMode:Text.Wrap;elide:Text.ElideNone
                    text:desk.inboxEnabled?"打开本机待办会先按编号核对，确认后才发送未勾选项。清单不会交给模型。":
                         "任务清单仅在本机编辑，不会发送给模型。勾选、添加、改标题或固定后，任务中心将保留这份清单。"
                }
                WishButton {
                    objectName:"wish-deliveries";text:"交付记录"
                    visible:inboxButton.visible && !!desk.deliveries && desk.deliveries.forList(store.records[pane.appId])
                    onClicked:desk.deliveries.showList(desk.active,store.records[pane.appId])
                }
                WishButton {
                    id:inboxButton
                    objectName:"wish-inbox";text:"本机待办";primary:true
                    visible:pane.localList && desk.inboxEnabled===true && !pane.renaming && !pane.streaming &&
                            !store.taskEditors.some(function(edit){return edit.id===pane.appId && !!edit.editor})
                    onClicked:desk.openInbox(pane.appId)
                }
            }
            Item {
                id:progress
                visible:pane.streaming || !pane.embedded && (!actions.inBar || pane.counts.total > 0)
                width:parent.width;height:actions.inBar?20:32
                Caption {
                    width:Math.max(0,parent.width-(actions.inBar?0:actions.width+8));height:parent.height
                    text:pane.streaming?"正在逐步生成…":pane.counts.total?pane.counts.done+" / "+pane.counts.total+" 项已完成":""
                    color:desk.muted;px:12
                }
            }
            Rectangle {
                visible:pane.counts.total>0;height:4;width:parent.width;radius:2;color:desk.hover
                Rectangle{height:parent.height;radius:2;color:desk.accent;width:parent.width*(pane.counts.total?pane.counts.done/pane.counts.total:0);Behavior on width{NumberAnimation{duration:140}}}
            }
            Item {
                id:grid
                width:parent.width
                readonly property bool twoColumns:store.grid(pane.appId)&&width>=296
                readonly property bool alongside:{
                    var rev=store.schemaRevision
                    if(!twoColumns||pane.embedded)return false
                    var rows=store.rows(pane.appId), timers=0
                    for(var i=0;i<rows.length;i++){
                        var kind=Engine.typeOf(rows[i])
                        if(kind==="TandemTimer")timers++
                        else if(kind!=="CheckBox"&&kind!=="TandemAddTask")return false
                    }
                    return timers===1&&pane.counts.total>0&&pane.counts.total<=6
                }
                // A single pass on the settled model keeps existing editors and
                // focus alive when streamed rows change span or a preview rolls back.
                function schedule(){Qt.callLater(arrange)}
                function arrange(){
                    var left=0, right=0, add=[], gap=8, half=Math.floor((width-9)/2)
                    function place(cell,x,y,w){
                        cell.x=x;cell.y=y;cell.width=w
                        return y+cell.height+gap
                    }
                    for(var i=0;i<cells.count;i++){
                        var cell=cells.itemAt(i)
                        if(!cell)continue
                        var timer=cell.kind==="TandemTimer", composer=cell.kind==="TandemAddTask"
                        if(alongside){
                            if(composer)add.push(cell)
                            else if(timer)right=place(cell,half+9,right,width-half-9)
                            else left=place(cell,0,left,half)
                        }else if(!twoColumns||timer||composer){
                            left=right=place(cell,0,Math.max(left,right),width)
                        }else if(left===right){
                            left=place(cell,0,left,half)
                        }else{
                            right=place(cell,half+9,right,width-half-9)
                            left=right=Math.max(left,right)
                        }
                    }
                    for(var j=0;j<add.length;j++)
                        left=place(add[j],0,Math.max(left,right),width)
                    height=Math.max(0,Math.max(left,right)-gap)
                }
                onWidthChanged:schedule()
                onAlongsideChanged:schedule()
                onTwoColumnsChanged:schedule()
                Repeater {
                    id:cells
                    model:keys
                    onCountChanged:grid.schedule()
                    WishCell {
                        appId:pane.appId;componentKey:cid;kind:ctype;embedded:pane.embedded
                        height:implicitHeight
                        onHeightChanged:grid.schedule()
                        onKindChanged:grid.schedule()
                        onOrderIndexChanged:grid.schedule()
                        readonly property int orderIndex:index
                    }
                }
            }
        }
    }
}
