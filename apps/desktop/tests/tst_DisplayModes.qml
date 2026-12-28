import QtQuick
import QtTest
import "../qml" as Desktop

Item {
    id:host
    width:1366;height:768
    property QtObject loginPreferences: backend
    property var systemServices: ({devicePage:"",deviceStatus:"",locked:false,deviceBusy:false,wifi:false,bluetooth:false})
    property var windowActions: ({hosting:false,localBusy:false})
    property bool login:true
    property bool permitted:true
    property var desk: ({loginDesktop:login,active:{appId:"settings"},requestedPower:permitted?"":"logout",
                         endDeviceBrowse:function(){},ink:"#172638",line:"#25445975",muted:"#536579",paper:"#fcfdfe",
                         accent:"#4b76a8",hover:"#17345276",dark:false})
    QtObject {
        id:backend
        property var displayInfo: ({})
        property int saved:0
        property int reverts:0
        property bool focused:false
        function scanDisplays(source) {
            focused=source.activeFocus
            displayInfo={generation:3,rows:[
                {index:-1,label:"DP-1 · 1366 × 768 · 60 Hz",readOnly:false},
                {index:0,label:"1280 × 720 · 59.940 Hz"},
                {index:-1,label:"DP-2 · 1440 × 900",readOnly:true}]}
        }
        function closeDisplays(){
            if(displayInfo.remaining)reverts++
            displayInfo={}
        }
        function previewDisplay(generation,index){
            if(generation===3 && index===0)
                displayInfo={busy:true,remaining:15,label:"DP-1 · 1280 × 720 · 59.940 Hz"}
        }
        function finishDisplay(keep) {
            if(keep)saved++
            else reverts++
            displayInfo={message:keep?"已保留":"已恢复"}
        }
    }
    Desktop.DeviceSettings {id:devices;width:390}
    property var dialog:null
    TestCase {
        name:"DisplayModes"
        when:windowShown
        function button(name) {
            const item=findChild(dialog.contentItem,name)
            verify(item!==null,name)
            verify(item.visible,name)
            const point=item.mapToItem(host,0,0)
            verify(point.x>=0 && point.y>=0 && point.x+item.width<=host.width &&
                   point.y+item.height<=host.height, name+" outside viewport")
            return item
        }
        function preview() {
            const opener=findChild(devices,"device-display-modes")
            verify(opener.enabled)
            mouseClick(opener)
            host.dialog=findChild(devices,"display-mode-popup")
            verify(dialog!==null)
            tryCompare(dialog,"opened",true)
            verify(backend.focused)
            wait(40)
            mouseClick(button("display-preview-0"))
            tryCompare(dialog,"trial",true)
            compare(button("display-countdown").text,"15 秒后自动恢复")
            button("display-cancel")
            verify(!button("display-keep").enabled)
        }
        function test_preview() {
            preview()
            compare(backend.saved,0)
            mouseClick(button("display-cancel"))
            tryCompare(backend,"reverts",1)
            dialog.close()
            preview()
            keyClick(Qt.Key_Escape)
            tryCompare(backend,"reverts",2)
            preview()
            host.permitted=false
            tryCompare(backend,"reverts",3)
            host.permitted=true
            preview()
            tryCompare(button("display-keep"),"enabled",true)
            mouseClick(button("display-keep"))
            tryCompare(backend,"saved",1)
            dialog.close()
            compare(backend.reverts,3)
            host.login=false
            verify(!findChild(devices,"device-display-modes").visible)
        }
    }
}
