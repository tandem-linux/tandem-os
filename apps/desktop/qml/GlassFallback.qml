import QtQuick 2.15

// The software scene graph cannot sample the live backdrop. Paint the two
// large desktop surfaces once per size / palette change, never per frame.
Canvas {
    id: face
    required property bool night
    required property real corner
    required property real pointer
    readonly property real topInset: 15
    readonly property bool dock: height-topInset<130
    antialiasing: true
    onNightChanged: requestPaint()
    onCornerChanged: requestPaint()
    onPointerChanged: requestPaint()
    onWidthChanged: requestPaint()
    onHeightChanged: requestPaint()
    onVisibleChanged: if(visible)requestPaint()
    onPaint: {
        var c=getContext("2d"), w=width, h=height-topInset
        var r=Math.min(corner,w/2,h/2)
        if(r<1)return
        c.clearRect(0,0,width,height)
        c.save()
        c.translate(0,topInset)
        c.beginPath()
        c.moveTo(r,0)
        if(pointer>0){
            c.lineTo(pointer-24,0)
            c.quadraticCurveTo(pointer-9,0,pointer,-13)
            c.quadraticCurveTo(pointer+9,0,pointer+24,0)
        }
        c.lineTo(w-r,0)
        c.arcTo(w,0,w,r,r)
        c.lineTo(w,h-r)
        c.arcTo(w,h,w-r,h,r)
        c.lineTo(r,h)
        c.arcTo(0,h,0,h-r,r)
        c.lineTo(0,r)
        c.arcTo(0,0,r,0,r)
        c.closePath()
        var base=c.createLinearGradient(0,0,dock?w*.22:0,h)
        base.addColorStop(0,night?"#162947":dock?"#d5d2d3":"#e5e7ec")
        base.addColorStop(.58,night?"#192d50":dock?"#ded8d7":"#e5e8ef")
        base.addColorStop(1,night?(dock?"#142540":"#304162"):(dock?"#d6d4d6":"#cbcbd0"))
        c.fillStyle=base
        c.fill()
        c.clip()
        c.lineWidth=3
        c.strokeStyle=night?"rgba(219,228,255,.16)":"rgba(255,255,255,.64)"
        c.stroke()
        // Narrow strokes add the bright core without a hard circular spot.
        var widths=[82,58,38,25,17,11,7,4]
        var levels=[.047,.060,.070,.096,.12,.17,.27,.8]
        for(var i=0;i<2;i++){
            var x=i?w-r*.65:r*.65, y=i?h:0
            var glow=c.createRadialGradient(x,y,0,x,y,dock?84:116)
            glow.addColorStop(0,"rgba(255,245,250,1)")
            glow.addColorStop(.4,"rgba(255,240,249,.58)")
            glow.addColorStop(1,"rgba(255,246,247,0)")
            c.strokeStyle=glow
            for(var n=0;n<widths.length;n++){
                c.globalAlpha=levels[n]*(dock ? .58 : 1)
                c.lineWidth=widths[n]
                c.stroke()
            }
        }
        c.restore()
    }
}
