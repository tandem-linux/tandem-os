import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Layouts 1.15

Item {
    id: pane
    objectName: "studioPane"
    required property WindowBar windowBar
    Caption {
        parent:pane.windowBar.trailing
        anchors.verticalCenter:parent.verticalCenter
        text:pane.store.onDevice?"本机 Qwen3":pane.store.gatewayConfigured?"许愿网关":"本地规则"
        px:12;color:desk.muted
    }
    readonly property var store: desk.wishes
    function command(key) {
        if(key==="stop"||key==="cancel"){store.stop();return true}
        if(key==="new"){store.selectTarget("");prompt.forceActiveFocus();return true}
        if(key==="focus"||key==="find"){prompt.forceActiveFocus();return true}
        if(key==="submit"||key==="send"){submit();return true}
        return false
    }
    function submit(){
        if(store.busy){store.stop();return}
        store.submit(prompt.text,store.target)
    }
    function openTaskList(id,archived){
        if(!archived){desk.showApp(id);return}
        if(!store.restoreTaskList(id))desk.toast(store.taskListError)
        else desk.toast("清单已恢复，可在本机继续编辑。")
    }
    readonly property var targets: {
        var generated=store.documents.filter(function(d){return !store.isTaskList(d.id)})
        if(store.onDevice)return [{key:"",name:"新建窗口"}].concat(generated.map(function(d){return {key:d.id,name:d.title}}))
        return [{key:"",name:"新建窗口"},{key:"files",name:"文件 · 窗口扩展"},{key:"notes",name:"手记 · 窗口扩展"}].concat(generated.map(function(d){return {key:d.id,name:d.title}}))
    }
    readonly property var examples: {
        if(store.onDevice)return store.target?[
            {label:"两列与倒计时",wish:"改成两列，再加一个 6 秒倒计时"},
            {label:"只加计时器",wish:"保持现在的列数，只加 2 分钟倒计时"},
            {label:"恢复单列",wish:"改回单列"}]:[
            {label:"旅行清单",wish:"做一个「落日之旅」清单，包括车票、相机、薄外套"},
            {label:"周末采购",wish:"做一个「周末采购」清单，包括牛奶、苹果、面包、鸡蛋"},
            {label:"观鸟准备",wish:"请列一份《观鸟准备》清单，包含望远镜、图鉴、水壶。"}]
        if(!store.target&&store.makeWidget)return [
            {label:"系统监控",wish:"把 CPU 和 GPU 放在一张桌面卡片里"},
            {label:"喝水打卡",wish:"做一个喝水打卡计数器小组件"},
            {label:"明日清单",wish:"做一个「明日出行」小组件，清单包括车票、耳机、相机"}]
        if(!store.target)return [
            {label:"旅行清单",wish:"做一个「落日之旅」清单，包括车票、相机、薄外套"},
            {label:"专注计时器",wish:"做一个 25 分钟的专注计时器"},
            {label:"喝水打卡",wish:"做一个喝水打卡计数器"}]
        return [
            {label:"添加计时器",wish:"添加一个 5 分钟的计时器"},
            store.controlled(store.target)?{label:"添加清单",wish:"添加一个任务清单"}:{label:"两列与倒计时",wish:"改成两列，再加一个 6 秒倒计时"},
            {label:"添加备注",wish:"添加一个备注栏"}]
    }
    Connections {
        target:store
        function onDraftChanged(){if(prompt.text!==store.draft)prompt.text=store.draft}
    }
    Flickable {
        id:scroll;anchors.fill:parent;clip:true;contentWidth:width;contentHeight:form.y+form.height+26;boundsBehavior:Flickable.StopAtBounds
        ScrollBar.vertical:ScrollBar{policy:ScrollBar.AsNeeded}
        Column {
            id:form
            x:Math.min(30,Math.max(15,scroll.width*.04));y:22;width:scroll.width-2*x;spacing:18
            Rectangle {
                width:parent.width; height:composer.height+26;radius:15;color:desk.paper;border.color:desk.line
                Column {
                    id:composer;x:15;y:13;width:parent.width-30;spacing:9
                    RowLayout {
                        width:parent.width;spacing:10
                        Text{text:"目标窗口";font.pixelSize:13;color:desk.muted}
                        ComboBox {
                            id:targets;objectName:"studioTarget";model:pane.targets;textRole:"name"
                            Layout.preferredWidth:Math.min(192,composer.width-89);implicitHeight:31
                            enabled:!store.busy
                            currentIndex:{
                                var options=pane.targets;for(var i=0;i<options.length;i++)if(options[i].key===store.target)return i
                                return 0
                            }
                            onActivated:store.selectTarget(pane.targets[index].key)
                            font.pixelSize:13
                            palette.button:desk.hover;palette.buttonText:desk.ink;palette.text:desk.ink;palette.base:desk.paper;palette.window:desk.paper;palette.windowText:desk.ink
                            palette.highlight:desk.accent;palette.highlightedText:desk.paper
                            background:Rectangle{radius:7;color:desk.hover;border.width:targets.visualFocus?1:0;border.color:desk.accent}
                            Accessible.name:"目标窗口"
                        }
                        Item{Layout.fillWidth:true}
                        TileButton {
                            objectName:"studioAsWidget";visible:!store.controlled(store.target);enabled:!store.busy
                            text:store.makeWidget?"固定到桌面":"小组件";symbol:"widgets";px:13;selected:store.makeWidget;base:desk.hover;height:31
                            onClicked:store.makeWidget=!store.makeWidget
                        }
                    }
                    TextArea {
                        id:prompt;objectName:"studioPrompt";width:parent.width;height:99
                        readOnly:store.busy
                        text:store.draft;onTextChanged:if(store.draft!==text)store.draft=text
                        selectByMouse:true;wrapMode:TextEdit.Wrap;topPadding:8;bottomPadding:6;leftPadding:2;rightPadding:2
                        font.pixelSize:15;color:desk.ink;placeholderTextColor:desk.muted
                        placeholderText:store.target?"例如，添加一个 5 分钟的计时器":"描述想做的窗口，例如「做一个旅行清单」"
                        background:Item{}
                        Accessible.name:"许愿描述"
                        Keys.onPressed:{
                            if((event.key===Qt.Key_Return||event.key===Qt.Key_Enter)&&(event.modifiers&Qt.ControlModifier)){
                                event.accepted=true;pane.submit()
                            }
                        }
                    }
                    RowLayout {
                        width:parent.width;spacing:12
                        Text { objectName:"studioStatus";text:store.feedback;Layout.fillWidth:true;wrapMode:Text.Wrap;font.pixelSize:12;color:desk.muted }
                        WishButton{id:send;objectName:"studioSubmit";primary:true;text:store.busy?"停止生成":store.makeWidget?(store.target?"更新小组件":"生成小组件"):store.target?"更新窗口":"生成窗口";onClicked:pane.submit()}
                    }
                }
            }
            Flow {
                width:parent.width;spacing:8
                Repeater {
                    model:pane.examples
                    WishButton {
                        text:modelData.label;enabled:!store.busy
                        onClicked:{store.draft=modelData.wish;prompt.forceActiveFocus();prompt.cursorPosition=prompt.length}
                    }
                }
            }
            Column {
                visible:store.taskDocuments.length>0
                width:parent.width;spacing:8
                Caption {text:"任务清单";strong:true;px:15}
                Caption {
                    width:parent.width;font.pixelSize:12;color:desk.muted
                    wrapMode:Text.Wrap;elide:Text.ElideNone
                    text:"仅在本机打开和编辑，不会发送给模型。已撤销的清单保留在这里，可手动恢复。"
                }
                Repeater {
                    model:store.taskDocuments
                    Rectangle {
                        width:parent.width;height:49;radius:10;color:desk.paper
                        RowLayout {
                            anchors.fill:parent;anchors.leftMargin:14;anchors.rightMargin:10;spacing:9
                            Caption {Layout.fillWidth:true;Layout.minimumWidth:0;text:modelData.title;px:14}
                            Caption {
                                visible:parent.width>255;px:12;color:desk.muted
                                text:modelData.status==="undone"?"已撤销":modelData.status==="changed"?"手动管理":"任务创建"
                            }
                            WishButton {
                                objectName:"wishTaskOpen_"+modelData.id
                                implicitHeight:30;text:modelData.status==="undone"?"恢复":"打开"
                                Accessible.name:text+"清单 "+modelData.title
                                onClicked:pane.openTaskList(modelData.id,modelData.status==="undone")
                            }
                        }
                    }
                }
            }
        }
    }
}
