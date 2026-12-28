import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Popup {
    id:dialog
    required property bool allowed
    required property var api
    readonly property var state:api ? api.displayInfo : ({})
    readonly property int remaining:state.remaining || 0
    readonly property bool trial:remaining>0
    onTrialChanged:if(trial)settle.restart()
    Timer {id:settle;interval:500}
    objectName:"display-mode-popup"
    parent:Overlay.overlay
    anchors.centerIn:parent
    width:Math.min(424,parent?parent.width-24:424)
    height:Math.min(trial?244:432,parent?parent.height-24:432)
    padding:20
    modal:true
    focus:true
    closePolicy:Popup.CloseOnEscape | Popup.CloseOnPressOutside
    onAllowedChanged:if(!allowed && visible)close()
    onOpened:{
        if(!allowed){close();return}
        review.forceActiveFocus()
        api.scanDisplays(review)
    }
    onAboutToHide:if(api)api.closeDisplays()
    background:Rectangle {radius:18;color:desk.paper;border.color:desk.line}
    contentItem:FocusScope {
        id:review
        focus:true
        onActiveFocusChanged:if(!activeFocus && dialog.opened)dialog.close()
        ColumnLayout {
            anchors.fill:parent
            spacing:12
            Caption {
                Layout.fillWidth:true
                text:dialog.trial?"保留新的显示模式？":"显示模式"
                strong:true;px:19
            }
            Caption {
                objectName:"display-mode-status"
                Layout.fillWidth:true
                text:dialog.trial ? dialog.state.label : dialog.state.message ||
                     "仅影响本次登录。试用后 15 秒内未确认会自动恢复。"
                color:desk.muted;px:13;wrapMode:Text.Wrap;elide:Text.ElideNone
            }
            ListView {
                id:choices
                objectName:"display-modes"
                visible:!dialog.trial
                Layout.fillHeight:true;Layout.fillWidth:true
                clip:true;spacing:3
                model:dialog.state.rows || []
                ScrollBar.vertical:ScrollBar {}
                delegate:RowLayout {
                    id:choice
                    required property var modelData
                    readonly property bool header:modelData.index<0
                    width:choices.width-10;height:header?54:40
                    Column {
                        Layout.fillWidth:true;Layout.minimumWidth:0;spacing:3
                        Caption {
                            width:parent.width;text:choice.modelData.label
                            strong:choice.header;px:14
                        }
                        Caption {
                            visible:choice.header;width:parent.width;color:desk.muted;px:12
                            text:choice.modelData.readOnly?"当前模式 · 暂无可安全切换的选项":"当前模式"
                        }
                    }
                    WishButton {
                        objectName:"display-preview-"+choice.modelData.index
                        visible:!choice.header;implicitHeight:30
                        enabled:dialog.allowed && !dialog.state.busy
                        text:"试用"
                        onClicked:dialog.api.previewDisplay(dialog.state.generation,choice.modelData.index)
                    }
                }
            }
            Caption {
                objectName:"display-countdown"
                visible:dialog.trial
                Layout.fillHeight:true;Layout.fillWidth:true
                strong:true;px:18
                text:dialog.remaining+" 秒后自动恢复"
            }
            RowLayout {
                Layout.fillWidth:true
                WishButton {
                    objectName:"display-refresh"
                    visible:!dialog.trial;enabled:!dialog.state.busy
                    text:"重新读取"
                    onClicked:dialog.api.scanDisplays(review)
                }
                Item {Layout.fillWidth:true}
                WishButton {
                    objectName:"display-cancel"
                    text:dialog.trial?"恢复原模式":dialog.state.busy?"取消":"完成"
                    onClicked:dialog.trial?dialog.api.finishDisplay(false):dialog.close()
                }
                WishButton {
                    objectName:"display-keep"
                    visible:dialog.trial;primary:true
                    enabled:dialog.allowed && dialog.trial && !settle.running && !dialog.state.confirming
                    text:"保留"
                    onClicked:dialog.api.finishDisplay(true)
                }
            }
        }
    }
}
