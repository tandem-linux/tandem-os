import QtQuick
import QtTest
import "../qml" as Desktop

TestCase {
    id: test
    name: "DisplayKeys"
    width: 700; height: 820
    when: windowShown
    property bool sddmSession: false
    property var systemServices: ({lockAvailable: true})
    property var desk: ({assistantInstalled: false, tasks: {available: false}, ink: "#1a1a1a", hover:"#ddd", line:"#ccc"})
    Desktop.SettingsPane { id: pane; width: 520; height: 790; appId: "keys" }

    function findRow(item, key) {
        if (item.text === key) return item.parent
        for (let child of item.children) {
            const row=findRow(child,key)
            if (row) return row
        }
        return null
    }

    function test_availability() {
        verify(!findRow(pane, "跨屏切换工作区"))
        sddmSession = true
        for (let w of [520,320,270]) {
            pane.width=w
            wait(30)
            const row=findRow(pane,"工作区移至左屏 / 右屏")
            verify(row !== null)
            const label=row.children[0], box=row.children[1]
            verify(box.x>=0 && box.x+box.width<=row.width)
            verify(label.implicitWidth<=box.x || label.height<=box.y)
            verify(label.implicitWidth<=row.width)
            if(w===520) verify(!row.stacked)
        }
        sddmSession=false
        wait(10)
        verify(!findRow(pane,"工作区移至左屏 / 右屏"))
    }
}
