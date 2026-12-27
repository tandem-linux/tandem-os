import QtQuick 2.15

// The trend is built from actual completed samples. Missing values do not
// silently become zero in the graph or the gauge.
Canvas {
    id:canvas
    property string kind
    property real value
    property var samples:[]
    property bool graphOnly:false
    property color ink:desk.dark?"#a4c3ef":"#436f9e"
    property color track:desk.line
    onValueChanged:requestPaint()
    onSamplesChanged:requestPaint()
    onInkChanged:requestPaint()
    onKindChanged:requestPaint()
    onPaint:{
        var g=getContext("2d")
        g.clearRect(0,0,width,height);g.globalAlpha=1
        g.lineCap="round";g.lineJoin="round";g.lineWidth=2.2
        g.strokeStyle=ink;g.fillStyle=ink
        function path(parts) {
            g.beginPath()
            g.moveTo(parts[0],parts[1])
            for(var i=2;i<parts.length;i+=2)g.lineTo(parts[i],parts[i+1])
            g.stroke()
        }
        if(kind==="battery"){
            g.beginPath();g.roundedRect(25,13,44,22,5,5);g.stroke()
            path([73,21,73,27])
            if(value>=0)g.fillRect(29,17,36*value/100,14)
            else {g.strokeStyle=track;path([36,24,57,24])}
        }else if(kind==="cpu"||kind==="gpu"||kind==="memory"){
            if(samples.length>=2){
                var points=[]
                for(var i=0;i<samples.length;i++){
                    points.push(width-3-(samples.length-1-i)*(width-6)/(samples.length-1),height-4-(height-8)*samples[i]/100)
                }
                path(points)
                g.fillStyle=track;g.lineTo(width-3,height-1);g.lineTo(points[0],height-1);g.closePath();g.fill()
            }else if(!graphOnly){
                g.strokeStyle=ink
                g.globalAlpha=.52
                g.beginPath();g.roundedRect(39,10,28,28,5,5);g.stroke()
                g.beginPath();g.roundedRect(46,17,14,14,2,2);g.stroke()
                for(var j=0;j<3;j++){
                    var x=46+j*7,y=17+j*7
                    path([x,5,x,10]);path([x,38,x,43]);path([34,y,39,y]);path([67,y,72,y])
                }
            }
        }else if(kind==="storage"){
            g.lineWidth=6;g.strokeStyle=track
            g.beginPath();g.arc(53,24,18,0,Math.PI*2);g.stroke()
            if(value>0){
                g.strokeStyle=ink;g.beginPath()
                g.arc(53,24,18,-Math.PI/2,Math.PI*(2*value/100-.5));g.stroke()
            }
        }else if(kind==="home"){
            path([31,23,53,6,75,23]);path([37,23,37,41,48,41,48,30,58,30,58,41,69,41,69,23])
        }else if(kind==="news"){
            g.lineWidth=3
            for(var k=0;k<3;k++){
                g.beginPath();g.arc(37,39,4+14*k,-Math.PI/2,0);g.stroke()
            }
        }else if(kind==="tasks"){
            g.beginPath();g.arc(53,24,18,0,Math.PI*2);g.stroke()
            path([45,24,51,30,62,18])
        }else if(kind==="recent"||kind==="photos"){
            path([34,13,34,38,71,38,71,13,34,13])
            if(kind==="photos"){
                path([36,35,47,23,55,31,60,26,69,35])
                g.beginPath();g.arc(61,19,2,0,Math.PI*2);g.fill()
            }else path([35,12,35,8,48,8,53,13])
        }else if(kind==="activity"){
            path([29,24,40,24,47,11,55,37,62,19,67,24,76,24])
        }
    }
}
