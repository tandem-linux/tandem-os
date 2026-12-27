import QtQuick 2.15
import "WidgetData.js" as Data

Item {
    id: scene
    property var weather
    property int radius: 25
    property bool hovered: false
    property real drift: hovered ? 1 : 0
    readonly property var report: weather.report
    readonly property var current: Data.condition(report.code)
    readonly property string kind: current[1]
    readonly property bool dusk: desk.dark || !!report.night
    readonly property bool lunar: !!report.night || (desk.dark && !report.time)
    Behavior on drift { NumberAnimation { duration: 440; easing.type: Easing.OutCubic } }
    onDriftChanged: picture.requestPaint()
    onDuskChanged: picture.requestPaint()
    onLunarChanged: picture.requestPaint()
    onKindChanged: picture.requestPaint()
    Canvas {
        id: picture
        anchors.fill: parent
        antialiasing: true
        onPaint: {
            var g = getContext("2d")
            var night = scene.dusk
            var cloudy = ["rain","storm","fog","cloud"].indexOf(scene.kind)>=0
            function gradient(x1,y1,x2,y2,stops) {
                var p=g.createLinearGradient(x1,y1,x2,y2)
                for (var i=0;i<stops.length;i++) p.addColorStop(stops[i][0],stops[i][1])
                return p
            }
            function circle(x,y,r,c) {
                g.fillStyle=c; g.beginPath(); g.arc(x,y,r,0,2*Math.PI); g.fill()
            }
            function glow(x,y,r,c) {
                var p=g.createRadialGradient(x,y,0,x,y,r)
                p.addColorStop(0,c);p.addColorStop(1,"transparent");circle(x,y,r,p)
            }
            function ridge(points,c) {
                g.beginPath();g.moveTo(0,149)
                for(var i=0;i<points.length;i+=2)g.lineTo(points[i],points[i+1])
                g.lineTo(280,149);g.closePath();g.fillStyle=c;g.fill()
            }
            function shape(r) {
                g.beginPath()
                g.moveTo(r,0);g.lineTo(width-r,0);g.arcTo(width,0,width,r,r)
                g.lineTo(width,height-r);g.arcTo(width,height,width-r,height,r)
                g.lineTo(r,height);g.arcTo(0,height,0,height-r,r)
                g.lineTo(0,r);g.arcTo(0,0,r,0,r);g.closePath()
            }
            g.clearRect(0,0,width,height)
            g.save()
            shape(scene.radius);g.clip()
            g.scale(width/280,height/149)
            g.fillStyle=gradient(15,0,192,208,night?
                [[0,"#1e335c"],[.51,"#394d86"],[.78,"#747da9"],[1,"#d3aec1"]]:
                (cloudy?[[0,"#395375"],[1,"#8399b5"]]:[[0,"#336092"],[.52,"#6294ca"],[1,"#bddff2"]]))
            g.fillRect(0,0,280,149)
            if(night)glow(229,128,142,"rgba(212,170,169,0.69)")
            else glow(238,90,125,"rgba(221,238,255,0.78)")
            ridge([0,106,13,101,27,103,43,95,58,98,65,97,80,101,102,99,117,104,136,97,143,99,155,94,159,95,175,89,187,92,199,89,215,92,231,88,246,90,255,84,262,85,280,79],
                night?"#415281":(cloudy?"#627f9d":"#658bb2"))
            ridge([0,90,19,93,31,99,36,98,47,102,56,101,70,107,87,108,97,112,119,112,133,116,165,109,180,104,192,106,198,103,206,104,217,99,235,100,254,91,266,90,280,86],
                night?"#273e69":(cloudy?"#536c89":"#4d75a0"))
            ridge([0,103,17,105,31,110,49,115,65,114,79,117,104,118,122,122,151,120,172,122,192,118,204,118,219,112,230,113,248,108,261,109,280,102],
                night?"#1d2b51":(cloudy?"#3c5778":"#355e8c"))
            g.fillStyle=gradient(0,149,0,105,[[0,night?"#141c3b":"#163b70"],[1,"rgba(22,59,112,0)"]])
            g.fillRect(0,105,280,44)
            g.fillStyle=gradient(0,100,160,100,[[0,"rgba(24,58,104,0.19)"],[1,"rgba(24,58,104,0)"]])
            g.fillRect(0,0,160,149)
            if(scene.lunar) {
                var stars=[164,23,177,34,152,66,215,25,228,36,246,56,146,35,214,63]
                for (var s=0;s<stars.length;s+=2) circle(stars[s],stars[s+1],.95,"rgba(255,255,255,.65)")
            }
            // Compensate for the wider forecast sheet when painting the sun or moon.
            g.save()
            g.translate(217+scene.drift*2,45-scene.drift*3)
            g.scale((height/149)/(width/280),1)
            if(scene.kind==="fair" || scene.kind==="sun") {
                glow(0,0,54,scene.lunar?"rgba(221,232,255,.55)":"rgba(255,218,141,.74)")
                if(scene.lunar) {
                    g.fillStyle=gradient(-26,-18,18,21,[[0,"#fffce8"],[1,"#dee7ff"]])
                    g.beginPath();g.moveTo(-4,-27)
                    g.bezierCurveTo(-12,-9,7,10,27,1)
                    g.bezierCurveTo(26,17,15,28,0,28)
                    g.bezierCurveTo(-35,28,-36,-21,-4,-27)
                    g.fill()
                } else circle(0,0,scene.kind==="sun"?30:27.5,gradient(-17,-20,14,23,[[0,"#fffcd6"],[.48,"#ffdf85"],[1,"#ffbb55"]]))
            }
            g.restore()
            if(scene.kind!=="sun") {
                g.translate((scene.kind==="fair"?152:159)-4*scene.drift,scene.kind==="fair"?29:21)
                g.fillStyle=night?"#dfe8f9":"#fafdff"
                g.beginPath();g.moveTo(20,49)
                g.bezierCurveTo(2,49,2,25,18,23)
                g.bezierCurveTo(21,5,41,-1,53,14)
                g.bezierCurveTo(61,9,71,14,72,23)
                g.bezierCurveTo(89,21,92,48,74,49)
                g.closePath();g.fill()
                g.fillStyle="rgba(255,255,255,0.42)"
                g.beginPath();g.moveTo(38,49)
                g.bezierCurveTo(27,49,26,31,39,31)
                g.bezierCurveTo(43,18,57,16,64,27)
                g.bezierCurveTo(72,23,77,28,79,33)
                g.bezierCurveTo(90,33,89,49,79,49)
                g.fill()
                g.lineWidth=3;g.lineCap="round";g.strokeStyle="#e6f4ff"
                if(scene.kind==="rain"||scene.kind==="fog"){
                    for(var i=0;i<(scene.kind==="rain"?4:2);i++) {
                        g.beginPath()
                        if(scene.kind==="rain"){g.moveTo(27+i*12,55);g.lineTo(23+i*12,63+3*(i%2))}
                        else {g.moveTo(20+i*7,53+7*i);g.lineTo(64+i*7,53+7*i)}
                        g.stroke()
                    }
                } else if(scene.kind==="storm"){
                    g.fillStyle="#ffe1a3";g.beginPath()
                    g.moveTo(48,51);g.lineTo(34,63);g.lineTo(42,63);g.lineTo(37,71)
                    g.lineTo(55,57);g.lineTo(47,57);g.lineTo(53,51);g.fill()
                } else if(scene.kind==="snow") {
                    for(var j=0;j<4;j++)circle(27+j*12,55+5*(j%2),2.3,"#e6f4ff")
                }
            }
            g.restore()
            shape(scene.radius)
            g.strokeStyle="rgba(255,255,255,.38)";g.lineWidth=2.5;g.stroke()
        }
    }
    Row {
        x: scene.width*.075; y: scene.height*.116; spacing: 10
        Text { text: scene.weather.city; color: "white"; font.pixelSize: 18; font.weight: Font.DemiBold }
        Text { anchors.verticalCenter: parent.verticalCenter; text: scene.weather.status; color: "#f3f7ff"; font.pixelSize: 12 }
    }
    Text {
        x: scene.width*.075; y: scene.height*.26
        font.family: "Liberation Sans"; font.pixelSize: Math.min(56,scene.height*.34)
        font.letterSpacing: -1.6; color: "white"; text: Math.round(scene.report.temp)+"°"
    }
    Text {
        x: scene.width*.075; y: scene.height*.888-height
        color: "white"; font.pixelSize: 15; font.weight: Font.Medium; text: scene.current[0]
    }
    Text {
        x: scene.width*.925-width; y: scene.height*.888-height
        color: "white"; font.pixelSize: 14; text: "高 "+Math.round(scene.report.days[0].high)+"°  低 "+Math.round(scene.report.days[0].low)+"°"
    }
}
