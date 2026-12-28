import QtQuick
import QtQml
import QtQuick.Controls
import QtQuick.Layouts

Item {
    id: pane
    property string appId: "settings"
    property bool dateOpen: false
    property bool accountOpen: false
    readonly property bool showLogin: typeof sddmSession!=="undefined" && sddmSession===true
    objectName: "settingsPane_"+appId
    function showPlanning(){
        if(!showLogin)return
        accountOpen=true
        Qt.callLater(function(){
            if(pane.accountOpen)scroller.contentY=Math.max(0,scroller.contentHeight-scroller.height)
        })
    }
    function command(key){if(key==="settings"){desk.showApp("settings");return true}return false}
    readonly property var shortcuts: (desk.assistantInstalled ?
        [[desk.localPlanning?"本机助手":"本机助手（已关闭）","Ctrl + Shift + K"]] : []).concat(desk.tasks.available?
        [["任务中心","Ctrl + Shift + J"]] : []).concat(systemServices.lockAvailable?
        [["锁定屏幕","Ctrl + Alt + L"]] : []).concat(showLogin ? [
        ["本屏切换工作区","Ctrl + Alt + PgUp / PgDn"],
        ["跨屏切换工作区","Ctrl + Alt + Home / End"],
        ["工作区移至左屏 / 右屏","Ctrl + Alt + Shift + PgUp / PgDn"],
        ["浏览器 / 终端窗口全屏","Ctrl + Alt + F"]
    ] : []).concat([
        ["搜索","Ctrl + K"],["启动器","Alt + L"],["显示或恢复桌面","Alt + D"],
        ["任务总览","F3"],["总览中轮选窗口","Alt + Tab"],
        ["切换桌面","Ctrl + Alt + ← / →"],["移动窗口到相邻桌面","Ctrl + Alt + Shift + ← / →"],
        ["切换窗口","Alt + `"],["台前调度","Alt + S"],["靠左 / 靠右平铺","Alt + ← / →"],
        ["最小化窗口","Ctrl + M"],["关闭当前窗口","Ctrl + W"],["切换全屏","F11"],["关闭弹层","Esc"],[showLogin?"注销…":"退出 tandem OS","Ctrl + Q"]
    ])
    Flickable {
        id:scroller;anchors.fill:parent;clip:true;contentWidth:width;contentHeight:inner.y+inner.height+22;boundsBehavior:Flickable.StopAtBounds
        ScrollBar.vertical:ScrollBar{policy:ScrollBar.AsNeeded}
        Loader{
            id:inner;x:Math.max(16,Math.min(30,scroller.width*.05));y:20;width:scroller.width-x*2
            sourceComponent:appId==="keys"?keys:appId==="guide"?guide:appId==="about"?about:
                            pane.accountOpen && pane.showLogin?accountPage:pane.dateOpen?datePage:settings
            onLoaded:scroller.contentY=0
        }
    }
    Component {
        id:settings
        Column {
            Component.onCompleted:systemServices.refresh()
            Timer {
                interval:2000;repeat:true
                running:parent.visible && desk.panel!=="controls" && !systemServices.locked
                onTriggered:systemServices.refreshAudio()
            }
            spacing:12
            Caption{text:"外观";px:15;strong:true}
            RowLayout {
                width:parent.width;spacing:9
                Repeater {
                    model:[{key:"light",name:"浅色"},{key:"dark",name:"深色"},{key:"auto",name:"跟随系统"}]
                    AbstractButton {
                        id:theme;objectName:"settingsTheme_"+modelData.key;Layout.fillWidth:true;Layout.preferredWidth:1;implicitHeight:82
                        checked:desk.appearance===modelData.key;Accessible.name:modelData.name;activeFocusOnTab:true
                        onClicked:desk.appearance=modelData.key
                        background:Rectangle{radius:9;color:desk.paper;border.width:theme.checked||theme.visualFocus?2:1;border.color:theme.checked||theme.visualFocus?desk.accent:desk.line}
                        contentItem:Item {
                            Item {
                                x:5;y:5;width:parent.width-10;height:44;clip:true
                                Image{anchors.fill:parent;source:assetBase+"wallpaper-"+(modelData.key==="dark"?"dark":"light")+".jpg";fillMode:Image.PreserveAspectCrop;sourceSize.width:400}
                                Item{
                                    anchors.right:parent.right;height:parent.height;width:parent.width/2;visible:modelData.key==="auto";clip:true
                                    Image{anchors.right:parent.right;height:parent.height;width:parent.width*2;source:assetBase+"wallpaper-dark.jpg";fillMode:Image.PreserveAspectCrop;sourceSize.width:400}
                                }
                            }
                            Caption{x:10;y:52;width:parent.width-21;text:modelData.name;px:13;strong:theme.checked}
                            Rectangle{visible:theme.checked;width:7;height:7;radius:4;color:desk.accent;anchors.right:parent.right;anchors.rightMargin:12;y:61}
                        }
                    }
                }
            }
            RowLayout {
                width:parent.width;spacing:10
                Caption {text:"日期与时间";strong:true;px:15;Layout.fillWidth:true}
                Caption {visible:parent.width>300;text:Qt.formatDateTime(desk.today,"M月d日  HH:mm");color:desk.muted;px:13}
                WishButton {
                    objectName:"settingsAction_datetime";text:"查看详情";implicitHeight:29
                    Accessible.name:"查看日期与时间";onClicked:pane.dateOpen=true
                }
            }
            RowLayout {
                visible:pane.showLogin;width:parent.width;spacing:10
                Caption {text:"账户与登录";strong:true;px:15;Layout.fillWidth:true}
                Caption {visible:parent.width>300;text:pane.showLogin?accountName:"";color:desk.muted;px:13}
                WishButton {
                    objectName:"settingsAction_account";text:"管理";implicitHeight:29
                    Accessible.name:"管理密码、自动锁屏与本机助手";onClicked:pane.accountOpen=true
                }
            }
            RowLayout {
                width:parent.width;spacing:12;visible:!!systemServices.wiredStatus
                Caption {text:"有线网络";strong:true;px:15;Layout.fillWidth:true}
                Caption {
                    objectName:"settings-wired-status";text:systemServices.wiredStatus || ""
                    color:desk.muted;px:13;Layout.maximumWidth:parent.width*.74
                }
            }
            Column {
                width:parent.width;spacing:7
                readonly property bool hosting:windowActions.hosting === true
                readonly property bool available:windowActions.canHost === true
                readonly property int peer:windowActions.pairingPid || 0
                id:access
                RowLayout {
                    width:parent.width
                    Caption {text:"Agent 窗口访问";px:15;strong:true;Layout.fillWidth:true}
                    Caption {
                        Layout.maximumWidth:access.width*.58
                        text:windowActions.hostStatus || "当前会话不可用"
                        color:access.hosting?desk.accent:desk.muted;px:12
                    }
                }
                Caption {
                    width:parent.width;px:13;color:desk.muted
                    wrapMode:Text.Wrap;elide:Text.ElideNone
                    text:access.peer ? "核对宿主终端里的 tandem-agent 进程号。号码不符或未主动连接时，请拒绝。" :
                         access.hosting ? (windowActions.photoMode ?
                            "额外共享已选照片数量。每次提议须确认，停止访问或锁屏会移除临时相册。" :
                            "只共享可见窗口标识和布局。停止或锁屏会撤回访问权限。") :
                         "仅本机同账户可申请，接入前需核对进程号。相册模式共享选中数量，改动逐次确认。"
                }
                Flow {
                    width:parent.width;spacing:8
                    WishButton {
                        objectName:"agent-host-read";text:"只读连接"
                        visible:!access.hosting;enabled:access.available
                        onClicked:windowActions.startHost(false)
                    }
                    WishButton {
                        objectName:"agent-host-layout";text:"允许提出布局建议"
                        visible:!access.hosting;enabled:access.available
                        onClicked:windowActions.startHost(true)
                    }
                    WishButton {
                        objectName:"agent-host-photos";text:"布局与临时相册"
                        visible:!access.hosting;enabled:access.available
                        onClicked:windowActions.startPhotoHost()
                    }
                    WishButton {
                        objectName:"agent-host-stop-settings";text:access.peer?"拒绝":"停止访问"
                        visible:access.hosting
                        onClicked:windowActions.stopHost()
                    }
                    WishButton {
                        id:pairButton
                        objectName:"agent-host-pair";primary:true
                        text:"允许接入  ·  PID "+access.peer
                        visible:access.peer>0
                        // Do not let a double click on a grant level also pair a caller.
                        enabled:visible && armedPeer===access.peer
                        property int armedPeer:0
                        onVisibleChanged: {
                            armedPeer=0
                            if(visible)armDelay.restart()
                            else armDelay.stop()
                        }
                        Timer {
                            id:armDelay;interval:650
                            onTriggered:if(pairButton.visible)pairButton.armedPeer=access.peer
                        }
                        onClicked:windowActions.approvePeer(armedPeer)
                    }
                }
            }
            Caption{text:"桌面控制";px:15;strong:true}
            Column {
                id: rows;width:parent.width;spacing:0
                Repeater {
                    model:[["wifi","无线网络"],["bluetooth","蓝牙"],["brightness","屏幕亮度"],["volume","输出音量"],["mute","静音"],["battery","电池"],["stage","台前调度"],["widgets","桌面小组件"],["keys","桌面操作"],["about","系统信息"]]
                    Item {
                        id:row;width:rows.width;height:43
                        property string key:modelData[0]
                        property string label:modelData[1]
                        readonly property bool isRadio:key==="wifi"||key==="bluetooth"
                        readonly property bool isRange:key==="brightness"||key==="volume"
                        readonly property bool available:key==="wifi"?systemServices.wifiAvailable:
                            key==="bluetooth"?systemServices.bluetoothAvailable:
                            key==="brightness"?systemServices.brightnessAvailable:
                            key==="volume"||key==="mute"?systemServices.volumeAvailable:key!=="battery"
                        readonly property string status:key==="wifi"?systemServices.wifiStatus:key==="bluetooth"?systemServices.bluetoothStatus:
                            key==="brightness"?systemServices.brightnessStatus:key==="volume"||key==="mute"?systemServices.volumeStatus:
                            key==="battery"?systemServices.batteryStatus:""
                        Column {
                            anchors.verticalCenter:parent.verticalCenter;width:parent.width*.4
                            Caption{width:parent.width;px:14;text:row.label}
                            Caption{
                                objectName:"settingsDevice_"+row.key
                                visible:row.key==="volume"&&row.available
                                text:visible?systemServices.outputName:"";width:parent.width
                                px:11;color:desk.muted
                            }
                        }
                        Row {
                            visible:row.isRange&&row.available;anchors.right:parent.right;anchors.verticalCenter:parent.verticalCenter;spacing:10
                            Slider {
                                id:slider;objectName:"settingsRange_"+row.key;width:Math.max(70,Math.min(180,row.width*.38));height:30
                                from:row.key==="brightness"?1:0;to:100;stepSize:1
                                Binding on value {
                                    when:!slider.pressed&&!releaseDelay.running
                                    restoreMode:Binding.RestoreNone
                                    value:Math.max(slider.from,row.key==="brightness"?systemServices.brightness:systemServices.volume)
                                }
                                Timer {id:releaseDelay;interval:230}
                                Accessible.name:row.label+(row.key==="volume"?" "+systemServices.outputName:"")
                                onMoved:{
                                    releaseDelay.restart()
                                    if(row.key==="brightness")systemServices.setBrightness(Math.round(value))
                                    else if(row.key==="volume")systemServices.setVolume(Math.round(value))
                                }
                                background:Rectangle {
                                    x:slider.leftPadding;y:slider.topPadding+slider.availableHeight/2-2.5;width:slider.availableWidth;height:5;radius:3;color:desk.hover
                                    Rectangle{height:parent.height;width:parent.width*slider.visualPosition;radius:3;color:desk.accent}
                                }
                                handle:Rectangle {
                                    x:slider.leftPadding+slider.visualPosition*(slider.availableWidth-width);y:slider.topPadding+(slider.availableHeight-height)/2
                                    width:15;height:15;radius:8;color:"#fff";border.color:slider.visualFocus?desk.accent:"#acb6c3";border.width:slider.visualFocus?2:1
                                }
                            }
                            Caption{width:38;height:30;horizontalAlignment:Text.AlignRight;text:slider.pressed||releaseDelay.running?Math.round(slider.value)+"%":row.status;px:12;color:desk.muted}
                        }
                        Caption {
                            visible:!row.available||row.isRadio
                            anchors.right:parent.right;anchors.verticalCenter:parent.verticalCenter
                            anchors.rightMargin:row.isRadio&&row.available?rowAction.width+10:0
                            text:row.status;width:Math.max(0,row.width*.66-anchors.rightMargin);horizontalAlignment:Text.AlignRight;color:desk.muted;px:13
                        }
                        WishButton {
                            id:rowAction
                            visible:!row.isRange&&row.available;width:Math.min(implicitWidth,row.width*.58);objectName:"settingsAction_"+row.key;implicitHeight:29;anchors.right:parent.right;anchors.verticalCenter:parent.verticalCenter
                            text:row.isRadio?((row.key==="wifi"?systemServices.wifi:systemServices.bluetooth)?"关闭":"开启"):row.key==="mute"?(systemServices.muted?"已开启":"已关闭"):row.key==="stage"?(desk.stage?"已开启":"已关闭"):row.key==="widgets"?"编辑小组件":row.key==="keys"?"键盘快捷键":"关于 tandem OS"
                            Accessible.name:row.label+" "+(row.isRadio?row.status+" ":"")+text
                            onClicked:{
                                if(row.key==="wifi")systemServices.setWifi(!systemServices.wifi)
                                else if(row.key==="bluetooth")systemServices.setBluetooth(!systemServices.bluetooth)
                                else if(row.key==="mute")systemServices.setMuted(!systemServices.muted)
                                else if(row.key==="stage")desk.toggleStage()
                                else if(row.key==="widgets"){desk.dismiss();desk.widgets.edit()}
                                else desk.showApp(row.key)
                            }
                        }
                        Rectangle{anchors.bottom:parent.bottom;width:parent.width;height:1;color:desk.line}
                    }
                }
            }
            DeviceSettings { width: parent.width }
        }
    }
    Component {
        id:accountPage
        Column {
            spacing:20
            RowLayout {
                width:parent.width;spacing:12
                WishButton {text:"返回";Accessible.name:"返回设置";onClicked:pane.accountOpen=false}
                Caption {text:"账户与登录";strong:true;px:18;Layout.fillWidth:true}
            }
            Rectangle {
                width:parent.width;height:accountContent.height+36
                radius:16;color:desk.paper;border.color:desk.line
                Column {
                    id:accountContent;x:18;y:18;width:parent.width-36;spacing:12
                    RowLayout {
                        width:parent.width;spacing:14
                        Rectangle {
                            width:46;height:46;radius:23;color:desk.dark?"#354f6d":"#dfeafa"
                            Caption {anchors.centerIn:parent;text:accountName.slice(0,1).toUpperCase();px:21;strong:true}
                        }
                        Column {
                            Layout.fillWidth:true;spacing:3
                            Caption {width:parent.width;text:accountName;px:18;strong:true}
                            Caption {width:parent.width;text:"本机账户";px:13;color:desk.muted}
                        }
                        WishButton {
                            visible:loginPreferences.hasTool && accountContent.width>=270
                            text:"更改密码";enabled:!loginPreferences.working;onClicked:loginPreferences.openTool(this)
                        }
                    }
                    WishButton {
                        visible:loginPreferences.hasTool && accountContent.width<270
                        text:"更改密码";enabled:!loginPreferences.working;onClicked:loginPreferences.openTool(this)
                    }
                    Caption {
                        width:parent.width;wrapMode:Text.Wrap;elide:Text.ElideNone;px:13;lineHeight:1.25;color:desk.muted
                        text:"开机登录和锁屏使用同一个密码。"+(loginPreferences.viewer?"查看器里的 F1 只显示初始密码。":"")
                    }
                }
                Connections {
                    target:loginPreferences
                    function onUnavailable(){desk.toast("无法打开系统密码工具，请稍后重试")}
                }
            }
            Column {
                spacing:12;width:parent.width
                Caption {text:"自动锁屏";px:16;strong:true}
                RowLayout {
                    width:parent.width;spacing:8
                    Repeater {
                        model:[1,5,15]
                        WishButton {
                            text:modelData+" 分钟";Layout.fillWidth:true;Layout.preferredWidth:1
                            primary:loginPreferences.minutes===modelData
                            Accessible.checkable:true;Accessible.checked:primary
                            onClicked:if(!loginPreferences.chooseMinutes(modelData))desk.toast("无法保存自动锁屏时间")
                        }
                    }
                }
                Caption {
                    width:parent.width;wrapMode:Text.Wrap;elide:Text.ElideNone;px:13;lineHeight:1.25;color:desk.muted
                    text:loginPreferences.minutes===loginPreferences.activeMinutes ?
                         "闲置 "+loginPreferences.activeMinutes+" 分钟后锁定屏幕。" :
                         "下次登录后生效。本次仍会在闲置 "+loginPreferences.activeMinutes+" 分钟后锁屏。"
                }
            }
            Column {
                spacing:7;width:parent.width
                RowLayout {
                    width:parent.width;spacing:10
                    Caption {
                        text:"本机助手与新图片任务";strong:true;px:16;Layout.fillWidth:true
                        wrapMode:Text.Wrap;elide:Text.ElideNone
                    }
                    WishButton {
                        id:planning
                        objectName:"settings-local-planning"
                        text:desk.localPlanning?"已开启":"已关闭"
                        primary:desk.localPlanning;enabled:desk.canChangePlanning
                        Accessible.name:"本机助手与新图片任务"
                        Accessible.checkable:true;Accessible.checked:desk.localPlanning
                        Accessible.description:planningHint.text
                        onClicked:desk.changePlanning(!desk.localPlanning)
                        onVisualFocusChanged:if(visualFocus)scroller.contentY=Math.max(0,scroller.contentHeight-scroller.height)
                    }
                }
                Caption {
                    id:planningHint;objectName:"settings-local-planning-detail"
                    width:parent.width;wrapMode:Text.Wrap;elide:Text.ElideNone;px:13;lineHeight:1.2;color:desk.muted
                    text:desk.planningBusy?"请先完成或取消当前操作，再更改此设置。":
                        "关闭后不能用助手下指令或新建图片任务。已有提醒照常，任务中心仍可查看和撤销。索引、清单交付和窗口访问单独管理。"
                }
            }
        }
    }
    Component {
        id:datePage
        Column {
            id:clockPage
            objectName:"settings-datetime"
            spacing:14
            property date now:new Date()
            readonly property var info:systemServices.timeInfo
            readonly property bool active:visible && !systemServices.locked
            readonly property int offset:-now.getTimezoneOffset()
            function padded(n){return (n<10?"0":"")+n}
            function value(key){
                if(info.available!==true)return "—"
                if(key==="Timezone")return info.Timezone || "未知"
                if(key==="NTP"){
                    if(info.CanNTP===false)return "系统未提供"
                    return info.NTP===true?"已启用":info.NTP===false?"已关闭":"未知"
                }
                return info.NTPSynchronized===true?"已同步":info.NTPSynchronized===false?"未同步":"未知"
            }
            Timer {interval:1000;repeat:true;running:clockPage.active;onTriggered:clockPage.now=new Date()}
            // NTPSynchronized can change without a PropertiesChanged signal.
            Timer {
                interval:30000;repeat:true;triggeredOnStart:true;running:clockPage.active
                onTriggered:systemServices.refreshTime()
            }
            Connections {
                target:systemServices;enabled:clockPage.active
                function onTimeSettingsChanged(){reread.restart()}
            }
            Timer {id:reread;interval:250;onTriggered:if(clockPage.active)systemServices.refreshTime()}
            RowLayout {
                width:parent.width;spacing:10
                WishButton {
                    objectName:"datetime-back";text:"返回";Accessible.name:"返回设置"
                    onClicked:pane.dateOpen=false
                }
                Caption {text:"日期与时间";strong:true;px:18;Layout.fillWidth:true}
                WishButton {
                    objectName:"datetime-refresh";enabled:!systemServices.timeBusy
                    text:enabled?"刷新":"读取中";onClicked:systemServices.refreshTime()
                }
            }
            Rectangle {
                width:parent.width;height:134;radius:16;color:desk.paper;border.color:desk.line
                Column {
                    anchors.centerIn:parent;spacing:3
                    Caption {
                        anchors.horizontalCenter:parent.horizontalCenter;color:desk.muted;px:14
                        text:Qt.formatDate(clockPage.now,"yyyy 年 M 月 d 日")+"  星期"+"日一二三四五六"[clockPage.now.getDay()]
                    }
                    Caption {
                        objectName:"datetime-clock";anchors.horizontalCenter:parent.horizontalCenter
                        text:Qt.formatTime(clockPage.now,"HH:mm:ss");px:clockPage.width<270?32:40;strong:true
                    }
                    Caption {
                        anchors.horizontalCenter:parent.horizontalCenter;px:13;color:desk.accent
                        text:"本地时间  UTC"+(clockPage.offset<0?"−":"+")+
                             clockPage.padded(Math.floor(Math.abs(clockPage.offset)/60))+":"+
                             clockPage.padded(Math.abs(clockPage.offset)%60)
                    }
                }
            }
            Column {
                width:parent.width
                Repeater {
                    model:[["Timezone","系统时区"],["NTP","网络校时 (NTP)"],["NTPSynchronized","系统时钟"]]
                    Item {
                        width:parent.width;height:Math.max(46,result.implicitHeight+18)
                        Caption {width:parent.width*.48;anchors.verticalCenter:parent.verticalCenter;text:modelData[1]}
                        Caption {
                            id:result;objectName:"datetime-"+modelData[0]
                            anchors.right:parent.right;anchors.verticalCenter:parent.verticalCenter
                            horizontalAlignment:Text.AlignRight;width:parent.width*.52
                            text:clockPage.value(modelData[0]);strong:true
                            wrapMode:Text.WrapAnywhere;elide:Text.ElideNone
                        }
                        Rectangle {anchors.bottom:parent.bottom;width:parent.width;height:1;color:desk.line}
                    }
                }
            }
            Caption {
                objectName:"datetime-status";width:parent.width;px:13;color:desk.muted
                wrapMode:Text.Wrap;elide:Text.ElideNone
                text:clockPage.info.available===undefined?"正在读取系统时间服务…":
                     !clockPage.info.available?"系统时间服务不可用。上方显示本机时钟，无法核实时区和同步状态。":
                     clockPage.info.NTP===true && clockPage.info.NTPSynchronized===false?
                        "网络校时已启用，系统时钟尚未同步。请检查网络连接后刷新。":
                        "校时状态由系统报告，每 30 秒刷新一次。"
            }
        }
    }
    Component {
        id:keys
        Column {
            spacing:5
            Repeater {
                model:pane.shortcuts
                Item {
                    readonly property bool stacked:keyLabel.implicitWidth+keyBox.width+8>width
                    width:parent.width;height:stacked?58:34
                    Caption{id:keyLabel;width:parent.width;height:parent.stacked?24:parent.height;px:14;text:modelData[0]}
                    Rectangle {
                        id:keyBox
                        x:parent.stacked?0:parent.width-width;y:parent.stacked?26:4
                        width:Math.max(38,keyText.implicitWidth+17);height:25;radius:5;color:desk.hover
                        Caption{id:keyText;anchors.centerIn:parent;px:12;text:modelData[1]}
                    }
                    Rectangle{width:parent.width;height:1;anchors.bottom:parent.bottom;color:desk.line}
                }
            }
        }
    }
    Component {
        id:about
        Column {
            spacing:14
            Row {spacing:12
                Image{width:50;height:50;source:desk.icon("launcher");sourceSize:Qt.size(100,100)}
                Caption{anchors.verticalCenter:parent.verticalCenter;text:"tandem OS";px:28;strong:true}
            }
            Caption{text:"原生桌面 · Qt Quick";px:16;strong:true}
            Text{width:parent.width;text:"手记、文件和许愿生成的窗口保存在这台设备上。";color:desk.muted;font.pixelSize:14;wrapMode:Text.WordWrap}
            WishButton{text:"打开许愿画室";onClicked:desk.showApp("studio")}
        }
    }
    Component {
        id:guide
        Column {
            spacing:15
            Text {width:parent.width;text:"在控制中心开启台前调度。当前窗口留在桌面，其他窗口缩到侧栏。点一下缩略图即可切换。";color:desk.ink;font.pixelSize:15;lineHeight:1.35;wrapMode:Text.WordWrap}
            Text {width:parent.width;text:"点击侧栏缩略图上的加号，可以让两个窗口并排工作。要移出当前窗口，请打开顶部的「窗口」菜单。";color:desk.muted;font.pixelSize:14;lineHeight:1.35;wrapMode:Text.WordWrap}
            WishButton{text:"打开控制中心";onClicked:desk.openPanel("controls")}
        }
    }
}
