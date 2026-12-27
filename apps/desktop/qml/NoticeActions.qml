import QtQuick 2.15

// Rebuild the buttons on replacement, even if their labels look identical.
// Opaque action keys never leave the D-Bus service.
Grid {
    id: strip
    property var notice
    property string prefix
    readonly property var commands: {
        var options=desk.noticeActions(notice),buttons=[]
        if(options)for(var i=0;i<options.labels.length;i++)
            buttons.push({label:options.labels[i],revision:options.revision,id:notice.remote})
        return buttons
    }
    columns:width<commands.length*88?1:Math.max(1,commands.length)
    spacing:8
    visible:commands.length>0
    Repeater {
        model:strip.commands
        TaskButton {
            objectName:strip.prefix+"-"+index
            implicitWidth:(strip.width-(strip.columns-1)*strip.spacing)/strip.columns
            implicitHeight:Math.max(34,caption.implicitHeight+10)
            text:modelData.label
            contentItem:Caption {
                id:caption;text:modelData.label;textFormat:Text.PlainText
                color:desk.dark?"#c3ddff":"#235b99"
                px:13;strong:true;horizontalAlignment:Text.AlignHCenter
                wrapMode:Text.WrapAnywhere;elide:Text.ElideNone;leftPadding:6;rightPadding:6
            }
            onClicked:if(visible && strip.notice && strip.notice.remote===modelData.id)
                desk.invokeNotice(strip.notice,modelData.revision,index)
        }
    }
}
