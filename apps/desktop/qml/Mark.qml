import QtQuick 2.15
Image {
    property string name
    property bool white: false
    property int size: 20
    width: size
    height: size
    source: name ? assetBase+"symbols/"+name+"-"+(white?"white":desk.dark?"dark":"light")+".svg" : ""
    sourceSize.width: size*2
    sourceSize.height: size*2
    fillMode: Image.PreserveAspectFit
    smooth: true
}
