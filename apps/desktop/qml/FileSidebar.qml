import QtQuick 2.15
Item{
    id:bar
    property var host
    readonly property var rows:{
        var out=[{title:"常用"},
            {label:"最近使用",id:"used",icon:"clock",path:"@used"},
            {label:"星标文件",id:"star",icon:"star",path:"@star"},
            {label:"下载",id:"dl",icon:"download",path:fileOps.special("dl")},
            {label:"桌面",id:"desktop",icon:"desktop",path:fileOps.special("desk")}]
        var mobile=host.volumes.filter(function(row){return row.device.removable})
        if(mobile.length)out=out.concat([{title:"移动设备"}],mobile)
        out.push({title:"位置"},
            {label:"个人文件",id:"home",icon:"home",path:fileOps.home()},
            {label:"最近修改",id:"recent",icon:"sort",path:"@recent"},
            {label:"废纸篓",id:"trash",icon:"trash"},
            {title:"标签"},
            {label:"设计",id:"design",dot:"#ec9450",path:"@design"},
            {label:"旅行",id:"travel",dot:"#4b8fea",path:"@travel"})
        if(fileOps.favorites.length){
            out.push({title:"收藏"})
            fileOps.favorites.forEach(function(p,i){out.push({label:host.name(p),id:"bookmark"+i,icon:"star",path:p,bookmark:true})})
        }
        out.push({title:"更多"},{label:"文稿",id:"documents",icon:"doc",path:fileOps.special("documents")},
                 {label:"图片",id:"pictures",icon:"photo",path:fileOps.special("pictures")},
                 {label:"文件系统",id:"root",icon:"drive",path:"/"})
        if(fileIndex.root&&!out.some(function(r){return r.path===fileIndex.root}))out.push({label:host.name(fileIndex.root),id:"root-index",icon:"scan",path:fileIndex.root})
        host.volumes.forEach(function(row){if(!row.device.removable)out.push(row)})
        out.push({label:"连接服务器",id:"network",icon:"server"},{label:"手记资料库",id:"library",icon:"folder"})
        return out
    }
    function target(p){
        var pt=locations.mapFromItem(host,p.x,p.y)
        if(pt.y<0||pt.y>=locations.height)return ""
        var idx=locations.indexAt(pt.x,pt.y+locations.contentY)
        if(idx<0)return ""
        var item=rows[idx]
        return (item.path||"").startsWith("/")?item.path:""
    }
    function launch(m){
        if(m.id==="network")host.dialog("connect")
        else if(m.id==="trash")desk.showApp("trash")
        else if(m.id==="library")host.command("library")
        else if(m.device)host.chooseVolume(m,false)
        else if(m.path)host.view.go(m.path)
        else desk.toast("此位置未配置")
    }
    ListView{
        id:locations;anchors.fill:parent;anchors.bottomMargin:57;anchors.topMargin:5;clip:true;boundsBehavior:Flickable.StopAtBounds;model:bar.rows
        delegate:Item{
            id:place;width:bar.width;height:modelData.title?(index?43:30):36
            readonly property bool hasAction:!!modelData.device&&(!!modelData.device.removable||!!modelData.device.uri)
            Caption{visible:!!modelData.title;text:modelData.title||"";x:24;y:index?20:7;px:11;color:desk.muted}
            FileButton{
                objectName:"fm-side-"+modelData.id
                visible:!modelData.title;text:modelData.label||"";iconName:modelData.icon||"";leading:true
                tip:modelData.device?modelData.device.uri||text+(modelData.device.readOnly?"（只读）":"")+" · "+(modelData.path||"点击挂载"):
                    modelData.path&&modelData.path.startsWith("/")?modelData.path:text
                leftPadding:modelData.dot?34:0
                Rectangle{visible:!!modelData.dot;color:modelData.dot||"transparent";width:9;height:9;radius:5;x:16;anchors.verticalCenter:parent.verticalCenter}
                on:!!modelData.path&&modelData.path===host.view.place;solid:!!modelData.path&&modelData.path===host.dropPath
                x:12;width:parent.width-(place.hasAction?74:modelData.bookmark?50:24);height:34;pixels:14
                onClicked:bar.launch(modelData)
            }
            FileButton{
                objectName:place.hasAction?"fm-volume-"+modelData.id:""
                visible:place.hasAction||!!modelData.bookmark
                text:modelData.bookmark?"×":modelData.device&&modelData.device.mounted?"卸载":"挂载"
                tip:modelData.bookmark?"取消收藏":text+" "+(modelData.label||"")
                anchors.right:parent.right;anchors.rightMargin:10;width:place.hasAction?48:26
                y:place.hasAction?3:0;height:place.hasAction?28:32;quiet:place.hasAction;prominent:place.hasAction
                enabled:!fileOps.busy
                onClicked:{
                    if(modelData.bookmark)fileOps.favorite(modelData.path,false)
                    else host.chooseVolume(modelData,modelData.device.mounted)
                }
            }
        }
    }
    Rectangle{width:parent.width-30;x:15;y:parent.height-55;height:1;color:desk.line}
    FileButton{
        objectName:"fm-index";x:11;anchors.bottom:parent.bottom;anchors.bottomMargin:11;width:bar.width-22;leading:true
        iconName:"scan"
        text:!fileIndex.online?(fileIndex.remote?"索引服务未连接":"索引不可用"):
             !fileIndex.root?"设置搜索索引":!fileIndex.grantId?"重新授权目录":
             fileIndex.paused?"索引已暂停":fileIndex.busy?"正在建立索引":"已索引 "+fileIndex.count+" 项"
        tip:(fileIndex.remote?"本机后台服务（tandem-indexd）":"桌面内置索引")+" · "+fileIndex.status
        onClicked:host.dialog("index")
    }
}
