import QtQuick 2.15

Item {
    id: review
    anchors.fill: parent
    readonly property bool preview: windowActions.phase === "preview"
    readonly property bool undoing: windowActions.phase === "undo"
    readonly property bool paired: !!windowActions.pair
    property bool changedLayout: false
    readonly property string mode: windowActions.layout
    readonly property string first: desk.labels[windowActions.app] || ""
    readonly property string second: desk.labels[windowActions.pair] || ""
    visible: preview || undoing

    function hits(x, y) {
        if (!visible) return false
        var p = card.mapFromItem(desk, x, y)
        return p.x >= 0 && p.x < card.width && p.y >= 0 && p.y < card.height
    }

    // Only native, fixed labels are displayed. No model-supplied prompt or window title.
    function summary() {
        if(mode==="album"){
            if(windowActions.reversing)return paired ? "恢复两窗布局并移除相册" : "移除本次临时相册"
            return (paired ? "分屏并固定 " : "固定 ")+windowActions.previewPhotos.length+" 张照片到桌面"
        }
        if (windowActions.reversing) return "恢复「" + first + "」" + (paired ? "与「" + second + "」" : "") + "原布局"
        if (paired) return first + "在左，" + second + "在右"
        switch (mode) {
        case "left": return "将「" + first + "」放在左半屏"
        case "right": return "将「" + first + "」放在右半屏"
        case "max": return "最大化「" + first + "」窗口"
        case "free": return "恢复「" + first + "」的自由布局"
        }
        return ""
    }

    Shortcut {
        sequence: "Esc"
        enabled: review.visible && review.preview
        onActivated: windowActions.decline()
    }

    Glass {
        id: card
        anchors.horizontalCenter: parent.horizontalCenter
        // A paired layout puts the right window's controls at top centre.
        // Keep the undo action clear of those controls during manual edits.
        y: review.preview ? desk.barH + (desk.height < 600 ? 10 : 18)
                          : desk.dockY - height - 16
        width: Math.min(review.width - 24, review.preview ? 438 : 268)
        height: review.preview ? 128 : 54
        radius: review.preview ? 23 : 19
        texture: desk.overlayMap.scene ? desk.overlayMap : desk.wallMap
        tint: desk.dark ? "#ed1c293d" : "#e6f3f8ff"
        shade: 1.35
        blur: 24

        // Block click-through only inside the card. The desktop around it stays live.
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onWheel: wheel.accepted = true
        }

        Item {
            anchors.fill: parent
            visible: review.preview
            enabled: visible

            Rectangle {
                id: screen
                x: 18
                anchors.verticalCenter: parent.verticalCenter
                width: 136; height: 88; radius: 14
                gradient: Gradient {
                    GradientStop { position: 0; color: desk.dark ? "#405981" : "#c7dcf6" }
                    GradientStop { position: 1; color: desk.dark ? "#263854" : "#a9c3e5" }
                }
                border.color: desk.line
                Caption {
                    visible:windowActions.reversing
                    anchors.centerIn: parent; text:"↶"; px:42; color:desk.accent; strong:true
                }
                Repeater {
                    model: (!review.preview || windowActions.reversing || review.mode==="album") ? 0 : review.paired ? 2 : 1
                    Rectangle {
                        readonly property bool floating: review.mode === "free"
                        readonly property bool half: review.mode === "left" || review.mode === "right"
                        x: floating ? 23 : index === 1 || review.mode === "right" ? 71 : 7
                        y: floating ? 16 : 7
                        width: floating ? 90 : half ? 58 : 122
                        height: floating ? 56 : 74
                        radius: 8
                        color: desk.dark ? "#cf1d2b42" : "#eaf9fcff"
                        border.color: desk.dark ? "#55ffffff" : "#fbffffff"
                        Rectangle {
                            anchors.horizontalCenter: parent.horizontalCenter
                            y: 5; width: 16; height: 2; radius: 1; color: desk.line
                        }
                        Image {
                            readonly property string appKey: index === 0 ? windowActions.app : windowActions.pair
                            anchors.centerIn: parent
                            anchors.verticalCenterOffset: 2
                            width: 30; height: 30
                            sourceSize: Qt.size(60, 60)
                            source: appKey && desk.labels[appKey] ? desk.icon(appKey) : ""
                        }
                    }
                }
                Grid {
                    anchors.centerIn:parent;columns:2;spacing:3
                    Repeater {
                        model:review.preview && review.mode==="album" && !windowActions.reversing ? windowActions.previewPhotos : []
                        Image {
                            width:windowActions.previewPhotos.length===1?128:62
                            height:windowActions.previewPhotos.length>2?38:80
                            fillMode:Image.PreserveAspectFit;source:modelData;cache:false
                        }
                    }
                }
            }

            Item {
                anchors.left: screen.right; anchors.leftMargin: 18
                anchors.right: parent.right; anchors.rightMargin: 18
                height: parent.height
                Caption {
                    y: 14; height: 21; px: 13
                    text: (windowActions.reversing ? "ACI 撤销请求" : review.mode==="album" ?
                           (windowActions.indexedPreview ? "来自索引 · 撤权即移除" :
                            review.paired ? "文件左 · 手记右 · 临时相册" : "仅本机 · 断开即移除") : "ACI 窗口请求") + "   ·   " + windowActions.seconds + " 秒"; color: desk.muted
                }
                Caption {
                    y: 38; height: 27; width: parent.width
                    text: review.summary(); px: 17; strong: true
                }
                TileButton {
                    objectName: "wa-decline"
                    y: 78; width: (parent.width - 10) / 2; height: 34; radius: 11
                    text: "拒绝"; base: desk.hover
                    over: desk.dark ? "#35ffffff" : "#24365982"
                    onClicked: windowActions.decline()
                }
                TileButton {
                    objectName: "wa-accept"
                    anchors.right: parent.right
                    y: 78; width: (parent.width - 10) / 2; height: 34; radius: 11
                    text: review.mode==="album" ? (windowActions.reversing ? "确认撤销" : review.paired ? "分屏并固定" : "固定相册") :
                          windowActions.reversing ? "撤销布局" : "应用布局"; bold: true; selected: true
                    activeColor: hovered ? "#285eaa" : "#356bb4"
                    enabled: review.preview && !!review.first && !!review.summary()
                             && (!review.paired || !!review.second)
                    onClicked: windowActions.accept()
                }
            }
        }

        Item {
            anchors.fill: parent
            visible: review.undoing
            enabled: visible
            Mark { x: 16; anchors.verticalCenter: parent.verticalCenter; size: 18; name: "check" }
            Caption { x: 43; height: parent.height; text: "已应用  ·  " + windowActions.seconds + " 秒"; px: 14; strong: true }
            TileButton {
                objectName: "wa-undo"
                anchors.right: parent.right; anchors.rightMargin: 46
                anchors.verticalCenter: parent.verticalCenter
                width: 60; height: 32; radius: 10
                text: "撤销"; bold: true; base: desk.hover
                fg: desk.dark ? "#bfdaff" : "#285b99"
                over: desk.dark ? "#35ffffff" : "#24365982"
                onClicked: windowActions.undo()
            }
            TileButton {
                objectName: "wa-dismiss"
                anchors.right: parent.right; anchors.rightMargin: 9
                anchors.verticalCenter: parent.verticalCenter
                width: 32; height: 32; radius: 16; symbol: "close"
                Accessible.name: "关闭撤销提示"
                onClicked: {
                    if(review.changedLayout && (review.mode!=="album" || review.paired))desk.forgetActionLayout()
                    windowActions.dismissUndo()
                }
            }
        }
    }
}
