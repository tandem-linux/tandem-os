import QtQuick 2.15

Row {
    spacing:9
    Repeater {
        model:["previous","playPause","next"]
        WidgetsButton {
            objectName:"media-"+modelData
            accessibleName:index===0?"上一首":index===2?"下一首":systemServices.mediaPlaying?"暂停":"播放"
            text:index===1?accessibleName:index===0?"‹":"›"
            width:index===1?74:42;height:32;radius:16;size:index===1?14:22;primary:index===1
            enabled:systemServices.mediaAvailable&&(index===0?systemServices.mediaCanPrevious:index===2?systemServices.mediaCanNext:systemServices.mediaPlaying?systemServices.mediaCanPause:systemServices.mediaCanPlay)
            opacity:enabled?1:.45
            onClicked:systemServices.media(modelData)
        }
    }
}
