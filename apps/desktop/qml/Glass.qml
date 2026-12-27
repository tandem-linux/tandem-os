import QtQuick 2.15
Item {
    id: pane
    property real radius: 24
    property real pointerX: -1
    property bool desktopSurface: false
    property color tint: desk.dark ? "#a518263e" : "#a1eef5fc"
    property real shade: 1
    property real blur: 18
    property real rim: 1
    property real polish: radius>=20 ? .52 : .32
    property var texture: desk.wallMap
    property point pos: { x; y; width; height; desk.width; desk.height; return mapToItem(desk,0,0) }
    property real offsetX: pos.x
    property real offsetY: pos.y
    property bool darkMode: desk.dark
    readonly property real pad: shade>0 ? 58 : 0
    // Sample a downscaled scene, not this panel's descendants. The independent
    // texture prevents a feedback loop and leaves all labels and glyphs sharp.
    ShaderEffect {
        visible: !softwareMode
        x:-pane.pad; y:-pane.pad; width:pane.width+2*pane.pad; height:pane.height+2*pane.pad
        property variant source: pane.texture
        property variant unfiltered: pane.texture ? pane.texture.raw : null
        property size extent: Qt.size(pane.width,pane.height)
        property size displaySize: Qt.size(desk.width,desk.height)
        property point origin: Qt.point(pane.offsetX,pane.offsetY)
        property real pad: pane.pad
        property real radius: pane.radius
        property real pointer: pane.pointerX
        property real sigma: pane.blur * .64
        property color tint: pane.tint
        property real power: pane.shade*(pane.darkMode ? 1.32 : .90)
        property real edge: pane.rim
        property real finish: pane.polish
        property real night: pane.darkMode ? 1 : 0
        fragmentShader: "
            varying highp vec2 qt_TexCoord0;
            uniform sampler2D source;
            uniform sampler2D unfiltered;
            uniform highp vec2 extent;
            uniform highp vec2 displaySize;
            uniform highp vec2 origin;
            uniform highp float pad;
            uniform highp float radius;
            uniform highp float pointer;
            uniform highp float sigma;
            uniform lowp vec4 tint;
            uniform lowp float power;
            uniform lowp float edge;
            uniform highp float finish;
            uniform lowp float night;
            uniform lowp float qt_Opacity;
            highp float sdf(highp vec2 p, highp float r){
                highp vec2 q=abs(p)-extent*.5+r;
                return length(max(q,0.0))+min(max(q.x,q.y),0.0)-r;
            }
            void main(){
                highp vec2 xy=qt_TexCoord0*(extent+pad*2.0)-pad;
                highp vec2 p=xy-extent*.5;
                highp float r=min(radius,min(extent.x,extent.y)*.5);
                // Raise the top boundary towards the menu button. Keeping the
                // pointer in the same distance field avoids a visible join.
                if(pointer>=0. && xy.y<r) {
                    highp float tongue=max(1.-abs(xy.x-pointer)/26.,0.);
                    p.y+=13.*tongue*tongue*tongue;
                }
                highp float dist=sdf(p,r);
                highp float s1=max(0.0,sdf(p-vec2(0.,10.),r));
                highp float s2=max(0.0,sdf(p-vec2(0.,2.),r));
                lowp float alpha=clamp(power*(.106*exp(-s1*s1/750.)+.047*exp(-s2*s2/46.)),0.,.68);
                lowp vec4 shadow=vec4(vec3(.032,.082,.164)*alpha,alpha);
                if(dist>20.){gl_FragColor=qt_Opacity*shadow;return;}
                // Two soft light sources reflected across the rounded shoulder.
                // Use surface-local distances, so the glints follow a moving panel.
                highp vec2 a=xy-vec2(r*.66,6.);
                highp vec2 b=extent-xy-vec2(r*.66,6.);
                highp vec2 radii=vec2(68.,43.)*clamp(r/38.,.46,1.26);
                highp float tl=exp(-dot(a/radii,a/radii));
                highp float br=exp(-dot(b/radii,b/radii));
                highp float spot=tl+.84*br;
                highp float scatter=edge*finish*spot*exp(-abs(dist)*.19)*(.19+.16*night);
                shadow=mix(shadow,vec4(1.,.96,1.,1.),scatter);
                if(dist>0.8){gl_FragColor=qt_Opacity*shadow;return;}
                // The backdrop is already Gaussian-filtered. Use a smoothly bent
                // sample only at the perimeter, never a sharp strip of wallpaper.
                highp float depth = max(-dist,0.);
                highp vec2 q=abs(p)-extent*.5+r;
                highp vec2 grad=max(q,0.)*sign(p);
                highp vec2 normal=dot(grad,grad)>.0001 ? normalize(grad) : vec2(0.);
                highp float bevel=clamp(r*.42,4.,17.);
                highp float curve=1.-smoothstep(0.,bevel,depth);
                highp vec2 uv=(origin+xy-normal*curve*edge*bevel*.76)/displaySize;
                lowp vec3 rgb=texture2D(source,uv).rgb;
                lowp vec3 sharper=texture2D(unfiltered,uv).rgb;
                rgb=mix(rgb,sharper,clamp(.20-sigma*.014,0.,.18)+curve*edge*.055);
                lowp vec3 gray=vec3(dot(rgb,vec3(.2126,.7152,.0722)));
                rgb=mix(gray,rgb,mix(.72,1.07,night));
                rgb=tint.rgb+(1.-tint.a)*rgb;
                highp float shoulder=exp(-depth*.077);
                highp float line=exp(-pow(abs(depth-1.52)*(.60+.13*night),2.));
                highp float facing=abs(dot(normal,vec2(.48,.877)));
                highp float key=pow(facing,4.);
                highp float weight=finish*edge;
                highp vec3 pearl=vec3(1.,.995,1.);
                highp vec3 sheen=vec3(1.,.89,.93);
                // Gentle reflected light across large faces, separate from the rim.
                highp vec2 face=xy/extent;
                highp vec2 beam=(face-vec2(.34,.25))*vec2(2.9,2.55);
                highp float wash=exp(-dot(beam,beam));
                rgb+=weight*(1.-night)*(vec3(.055,.038,.026)*wash-vec3(.046,.041,.034)*smoothstep(.6,1.,face.y));
                // A soft interior bloom, a narrow specular core and a brighter
                // silhouette are independent. This keeps the centre readable.
                highp float body=(.016+key*.016+spot*(.36+.19*night))*shoulder;
                highp float halo=spot*.18*exp(-depth*.022);
                rgb=mix(rgb,mix(pearl,sheen,night*.64),weight*(body+halo));
                highp float seam=exp(-depth*.35);
                highp float band=mix(.59,.095,night)+key*.073;
                highp float flare=pow(spot,1.8+night*.52);
                highp float highlight=line*(band+flare*mix(.37,.72,night))
                        +seam*(.11+key*.065+flare*.28);
                rgb=mix(rgb,pearl,clamp(highlight*weight,0.,.936));
                rgb=mix(rgb,sheen,weight*night*flare*.20*exp(-abs(depth-4.)*.32));
                gl_FragColor=mix(vec4(rgb,1.),shadow,smoothstep(-.68,.68,dist))*qt_Opacity;
            }"
    }
    Repeater {
        model: softwareMode && pane.shade>0 ? 7 : 0
        Rectangle {x:-2-index*2; y:-index*1.45+1; width:pane.width+4+4*index; height:pane.height+4+4*index
            radius:pane.radius+index*2; color:"#0b192c"; opacity:pane.shade*(7-index)*.0045}
    }
    Loader {
        active: softwareMode && pane.desktopSurface && pane.visible
        x:0;y:-15;width:pane.width;height:pane.height+15
        sourceComponent: GlassFallback {
            night:pane.darkMode;corner:pane.radius;pointer:pane.pointerX
        }
    }
    Rectangle {
        visible:softwareMode && !pane.desktopSurface;anchors.fill:parent; radius:pane.radius
        color:Qt.tint(pane.darkMode?"#20365b":"#ced7e6",pane.tint)
        border.width:pane.rim; border.color:pane.darkMode?"#5cffffff":"#c0ffffff"
    }
}
