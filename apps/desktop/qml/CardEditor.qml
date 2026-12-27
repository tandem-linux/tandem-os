import QtQuick 2.15
import QtQuick.Controls 2.15

Loader {
    id:editor
    readonly property var store:desk.widgets
    readonly property string key:store.contextTile
    readonly property var deck:store.deck(key)
    sourceComponent:store.section==="edit"?catalogue:store.section==="stackEdit"?stack:store.section==="stackPicker"?picker:context

    Component {
        id:catalogue
        Column {
            spacing:13
            CardText {
                width:parent.width;color:desk.muted;font.pixelSize:13;wrapMode:Text.Wrap
                text:"选择要固定的卡片。将一张拖到另一张中央即可叠放，用滚轮切换。"
            }
            Grid {
                width:parent.width
                columns:width>=405?2:1
                spacing:6
                Repeater {
                    model:editor.store.catalogue
                    WidgetsButton {
                        readonly property bool checked:editor.store.isPinned(modelData)
                        objectName:"switch-"+modelData
                        text:editor.store.label(modelData);width:(parent.width-6)/parent.columns;height:42
                        selected:checked;reserve:41;size:14;alignment:Text.AlignLeft
                        onClicked:if(checked)editor.store.unpin(modelData);else desk.pinCard(modelData)
                        Rectangle {
                            width:35;height:21;radius:11
                            anchors.right:parent.right;anchors.rightMargin:10;anchors.verticalCenter:parent.verticalCenter
                            color:parent.checked?"#4a82ba":desk.line
                            Rectangle {
                                width:17;height:17;radius:9;y:2;x:parent.parent.checked?16:2;color:"white"
                                Behavior on x {NumberAnimation{duration:reduceMotion?0:175;easing.type:Easing.OutCubic}}
                            }
                        }
                    }
                }
            }
            Item {
                width:parent.width;height:39
                WidgetsButton {text:"重排位置";onClicked:{editor.store.positions={};editor.store.arrange();editor.store.persist()}}
                WidgetsButton {anchors.right:parent.right;primary:true;text:"完成";onClicked:editor.store.dismiss()}
            }
        }
    }
    Component {
        id:context
        Column {
            spacing:6
            WidgetsButton {
                objectName:"widgetPop";text:"展开为窗口";width:parent.width;height:40;primary:true
                onClicked:{var host=desk,key=editor.key;editor.store.dismiss();host.popCard(key)}
            }
            WidgetsButton {objectName:"stackEdit";visible:!!editor.deck;text:"编辑叠放";width:parent.width;flat:true;onClicked:editor.store.open("stackEdit")}
            WidgetsButton {objectName:"stackPicker";text:editor.deck?"加入更多卡片":"与其他小组件叠放";width:parent.width;flat:true;onClicked:editor.store.open("stackPicker")}
            WidgetsButton {text:"编辑小组件…";width:parent.width;flat:true;onClicked:editor.store.edit()}
            WidgetsButton {objectName:"widgetRemove";text:"从桌面移除";width:parent.width;flat:true;onClicked:{editor.store.unpin(editor.key);editor.store.dismiss()}}
        }
    }
    Component {
        id:picker
        Column {
            spacing:5
            Repeater {
                model:editor.store.catalogue.filter(function(k){return editor.store.keyOf(k)!==editor.store.keyOf(editor.key)})
                WidgetsButton {
                    objectName:"stackAdd-"+modelData
                    text:editor.store.label(modelData)+(editor.store.isPinned(modelData)?"   ·   在桌面上":"")
                    width:parent.width;alignment:Text.AlignLeft;flat:true
                    onClicked:{
                        var k=modelData,store=editor.store,key=editor.key
                        if(!store.isPinned(k))desk.pinCard(k)
                        if(store.stack(key,k))store.open("stackEdit")
                    }
                }
            }
        }
    }
    Component {
        id:stack
        Column {
            spacing:10
            WidgetsButton {
                objectName:"stackSmart";width:parent.width;selected:!!editor.deck&&editor.deck.smart
                text:"智能轮换    "+(selected?"开":"关")
                onClicked:{
                    var d=editor.deck
                    editor.store.replaceDeck(d,{items:d.items,at:d.at,smart:!d.smart})
                    editor.store.persist()
                }
            }
            CardText {
                width:parent.width;wrapMode:Text.Wrap;color:desk.muted;font.pixelSize:13
                text:"每 15 秒轮换，优先呈现活动、播放或提醒。手动翻页后暂停 30 秒，悬停时保持当前页。"
            }
            Repeater {
                model:editor.deck?editor.deck.items:[]
                Row {
                    spacing:6;width:parent.width
                    WidgetsButton {
                        width:parent.width-117;text:editor.store.label(modelData)
                        selected:!!editor.deck&&index===editor.deck.at;alignment:Text.AlignLeft
                        onClicked:{var store=editor.store;store.cycle(editor.key,index-editor.deck.at);store.dismiss()}
                    }
                    WidgetsButton {
                        objectName:"stackUp-"+modelData;text:"↑";width:37;enabled:index!==0;opacity:enabled?1:.35
                        accessibleName:"上移";onClicked:editor.store.moveUp(modelData)
                    }
                    WidgetsButton {
                        objectName:"stackRemove-"+modelData;text:"移出";width:66
                        onClicked:{
                            var next=editor.deck.items[index?0:1],store=editor.store
                            store.detach(modelData)
                            store.contextTile=next
                            if(!store.deck(next))store.dismiss()
                        }
                    }
                }
            }
            WidgetsButton {text:"加入更多卡片";width:parent.width;onClicked:editor.store.open("stackPicker")}
            WidgetsButton {objectName:"stackSplit";text:"拆为独立卡片";width:parent.width;flat:true;onClicked:{editor.store.split(editor.key);editor.store.dismiss()}}
        }
    }
}
