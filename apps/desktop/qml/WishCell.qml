import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Layouts 1.15

Item {
    id: cell
    property string appId: ""
    property string componentKey: ""
    property string kind: ""
    property bool embedded: false
    property var store: desk.wishes
    readonly property var part: store.lookup(appId,componentKey)
    readonly property var spec: part ? (part.component[kind]||{}) : ({})
    implicitHeight: loader.item ? loader.item.implicitHeight : 0
    Loader {
        id:loader;width:parent.width;height:parent.implicitHeight
        sourceComponent:cell.kind==="CheckBox"?checkView:cell.kind==="TextField"?memoView:cell.kind==="TandemAddTask"?composerView:cell.kind==="TandemCounter"?counterView:cell.kind==="TandemTimer"?timerView:cell.kind==="Text"?textView:cell.kind==="Divider"?dividerView:cell.kind==="Button"?buttonView:null
    }
    Component{
        id:textView
        Text{text:store.bound(cell.appId,cell.spec.text);color:desk.ink;wrapMode:Text.Wrap;textFormat:Text.PlainText;font.pixelSize:cell.spec.usageHint==="h2"?18:14}
    }
    Component{
        id:dividerView
        Item{implicitHeight:9;Rectangle{width:parent.width;height:1;anchors.verticalCenter:parent.verticalCenter;color:desk.line}}
    }
    Component{
        id:buttonView
        Item{
            implicitHeight:35
            WishButton{
                readonly property var childPart:store.lookup(cell.appId,cell.spec.child||"")
                text:childPart&&childPart.component.Text?store.bound(cell.appId,childPart.component.Text.text):"保存"
                width:Math.min(parent.width,implicitWidth);primary:true
                Component.onCompleted:contentItem.textFormat=Text.PlainText
                onClicked:store.activateButton(cell.appId,cell.componentKey)
            }
        }
    }
    Component {
        id:checkView
        AbstractButton {
            id:check;objectName:"wishCheck_"+cell.componentKey
            text:store.bound(cell.appId,cell.spec.label)
            readonly property string path:cell.spec.value?cell.spec.value.path:"/"+cell.componentKey
            readonly property bool completed:store.value(cell.appId,path,false)
            implicitHeight:Math.max(40,checkLabel.implicitHeight+16);hoverEnabled:true
            Accessible.role:Accessible.CheckBox;Accessible.name:text;Accessible.checked:completed;activeFocusOnTab:true
            onClicked:store.setValue(cell.appId,path,!completed)
            background:Rectangle{radius:8;color:desk.hover;border.width:check.visualFocus?1:0;border.color:desk.accent}
            contentItem:Item {
                Rectangle {
                    x:12;width:17;height:17;anchors.verticalCenter:parent.verticalCenter;radius:4
                    color:check.completed?desk.accent:"transparent";border.width:check.completed?0:1;border.color:desk.muted
                    Text{anchors.centerIn:parent;text:"✓";visible:check.completed;color:desk.dark?"#192538":"white";font.pixelSize:14;font.bold:true}
                }
                Text {
                    id:checkLabel;x:39;width:Math.max(20,parent.width-x-9);anchors.verticalCenter:parent.verticalCenter
                    text:check.text;textFormat:Text.PlainText;font.pixelSize:14;color:check.completed?desk.muted:desk.ink;font.strikeout:check.completed;wrapMode:Text.Wrap
                }
            }
        }
    }
    Component {
        id:memoView
        Column {
            id:field;spacing:6
            Text{text:store.bound(cell.appId,cell.spec.label)||"我的记录";textFormat:Text.PlainText;color:desk.muted;font.pixelSize:12}
            TextArea {
                id:note;objectName:"wishMemo_"+cell.componentKey;width:parent.width;height:Math.max(64,Math.min(120,contentHeight+20))
                readonly property string path:cell.spec.text?cell.spec.text.path:"/"+cell.componentKey
                text:String(store.value(cell.appId,path,""));textFormat:TextEdit.PlainText;color:desk.ink;wrapMode:TextEdit.Wrap;selectByMouse:true;font.pixelSize:14
                onTextChanged:if(activeFocus&&text!==String(store.value(cell.appId,path,"")))store.setValue(cell.appId,path,text)
                background:Rectangle{color:desk.paper;radius:8;border.color:note.activeFocus?desk.accent:desk.line}
            }
        }
    }
    Component {
        id:composerView
        Rectangle{
            implicitHeight:39;radius:8;color:desk.paper;border.color:addField.activeFocus?desk.accent:desk.line
            function add(){if(store.addTask(cell.appId,addField.text))addField.clear();addField.forceActiveFocus()}
            RowLayout {
                anchors.fill:parent;anchors.leftMargin:10;anchors.rightMargin:4;spacing:6
                TextField {
                    id:addField;objectName:"wishNewTask";Layout.fillWidth:true;padding:0;maximumLength:90
                    selectByMouse:true;font.pixelSize:14;color:desk.ink;placeholderText:"添加一项任务";placeholderTextColor:desk.muted
                    background:Item{}
                    readonly property bool pending:text.length>0 || inputMethodComposing
                    onPendingChanged:if(store && store.trackTaskEdit)store.trackTaskEdit(addField,cell.appId,pending)
                    Component.onDestruction:if(pending && store && store.trackTaskEdit)store.trackTaskEdit(addField,cell.appId,false)
                    onAccepted:parent.parent.add();Accessible.name:"新任务"
                }
                WishButton{text:"添加";implicitHeight:30;onClicked:parent.parent.add()}
            }
        }
    }
    Component {
        id:timerView
        Rectangle {
            id:timerCard;implicitHeight:cell.embedded?78:128;border.color:desk.line;radius:11;color:desk.paper
            enabled:!store.networkJob || store.streamId!==cell.appId
            readonly property int duration:Math.max(1,Number(cell.spec.seconds)||1500)
            readonly property var storedTime:store.timerState(cell.appId,cell.componentKey,duration)
            readonly property int secondsLeft:store.remaining(cell.appId,cell.componentKey,duration)
            function two(n){return (n<10?"0":"")+n}
            Text{x:14;y:cell.embedded?8:12;text:"专注计时";font.pixelSize:12;color:desk.muted}
            Text {
                x:14;y:cell.embedded?26:28;objectName:"wishTimerDigits"
                text:timerCard.two(Math.floor(timerCard.secondsLeft/60))+":"+timerCard.two(timerCard.secondsLeft%60)
                font.pixelSize:cell.embedded?29:38;font.weight:Font.DemiBold;color:desk.ink
            }
            Row {
                x:cell.embedded?Math.max(108,parent.width-width-12):14;y:cell.embedded?36:81;spacing:7
                WishButton {
                    objectName:"wishTimerToggle";primary:true;implicitHeight:31
                    text:timerCard.storedTime.end>0&&timerCard.secondsLeft>0?"暂停":timerCard.secondsLeft===0?"再次开始":timerCard.secondsLeft===timerCard.duration?"开始":"继续"
                    onClicked:store.toggleTimer(cell.appId,cell.componentKey,timerCard.duration)
                }
                WishButton{text:"重置";implicitHeight:31;onClicked:store.resetTimer(cell.appId,cell.componentKey,timerCard.duration)}
            }
        }
    }
    Component {
        id:counterView
        Rectangle {
            id:countCard;implicitHeight:94;radius:11;color:desk.paper;border.color:desk.line
            readonly property string key:"/count/"+cell.componentKey
            readonly property int count:Number(store.value(cell.appId,key,0))
            Text{x:14;y:11;text:store.bound(cell.appId,cell.spec.label)||"累计次数";textFormat:Text.PlainText;color:desk.muted;font.pixelSize:12}
            Row {
                x:14;y:38;spacing:15
                WishButton{text:"−";Accessible.name:"减一次";enabled:countCard.count>0;onClicked:store.setValue(cell.appId,countCard.key,countCard.count-1)}
                Text{objectName:"wishCount";text:countCard.count;anchors.verticalCenter:parent.verticalCenter;font.pixelSize:27;font.weight:Font.DemiBold;color:desk.ink}
                WishButton{objectName:"wishIncrement";text:"+";Accessible.name:"加一次";onClicked:store.setValue(cell.appId,countCard.key,Math.min(999999,countCard.count+1))}
            }
        }
    }
}
