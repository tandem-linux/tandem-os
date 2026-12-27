import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Window 2.15

Glass {
    id: sheet
    objectName:"inbox-sheet"
    readonly property var controller: desk.inbox
    readonly property string phase: controller ? controller.phase : "checking"
    readonly property bool draft: visible && phase==="draft"
    readonly property bool pending: phase==="checking" || phase==="creating" || phase==="undoing"
    readonly property bool recheck: ["created","changed","undone","error","empty"].indexOf(phase)>=0
    readonly property bool compact: width<480 || desk.height<425
    readonly property int inset: compact?14:23
    readonly property int count: controller?controller.count:0
    readonly property color blue: desk.dark?"#adceff":"#235b99"
    readonly property color field: desk.dark?"#ad121e2e":"#dcffffff"
    width: Math.min(610,desk.width-24)
    height: Math.min(desk.height-desk.barH-24,
                     Math.max(draft?338:248,Math.min(draft?560:365,body.height+header.y+header.height+footer.height+3*inset)))
    anchors.horizontalCenter:parent.horizontalCenter
    y:desk.barH+Math.max(10,Math.round((desk.height-desk.barH-height)*.38))
    radius:compact?18:25
    texture:desk.overlayMap.scene?desk.overlayMap:desk.wallMap
    tint:desk.dark?"#f11a2534":"#f1f4f8fe"
    shade:1.4;blur:30
    enabled:visible

    function focusPage(){
        if(!visible)return
        page.contentY=0
        // A status reply must not put a write under the user's Enter key.
        if(draft || page.contentHeight>page.height)page.forceActiveFocus()
        else closeButton.forceActiveFocus()
    }
    onVisibleChanged:if(visible)Qt.callLater(focusPage)
    onPhaseChanged:if(visible)Qt.callLater(focusPage)
    Keys.onPressed:{
        if(event.key===Qt.Key_Escape){event.accepted=true;desk.dismiss();return}
        if(event.key!==Qt.Key_Tab && event.key!==Qt.Key_Backtab)return
        var buttons=[closeButton,page,cancelButton,refreshButton,createButton,undoButton,finishButton]
            .filter(function(item){return item.enabled && item.visible && item.activeFocusOnTab})
        var index=buttons.indexOf(Window.activeFocusItem)
        var step=event.key===Qt.Key_Backtab || (event.modifiers & Qt.ShiftModifier)?-1:1
        if(buttons.length)buttons[(index+step+buttons.length)%buttons.length].forceActiveFocus(Qt.TabFocusReason)
        event.accepted=true
    }
    MouseArea {anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true}

    Item {
        id:header
        x:sheet.inset;y:sheet.compact?8:15;width:parent.width-2*x;height:36
        Mark {name:"fm-list";size:21;anchors.verticalCenter:parent.verticalCenter}
        Caption {
            x:29;width:Math.max(0,closeButton.x-x-5);height:parent.height
            text:"本机待办 · org.example.Inbox";px:sheet.compact?13:16;strong:true
            wrapMode:Text.Wrap;elide:Text.ElideNone
        }
        TaskButton {
            id:closeButton;objectName:"inbox-close";symbol:"close";text:"关闭本机待办"
            anchors.right:parent.right;subtle:true
            onClicked:desk.dismiss()
        }
    }
    Rectangle {
        anchors.top:header.bottom;anchors.topMargin:sheet.compact?5:10
        anchors.left:header.left;anchors.right:header.right;height:1;color:desk.line
    }
    Flickable {
        id:page;objectName:"inbox-review"
        anchors.left:header.left;anchors.right:header.right
        anchors.top:header.bottom;anchors.topMargin:sheet.inset
        anchors.bottom:footer.top;anchors.bottomMargin:sheet.inset
        clip:true;contentWidth:width;contentHeight:body.height
        boundsBehavior:Flickable.StopAtBounds
        activeFocusOnTab:sheet.draft || contentHeight>height
        ScrollBar.vertical:ScrollBar{policy:ScrollBar.AsNeeded}
        function moveBy(delta){contentY=Math.max(0,Math.min(contentHeight-height,contentY+delta))}
        Keys.onPressed:{
            switch(event.key){
            case Qt.Key_Down:moveBy(36);break
            case Qt.Key_Up:moveBy(-36);break
            case Qt.Key_PageDown:moveBy(height*.85);break
            case Qt.Key_PageUp:moveBy(-height*.85);break
            case Qt.Key_Home:contentY=0;break
            case Qt.Key_End:moveBy(contentHeight);break
            default:return
            }
            event.accepted=true
        }
        Column {
            id:body
            width:page.width-8
            y:sheet.draft?0:Math.max(0,(page.height-height)/2)
            spacing:sheet.compact?8:12
            Caption {
                objectName:"inbox-status";width:parent.width;strong:true
                px:sheet.compact?17:21;wrapMode:Text.Wrap;elide:Text.ElideNone
                text:{
                    switch(sheet.phase){
                    case "draft":return "核对 "+rows.count+" 项未完成待办"
                    case "creating":return "正在创建待办…"
                    case "created":return "已创建 "+sheet.count+" 项待办"
                    case "changed":return "待办已修改，无法撤销"
                    case "undoing":return "正在撤销创建…"
                    case "undone":return "待办已归档"
                    case "empty":return "没有未勾选的项目"
                    case "error":return "暂时无法核实待办状态"
                    default:return "正在核对本机待办…"
                    }
                }
            }
            Caption {
                width:parent.width;px:sheet.compact?13:14;lineHeight:1.12
                wrapMode:Text.Wrap;elide:Text.ElideNone
                color:sheet.phase==="error"?(desk.dark?"#ffc08f":"#a14617"):desk.muted
                text:{
                    switch(sheet.phase){
                    case "draft":return "已按操作编号核对。本机待办只在你确认后收到标题和下方未勾选项。不附带原图、路径或手记正文，也不交给模型。"
                    case "created":return "已核对上次确认的独立副本。它不会跟随原清单更新。撤销只归档这份副本，保留原清单。"
                    case "changed":return "本机待办中有 "+sheet.count+" 项。已保留你的修改，原清单不受影响。"
                    case "undone":return "本机待办已归档本次创建的项目，原清单仍可使用。"
                    case "empty":return "清单中的项目已全部完成，无需创建待办。"
                    case "error":return sheet.controller.error || "请检查本机待办是否可用，然后重新核对。"
                    default:return ""
                    }
                }
                visible:!!text
            }
            ProgressBar {
                visible:sheet.pending;width:Math.min(250,parent.width)
                indeterminate:visible&&!reduceMotion;value:1
            }
            Rectangle {
                visible:sheet.draft;width:parent.width;height:review.height+24
                color:sheet.field;radius:12;border.color:page.activeFocus?desk.accent:desk.line
                Column {
                    id:review;x:13;y:12;width:parent.width-2*x;spacing:10
                    Caption {
                        objectName:"inbox-title";width:parent.width;strong:true;px:16
                        text:sheet.draft?sheet.controller.title:"";wrapMode:Text.Wrap;elide:Text.ElideNone
                    }
                    Repeater {
                        id:rows;model:sheet.draft?sheet.controller.items:[]
                        Item {
                            width:review.width;height:itemText.implicitHeight+11
                            Rectangle {width:parent.width;height:1;color:desk.line}
                            Rectangle {x:2;y:18;width:6;height:6;radius:3;color:sheet.blue}
                            Caption {
                                id:itemText;objectName:"inbox-item-"+index
                                x:18;y:10;width:parent.width-x;wrapMode:Text.Wrap;elide:Text.ElideNone
                                text:modelData
                            }
                        }
                    }
                }
            }
        }
    }
    Item {
        id:footer;anchors.left:header.left;anchors.right:header.right
        anchors.bottom:parent.bottom;anchors.bottomMargin:sheet.compact?12:18
        height:36
        TaskButton {
            id:cancelButton;visible:sheet.draft;text:"取消"
            onClicked:desk.dismiss()
        }
        TaskButton {
            id:refreshButton;objectName:"inbox-recheck";visible:sheet.recheck;text:"重新核对"
            onClicked:sheet.controller.refresh()
        }
        TaskButton {
            id:createButton;objectName:"inbox-create";visible:sheet.draft;enabled:visible&&rows.count>0
            anchors.right:parent.right;primary:true;text:"确认创建 "+rows.count+" 项"
            onClicked:if(sheet.draft)sheet.controller.create()
        }
        TaskButton {
            id:undoButton;objectName:"inbox-undo";visible:sheet.phase==="created"
            anchors.right:parent.right;foreground:sheet.blue;text:"撤销本次创建"
            onClicked:if(visible)sheet.controller.undo()
        }
        TaskButton {
            id:finishButton;visible:!sheet.draft && sheet.phase!=="created"
            anchors.right:parent.right;text:sheet.pending?"关闭":"完成"
            onClicked:desk.dismiss()
        }
    }
}
