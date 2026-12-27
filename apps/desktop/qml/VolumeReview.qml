import QtQuick 2.15
import QtQuick.Window 2.15
import "VolumeIntent.js" as Volume

Column {
    id:review
    spacing:14
    signal hint(string message)
    signal back()
    readonly property var channel:typeof volumeSession!=="undefined"?volumeSession:null
    readonly property bool available:!!channel && channel.available
    readonly property var snapshot:available?channel.state:({})
    readonly property string phase:snapshot.phase || ""
    readonly property bool showing:phase!==""
    readonly property bool ready:phase==="preview" || phase==="applied"
    readonly property bool foreground:available && desk.ready && desk.panel==="assistant" &&
        desk.assistantEnabled && !windowActions.localBusy && !!Window.window && Window.window.active
    property int space:-1
    visible:showing
    enabled:visible && foreground
    function offer(text){
        var level=Volume.parse(text)
        if(level===null)return false
        if(level<0)hint("请单独指定 0% 到 100% 之间的整数，例如「把音量调到 30%」。")
        else if(!foreground || !systemServices.volumeAvailable)hint("当前无法调节默认音频输出。")
        else if(!systemServices.volumeReviewAvailable)
            hint("助手需要可核验的 PipeWire 输出，当前音量应在 0% 到 100% 之间。请先查看控制中心。")
        else{
            space=desk.spaceIndex
            hint("")
            channel.preview(level)
        }
        return true
    }
    function reset(){
        if(channel)channel.stop()
        space=-1
    }
    onForegroundChanged:if(showing && !foreground)reset()
    Timer {id:guard;interval:550}
    onPhaseChanged:{
        if(ready)guard.restart()
        if(showing)cancel.forceActiveFocus()
    }
    Connections {
        target:desk
        function onSpaceIndexChanged(){if(review.showing)review.reset()}
    }
    Caption {
        width:parent.width;strong:true;px:20
        text:review.phase==="preview"?"调整音量":review.phase==="applied" || review.phase==="expired"?"音量已调整":
             review.phase==="timeout"?"预览已过期":
             review.phase==="undone"?"已恢复原音量":review.phase==="same"?"已是目标音量":
             review.phase==="checking"?"正在核对输出设备…":review.phase==="unknown"?"请检查当前音量":"本次操作已停止"
    }
    Caption {
        width:parent.width;px:15;wrapMode:Text.WrapAnywhere;elide:Text.ElideNone
        visible:review.ready || review.phase==="undone" || review.phase==="same"
        text:review.snapshot.device || ""
    }
    Caption {
        width:parent.width;px:26;strong:true;color:desk.accent
        visible:review.ready || review.phase==="undone" || review.phase==="same"
        text:!visible?"":review.phase==="preview"?review.snapshot.from+"%  →  "+review.snapshot.to+"%":
            (review.phase==="applied"?review.snapshot.to:review.snapshot.from)+"%"
    }
    Caption {
        width:parent.width;px:14;color:desk.muted;wrapMode:Text.Wrap;elide:Text.ElideNone
        visible:review.phase!=="checking"
        text:review.phase==="timeout"?"本次未调整音量。请返回后重新预览。":
             review.phase==="expired"?"快速恢复已过期。可在控制中心调节音量。":
             review.phase==="changed"?"设备、音量或会话已变化，或无法核实当前输出。请重新预览。":
             review.phase==="unknown"?"修改请求已发出，未能确认结果。请在控制中心查看。":
             review.phase==="applied"?(review.snapshot.muted?"仍为静音。":"")+"90 秒内可在此恢复，关闭面板后失效。":
             review.snapshot.muted?"当前已静音，调整音量不会取消静音。":"仅调节此设备，静音状态保持不变。"
    }
    Row {
        anchors.right:parent.right;spacing:10
        TaskButton {
            id:cancel;objectName:"volume-close"
            text:review.phase==="preview"?"取消":review.phase==="checking"?"关闭":"返回"
            onClicked:{review.reset();review.back()}
        }
        TaskButton {
            objectName:"volume-apply";visible:review.phase==="preview"
            enabled:visible && !guard.running
            text:"确认调整";primary:true
            onClicked:if(visible && review.foreground && review.space===desk.spaceIndex)review.channel.apply()
        }
        TaskButton {
            objectName:"volume-undo";visible:review.phase==="applied"
            enabled:visible && !guard.running
            text:visible?"恢复到 "+review.snapshot.from+"%":"恢复"
            onClicked:if(visible && review.foreground && review.space===desk.spaceIndex)review.channel.undo()
        }
    }
}
