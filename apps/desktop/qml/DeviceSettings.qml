import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Column {
    id:devices
    property string singlePage: ""
    readonly property bool compact: !!singlePage
    readonly property bool owner: desk.deviceBrowser === devices
    readonly property bool elsewhere: !!systemServices.devicePage && !owner
    readonly property string page: owner ? systemServices.devicePage : ""
    readonly property bool canSearch: !busy && !elsewhere && !systemServices.locked
    function release() { if (desk) desk.endDeviceBrowse(devices) }
    function scan(kind) {
        if (canSearch && (!compact || singlePage === kind)) desk.browseDevices(devices, kind)
    }
    // Drop stale device rows on a radio change, even when the change was
    // made outside this settings view.
    readonly property bool wifiOn:systemServices.wifi && systemServices.wifiAvailable
    readonly property bool bluetoothOn:systemServices.bluetooth && systemServices.bluetoothAvailable
    onWifiOnChanged: if (!wifiOn && page==="wifi") release()
    onBluetoothOnChanged: if (!bluetoothOn && page==="bluetooth") release()
    readonly property bool busy:systemServices.deviceBusy
    spacing:9
    Component.onDestruction: release()
    onVisibleChanged: if (!visible && (compact || page==="wifi")) release()

    RowLayout{
        visible: !devices.compact
        width:parent.width
        Caption{Layout.fillWidth:true;text:"设备与输出";px:15;strong:true}
        WishButton{
            objectName:"device-close";visible:!!devices.page
            text:"收起";implicitHeight:29;onClicked:devices.release()
        }
    }
    Flow {
        visible: !devices.compact
        width:parent.width;spacing:7
        Repeater{
            model:[["wifi","扫描 Wi-Fi"],["bluetooth","扫描蓝牙"],["external","检测外接屏"],["audio","音频输出"]]
            WishButton{
                objectName:"device-scan-"+modelData[0]
                text:modelData[1];primary:devices.page===modelData[0];enabled:devices.canSearch
                onClicked:devices.scan(modelData[0])
            }
        }
        WishButton {
            objectName:"device-display-modes"
            visible:!devices.compact && !!desk.loginDesktop
            enabled:devices.canSearch && displayDialog.allowed
            text:"显示模式"
            onClicked:{devices.release();displayDialog.open()}
        }
    }
    DisplayModesPopup {
        id:displayDialog
        allowed:!devices.compact && devices.visible && !!desk.loginDesktop && !systemServices.locked &&
                !desk.panel && !desk.inWelcome && !desk.requestedPower && !!desk.active &&
                desk.active.appId==="settings" && !windowActions.hosting && !windowActions.localBusy
        api:allowed || visible ? loginPreferences : null
    }
    Caption{
        objectName:devices.compact?"control-device-status":"device-status"
        visible:!!devices.page;width:parent.width;px:13;color:desk.muted
        wrapMode:Text.Wrap;elide:Text.ElideNone;text:systemServices.deviceStatus
    }
    Repeater {
        model:devices.page ? systemServices.deviceRows : []
        delegate:Column {
            id:device
            readonly property var dataRow:modelData
            width:devices.width;spacing:3
            Rectangle{width:parent.width;height:1;color:desk.line}
            RowLayout {
                width:parent.width
                Column {
                    Layout.fillWidth:true;Layout.minimumWidth:0;spacing:2
                    Caption{width:parent.width;text:device.dataRow.name;px:14;textFormat:Text.PlainText}
                    Caption{width:parent.width;text:device.dataRow.info;px:12;color:desk.muted}
                }
                WishButton {
                    objectName:(devices.compact?"control-device-choose-":"device-choose-")+index
                    visible:!!device.dataRow.action;enabled:devices.canSearch;implicitHeight:30
                    Layout.minimumWidth:implicitWidth
                    text:device.dataRow.action
                    onClicked:if(devices.owner && devices.page)systemServices.chooseDevice(device.dataRow.generation,device.dataRow.index,
                                                          device.dataRow.brightness>=0?Math.round(level.value):-1)
                }
            }
            RowLayout {
                width:parent.width;visible:device.dataRow.brightness>=0
                Slider{
                    id:level;objectName:"device-brightness-"+index
                    from:1;to:100;stepSize:1;enabled:devices.canSearch;Layout.fillWidth:true
                    value:Math.max(1,device.dataRow.brightness)
                    Accessible.name:device.dataRow.name+" 亮度"
                }
                Caption{px:13;text:Math.round(level.value)+"%";color:desk.muted}
            }
        }
    }
}
