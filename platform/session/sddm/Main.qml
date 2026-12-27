import QtQuick 2.15
import QtQuick.Controls 2.15
import QtQuick.Window 2.15

// Only the SDDM greeter loads this file. SDDM owns authentication and sessions.
Rectangle {
    id: screen
    width:Screen.width;height:Screen.height
    color:"#122439"
    property date now:new Date()
    property bool night: config.Theme==="dark" || (config.Theme!=="light"&&(now.getHours()<7||now.getHours()>=19))
    property bool busy:false
    property string pending:""
    property color primary:night?"#f0f6ff":"#1b3557"
    property color veil:night?"#ca15243a":"#c5f4f9ff"
    property color field:night?"#83101d30":"#adffffff"
    property string warning:""
    function login(){
        if(busy||pending)return
        if(!account.text.trim()){account.forceActiveFocus();return}
        if(desktops.currentIndex<0){warning="未找到可用会话";return}
        warning="";busy=true
        sddm.login(account.text.trim(),secret.text,desktops.currentIndex)
        secret.clear()
    }
    Timer{interval:1000;running:true;repeat:true;onTriggered:screen.now=new Date()}
    Connections{
        target:sddm
        function onLoginFailed(){
            screen.busy=false;secret.clear()
            screen.warning="登录失败，请检查用户名和密码。"
            secret.forceActiveFocus()
        }
        function onLoginSucceeded(){secret.clear();fade.start()}
    }
    Image{
        id:wall;anchors.fill:parent;fillMode:Image.PreserveAspectCrop;source:screen.night?"wallpaper-dark.jpg":"wallpaper-light.jpg"
        scale:1.04
        NumberAnimation on scale {from:1.04;to:1;duration:940;easing.type:Easing.OutCubic}
    }
    Rectangle {anchors.fill:parent;gradient:Gradient{
        GradientStop{position:0;color:"#15142845"}GradientStop{position:.6;color:"#0f21395c"}GradientStop{position:1;color:"#78071730"}
    }}
    Item {
        id:page;anchors.fill:parent
        opacity:0
        NumberAnimation on opacity {from:0;to:1;duration:460}
        NumberAnimation {id:fade;target:page;property:"opacity";to:0;duration:280}
        Text {x:32;y:22;text:"tandem OS";color:primary;font.pixelSize:21;font.weight:Font.DemiBold}
        Button {
            anchors.right:parent.right;anchors.rightMargin:28;y:16;height:36;width:91
            text:screen.night?"浅色外观":"深色外观";onClicked:screen.night=!screen.night
            background:Rectangle{radius:18;color:screen.veil}
            contentItem:Text{text:parent.text;color:screen.primary;horizontalAlignment:Text.AlignHCenter;verticalAlignment:Text.AlignVCenter;font.pixelSize:13}
        }
        Column{
            anchors.horizontalCenter:parent.horizontalCenter
            y:Math.max(23,(page.height-loginPanel.height-120)*.19)
            Text{anchors.horizontalCenter:parent.horizontalCenter;color:screen.primary;text:Qt.formatDate(screen.now,"M月d日")+"   星期"+"日一二三四五六"[screen.now.getDay()];font.pixelSize:Math.min(26,screen.height*.032);font.weight:Font.Medium}
            Text{
                anchors.horizontalCenter:parent.horizontalCenter
                font.pixelSize:Math.max(48,Math.min(168,(screen.height-398)*.34));font.weight:Font.DemiBold
                font.letterSpacing:-Math.min(168,(screen.height-398)*.34)*.055;text:Qt.formatTime(screen.now,"hh:mm");color:screen.primary
            }
        }
        Rectangle{
            id:loginPanel;width:334;height:302;radius:30
            anchors.horizontalCenter:parent.horizontalCenter;anchors.bottom:parent.bottom
            anchors.bottomMargin:Math.min(screen.height*.105,108);color:screen.veil;border.color:"#89ffffff"
            Rectangle{
                anchors.horizontalCenter:parent.horizontalCenter;y:18;height:56;width:56;radius:28;color:screen.field;border.color:"#73ffffff"
                Text{anchors.centerIn:parent;text:account.text?account.text.charAt(0).toUpperCase():"T";color:screen.primary;font.pixelSize:26;font.weight:Font.DemiBold;textFormat:Text.PlainText}
            }
            TextField{
                id:account;x:24;y:87;width:parent.width-48;height:40
                placeholderText:"用户名";selectByMouse:true;text:userModel.lastUser||""
                color:screen.primary;placeholderTextColor:screen.night?"#b4c5d6":"#51677b";font.pixelSize:15;leftPadding:14
                enabled:!screen.busy;maximumLength:128
                background:Rectangle{radius:13;color:screen.field;border.color:account.activeFocus?"#659ee4":"#40ffffff"}
                onAccepted:secret.forceActiveFocus()
                KeyNavigation.tab:secret
            }
            TextField{
                id:secret;x:24;y:136;width:parent.width-48;height:42
                enabled:!screen.busy;color:screen.primary;placeholderTextColor:screen.night?"#b4c5d6":"#51677b"
                placeholderText:"密码";font.pixelSize:15;leftPadding:14;rightPadding:46
                echoMode:TextInput.Password;passwordMaskDelay:0
                inputMethodHints:Qt.ImhHiddenText|Qt.ImhSensitiveData|Qt.ImhNoPredictiveText
                background:Rectangle{radius:13;color:screen.field;border.color:secret.activeFocus?"#659ee4":"#40ffffff"}
                onAccepted:screen.login()
                KeyNavigation.tab:desktops
                Button {
                    x:parent.width-37;y:5;width:32;height:32
                    background:Rectangle{radius:16;color:"#4074ae"}
                    contentItem:Text{text:screen.busy?"…":"→";font.pixelSize:18;color:"white";horizontalAlignment:Text.AlignHCenter;verticalAlignment:Text.AlignVCenter}
                    onClicked:screen.login()
                    Accessible.name:"登录"
                }
            }
            ComboBox {
                id:desktops;x:24;y:190;width:parent.width-48;height:36;model:sessionModel;textRole:"name"
                currentIndex:Math.max(0,sessionModel.lastIndex);enabled:!screen.busy
                background:Rectangle{radius:12;color:screen.field}
                contentItem:Text{leftPadding:10;verticalAlignment:Text.AlignVCenter;text:desktops.displayText;color:screen.primary;elide:Text.ElideRight;font.pixelSize:14}
                KeyNavigation.tab:account
            }
            Text {
                anchors.horizontalCenter:parent.horizontalCenter;y:244;color:screen.primary;font.pixelSize:13
                text:screen.warning||(screen.busy?"正在登录…":keyboard.capsLock?"大写锁定已开启":"输入密码，按回车登录")
            }
        }
        Row {
            anchors.horizontalCenter:parent.horizontalCenter;anchors.bottom:parent.bottom;anchors.bottomMargin:10;spacing:8
            Repeater{
                model:screen.pending?["取消","确认"+screen.pending]:["睡眠","重新启动","关机"]
                Button {
                    width:110;height:36;text:modelData;enabled:!screen.busy&&(screen.pending!==""||[sddm.canSuspend,sddm.canReboot,sddm.canPowerOff][index])
                    background:Rectangle{radius:18;color:parent.hovered?"#9e092039":"#58081e33"}
                    contentItem:Text{text:modelData;horizontalAlignment:Text.AlignHCenter;verticalAlignment:Text.AlignVCenter;color:"white";font.pixelSize:14}
                    onClicked:{
                        if(!screen.pending){screen.pending=modelData;return}
                        var op=screen.pending,ok=index===1
                        screen.pending=""
                        if(!ok)return
                        if(op==="睡眠")sddm.suspend()
                        else if(op==="重新启动")sddm.reboot()
                        else if(op==="关机")sddm.powerOff()
                    }
                }
            }
        }
    }
    Component.onCompleted:if(account.text)secret.forceActiveFocus();else account.forceActiveFocus()
}
