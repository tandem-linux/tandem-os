import QtQuick 2.15
import QtTest 1.2
import "../qml"

// Exercise the actual power/exit surface without quitting or contacting logind.
Item {
    id: desk
    width: 720; height: 490
    property string requestedPower: ""
    property bool inWelcome: false
    property string accountName: "tandem"
    property string assetBase: Qt.resolvedUrl("../assets/")
    property string avatarSource: ""
    property bool startAnimation: false
    property bool reduceMotion: true
    property bool dark: false
    property color paper: dark?"#1b212d":"#fcfdfe"
    property color muted: dark?"#bbcbe1":"#536579"
    property color ink: dark?"#eff5ff":"#172638"
    property color hover: "#17345276"
    property color accent: "#4b76a8"
    property var today: new Date()
    property var widgets: ({weatherSummary:""})
    property int exits: 0
    property int closes: 0
    property int locks: 0
    property string powerCall: ""
    property QtObject systemServices: QtObject {
        property bool locked: false
        property bool batteryAvailable: false
        property bool lockAvailable: true
        property bool canReboot: true
        property bool canPowerOff: true
        property bool canSuspend: true
        property bool lockBeforeSleep: true
        property bool vmPause: true
        function power(action,dark) { desk.powerCall=action }
    }
    function clamp(v,lo,hi) { return Math.max(lo,Math.min(hi,v)) }
    function saveSession() {}
    function lockScreen() { ++locks; requestedPower="" }
    function confirmLogout() { ++exits; requestedPower="" }
    Shortcut {sequence:"Ctrl+W"; onActivated:++desk.closes}
    TextInput {id: editor; text:"原文"}
    Welcome {anchors.fill:parent}

    TestCase {
        name: "Logout"
        when: windowShown
        function init() {
            desk.requestedPower=""
            desk.exits=0; desk.locks=0; desk.closes=0; desk.powerCall=""
            editor.forceActiveFocus()
            tryCompare(editor,"activeFocus",true)
        }
        function test_modalKeys() {
            desk.requestedPower="logout"
            verify(!editor.activeFocus)
            keyClick(Qt.Key_Return)
            keyClick(Qt.Key_Enter)
            keyClick(Qt.Key_A)
            keyClick(Qt.Key_W,Qt.ControlModifier)
            compare(editor.text,"原文")
            compare(desk.requestedPower,"logout")
            compare(desk.closes,0)
            keyClick(Qt.Key_Escape)
            compare(desk.requestedPower,"")
            compare(desk.exits,0)
            verify(editor.activeFocus)
            keyClick(Qt.Key_W,Qt.ControlModifier)
            compare(desk.closes,1)
        }
        function test_keyboardConsent() {
            desk.requestedPower="logout"
            keyClick(Qt.Key_Space)
            compare(desk.exits,0)
            compare(desk.requestedPower,"")
            desk.requestedPower="logout"
            keyClick(Qt.Key_Tab)
            keyClick(Qt.Key_Return)
            compare(desk.exits,0)
            keyClick(Qt.Key_Space)
            compare(desk.exits,1)
            compare(desk.powerCall,"")
        }
        function test_lockTakesPriority() {
            desk.requestedPower="logout"
            keyClick(Qt.Key_L,Qt.ControlModifier|Qt.AltModifier)
            compare(desk.requestedPower,"")
            compare(desk.locks,1)
            compare(desk.exits,0)
        }
        function test_click_data() { return [{tag:"light",dark:false},{tag:"dark",dark:true}] }
        function test_click(data) {
            desk.dark=data.dark
            desk.requestedPower="logout"
            mouseClick(desk,desk.width/2-5,desk.height/2+48)
            compare(desk.requestedPower,"")
            compare(desk.exits,0)
            desk.requestedPower="logout"
            mouseClick(desk,desk.width/2+103,desk.height/2+48)
            compare(desk.exits,1)
            compare(desk.powerCall,"")
            desk.requestedPower="suspend"
            mouseClick(desk,desk.width/2+103,desk.height/2+48)
            compare(desk.powerCall,"suspend")
            compare(desk.exits,1)
        }
    }
}
