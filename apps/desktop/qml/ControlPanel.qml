import QtQuick 2.15
import QtQuick.Controls 2.15

Item {
    id: panel
    objectName: "controlCenter"

    function size(ratio, min, max) {
        return Math.round(Math.max(min,Math.min(desk.width*ratio,max)))
    }
    readonly property int paddingX: Math.round(width*.09)
    readonly property int paddingY: size(.017,18,28)
    readonly property int lineH: size(.0313,38,50)
    readonly property int headingSize: size(.0164,20,26)
    readonly property int headingH: Math.max(32,Math.ceil(headingSize*1.45))
    readonly property int marginY: size(.007,8,11)
    readonly property int textSize: size(.0112,15,18)
    readonly property int detailSize: size(.0098,13,16)
    readonly property color highlight: desk.dark?"#b9bada":"#5f7d9e"

    x: desk.width-width-size(.014,13,25)
    y: desk.barH+size(.0145,13,23)
    width: size(.28,345,448)
    readonly property int compactHeight: Math.round(width*.725)
    property bool expanded: false
    readonly property color blue: desk.dark ? "#3e72be" : "#3474d0"
    property string detail:""
    property Item returnTo
    function toggle(kind,on) {
        if (!visible || systemServices.locked) return
        if (kind==="wifi") systemServices.setWifi(!on)
        else if (kind==="bluetooth") systemServices.setBluetooth(!on)
    }
    function open(kind,button) {
        if (!visible || systemServices.locked) return
        if (detail && detail!==kind) results.release()
        returnTo=button||null
        detail=kind
        scroll.contentY=0
        goBack.forceActiveFocus()
        if (kind==="audio") results.scan(kind)
    }
    function back() {
        results.release()
        detail=""
        if (returnTo && visible) returnTo.forceActiveFocus()
        returnTo=null
    }
    height: detail ? Math.min(desk.dockY-y-8,Math.max(compactHeight,details.desired)) : compactHeight+(expanded?84:0)
    Behavior on height { enabled: panel.visible && !reduceMotion;NumberAnimation{duration:160;easing.type:Easing.OutCubic} }

    property real progress: 1
    Timer {
        interval:2000;repeat:true
        running:panel.visible && !panel.detail && !systemServices.locked
        onTriggered:systemServices.refreshAudio()
    }
    onVisibleChanged: {
        enter.stop()
        if (visible) systemServices.refresh()
        else { if(detail)back(); expanded=false }
        if (visible && !(typeof reduceMotion !== "undefined" && reduceMotion)) enter.start()
        else progress=1
    }
    NumberAnimation {
        id:enter;target:panel;property:"progress";from:0;to:1
        duration:185;easing.type:Easing.OutCubic
    }
    opacity:progress
    transform:Scale {
        origin.x:panel.width*.91;origin.y:0
        xScale:.935+.065*panel.progress
        yScale:xScale
    }
    Glass {
        desktopSurface:true

        anchors.fill:parent; texture: desk.overlayMap
        offsetX:panel.x;offsetY:panel.y
        pointerX:desk.dark ? -1 : desk.clamp(desk.controlsX-panel.x,64,panel.width-64)
        radius:panel.size(.0253,29,40); polish:1
        tint:desk.dark?"#981d2b40":"#adedebeb"; blur:26;shade:1.18
    }
    MouseArea { anchors.fill: parent; acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true }
    Column {
        id: content
        visible:!panel.detail
        x:panel.paddingX+1; y:panel.paddingY+1; width:panel.width-x-panel.paddingX+2
        Item {
            width:content.width;height:Math.round(panel.compactHeight*.322)-panel.paddingY-3-panel.lineH/2
            Caption { y:-3;text:"控制中心";px:panel.headingSize;strong:true;height:panel.headingH;font.weight:Font.Bold;font.letterSpacing:-.5 }
            TileButton {
                objectName:"control-more"
                Accessible.name:panel.expanded?"收起快捷操作":"更多快捷操作"
                width:36;height:32;radius:12;activeFocusOnTab:true
                anchors.right:parent.right;y:Math.round((panel.headingH-height)/2)
                base:activeFocus||panel.expanded?desk.hover:"transparent"
                Row {anchors.centerIn:parent;spacing:3
                    Repeater {model:3;Rectangle {width:4;height:4;radius:2;color:desk.dark?"#cfd7e6":"#435368"}}
                }
                Keys.onReturnPressed:clicked()
                Keys.onSpacePressed:clicked()
                onClicked:panel.expanded=!panel.expanded
            }
            TileButton {
                objectName:"controlSettings";visible:panel.expanded
                Accessible.name:"系统设置";symbol:"settings";width:32;height:32;radius:16
                anchors.rightMargin:42
                anchors.right:parent.right;y:Math.round((panel.headingH-height)/2)
                onClicked:desk.showApp("settings")
            }
        }
        Repeater {
            model:["wifi","bluetooth"]
            Item {
                id:connection
                readonly property bool wireless: modelData==="wifi"
                readonly property bool on: wireless ? systemServices.wifi : systemServices.bluetooth
                readonly property string title: wireless ? "无线网络" : "蓝牙"
                readonly property string status: wireless ? systemServices.wifiStatus : systemServices.bluetoothStatus
                width:content.width;height:panel.lineH
                TileButton {
                    id:radio
                    objectName:"control-"+modelData
                    x:-4;width:40;height:parent.height;radius:15
                    base:activeFocus?desk.hover:"transparent"
                    enabled:connection.wireless ? systemServices.wifiAvailable : systemServices.bluetoothAvailable
                    activeFocusOnTab:true
                    Accessible.name:connection.title+"开关"
                    Accessible.role:Accessible.CheckBox
                    Accessible.checked:connection.on
                    Rectangle {
                        anchors.centerIn:parent;width:32;height:32;radius:16
                        color:connection.on ? panel.blue : desk.dark?"#20e6edff":"#30ffffff"
                        border.width:1;border.color:radio.activeFocus ? desk.ink : "#30ffffff"
                        Behavior on color {enabled:!reduceMotion;ColorAnimation{duration:130}}
                        Mark {anchors.centerIn:parent;name:modelData;size:20;white:connection.on}
                    }
                    Keys.onReturnPressed:clicked()
                    Keys.onSpacePressed:clicked()
                    onClicked:if(enabled)panel.toggle(modelData,connection.on)
                }
                TileButton {
                    id:expand
                    objectName:"control-"+modelData+"-details"
                    x:40;width:parent.width-x+9;height:parent.height-2;radius:12
                    anchors.verticalCenter:parent.verticalCenter
                    activeFocusOnTab:true
                    base:activeFocus?desk.hover:"transparent"
                    Accessible.name:connection.title+"详情，"+connection.status
                    Caption {
                        id:label;x:8;anchors.verticalCenter:parent.verticalCenter
                        text:connection.title;px:panel.textSize;strong:true
                    }
                    Caption {
                        anchors.left:label.right;anchors.leftMargin:10
                        anchors.right:chevron.left;anchors.rightMargin:6
                        anchors.verticalCenter:parent.verticalCenter
                        text:connection.status;horizontalAlignment:Text.AlignRight
                        px:panel.detailSize;color:desk.muted
                    }
                    Mark {
                        id:chevron;anchors.right:parent.right;anchors.rightMargin:6
                        anchors.verticalCenter:parent.verticalCenter;name:"right";size:14;opacity:.75
                    }
                    Keys.onSpacePressed:clicked()
                    Keys.onReturnPressed:clicked()
                    Keys.onRightPressed:clicked()
                    onClicked:panel.open(modelData,expand)
                }
            }
        }
        Item {
            width:content.width;height:2*panel.marginY+1
            Rectangle {width:parent.width;height:1;y:panel.marginY;color:desk.line}
        }
        Repeater {
            model:2
            Item {
                id: slider
                width:content.width;height:panel.lineH
                objectName:index===0?"controlBrightness":"controlVolume"
                readonly property int minimum:index===0?1:0
                readonly property bool available:index===0?systemServices.brightnessAvailable:systemServices.volumeAvailable
                readonly property string status:index===0?systemServices.brightnessStatus:systemServices.volumeStatus
                readonly property int actual:index===0?systemServices.brightness:systemServices.volume
                readonly property int value:gesture.pressed||releaseDelay.running?preview:actual
                property int preview:0
                enabled:available
                Timer {id:releaseDelay;interval:230}
                property real fraction:Math.max(0,Math.min(1,(value-minimum)/(100-minimum)))
                function update(amount){
                    var n=Math.max(minimum,Math.min(100,Math.round(amount)))
                    if(!available) return
                    preview=n
                    releaseDelay.restart()
                    if(index===0) systemServices.setBrightness(n)
                    else systemServices.setVolume(n)
                }
                activeFocusOnTab:true
                Accessible.role:Accessible.Slider
                Accessible.name:sliderLabel.text+" "+(index===1?systemServices.outputName+" ":"")+status
                Accessible.onIncreaseAction:update(value+1)
                Accessible.onDecreaseAction:update(value-1)
                Keys.onLeftPressed:update(value-1)
                Keys.onRightPressed:update(value+1)
                Keys.onPressed: {
                    if(event.key===Qt.Key_Home){update(minimum);event.accepted=true}
                    else if(event.key===Qt.Key_End){update(100);event.accepted=true}
                }
                Mark {
                    x:-1;anchors.verticalCenter:parent.verticalCenter;size:23;name:index===0?"sun":"speaker"
                    Rectangle {
                        visible:index===1&&systemServices.muted
                        anchors.centerIn:parent;rotation:45;width:2;height:24;radius:1;color:desk.ink
                    }
                }
                MouseArea {
                    visible:index===1;objectName:"controlMute";width:35;height:parent.height
                    cursorShape:Qt.PointingHandCursor
                    Accessible.name:systemServices.muted?"解除静音":"静音"
                    Accessible.role:Accessible.Button
                    Accessible.onPressAction:systemServices.setMuted(!systemServices.muted)
                    onClicked:systemServices.setMuted(!systemServices.muted)
                }
                Caption {
                    id:sliderLabel
                    x:47;anchors.verticalCenter:parent.verticalCenter
                    text:index===0?"亮度":"音量";px:panel.textSize
                }
                Item {
                    id: rail
                    visible:index===0 || slider.available
                    x:Math.round(panel.width*.263);width:parent.width-x-61;height:parent.height
                    opacity: slider.available ? 1 : .46
                    Rectangle {
                        anchors.verticalCenter:parent.verticalCenter
                        width:parent.width;height:6;radius:3;color:desk.dark?"#55657d":"#a5adba"
                        Rectangle {visible:slider.available;height:6;radius:3;color:panel.highlight;width:parent.width*slider.fraction}
                        Item {
                            visible:slider.available;x:parent.width*slider.fraction-7.5
                            width:15;height:15;anchors.verticalCenter:parent.verticalCenter
                            scale:gesture.pressed ? 1.1:1
                            Behavior on scale {NumberAnimation {duration:100}}
                            Rectangle {width:17;height:17;x:-1;y:0;radius:8.5;color:"#33163758"}
                            Rectangle {
                                anchors.fill:parent;radius:9;color:"white"
                                border.width:1;border.color:slider.activeFocus?desk.accent:"#33a4adba"
                            }
                        }
                    }
                    MouseArea {
                        id:gesture
                        anchors.fill:parent
                        cursorShape:Qt.PointingHandCursor;preventStealing:true
                        function moveTo(position){
                            slider.update(slider.minimum+(100-slider.minimum)*position/width)
                        }
                        onPressed:moveTo(mouse.x)
                        onPositionChanged:if(pressed)moveTo(mouse.x)
                        onWheel:{slider.update(slider.value+wheel.angleDelta.y/60);wheel.accepted=true}
                    }
                }
                Caption {
                    z:1
                    anchors.right:parent.right;anchors.verticalCenter:parent.verticalCenter
                    text:slider.available?(index===1&&systemServices.muted?"静音":slider.value+"%"):
                         index===1?slider.status:"—"
                    Accessible.name:slider.status
                    color:desk.dark?"#cfd7e6":"#435368";px:panel.detailSize
                }
                TileButton {
                    id:outputPicker;objectName:"control-audio-details"
                    visible:index===1 && slider.available
                    width:74;height:parent.height-4;radius:12
                    anchors.right:parent.right;anchors.rightMargin:-25;anchors.verticalCenter:parent.verticalCenter
                    base:activeFocus?desk.hover:"transparent";activeFocusOnTab:true
                    Accessible.name:"音频输出，"+systemServices.outputName
                    Mark {
                        anchors.right:parent.right;anchors.rightMargin:4;anchors.verticalCenter:parent.verticalCenter
                        name:"right";size:14;opacity:.75
                    }
                    onClicked:panel.open("audio",outputPicker)
                    Keys.onReturnPressed:clicked()
                    Keys.onSpacePressed:clicked()
                }
            }
        }
        Item {height:16;width:1}
        Row {
            visible:panel.expanded && panel.height>=panel.compactHeight+80
            width:content.width;spacing:9
            Repeater {
                model:["stage","widgets","moon"]
                Rectangle {
                    id:tool
                    objectName:"control-"+modelData
                    property bool chosen:index===0?desk.stage:index===2?desk.dark:false
                    function activate(){
                        if(index===0)desk.toggleStage()
                        else if(index===1){desk.dismiss();desk.widgets.edit()}
                        else desk.toggleTheme()
                    }
                    width:(content.width-18)/3;height:68;radius:16
                    color:chosen?"#466a99":desk.dark?"#13f0f5ff":"#5cffffff"
                    border.color:activeFocus?desk.accent:desk.dark?"#1cffffff":"#4dffffff"
                    border.width:1
                    scale:buttonMouse.pressed ? .976:buttonMouse.containsMouse?1.025:1
                    Behavior on scale {NumberAnimation{duration:120;easing.type:Easing.OutCubic}}
                    Behavior on color {ColorAnimation{duration:160}}
                    activeFocusOnTab:true
                    Accessible.name:toolLabel.text
                    Accessible.role:Accessible.Button
                    Accessible.onPressAction:activate()
                    Keys.onReturnPressed:activate()
                    Keys.onSpacePressed:activate()
                    Mark {anchors.horizontalCenter:parent.horizontalCenter;y:11;size:22;name:modelData;white:tool.chosen}
                    Caption {
                        id:toolLabel
                        anchors.horizontalCenter:parent.horizontalCenter;y:39;height:18
                        px:13;color:tool.chosen?"white":desk.ink
                        text:["台前调度","小组件","深色模式"][index]
                    }
                    MouseArea {
                        id:buttonMouse
                        anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
                        onClicked:tool.activate()
                    }
                }
            }
        }
    }
    Item {
        id:details
        visible:!!panel.detail
        x:Math.round(panel.paddingX*.76);y:panel.paddingY-2
        width:panel.width-2*x
        height:Math.max(0,panel.height-y-panel.paddingY)
        readonly property bool wifi:panel.detail==="wifi"
        readonly property bool audio:panel.detail==="audio"
        readonly property string title:audio?"音频输出":wifi?"无线网络":"蓝牙"
        readonly property bool available:audio || (wifi ? systemServices.wifiAvailable : systemServices.bluetoothAvailable)
        readonly property bool on:audio ? systemServices.volumeAvailable : wifi ? systemServices.wifi : systemServices.bluetooth
        readonly property string status:audio ? (systemServices.outputName || systemServices.volumeStatus) :
                                         wifi ? systemServices.wifiStatus : systemServices.bluetoothStatus
        readonly property int desired:scroll.y+Math.max(42,results.height)+2*panel.paddingY
        TileButton {
            id:goBack;objectName:"control-back"
            width:36;height:36;radius:18;symbol:"left";symbolSize:18
            base:activeFocus?desk.hover:"transparent";activeFocusOnTab:true
            Accessible.name:"返回控制中心"
            onClicked:panel.back()
            Keys.onReturnPressed:clicked()
            Keys.onSpacePressed:clicked()
        }
        Caption {
            anchors.horizontalCenter:parent.horizontalCenter;anchors.verticalCenter:goBack.verticalCenter
            px:panel.headingSize-3;strong:true;text:details.title
        }
        TileButton {
            objectName:"control-open-settings";anchors.right:parent.right
            width:36;height:36;radius:18;symbol:"settings";symbolSize:20
            base:activeFocus?desk.hover:"transparent";activeFocusOnTab:true
            Accessible.name:"打开系统设置"
            onClicked:desk.showApp("settings")
            Keys.onReturnPressed:clicked()
            Keys.onSpacePressed:clicked()
        }
        Rectangle {
            id:summary;y:goBack.height+12;width:parent.width;height:58;radius:17
            color:desk.dark?"#17000000":"#70ffffff"
            border.color:desk.dark?"#1dffffff":"#71ffffff"
            Rectangle {
                x:12;anchors.verticalCenter:parent.verticalCenter;width:34;height:34;radius:17
                color:details.on?panel.blue:desk.hover
                Mark {anchors.centerIn:parent;name:details.audio?"speaker":panel.detail;size:21;white:details.on}
            }
            Caption {
                anchors.left:parent.left;anchors.leftMargin:56
                anchors.right:details.audio?parent.right:power.left;anchors.rightMargin:12
                anchors.verticalCenter:parent.verticalCenter
                px:panel.textSize-1;strong:true;text:details.status;textFormat:Text.PlainText
            }
            TileButton {
                id:power;objectName:"control-detail-switch"
                anchors.right:parent.right;anchors.rightMargin:9;anchors.verticalCenter:parent.verticalCenter
                width:54;height:38;radius:18
                visible:!details.audio && details.available;activeFocusOnTab:true
                Accessible.name:details.title+"开关";Accessible.role:Accessible.CheckBox
                Accessible.checked:details.on
                Rectangle {
                    anchors.centerIn:parent;width:44;height:25;radius:13
                    color:details.on?panel.blue:desk.dark?"#43607a":"#adbbcc"
                    border.color:power.activeFocus?desk.ink:"transparent"
                    Rectangle {
                        width:21;height:21;radius:11;color:"white";y:2;x:details.on?21:2
                        Behavior on x {enabled:!reduceMotion;NumberAnimation{duration:140;easing.type:Easing.OutCubic}}
                    }
                }
                Keys.onReturnPressed:clicked()
                Keys.onSpacePressed:clicked()
                onClicked:if(visible)panel.toggle(panel.detail,details.on)
            }
        }
        Caption {
            x:4;y:summary.y+summary.height+13;height:32
            px:panel.textSize-1;strong:true;text:details.audio?"输出设备":details.wifi?"附近网络":"附近设备"
        }
        WishButton {
            id:scan;objectName:"control-scan"
            anchors.right:parent.right;y:summary.y+summary.height+13
            visible:(details.audio||details.on)&&details.available&&!results.elsewhere
            enabled:results.canSearch
            text:results.busy?"请稍候…":details.audio?"刷新":results.page?"重新扫描":"扫描"
            implicitHeight:32
            onClicked:if(visible&&enabled){scroll.contentY=0;results.scan(panel.detail)}
        }
        Flickable {
            id:scroll
            x:4;y:scan.y+scan.height+8
            width:parent.width-5;height:Math.max(0,parent.height-y)
            clip:true;contentWidth:width
            contentHeight:results.height+6;boundsBehavior:Flickable.StopAtBounds
            ScrollBar.vertical:ScrollBar {policy:ScrollBar.AsNeeded}
            DeviceSettings {
                id:results;width:scroll.width-9
                singlePage:panel.detail||"wifi"
                Caption {
                    visible:!results.page
                    text:results.elsewhere?"设备列表已在设置中打开。收起列表后可在这里扫描。":
                        details.audio?"点「刷新」查看输出设备。":
                        !details.available?"请检查设备或系统服务。":
                        !details.on?"开启"+details.title+"后即可查找。":
                        details.wifi?"点「扫描」连接附近网络，或断开当前连接。":"点「扫描」查找、连接或断开蓝牙设备。"
                    width:parent.width;px:13;color:desk.muted;wrapMode:Text.Wrap;elide:Text.ElideNone
                }
            }
        }
    }
}
