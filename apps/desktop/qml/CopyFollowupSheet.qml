import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Window 2.15

Glass {
    id: sheet
    required property var control
    readonly property bool compact:width<455 || desk.height<450
    readonly property bool saving:control.phase==="saving"
    readonly property bool uncertain:control.phase==="error" && !!control.listId
    readonly property int inset:compact?15:24
    width:Math.min(534,desk.width-24)
    height:Math.min(desk.height-desk.barH-24,Math.min(535,content.height+footer.height+inset*3))
    anchors.horizontalCenter:parent.horizontalCenter
    y:desk.barH+Math.max(10,Math.round((desk.height-desk.barH-height)*.38))
    radius:compact?18:25
    texture:desk.overlayMap.scene?desk.overlayMap:desk.wallMap
    tint:desk.dark?"#f11a2534":"#f1f4f8fe"
    shade:1.4;blur:30
    enabled:visible
    objectName:"followup-preview"
    onVisibleChanged:if(visible){
        page.contentY=0
        page.forceActiveFocus()
    }
    Keys.onPressed:{
        if(event.key===Qt.Key_Escape){desk.dismiss();event.accepted=true;return}
        if(event.key!==Qt.Key_Tab && event.key!==Qt.Key_Backtab)return
        var order=[page,back,confirm].filter(function(c){return c.visible && c.enabled})
        var index=order.indexOf(Window.activeFocusItem)
        var step=event.key===Qt.Key_Backtab || (event.modifiers & Qt.ShiftModifier)?-1:1
        order[(index+step+order.length)%order.length].forceActiveFocus(Qt.TabFocusReason)
        event.accepted=true
    }
    MouseArea{anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true}
    Flickable {
        id:page
        clip:true;boundsBehavior:Flickable.StopAtBounds
        anchors.fill:parent;anchors.margins:sheet.inset;anchors.bottomMargin:footer.height+sheet.inset*2
        contentWidth:width;contentHeight:content.height
        ScrollBar.vertical:ScrollBar{policy:ScrollBar.AsNeeded}
        Keys.onPressed:{
            var dy=event.key===Qt.Key_Down?40:event.key===Qt.Key_Up?-40:
                event.key===Qt.Key_PageDown?height*.85:event.key===Qt.Key_PageUp?-height*.85:
                event.key===Qt.Key_Home?-contentHeight:event.key===Qt.Key_End?contentHeight:0
            if(!dy)return
            contentY=Math.max(0,Math.min(contentHeight-height,contentY+dy))
            event.accepted=true
        }
        Column {
            id:content
            width:page.width-8;spacing:sheet.compact?10:15
            Caption {
                width:parent.width;color:desk.dark?"#adceff":"#235b99";strong:true
                text:"另存跟进清单  ·  "+sheet.control.items.length+" 项"
            }
            Caption {
                objectName:"followup-title";width:parent.width;strong:true;px:sheet.compact?18:22
                text:sheet.control.title;wrapMode:Text.Wrap;elide:Text.ElideNone
            }
            Caption {
                width:parent.width;wrapMode:Text.Wrap;elide:Text.ElideNone;lineHeight:1.2
                text:"只把本次核对时勾选的文字存入本机新清单。原清单和应用副本保持不变。"
            }
            Column {
                width:parent.width
                Repeater {
                    model:sheet.control.items
                    Item {
                        width:content.width;height:label.implicitHeight+23
                        Rectangle{width:parent.width;height:1;color:desk.line}
                        Rectangle{width:7;height:7;x:3;y:18;radius:4;color:desk.accent}
                        Caption {
                            id:label;objectName:"followup-item-"+index
                            x:21;y:11;width:parent.width-x;px:15
                            text:modelData;wrapMode:Text.Wrap;elide:Text.ElideNone
                        }
                    }
                }
            }
            Caption {
                id:result;width:parent.width;visible:!!text;wrapMode:Text.Wrap;elide:Text.ElideNone
                text:sheet.control.error || (sheet.control.phase==="checking"?"正在核对新清单…":"")
                color:sheet.control.error?(desk.dark?"#ffc9a3":"#963b14"):desk.muted
                onTextChanged:if(text && sheet.control.error)Qt.callLater(function(){
                    page.contentY=Math.max(0,page.contentHeight-page.height)
                })
            }
        }
    }
    Item {
        id:footer;anchors.left:parent.left;anchors.right:parent.right;anchors.bottom:parent.bottom
        anchors.margins:sheet.inset;height:36
        TaskButton {
            id:back;objectName:"followup-back"
            text:sheet.uncertain || sheet.saving?"关闭":"返回副本"
            onClicked:if(sheet.uncertain || sheet.saving)desk.dismiss();else sheet.control.reset()
        }
        TaskButton {
            id:confirm;objectName:"followup-confirm";anchors.right:parent.right
            visible:sheet.saving || sheet.control.phase==="ready";enabled:sheet.control.phase==="ready"
            primary:true;text:sheet.saving?"保存中…":"确认另存"
            onClicked:if(enabled && visible)sheet.control.confirm()
        }
    }
}
