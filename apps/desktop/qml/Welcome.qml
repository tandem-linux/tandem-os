import QtQuick 2.15
import QtQuick.Window 2.15
Item {
    id:welcome
    property real splash:startAnimation?1:0
    readonly property bool asking:!!desk.requestedPower
    readonly property bool open:desk.inWelcome||systemServices.locked
    readonly property string sleepTitle:systemServices.vmPause?"暂停虚拟机":"睡眠"
    readonly property bool logout:desk.requestedPower==="logout"
    readonly property string powerTitle:logout?"注销":desk.requestedPower==="suspend"?sleepTitle:desk.requestedPower==="reboot"?"重新启动":"关机"
    visible:splash>0||wall.opacity>0||asking
    enabled:visible
    function reveal(){
        if(reduceMotion)return
        welcome.splash=1;anim.restart()
    }
    function enter(){desk.inWelcome=false;desk.forceActiveFocus()}
    Component.onCompleted:if(startAnimation)show.start()
    Timer{id:show;interval:350;onTriggered:anim.start()}
    NumberAnimation{id:anim;target:welcome;property:"splash";to:0;duration:540;easing.type:Easing.OutCubic}
    MouseArea{anchors.fill:parent;acceptedButtons:Qt.AllButtons;onClicked:if(welcome.asking)desk.requestedPower=""}
    Item {
        id:wall;anchors.fill:parent
        opacity:welcome.open?1:0
        Behavior on opacity{enabled:!reduceMotion;NumberAnimation{duration:380;easing.type:Easing.OutCubic}}
        Image{
            anchors.fill:parent;fillMode:Image.PreserveAspectCrop;source:assetBase+"wallpaper-"+(desk.dark?"dark":"light")+".jpg"
            scale:1+(1-wall.opacity)*.045
        }
        Rectangle{anchors.fill:parent;gradient:Gradient{
            GradientStop{position:0;color:desk.dark?"#26051129":"#30557191"}
            GradientStop{position:.45;color:"#0508152a"}
            GradientStop{position:1;color:"#9809182d"}
        }}
        Row { x:32;y:24;spacing:10
            Mark{name:"brand";white:true;size:28}
            Caption{color:"white";text:"tandem OS";px:20;strong:true}
        }
        Caption{anchors.right:parent.right;anchors.rightMargin:32;y:26;color:"white";px:14;text:systemServices.batteryAvailable?systemServices.batteryStatus:""}
        Column{
            anchors.horizontalCenter:parent.horizontalCenter
            y:Math.max(45,parent.height*.105);spacing:0
            Text{anchors.horizontalCenter:parent.horizontalCenter;color:desk.dark?"#f1f7ff":"#213c5a";text:Qt.formatDate(desk.today,"M月d日")+"  星期"+"日一二三四五六"[desk.today.getDay()];font.pixelSize:Math.round(desk.clamp(desk.height*.03,18,32));font.weight:Font.Medium}
            Text{
                objectName:"welcome-clock";anchors.horizontalCenter:parent.horizontalCenter
                font.pixelSize:Math.round(desk.clamp(desk.height*.183,75,189));font.weight:Font.DemiBold
                font.letterSpacing: -desk.clamp(desk.height*.183,75,189)*.055;text:Qt.formatTime(desk.today,"hh:mm")
                color:desk.dark?"#eef5ff":"#223e5f";opacity:.94
            }
            Rectangle {
                anchors.horizontalCenter:parent.horizontalCenter;visible:!!weather.text&&desk.height>620
                width:weather.width+34;height:34;radius:17;color:desk.dark?"#46182944":"#70f1f7ff";border.color:"#35ffffff"
                Caption {id:weather;anchors.centerIn:parent;text:desk.widgets.weatherSummary||"";color:desk.dark?"white":"#1a3453";strong:true}
            }
        }
        Column {
            visible:!systemServices.locked;spacing:9
            anchors.horizontalCenter:parent.horizontalCenter
            anchors.bottom:parent.bottom;anchors.bottomMargin:desk.height*.085
            Rectangle {width:68;height:68;radius:34;color:"#c7e4f1ff";anchors.horizontalCenter:parent.horizontalCenter;border.color:"#ceffffff";border.width:2
                Caption {text:accountName.charAt(0).toUpperCase();strong:true;color:"#2c4b70";px:28;anchors.centerIn:parent;visible:photo.status!==Image.Ready}
                Image {id:photo;anchors.centerIn:parent;visible:status===Image.Ready;source:avatarSource;width:46;height:46;fillMode:Image.PreserveAspectFit}
            }
            Caption {text:accountName;px:20;strong:true;color:"white";anchors.horizontalCenter:parent.horizontalCenter}
            Rectangle {
                width:180;height:41;radius:21;anchors.horizontalCenter:parent.horizontalCenter;color:go.containsMouse?"#eaffffff":"#b9ffffff";border.color:"#aaffffff"
                Caption{anchors.centerIn:parent;text:"进入桌面   →";px:15;color:"#203852";strong:true}
                MouseArea{id:go;objectName:"enterDesktop";anchors.fill:parent;hoverEnabled:true;onClicked:welcome.enter()}
            }
            Caption{text:"欢迎页  ·  当前会话未锁定";px:12;color:"#edf4fb";anchors.horizontalCenter:parent.horizontalCenter}
        }
        Row {x:26;y:parent.height-60;spacing:9
            TileButton{objectName:"welcome-lock";symbol:"lock";base:"#66091429";over:"#aa091429";fg:"white";text:"锁屏";enabled:systemServices.lockAvailable;onClicked:desk.lockScreen()}
            TileButton{text:welcome.sleepTitle;base:"#66091429";over:"#aa091429";fg:"white";enabled:systemServices.canSuspend;onClicked:desk.askPower("suspend")}
        }
        Row {anchors.right:parent.right;anchors.rightMargin:26;y:parent.height-60;spacing:9
            TileButton{text:"重新启动";base:"#66091429";over:"#aa091429";fg:"white";enabled:systemServices.canReboot;onClicked:desk.askPower("reboot")}
            TileButton{text:"关机";base:"#66091429";over:"#aa091429";fg:"white";enabled:systemServices.canPowerOff;onClicked:desk.askPower("poweroff")}
        }
        Shortcut{sequence:"Return";enabled:desk.inWelcome&&!welcome.asking;onActivated:welcome.enter()}
    }
    Rectangle {
        anchors.fill:parent;opacity:welcome.splash;visible:opacity>0;color:desk.dark?"#0e1a2d":"#eff5fb"
        Column {
            anchors.centerIn:parent;spacing:10;scale:.98+(1-welcome.splash)*.13
            Mark{name:"brand";size:74;anchors.horizontalCenter:parent.horizontalCenter}
            Caption{strong:true;px:27;text:"tandem OS"}
        }
    }
    Rectangle {
        id:decision
        anchors.fill:parent;visible:welcome.asking;color:"#75051324"
        property var previousFocus:null
        property bool confirmSelected:false
        onVisibleChanged:{
            if(visible && desk.requestedPower==="logout"){
                previousFocus=Window.activeFocusItem
                confirmSelected=false
                forceActiveFocus()
            }else if(!visible && previousFocus){
                if(Window.active && !systemServices.locked && previousFocus.visible && previousFocus.enabled)
                    previousFocus.forceActiveFocus()
                previousFocus=null
            }
        }
        // Keep desktop shortcuts and the underlying editor out of the dialog.
        // A repeated Return from the menu must never confirm a logout.
        Keys.onShortcutOverride: function(event){if(welcome.logout)event.accepted=true}
        Keys.onPressed: function(event){
            if(!welcome.logout)return
            event.accepted=true
            if(event.isAutoRepeat)return
            if(event.key===Qt.Key_Escape)desk.requestedPower=""
            else if(event.key===Qt.Key_L && event.modifiers===(Qt.ControlModifier|Qt.AltModifier))desk.lockScreen()
            else if(event.key===Qt.Key_Tab || event.key===Qt.Key_Backtab)confirmSelected=!confirmSelected
            else if(event.key===Qt.Key_Space && !event.modifiers){
                if(confirmSelected)desk.confirmLogout()
                else desk.requestedPower=""
            }
        }
        MouseArea{anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true;onClicked:desk.requestedPower=""}
        Rectangle {
            anchors.centerIn:parent;width:Math.min(362,parent.width-24);height:182;color:desk.paper;radius:22
            MouseArea{anchors.fill:parent}
            Caption{x:24;y:23;width:parent.width-48;strong:true;px:22
                text:welcome.logout?"注销 "+accountName+"？":"确认"+welcome.powerTitle+"？"}
            Caption {
                x:24;y:66;width:parent.width-48;px:14;color:desk.muted
                wrapMode:Text.Wrap;elide:Text.ElideNone
                text:welcome.logout?"这会关闭当前会话中的应用并返回登录页。请先保存工作。":
                     desk.requestedPower!=="suspend"?"将影响整台电脑。请先保存所有工作。":
                     systemServices.vmPause?"先锁定屏幕，再暂停虚拟机。按 F2 恢复。":
                     systemServices.lockBeforeSleep?"将先锁定屏幕，锁定成功后才会请求睡眠。":"将请求系统进入睡眠。"
            }
            Row {anchors.right:parent.right;anchors.rightMargin:22;y:119;spacing:9
                TileButton{objectName:welcome.logout?"logout-cancel":""
                    width:87;height:39;text:"取消";base:desk.hover;selected:welcome.logout&&!decision.confirmSelected
                    onClicked:desk.requestedPower=""}
                TileButton{objectName:welcome.logout?"logout-confirm":""
                    width:112;height:39;selected:!welcome.logout||decision.confirmSelected
                    base:desk.hover;text:welcome.powerTitle
                    onClicked:{
                        if(welcome.logout)return desk.confirmLogout()
                        var op=desk.requestedPower
                        desk.requestedPower="";desk.saveSession();systemServices.power(op,desk.dark)
                    }}
            }
        }
    }
    Shortcut{sequence:"Esc";enabled:welcome.asking||desk.inWelcome;onActivated:if(welcome.asking)desk.requestedPower="";else welcome.enter()}
}
