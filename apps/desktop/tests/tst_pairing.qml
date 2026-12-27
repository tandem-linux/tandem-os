import QtQuick 2.15
import QtQuick.Window 2.15
import QtTest 1.2
import "../qml"

Item {
    id:desk
    width:720;height:490
    property bool dark:false
    property color paper:dark?"#1b212d":"#fcfdfe"
    property color muted:dark?"#bbcbe1":"#536579"
    property color ink:dark?"#eff5ff":"#172638"
    property color hover:"#17345276"
    property color line:"#25445975"
    property string assetBase:Qt.resolvedUrl("../assets/")
    property int shortcuts:0
    property int clicks:0
    property int locks:0
    property int sequence:0
    property bool locked:false
    property bool owner:true
    property var answers:[]
    property QtObject systemServices:QtObject {
        property var pairingRequest:({})
        function answerPairing(id,accept){
            desk.answers.push({id:id,accept:accept})
            pairingRequest={}
        }
    }
    function lockScreen(){locked=true;++locks}
    Window {id:other;width:120;height:100;visible:false}
    TextInput {id:editor;text:"原文"}
    MouseArea {anchors.fill:parent;onClicked:++desk.clicks}
    Shortcut {sequence:"Ctrl+W";onActivated:++desk.shortcuts}
    Shortcut {sequence:"Esc";onActivated:++desk.shortcuts}
    Shortcut {sequence:"Ctrl+Alt+L";onActivated:desk.lockScreen()}
    PairingPrompt {id:prompt;allowed:desk.owner && !desk.locked}
    TestCase {
        name:"Pairing"
        when:windowShown
        function token(id){return id+"-"+desk.sequence}
        function control(name){return findChild(prompt,"pairing-"+name)}
        function show(id) {
            desk.systemServices.pairingRequest={id:token(id),label:"<b>设备</b>",address:"4A:B2",number:"007452"}
            verify(prompt.visible)
            verify(prompt.activeFocus)
            verify(control("keys").activeFocus)
            compare(control("label").textFormat,Text.PlainText)
            compare(control("number").text,"007452")
        }
        function answered(id,accept) {
            compare(desk.answers.length,1)
            compare(desk.answers[0].id,token(id))
            compare(desk.answers[0].accept,accept)
            verify(!prompt.visible)
            compare(control("number").text,"")
            compare(desk.clicks,0)
            compare(desk.shortcuts,0)
        }
        function init() {
            ++desk.sequence
            desk.width=720;desk.height=490
            desk.dark=false;desk.locked=false;desk.owner=true
            desk.answers=[];desk.locks=0;desk.shortcuts=0;desk.clicks=0
            editor.forceActiveFocus()
            tryCompare(editor,"activeFocus",true)
        }
        function cleanup(){desk.systemServices.pairingRequest={}}
        function test_defaults() {
            show("a")
            keyClick(Qt.Key_Return)
            keyClick(Qt.Key_Enter)
            keyClick(Qt.Key_W,Qt.ControlModifier)
            keyClick(Qt.Key_A)
            compare(editor.text,"原文")
            compare(desk.answers.length,0)
            keyClick(Qt.Key_Space)
            answered("a",false)
            verify(editor.activeFocus)
            keyClick(Qt.Key_W,Qt.ControlModifier)
            compare(desk.shortcuts,1)
        }
        function test_dismiss_data(){return [{tag:"outside"},{tag:"cancel"},{tag:"escape"}]}
        function test_dismiss(row) {
            show("b")
            if(row.tag==="outside")mouseClick(desk,10,10)
            if(row.tag==="cancel")mouseClick(control("cancel"))
            if(row.tag==="escape")keyClick(Qt.Key_Escape)
            answered("b",false)
        }
        function test_keyboard() {
            show("c")
            tryCompare(prompt,"armed",true)
            keyClick(Qt.Key_Tab)
            verify(prompt.confirmSelected)
            keyClick(Qt.Key_Enter)
            keyClick(Qt.Key_Return)
            keyClick(Qt.Key_Space,Qt.ControlModifier)
            compare(desk.answers.length,0)
            keyClick(Qt.Key_Space)
            answered("c",true)
        }
        function test_mouse_data(){return [{tag:"light",dark:false},{tag:"dark",dark:true}]}
        function test_mouse(row) {
            desk.dark=row.dark
            desk.width=320
            show("d")
            mouseClick(control("confirm"))
            compare(desk.answers.length,0)
            tryCompare(prompt,"armed",true)
            mouseClick(control("confirm"),10,10,Qt.RightButton)
            compare(desk.answers.length,0)
            mouseClick(control("confirm"))
            answered("d",true)
        }
        function test_replacement_data(){return [{tag:"key"},{tag:"mouse"}]}
        function test_replacement(row) {
            show("old")
            tryCompare(prompt,"armed",true)
            keyClick(Qt.Key_Tab)
            if(row.tag==="mouse")mousePress(control("confirm"))
            else keyPress(Qt.Key_Space)
            show("new")
            verify(!prompt.confirmSelected)
            tryCompare(prompt,"armed",true)
            if(row.tag==="mouse")mouseRelease(control("confirm"))
            else keyRelease(Qt.Key_Space)
            compare(desk.answers.length,0)
            keyClick(Qt.Key_Escape)
            answered("new",false)
        }
        function test_abort_data(){return [{tag:"owner"},{tag:"lock"},{tag:"focus"},{tag:"changed"},{tag:"shortcut"},{tag:"meta"}]}
        function test_abort(row) {
            show("e")
            tryCompare(prompt,"armed",true)
            mousePress(control("confirm"))
            if(row.tag==="owner")desk.owner=false
            if(row.tag==="lock")desk.locked=true
            if(row.tag==="focus")editor.forceActiveFocus()
            if(row.tag==="shortcut")keyClick(Qt.Key_L,Qt.ControlModifier|Qt.AltModifier)
            if(row.tag==="meta")keyClick(Qt.Key_L,Qt.MetaModifier)
            if(row.tag==="changed")desk.systemServices.pairingRequest={id:token("e"),label:"设备",address:"4A:B2",number:"765432"}
            mouseRelease(control("confirm"))
            answered("e",false)
            if(row.tag==="shortcut" || row.tag==="meta")compare(desk.locks,1)
        }
        function test_focusWindow() {
            show("switch")
            keyClick(Qt.Key_Tab)
            other.show()
            other.requestActivate()
            tryCompare(prompt,"visible",false)
            answered("switch",false)
            other.hide()
            desk.Window.window.requestActivate()
            tryCompare(desk.Window.window,"active",true)
            verify(!prompt.visible)
        }
        function test_bounds() {
            desk.width=1440
            desk.height=900
            show("size")
            function center(item) {return item.mapToItem(desk,item.width/2,item.height/2)}
            compare(center(control("confirm")),Qt.point(813,562))
            compare(center(control("cancel")),Qt.point(627,562))
            var n=center(control("number"))
            verify(Math.abs(n.x-720)<=1 && Math.abs(n.y-441)<=1)
            desk.width=320
            desk.height=240
            var card=control("card")
            var top=card.mapToItem(desk,0,0)
            var bottom=card.mapToItem(desk,card.width,card.height)
            verify(top.x>0 && top.y>0 && bottom.x<320 && bottom.y<240)
            verify(control("number").width<card.inner)
            verify(control("confirm").width>=120)
        }
        function test_blockedOnArrival() {
            desk.locked=true
            desk.systemServices.pairingRequest={id:token("blocked"),label:"设备",address:"11:22",number:"007452"}
            answered("blocked",false)
            desk.locked=false
            verify(!prompt.visible)
        }
        function test_invalid() {
            desk.systemServices.pairingRequest={id:token("f"),label:"设备",address:"11:22",number:"12345"}
            answered("f",false)
        }
        function test_withdrawn() {
            show("g")
            desk.systemServices.pairingRequest={}
            verify(!prompt.visible)
            compare(desk.answers.length,0)
            verify(editor.activeFocus)
        }
    }
}
