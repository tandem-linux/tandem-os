import QtQuick 2.15
import "WidgetData.js" as Data

Column {
    id: forecast
    property var weather
    spacing: 0
    WeatherScene { width: parent.width; height:165; radius:22; weather: forecast.weather }
    Text {
        x: 3; topPadding:18; bottomPadding:6
        font.weight: Font.DemiBold; color: desk.ink; font.pixelSize:17; text:"五日预报"
    }
    Repeater {
        model: forecast.weather.report.days
        Item {
            width: forecast.width; height: 39
            Text {
                x: 3; anchors.verticalCenter: parent.verticalCenter
                font.pixelSize:14; color:desk.ink
                text:index===0?"今天":index===1?"明天":"周"+"日一二三四五六"[new Date(modelData.date+"T00:00:00Z").getUTCDay()]
            }
            Text { x:54; anchors.verticalCenter: parent.verticalCenter; font.pixelSize:14; color:desk.ink; text:Data.condition(modelData.code)[0] }
            Text {
                x:117; width:32; anchors.verticalCenter: parent.verticalCenter
                font.pixelSize:14; color:desk.muted; text:Math.round(modelData.low)+"°"; horizontalAlignment:Text.AlignRight
            }
            Rectangle {
                id: scaleBar
                x:159; anchors.verticalCenter:parent.verticalCenter
                width: parent.width-200; height:5; radius:3; color:desk.line
                readonly property real unit: (width-4)/Math.max(1,forecast.weather.maximum-forecast.weather.minimum)
                Rectangle {
                    x: (modelData.low-forecast.weather.minimum)*scaleBar.unit
                    width:4+(modelData.high-modelData.low)*scaleBar.unit; height:parent.height; radius:3
                    gradient: Gradient {
                        orientation: Gradient.Horizontal
                        GradientStop{position:0; color:"#70a5d2"}
                        GradientStop{position:1; color:"#e4aa5d"}
                    }
                }
            }
            Text { x:parent.width-width-3; anchors.verticalCenter:parent.verticalCenter; color:desk.ink; font.pixelSize:14; text:Math.round(modelData.high)+"°" }
            Rectangle { anchors.bottom:parent.bottom; width:parent.width; height:1; color:desk.line }
        }
    }
    Text { x:3; width:parent.width-6; topPadding:12; wrapMode:Text.Wrap; color:desk.muted; font.pixelSize:13; text:forecast.weather.note }
    Text {
        id:provider;objectName:"weather-source";activeFocusOnTab:true
        x:3; topPadding:3; font.pixelSize:13; font.underline:true; color:activeFocus?desk.accent:desk.muted; text:"天气数据由 Open-Meteo 提供"
        Accessible.role:Accessible.Button;Accessible.name:"打开 Open-Meteo 网站"
        Accessible.onPressAction:desk.browserLinks.visit(provider)
        Keys.onReturnPressed:desk.browserLinks.visit(provider)
        Keys.onEnterPressed:desk.browserLinks.visit(provider)
        Keys.onSpacePressed:desk.browserLinks.visit(provider)
        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked:desk.browserLinks.visit(provider) }
    }
}
