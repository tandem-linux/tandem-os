import QtQuick 2.15
Item {
    id: frame
    property string appId
    property string title
    property string groupId
    property int space:0
    readonly property bool local:space===desk.spaceIndex
    property alias preview:sheet
    property string layoutMode:"free"
    property real px; property real py; property real pw; property real ph
    property int order:1
    property bool minimized:false
    property bool centerOnRestore:false
    property bool closing:false
    property bool moving:false
    property alias content: body.item
    readonly property bool front: desk.active===frame
    readonly property bool parked: local && !!desk.stage && !!desk.active && groupId!==desk.active.groupId
    readonly property int slot: desk.parked.indexOf(frame)
    readonly property int member: desk.groupMembers.indexOf(frame)
    readonly property bool grouped: desk.groupMembers.length>1&&member>=0
    readonly property real topEdge: desk.barH+9
    readonly property real leftEdge: desk.railW+10
    readonly property real availW: desk.width-leftEdge-10
    readonly property real availH: desk.dockY-15-topEdge
    readonly property real corner: layoutMode==="max"||grouped||split ? 16 : 22
    readonly property bool foreground: front || closing || flight.running
    readonly property var backdrop: foreground && !parked ? desk.sceneMap : desk.wallMap
    Binding on parent { value: frame.foreground ? desk.upperWindows : desk.lowerWindows }
    readonly property real thumbW: Math.min(desk.railW*.82,((availH-(desk.pages>1?68:0))/Math.max(1,desk.parked.length)-36)*1.51)
    readonly property real railHeight: thumbW*.65+36
    readonly property bool split: layoutMode==="left"||layoutMode==="right"
    readonly property int cols:desk.groupMembers.length<=2?2:desk.groupMembers.length<=4?2:3
    readonly property int rows:Math.ceil(desk.groupMembers.length/cols)
    readonly property real targetWidth: grouped ? (availW-10*(cols-1))/cols : split ? (availW-10)/2 : layoutMode==="max"?availW:Math.min(pw,availW)
    readonly property real targetHeight:grouped ? (availH-10*(rows-1))/rows : layoutMode!=="free"?availH:Math.min(ph,availH)
    readonly property real normalX:grouped?leftEdge+(member%cols)*(width+10):layoutMode==="right"?leftEdge+width+10:layoutMode!=="free"?leftEdge:desk.clamp(px,leftEdge,desk.width-width-10)
    readonly property real normalY:grouped?topEdge+Math.floor(member/cols)*(height+10):layoutMode==="free"?desk.clamp(py,topEdge,desk.dockY-15-height):topEdge
    width:Math.round(targetWidth);height:Math.round(targetHeight)
    x:Math.round(parked?(desk.railW-thumbW)*.5:normalX)
    y:Math.round(parked?topEdge+(availH-desk.parked.length*railHeight)/2+slot*railHeight:normalY)
    visible:local&&(closing||flight.running||(parked?slot>=0:!minimized))
    z:closing||flight.running?70000:(parked?0:order)
    property bool live:false
    readonly property bool ease:local&&live&&!reduceMotion&&!moving&&!flight.running
    Behavior on x {enabled:frame.ease;NumberAnimation{duration:260;easing.type:Easing.OutCubic}}
    Behavior on y {enabled:frame.ease;NumberAnimation{duration:260;easing.type:Easing.OutCubic}}
    Behavior on width {enabled:frame.ease;NumberAnimation{duration:245;easing.type:Easing.OutCubic}}
    Behavior on height {enabled:frame.ease;NumberAnimation{duration:245;easing.type:Easing.OutCubic}}
    Component.onCompleted:live=true
    property real sizeFactor:parked ? thumbW/Math.max(1,width) : 1
    Behavior on sizeFactor {enabled:frame.ease;NumberAnimation{duration:275;easing.type:Easing.OutCubic}}
    property real t:0
    property point landing:Qt.point(0,0)
    function smooth(n){n=desk.clamp(n,0,1);return n*n*(3-2*n)}
    function warp(){
        var w=width,h=height
        if(t<=0||w<1||h<1)return Qt.matrix4x4(1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1)
        var tx=landing.x-x,ty=landing.y-y
        var head=smooth((t-.065)/.935),tail=smooth(t/.84)
        var a=w+(32-w)*head,b=Math.max(w+(32-w)*smooth(t/.73),a*.26),k=a/b
        var lx=w/2+(tx-w/2)*head-a/2,bx=w/2+(tx-w/2)*tail-b/2
        var iy=(ty-9)*head,by=h+(ty+9-h)*tail
        return Qt.matrix4x4(a/w,(bx*k-lx)/h,0,lx, 0,(by*k-iy)/h,0,iy, 0,0,1,0, 0,(k-1)/h,0,1)
    }
    transform:[
        Scale{origin.x:0;origin.y:0;xScale:frame.sizeFactor;yScale:frame.sizeFactor},
        Matrix4x4{matrix:frame.warp()}
    ]
    opacity: 1-.91*smooth((t-.76)/.24)
    function containsPoint(ax,ay){return ax>=x&&ax<x+width&&ay>=y&&ay<y+height}
    function enter(){if(!reduceMotion)intro.restart()}
    function shrink(){
        if(reduceMotion||desk.stage){t=0;return}
        landing=desk.dock.targetFor(appId);flight.stop();flight.to=1;flight.duration=590*(1-t);flight.start()
    }
    function restore(instant){
        // A fresh session preloads Files before the Wayland output is sized.
        if(centerOnRestore){centerOnRestore=false;center()}
        if(instant||reduceMotion||desk.stage){t=0;return}
        landing=desk.dock.targetFor(appId)
        if(!flight.running)t=1
        flight.stop();flight.to=0;flight.duration=590*t;flight.start()
    }
    onParkedChanged:if(parked){flight.stop();t=0}
    NumberAnimation {id:flight;target:frame;property:"t"}
    NumberAnimation {id:intro;target:sheet;property:"scale";from:.94;to:1;duration:255;easing.type:Easing.OutCubic}
    function retire(){
        var hide=!visible||parked||reduceMotion;closing=true;flight.stop()
        if(hide){frame.destroy();return}
        intro.stop();fade.start()
    }
    ParallelAnimation {id:fade
        NumberAnimation {target:sheet;property:"opacity";to:0;duration:182;easing.type:Easing.InOutQuad}
        NumberAnimation {target:sheet;property:"scale";to:.93;duration:182;easing.type:Easing.InOutQuad}
        onFinished:frame.destroy()
    }
    function maximize(){desk.tile(frame,layoutMode==="max"?"free":"max")}
    function center(){layoutMode="free";px=(desk.width+desk.railW-pw)/2;py=topEdge+(availH-ph)/2;desk.saveSoon()}
    function moveFromBar(point,offset) {
        moving=true
        layoutMode="free"
        px=point.x-offset.x
        py=point.y-offset.y
        desk.pinZone=(desk.generated(appId)||desk.card(appId))&&point.x>=26&&point.x<284&&point.y>desk.barH+20&&point.y<desk.barH+183
        desk.snapPreview=desk.pinZone?0:point.y<desk.barH+15?3:point.x<desk.railW+20?1:point.x>desk.width-20?2:0
    }
    function endMove(apply) {
        const pin=desk.pinZone, zone=desk.snapPreview
        desk.pinZone=false
        desk.snapPreview=0
        moving=false
        if(!apply)return
        if(pin){desk.pinCard(desk.card(appId)?appId.slice(5):appId);return}
        if(zone)layoutMode=["free","left","right","max"][zone]
        desk.saveSoon()
    }
    Item {
        id:sheet; anchors.fill:parent
        enabled:!frame.parked&&!frame.closing&&!frame.minimized
        WindowSurface {
            anchors.fill:parent
            targetFrame:frame
            sidebarWidth:header.sidebarWidth
            barHeight:header.height
        }
        Item {
            id:shell;anchors.fill:parent;clip:true
            layer.enabled: !softwareMode
            layer.smooth:true
            layer.effect:ShaderEffect {
                property real corner:frame.corner
                property size box:Qt.size(frame.width,frame.height)
                property variant source
                property real waist:Math.pow(Math.sin(Math.PI*frame.t),2)*.089
                fragmentShader:"
                    varying highp vec2 qt_TexCoord0;
                    uniform sampler2D source;
                    uniform highp float corner;
                    uniform highp float waist;
                    uniform highp vec2 box;
                    uniform lowp float qt_Opacity;
                    void main(){
                        highp vec2 uv=qt_TexCoord0;
                        uv.x=(uv.x-.5)/(1.-waist*sin(3.14159265*uv.y))+.5;
                        highp vec2 d=abs((uv-.5)*box)-box*.5+corner;
                        highp float edge=length(max(d,0.))+min(max(d.x,d.y),0.)-corner;
                        lowp vec4 col=texture2D(source,uv);
                        gl_FragColor=qt_Opacity*col*(1.-smoothstep(-1.3,.1,edge));
                    }"
            }
            MouseArea {anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true}
            WindowBar {
                id:header
                width:parent.width
                targetFrame:frame
                title:body.item && body.item.windowTitle || frame.title
                sidebarWidth:body.item && body.item.windowSidebarWidth || 0
            }
            Loader {
                id:body
                anchors.top:header.bottom
                anchors.bottom:parent.bottom
                width:parent.width
                clip:true
                sourceComponent:desk.card(frame.appId)?cardPage:frame.appId==="studio"?studioPage:desk.generated(frame.appId)?wishPage:["files","notes","trash"].indexOf(frame.appId)>=0?filePage:settingsPage
            }
            Component{id:filePage;FileManager{appId:frame.appId;front:frame.front;windowBar:header}}
            Component{id:studioPage;StudioPane{windowBar:header}}
            Component{id:cardPage;CardWindow{kind:frame.appId.slice(5);windowBar:header}}
            Component{id:wishPage;WishPane{appId:frame.appId;windowBar:header}}
            Component{id:settingsPage;SettingsPane{appId:frame.appId}}
        }
        Rectangle {
            anchors.fill:parent;radius:frame.corner;color:"transparent";border.width:1
            border.color:desk.dark?(frame.front?"#71e2efff":"#33dfedff"):(frame.front?"#d9ffffff":"#adffffff")
        }
        Repeater {
            model:["n","e","s","w","nw","ne","se","sw"]
            delegate: MouseArea {
                readonly property bool west:modelData.indexOf("w")>=0
                readonly property bool north:modelData.indexOf("n")>=0
                readonly property bool cornerEdge:index>=4
                readonly property bool vertical:index===0||index===2
                enabled:!frame.grouped&&frame.layoutMode==="free"
                x: west?0:vertical?12:frame.width-width
                y: north?0:!vertical&&!cornerEdge?12:frame.height-height
                width:cornerEdge?12:vertical?frame.width-24:5
                height:cornerEdge?12:vertical?5:frame.height-24
                cursorShape:cornerEdge?(west===north?Qt.SizeFDiagCursor:Qt.SizeBDiagCursor):vertical?Qt.SizeVerCursor:Qt.SizeHorCursor
                property point down;property rect initial
                onPressed:{frame.moving=true;down=mapToItem(desk,mouse.x,mouse.y);initial=Qt.rect(frame.x,frame.y,frame.width,frame.height)}
                onPositionChanged:{
                    if(!pressed)return
                    var p=mapToItem(desk,mouse.x,mouse.y),dx=p.x-down.x,dy=p.y-down.y
                    if(!vertical){
                        var w=desk.clamp(initial.width+(west?-dx:dx),330,west?initial.x+initial.width-frame.leftEdge:desk.width-initial.x-10)
                        frame.pw=w;frame.px=initial.x+(west?initial.width-w:0)
                    }
                    if(vertical||cornerEdge){
                        var h=desk.clamp(initial.height+(north?-dy:dy),230,north?initial.y+initial.height-frame.topEdge:desk.dockY-initial.y-15)
                        frame.ph=h;frame.py=initial.y+(north?initial.height-h:0)
                    }
                }
                onReleased:{frame.moving=false;desk.saveSoon()}
                onCanceled:frame.moving=false
            }
        }
    }
    Rectangle {
        visible:frame.parked
        anchors.fill:parent;color:"transparent";border.color:"#65ffffff";border.width:4;radius:frame.corner
        MouseArea {
            id:thumb;objectName:"thumb-"+frame.appId;anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor
            onClicked:{if(mouse.modifiers&Qt.ShiftModifier)desk.group(frame);else desk.focusWindow(frame,true)}
        }
        Rectangle {
            anchors.top:parent.bottom;anchors.horizontalCenter:parent.horizontalCenter;anchors.topMargin:5/scale
            scale:1/Math.max(.01,frame.sizeFactor);transformOrigin:Item.Top
            width:Math.min(frame.thumbW,miniText.implicitWidth+28);height:22;radius:6;color:"#9c1c2f48"
            Image{x:4;y:3;width:16;height:16;source:desk.icon(desk.art(frame.appId))}
            Caption{id:miniText;x:23;height:22;width:parent.width-26;px:11;text:frame.title;color:"white"}
        }
        Rectangle {
            anchors.right:parent.right;anchors.top:parent.top;width:24;height:24;radius:12
            scale:1/Math.max(.01,frame.sizeFactor);transformOrigin:Item.Center
            color:add.containsMouse?"#badcff":"#f0f7ff"
            opacity:thumb.containsMouse||add.containsMouse?1:.6
            Caption{anchors.centerIn:parent;text:"+";px:17;color:"#153046"}
            MouseArea{id:add;objectName:"join-"+frame.appId;anchors.fill:parent;hoverEnabled:true;cursorShape:Qt.PointingHandCursor;onClicked:desk.group(frame)}
        }
    }
}
