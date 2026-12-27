import QtQuick 2.15
import QtQuick.Controls 2.15

Item {
    id: review
    property var plan:null
    property real availableHeight: 360
    signal picked(string choiceId)
    signal back()
    visible: !!plan
    enabled: visible
    height: choices.y+choices.height+8+notice.height
    onPlanChanged: choices.contentY=0
    Caption {
        objectName:"local-goal-question"
        x:2;width:parent.width-78;height:Math.max(32,implicitHeight)
        id:question
        px:15;strong:true;wrapMode:Text.Wrap;maximumLineCount:2
        text:review.plan?review.plan.question:""
    }
    TaskButton {
        objectName:"local-goal-back"
        x:parent.width-width;width:68;height:32
        subtle:true;text:"返回";onClicked:review.back()
    }
    Flickable {
        id:choices
        y:question.height+6;width:parent.width
        height:Math.min(contentHeight,Math.max(64,review.availableHeight-y-8-notice.height))
        contentWidth:width;contentHeight:cards.height
        boundsBehavior:Flickable.StopAtBounds
        clip:true
        ScrollBar.vertical:ScrollBar {policy:choices.contentHeight>choices.height?ScrollBar.AsNeeded:ScrollBar.AlwaysOff}
        Column {
            id:cards;width:parent.width;spacing:6
            Repeater {
                model:review.plan?review.plan.choices:[]
                Rectangle {
                    width:cards.width;height:Math.max(62,description.height+20,action.height+16);radius:13
                    color:desk.dark?"#44627589":"#bfffffff"
                    border.color:desk.line
                    Column {
                        id:description
                        x:action.x+action.width+12;anchors.verticalCenter:parent.verticalCenter
                        width:parent.width-action.width-34;spacing:3
                        Caption {
                            width:parent.width;px:14;strong:true
                            wrapMode:Text.Wrap;elide:Text.ElideNone
                            text:modelData.detail
                        }
                        Caption {
                            width:parent.width;px:12;color:desk.muted
                            wrapMode:Text.Wrap;elide:Text.ElideNone
                            text:modelData.steps.join(" → ")
                        }
                    }
                    TaskButton {
                        id:action
                        objectName:"local-goal-"+modelData.id
                        readonly property bool app:modelData.id.indexOf("app-")===0
                        width:app?Math.min(142,Math.max(86,cards.width*.29)):96
                        height:app?Math.max(34,actionLabel.implicitHeight+10):34
                        primary:true
                        contentItem:Caption {
                            id:actionLabel
                            text:action.text;strong:true;color:action.foreground
                            horizontalAlignment:Text.AlignHCenter;wrapMode:Text.Wrap
                            elide:Text.ElideNone
                        }
                        // Keep a repeat click away from the approval button
                        // on the right of the next sheet.
                        x:12;anchors.verticalCenter:parent.verticalCenter
                        text:modelData.label
                        Accessible.description:modelData.detail
                        onClicked:if(visible && enabled)review.picked(modelData.id)
                        onVisualFocusChanged:if(visualFocus){
                            var row=parent
                            if(row.y<choices.contentY)choices.contentY=row.y
                            else if(row.y+row.height>choices.contentY+choices.height)
                                choices.contentY=row.y+row.height-choices.height
                        }
                    }
                }
            }
        }
    }
    Caption {
        id:notice
        x:2;y:choices.y+choices.height+8;width:parent.width-4
        text:review.plan && review.plan.notice ? review.plan.notice : "选择方案只进入核对页面，写入前仍需你确认。"
        px:13;color:desk.muted;wrapMode:Text.Wrap;elide:Text.ElideNone
    }
}
