import QtQuick 2.15
// One shared, low resolution, two-pass Gaussian per backdrop. There is no
// dependency from a source scene to a panel displaying that same texture.
ShaderEffectSource {
    id: result
    visible:false
    property Item scene
    property alias raw:capture
    property real sigma:21
    readonly property size reduced:Qt.size(Math.ceil(desk.width/5),Math.ceil(desk.height/5))
    width:reduced.width;height:reduced.height
    textureSize:reduced;smooth:true
    readonly property string kernel:"
        varying highp vec2 qt_TexCoord0;
        uniform sampler2D source;
        uniform highp vec2 delta;
        uniform lowp float qt_Opacity;
        void main() {
            lowp vec4 sum=vec4(0.0);
            highp float weight=0.;
            for(int i=-10;i<=10;i++){
                highp float n=float(i);
                highp float k=exp(-0.03125*n*n);
                sum+=texture2D(source,qt_TexCoord0+n*delta)*k;
                weight+=k;
            }
            gl_FragColor=qt_Opacity*sum/weight;
        }"
    ShaderEffectSource {
        id:capture;visible:false;smooth:true
        sourceItem:result.scene
        width:result.width;height:result.height;textureSize:result.reduced
    }
    ShaderEffectSource {
        id:horizontal;visible:false;smooth:true
        width:result.width;height:result.height;textureSize:result.reduced
        sourceItem:ShaderEffect {
            width:result.width;height:result.height
            property variant source:capture
            property point delta:Qt.point(result.sigma*.25/desk.width,0)
            fragmentShader:result.kernel
        }
    }
    sourceItem:ShaderEffect {
        width:result.width;height:result.height
        property variant source:horizontal
        property point delta:Qt.point(0,result.sigma*.25/desk.height)
        fragmentShader:result.kernel
    }
}
