import QtQuick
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
    readonly property url kernel:Qt.resolvedUrl("shaders/blur.frag.qsb")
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
            property var source:capture
            property point delta:Qt.point(result.sigma*.25/desk.width,0)
            fragmentShader:result.kernel
        }
    }
    sourceItem:ShaderEffect {
        width:result.width;height:result.height
        property var source:horizontal
        property point delta:Qt.point(0,result.sigma*.25/desk.height)
        fragmentShader:result.kernel
    }
}
