import QtQuick 2.15
import QtQuick.Window 2.15

// Only compare a number already shown on the other device. No PIN collection.
FocusScope {
    id: prompt
    objectName: "pairing-prompt"
    anchors.fill: parent
    property bool allowed: false
    readonly property bool foreground: allowed && Window.active && Qt.application.state===Qt.ApplicationActive
    property var current: null
    property Item previous: null
    property string answered: ""
    property bool confirmSelected: false
    property bool armed: false
    property int generation: 0
    property int spaceDown: -1
    visible: !!current
    enabled: visible

    function same(r) {
        return !!current && !!r && r.id===current.id && r.number===current.number &&
               r.label===current.label && r.address===current.address
    }
    function ownsFocus() {
        return foreground && visible && enabled && activeFocus && keyboard.activeFocus &&
               Window.activeFocusItem===keyboard
    }
    function resetInput() {
        ++generation
        delay.stop()
        armed=false
        confirmSelected=false
        spaceDown=-1
    }
    function close() {
        if(!current)return
        var restore=ownsFocus() && previous && previous.enabled && previous.visible
        var old=previous
        previous=null
        resetInput()
        current=null
        if(restore)old.forceActiveFocus()
        else if(foreground && keyboard.activeFocus)desk.forceActiveFocus()
    }
    function reply(accept) {
        if(!current)return
        var id=current.id
        var valid=accept && armed && ownsFocus() && same(systemServices.pairingRequest)
        answered=id
        close()
        systemServices.answerPairing(id,valid)
    }
    function cancel(){ reply(false) }
    function refresh() {
        var r=systemServices.pairingRequest
        if(!r || !r.id){close();return}
        if(r.id===answered){close();return}
        if(same(r))return
        if(!foreground || (current && current.id===r.id) || typeof r.id!=="string" ||
           typeof r.label!=="string" || !r.label.trim() ||
           typeof r.address!=="string" || !/^[0-9A-Fa-f]{2}:?[0-9A-Fa-f]{2}$/.test(r.address) ||
           typeof r.number!=="string" || !/^[0-9]{6}$/.test(r.number)){
            answered=r.id
            close()
            systemServices.answerPairing(r.id,false)
            return
        }
        if(!current)previous=Window.activeFocusItem
        resetInput()
        current={id:r.id,label:r.label,address:r.address,number:r.number}
        keyboard.forceActiveFocus()
        if(!ownsFocus())return cancel()
        delay.start()
    }
    Component.onCompleted: refresh()
    onForegroundChanged: if(!foreground)cancel()
    Connections {
        target:systemServices
        function onPairingRequestChanged(){prompt.refresh()}
    }
    Timer {id:delay;interval:350;onTriggered:prompt.armed=prompt.ownsFocus() && prompt.same(systemServices.pairingRequest)}

    // One focus sink traps desktop shortcuts. An unmodified Space must both
    // start and finish after a deliberate Tab on the same comparison.
    Item {
        id:keyboard
        objectName:"pairing-keys"
        focus:true
        onActiveFocusChanged:if(!activeFocus)prompt.cancel()
        Keys.onShortcutOverride:function(event){event.accepted=true}
        Keys.onPressed:function(event){
            event.accepted=true
            if(event.isAutoRepeat)return
            var mods=event.modifiers
            if(event.key===Qt.Key_Escape)prompt.cancel()
            else if(event.key===Qt.Key_L && (mods===Qt.MetaModifier || mods===(Qt.ControlModifier|Qt.AltModifier))){
                prompt.cancel()
                desk.lockScreen()
            }else if((event.key===Qt.Key_Tab || event.key===Qt.Key_Backtab) &&
                     (!mods || mods===Qt.ShiftModifier)){
                prompt.spaceDown=-1
                prompt.confirmSelected=!prompt.confirmSelected
            }else if(event.key===Qt.Key_Space && !mods){
                if(!prompt.confirmSelected)prompt.cancel()
                else if(prompt.armed)prompt.spaceDown=prompt.generation
            }
        }
        Keys.onReleased:function(event){
            event.accepted=true
            if(event.isAutoRepeat || event.key!==Qt.Key_Space)return
            var down=prompt.spaceDown
            prompt.spaceDown=-1
            if(down===prompt.generation && !event.modifiers && prompt.confirmSelected)prompt.reply(true)
        }
    }
    Rectangle {anchors.fill:parent;color:"#75051324"}
    MouseArea {
        anchors.fill:parent;acceptedButtons:Qt.AllButtons;hoverEnabled:true
        onWheel:wheel.accepted=true
        onClicked:prompt.cancel()
    }
    Rectangle {
        id:card
        objectName:"pairing-card"
        anchors.centerIn:parent
        width:Math.max(280,Math.min(408,parent.width-24));height:308
        scale:Math.max(0,Math.min(1,(parent.height-16)/height,(parent.width-16)/width))
        color:desk.paper;radius:22;border.color:desk.line
        readonly property int pad:width<350 ? 14 : 24
        readonly property int inner:width-2*pad
        MouseArea {anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true}
        Mark {name:"bluetooth";size:24;x:card.pad;y:24}
        Caption {text:"蓝牙配对";x:card.pad+32;y:19;height:34;strong:true;px:22}
        Caption {
            objectName:"pairing-label"
            x:card.pad;y:59;width:card.inner;height:24;strong:true;px:16
            text:prompt.current?prompt.current.label:""
        }
        Caption {
            objectName:"pairing-address"
            x:card.pad;y:83;width:card.inner;height:20;color:desk.muted;px:13
            text:prompt.current?"设备尾号  "+prompt.current.address:""
        }
        Rectangle {
            x:card.pad;y:111;width:card.inner;height:68;radius:13
            color:desk.dark?"#273952":"#e9f1fb"
            Caption {
                objectName:"pairing-number"
                anchors.centerIn:parent;strong:true;px:36
                color:desk.dark?"#c7e0ff":"#21588f"
                font.family:"monospace";font.letterSpacing:4
                text:prompt.current?prompt.current.number:""
            }
        }
        Caption {
            x:card.pad;y:186;width:card.inner;height:51;color:desk.muted
            text:"请核对两台设备显示的数字。\n只有完全相同才可配对。"
            wrapMode:Text.Wrap;elide:Text.ElideNone
        }
        Repeater {
            model:["取消","数字相同，配对"]
            Rectangle {
                id:button
                objectName:index?"pairing-confirm":"pairing-cancel"
                readonly property bool chosen:prompt.confirmSelected===(index===1)
                width:(card.inner-12)/2;height:40;radius:10
                x:card.pad+index*(width+12);y:246
                color:chosen?(desk.dark?"#3d6096":"#3666a3"):area.containsMouse?desk.line:desk.hover
                opacity:index && !prompt.armed ? .62 : area.pressed ? .82 : 1
                Accessible.role:Accessible.Button
                Accessible.name:modelData
                Accessible.focused:chosen && prompt.activeFocus
                Caption {anchors.centerIn:parent;text:modelData;strong:true;color:button.chosen?"white":desk.ink}
                MouseArea {
                    id:area
                    anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
                    property int down:-1
                    onPressed:function(mouse){
                        down=(!index || (prompt.armed && !mouse.modifiers &&
                              mouse.source===Qt.MouseEventNotSynthesized)) ? prompt.generation : -1
                    }
                    onCanceled:down=-1
                    onClicked:function(mouse){
                        var valid=down===prompt.generation
                        down=-1
                        if(valid && !mouse.modifiers)prompt.reply(index===1)
                    }
                }
            }
        }
    }
}
