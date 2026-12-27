import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Window 2.15

// The greeter supplies the models and handles authentication and power requests.
Rectangle {
    id: screen
    width:Screen.width; height:Screen.height
    color:"#122439"
    property date now:new Date()
    property bool night:config.Theme==="dark" || (config.Theme!=="light" && (now.getHours()<7 || now.getHours()>=19))
    property bool busy:false
    property string warning:""
    property string pending:""
    // SDDM's Wayland keyboard backend can leave capsLock at its initial
    // value. Use a local hint until the backend reports a real transition.
    readonly property bool reportedCaps:!!keyboard.capsLock
    property bool capsReported:false
    property bool checkCase:false
    onReportedCapsChanged:{capsReported=true;checkCase=false}
    Keys.onPressed: function(event){
        if(event.key===Qt.Key_CapsLock && !event.isAutoRepeat && !screen.capsReported)
            screen.checkCase=!screen.checkCase
    }
    readonly property bool available:!busy && !pending
    readonly property real unit:Math.min(width/390,height/460,1.4,Math.max(.83,height/900))
    readonly property real fieldY:height-Math.max(110*unit,height*.127)
    readonly property bool narrow:width<550

    function focusInput(){
        if(account.text.trim())secret.forceActiveFocus()
        else account.forceActiveFocus()
    }
    function login(){
        if(!available)return
        if(!account.text.trim()){account.forceActiveFocus();return}
        if(desktops.currentIndex<0 || desktops.currentIndex>=desktops.count){
            warning="未找到可用会话";return
        }
        warning="";busy=true
        sddm.login(account.text.trim(),secret.text,desktops.currentIndex)
        secret.clear()
    }
    function power(action){
        if(busy)return
        secret.clear()
        if(!pending){pending=action;return}
        var approved=pending
        pending=""
        focusInput()
        if(action!=="确认"+approved)return
        if(approved==="睡眠" && config.PowerMode!=="session-only" && sddm.canSuspend)sddm.suspend()
        else if(approved==="重新启动" && sddm.canReboot)sddm.reboot()
        else if(approved==="关机" && sddm.canPowerOff)sddm.powerOff()
    }
    Timer{interval:1000;running:true;repeat:true;onTriggered:screen.now=new Date()}
    Shortcut{sequence:"Esc";enabled:!!screen.pending;onActivated:screen.power("取消")}
    Connections{
        target:sddm
        function onLoginFailed(){
            screen.busy=false;secret.clear()
            screen.warning="登录失败，请检查用户名和密码"
            screen.focusInput()
        }
        function onLoginSucceeded(){secret.clear()}
    }
    Image{anchors.fill:parent;fillMode:Image.PreserveAspectCrop;source:screen.night?"wallpaper-dark.jpg":"wallpaper-light.jpg"}
    Rectangle{anchors.fill:parent;gradient:Gradient{
        GradientStop{position:0;color:"#4a061124"}
        GradientStop{position:.23;color:"#57071326"}
        GradientStop{position:.49;color:"#17060e21"}
        GradientStop{position:.79;color:"#6e060f1f"}
        GradientStop{position:1;color:"#90060d1c"}
    }}
    component Pill: Button {
        height:34; width:implicitContentWidth+26
        opacity:enabled?1:.52
        background:Rectangle{
            radius:height/2;color:parent.hovered?"#b5263f5c":"#780b2039"
            border.width:parent.visualFocus?2:1;border.color:parent.visualFocus?"white":"#38ffffff"
        }
        contentItem:Text{
            text:parent.text;textFormat:Text.PlainText;color:"white";font.pixelSize:14
            horizontalAlignment:Text.AlignHCenter;verticalAlignment:Text.AlignVCenter
        }
    }
    Pill{
        anchors.right:parent.right;anchors.rightMargin:16;y:14
        text:screen.night?"浅色外观":"深色外观";enabled:screen.available
        onClicked:{screen.night=!screen.night;screen.focusInput()}
    }
    Item{
        x:parent.width/2;y:parent.height*.118
        scale:screen.unit;transformOrigin:Item.TopLeft
        Text{
            anchors.centerIn:parent;text:Qt.formatDate(screen.now,"M月d日")+"  星期"+"日一二三四五六"[screen.now.getDay()]
            font.pixelSize:23;font.weight:Font.Medium;color:"white"
            style:Text.Raised;styleColor:"#33040a16"
        }
        Text{
            anchors.centerIn:parent;anchors.verticalCenterOffset:88
            font.family:"DejaVu Sans";font.pixelSize:127;font.bold:true;font.letterSpacing:-7.5
            text:Qt.formatTime(screen.now,"hh:mm");color:"white";style:Text.Raised;styleColor:"#39040a16"
        }
    }
    // Let Qt resolve the public name role of SDDM's filtered user model.
    ComboBox{id:users;visible:false;model:userModel;textRole:"name"}
    Item{
        x:parent.width/2;y:screen.fieldY
        scale:screen.unit;transformOrigin:Item.TopLeft
        Canvas{
            x:-40;y:-159;width:80;height:80
            onPaint:{
                var c=getContext("2d")
                c.save();c.translate(40,40)
                c.beginPath();c.arc(0,0,37,0,2*Math.PI);c.clip()
                var sky=c.createLinearGradient(-10,-36,5,25)
                sky.addColorStop(0,"#428ada");sky.addColorStop(.66,"#f0c9b3");sky.addColorStop(1,"#f5b8a0")
                c.fillStyle=sky;c.fillRect(-40,-40,80,80)
                c.beginPath();c.arc(12,-11,8,0,2*Math.PI);c.fillStyle="#fff5d1";c.fill()
                c.beginPath();c.moveTo(-42,12);c.lineTo(-13,-12);c.lineTo(8,9);c.lineTo(27,-4)
                c.lineTo(44,7);c.lineTo(44,44);c.lineTo(-42,44);c.fillStyle="#5273ab";c.fill()
                c.beginPath();c.moveTo(-44,-3);c.bezierCurveTo(-17,7,-5,18,44,23)
                c.lineTo(42,44);c.lineTo(-42,44);c.fillStyle="#264a82";c.fill()
                c.beginPath();c.moveTo(-27,38);c.bezierCurveTo(-9,15,16,12,42,4)
                c.lineTo(42,44);c.lineTo(-27,44);c.fillStyle="#132952";c.fill()
                c.restore()
                c.beginPath();c.arc(40,40,37,0,2*Math.PI);c.strokeStyle="#c2ffffff";c.lineWidth=1.65;c.stroke()
            }
        }
        TextField{
            id:account;objectName:"account";x:-145;y:-75;width:290;height:42
            enabled:screen.available;maximumLength:128;selectByMouse:true
            placeholderText:"输入用户名";placeholderTextColor:"#ebffffff";color:"white"
            horizontalAlignment:activeFocus?TextInput.AlignLeft:TextInput.AlignHCenter
            leftPadding:activeFocus?17:5;rightPadding:5;font.pixelSize:activeFocus?18:22;font.weight:Font.DemiBold
            Accessible.name:"用户名"
            background:Rectangle{radius:21;visible:account.activeFocus||!account.text;color:"#990b2039";border.color:"#b0ffffff"}
            onTextEdited:{secret.clear();screen.warning=""}
            onAccepted:if(text.trim())secret.forceActiveFocus()
            KeyNavigation.tab:secret
        }
        Rectangle{
            x:-145;y:-24;width:290;height:48;radius:24;color:"#980f213a"
            border.color:screen.warning?"#ffb3a4":secret.activeFocus?"#edffffff":"#98ffffff"
            border.width:secret.activeFocus?2:1
            Canvas{
                x:16;y:12;width:24;height:24
                onPaint:{
                    var c=getContext("2d")
                    c.strokeStyle="white";c.lineWidth=1.7;c.lineJoin="round"
                    c.beginPath();c.arc(12,8,4.5,Math.PI,2*Math.PI);c.lineTo(16.5,11);c.moveTo(7.5,8);c.lineTo(7.5,11)
                    c.rect(5,11,14,10);c.stroke()
                }
            }
            TextField{
                id:secret;objectName:"password";x:47;width:195;height:48;enabled:screen.available
                echoMode:TextInput.Password;passwordMaskDelay:0
                inputMethodHints:Qt.ImhHiddenText|Qt.ImhSensitiveData|Qt.ImhNoPredictiveText
                padding:4;color:"white";placeholderTextColor:"#e6ffffff";font.pixelSize:16
                placeholderText:screen.busy?"正在登录…":"输入密码";background:null
                Accessible.name:"密码"
                onTextEdited:screen.warning=""
                onAccepted:screen.login()
                KeyNavigation.tab:desktops
            }
            Button{
                x:242;y:3;width:42;height:42;enabled:screen.available
                background:Rectangle{radius:21;color:parent.hovered||parent.visualFocus?"#44ffffff":"transparent"}
                contentItem:Text{text:"↵";font.pixelSize:23;color:"white";horizontalAlignment:Text.AlignHCenter;verticalAlignment:Text.AlignVCenter}
                Accessible.name:"登录";onClicked:screen.login()
            }
        }
        Text{
            x:-190;y:30;width:380;height:31;horizontalAlignment:Text.AlignHCenter;verticalAlignment:Text.AlignVCenter
            font.pixelSize:14;color:"white";style:Text.Raised;styleColor:"#55040a16"
            text:screen.pending||screen.busy?"":screen.warning||(screen.reportedCaps?"大写锁定已开启":
                 screen.checkCase?"请注意大小写":account.activeFocus?"输入用户名，按回车继续":"按回车键登录")
        }
    }
    Row{
        x:14;y:parent.height-height-12;spacing:7;visible:!screen.pending
        ComboBox{
            id:desktops;objectName:"sessions";width:screen.narrow?135:184;height:34
            model:sessionModel;textRole:"name";enabled:screen.available
            currentIndex:count>0 && sessionModel.lastIndex>=0 && sessionModel.lastIndex<count?sessionModel.lastIndex:count?0:-1
            Accessible.name:"桌面会话"
            background:Rectangle{radius:17;color:"#780b2039";border.color:desktops.visualFocus?"white":"#38ffffff"}
            indicator:Text{x:parent.width-23;anchors.verticalCenter:parent.verticalCenter;text:"⌄";color:"white";font.pixelSize:16}
            contentItem:Text{leftPadding:7;verticalAlignment:Text.AlignVCenter;text:desktops.displayText||"无可用会话";textFormat:Text.PlainText;color:"white";elide:Text.ElideRight;font.pixelSize:14}
            onActivated:screen.focusInput()
            KeyNavigation.tab:account
        }
        Pill{
            visible:!screen.narrow;enabled:screen.available;text:"切换账户"
            onClicked:{secret.clear();account.clear();screen.warning="";account.forceActiveFocus()}
        }
    }
    Row{
        anchors.right:parent.right;anchors.rightMargin:screen.pending?(parent.width-width)/2:14
        anchors.bottom:parent.bottom;anchors.bottomMargin:12
        spacing:6
        Repeater{
            model:screen.pending?["取消","确认"+screen.pending]:
                  config.PowerMode==="session-only"?["重新启动","关机"]:["睡眠","重新启动","关机"]
            Pill{
                text:modelData;enabled:!screen.busy&&(!!screen.pending||
                    (text==="睡眠"?sddm.canSuspend:text==="重新启动"?sddm.canReboot:sddm.canPowerOff))
                onClicked:screen.power(text)
            }
        }
    }
    Component.onCompleted:{
        account.text=userModel.lastUser||(users.count===1?users.textAt(0):"")
        focusInput()
    }
}
