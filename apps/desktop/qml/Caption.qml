import QtQuick 2.15
Text {
    property int px: 14
    property bool strong: false
    font.pixelSize: px
    font.weight: strong ? Font.DemiBold : Font.Normal
    color: desk.ink
    elide: Text.ElideRight
    verticalAlignment: Text.AlignVCenter
    textFormat: Text.PlainText
    renderType: Text.NativeRendering
}
