import QtQuick 2.15
import QtQuick.Window 2.15

// Use the unchanged shared title buttons. A separate explicit local
// showNormal button also lets us test restoration after a minimize request.
Dual {
    id: page
    Component.onCompleted: console.info("LAB visibility", nativeView.visibility)
    Connections {
        target: nativeView
        function onVisibilityChanged() { console.info("LAB visibility", nativeView.visibility) }
    }
    Rectangle {
        width: 138; height: 46; radius: 12
        anchors.centerIn: parent
        color: page.paper
        Text {
            anchors.centerIn: parent
            text: "恢复窗口"
            color: page.ink
            font.pixelSize: 16
        }
        MouseArea {
            anchors.fill: parent
            onClicked: {
                console.info("LAB restore")
                nativeView.showNormal()
            }
        }
    }
}
