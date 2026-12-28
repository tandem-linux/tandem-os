import QtQuick
import QtQuick.Controls

FocusScope {
    id: finder
    anchors.fill:parent
    readonly property bool launcher:desk.panel==="launcher"
    readonly property var login:desk.loginDesktop && typeof loginPreferences!=="undefined"?loginPreferences:null
    function openTerminal(){
        if(login && login.hasTerminal && visible && activeFocus && desk.ready && !desk.inWelcome &&
           !desk.requestedPower && !systemServices.locked)login.openTerminal(finder)
    }
    onActiveFocusChanged:if(!activeFocus && login)login.cancelTerminal()
    Connections {
        target:finder.login
        function onTerminalOpening(){desk.dismiss()}
        function onTerminalUnavailable(){
            if(!systemServices.locked)desk.toast(finder.login.terminalRunning?
                "终端已打开，按 Ctrl + Alt + Home / End 切换工作区。":"无法打开终端，请检查登录会话和终端安装。")
        }
    }
    property int selected:-1
    readonly property var apps:[
        {key:"files",title:"文件",words:"files finder 文件夹 目录 个人空间 文件管理"},
        {key:"notes",title:"手记",words:"notes 便笺 笔记 记事 记录"},
        {key:"studio",title:"许愿画室",words:"studio 许愿 AI a2ui 生成 热更新 对话 窗口"},
        {key:"settings",title:"设置",words:"settings 外观 显示 主题 声音"},
        {key:"keys",title:"键盘快捷键",words:"keys 键盘 快捷键"},
        {key:"guide",title:"台前调度指南",words:"guide 使用帮助"},
        {key:"about",title:"关于 tandem OS",words:"about 版本"}]
    property var diskMatches:[]
    property bool searchingFiles:false
    property string diskError:""
    property int seq:0
    property int openWhenReady:-1
    readonly property string activeGrant:fileIndex.online?fileIndex.grantId:""
    onActiveGrantChanged:if(visible){openWhenReady=-1;queueDisk()}
    function queueDisk(){
        diskMatches=[];seq++;waitDisk.stop();diskError=""
        searchingFiles=!!(visible&&!launcher&&activeGrant&&field.text.trim())
        if(searchingFiles)waitDisk.start()
    }
    Timer{id:waitDisk;interval:160;onTriggered:fileIndex.search("finder-"+finder.seq,field.text.trim(),"","")}
    Connections{
        target:fileIndex
        function onResults(tag,entries,error){
            if(tag!=="finder-"+finder.seq||!finder.visible)return
            finder.searchingFiles=false
            finder.diskError=error||""
            finder.diskMatches=entries.slice(0,15)
            if(finder.openWhenReady===finder.seq){
                finder.openWhenReady=-1
                var hit=finder.matches[0]
                if(!error && entries.length && hit && !hit.terminal && !hit.browser)finder.pick(0)
            }
        }
        function onRefreshed(){if(finder.visible)finder.queueDisk()}
    }
    onVisibleChanged:if(!visible){seq++;diskMatches=[];waitDisk.stop();searchingFiles=false;diskError=""}
    readonly property var matches:{
        if(!visible)return []
        var q=field.text.trim().toLowerCase(), found=[]
        function includes(s){return !q || String(s||"").toLowerCase().indexOf(q)!==-1}
        for(var i=0;i<apps.length;i++){
            var a=apps[i]
            if(includes(a.title+" "+a.words))found.push({appId:a.key,arg:"",category:"应用",icon:desk.art(a.key),title:a.title})
        }
        if(q && includes("废纸篓 trash 回收站 删除 恢复"))
            found.push({appId:"files",arg:"trash:///",category:"文件 · 位置",icon:"trash",title:"废纸篓"})
        // Local actions never go through showApp, session restore or delayed file results.
        var slot=4
        if(login && login.hasTerminal && includes("终端 terminal foot 命令行"))
            found.splice(slot++,0,{appId:"terminal",terminal:true,title:"终端",category:"应用 · Ctrl+D 退出",icon:"window"})
        if(desk.browserLinks.installed && desk.browserLinks.foreground && includes("Firefox 浏览器 网页 web"))
            found.splice(slot,0,{appId:"browser",browser:true,title:"Firefox 浏览器",category:"应用 · Firefox ESR",
                                 iconSource:"file:///usr/share/icons/hicolor/48x48/apps/firefox-esr.png"})
        var docs=desk.wishes?desk.wishes.documents:[]
        docs.forEach(function(doc){if(includes(doc.title))found.push({appId:doc.id,arg:"",category:"生成窗口",icon:"studio",title:doc.title})})
        if(!launcher){
            if(q)diskMatches.forEach(function(f){
                found.push({appId:"files",arg:"show:"+f.path,category:f.reason+" · "+fileOps.parent(f.path),
                            icon:f.kind==="folder"?"desktop-folder":"files",title:f.name,
                            photo:f.kind==="photo"&&!f.link?f:null})
            })
            if(q && desk.library){
                var rev=desk.library.revision
                desk.library.search(q).slice(0,24).forEach(function(item){
                    var source=desk.library.get(item.arg)
                    var icon=source&&source.type==="folder"?"desktop-folder":item.appId==="notes"?"notes":"files"
                    found.push({appId:item.appId,arg:item.arg,category:item.category,icon:icon,title:item.title})
                })
            }
            desk.frames.forEach(function(f){if(f&&!f.closing&&includes(f.title))found.push({appId:f.appId,arg:"",category:f.local?"已打开的窗口":desk.spaces[f.space],icon:"window",title:f.title})})
        }
        return launcher?found:found.slice(0,45)
    }
    function begin(){
        selected=-1;field.clear();grid.reset();field.forceActiveFocus()
        results.positionViewAtBeginning()
    }
    function leaveFolder(){if(launcher&&grid.folderId)grid.back();else desk.dismiss()}
    function pick(index){
        if(index<0||index>=matches.length)return
        var hit=matches[index]
        if(hit.terminal)return openTerminal()
        if(hit.browser)return desk.browserLinks.openBrowser(finder)
        desk.dismiss();desk.showApp(hit.appId,hit.arg)
    }
    function move(step){
        var count=matches.length;if(!count)return
        var initial=step>0?0:count-1
        selected=selected<0?initial:(selected+step+count)%count
        results.positionViewAtIndex(selected,ListView.Contain)
    }
    Rectangle{
        anchors.left:parent.left;anchors.right:parent.right;y:desk.barH;height:parent.height-y;color:desk.dark?"#28050e1e":"#21192639"
        MouseArea{anchors.fill:parent;acceptedButtons:Qt.AllButtons;onClicked:desk.dismiss();onWheel:wheel.accepted=true}
    }
    Item {
        id:panel;anchors.horizontalCenter:parent.horizontalCenter
        y:desk.barH+Math.max(20,Math.min(115,Math.round(finder.height*.10)))
        width:Math.min(610,finder.width-30)
        height:Math.max(145,Math.min(finder.height-y-28,headAndField.height+(finder.launcher?grid.compact?206:312:finder.matches.length?finder.matches.length*51:60)+34))
        Glass{anchors.fill:parent;texture:desk.overlayMap;radius:25;tint:desk.dark?"#df222d40":"#e8f5f9ff"}
        MouseArea{anchors.fill:parent;acceptedButtons:Qt.AllButtons;onWheel:wheel.accepted=true}
        Item {
            id:headAndField;x:22;y:16;width:parent.width-44;height:87
            Caption{id:heading;px:23;strong:true;height:31;text:finder.launcher?"启动器":"搜索"}
            Caption {
                id:hints;objectName:"finder-shortcuts"
                anchors.left:heading.right;anchors.leftMargin:14
                anchors.right:closeButton.left;anchors.rightMargin:14
                height:31;px:12;color:desk.muted;horizontalAlignment:Text.AlignRight
                FontMetrics {id:measure;font:hints.font}
                text:{
                    if(field.text || field.inputMethodComposing)return ""
                    var keys=[]
                    if(desk.assistantEnabled)keys.push("本机助手  Ctrl+Shift+K")
                    if(desk.taskCenterEnabled)keys.push("任务中心  Ctrl+Shift+J")
                    if(systemServices.lockAvailable && !systemServices.locked)keys.push("锁屏  Ctrl+Alt+L")
                    while(keys.length && measure.advanceWidth(keys.join("     "))>width-2)keys.pop()
                    return keys.join("     ")
                }
            }
            TileButton{id:closeButton;objectName:"finder-close";anchors.right:parent.right;y:0;symbol:"close";width:30;height:30;Accessible.name:"关闭";onClicked:desk.dismiss()}
            Rectangle{
                id:searchBox;anchors.bottom:parent.bottom;width:parent.width;height:43;radius:12
                color:desk.dark?"#d22a3646":"#dcffffff";border.width:1;border.color:field.activeFocus?desk.accent:desk.line
                Mark{x:12;anchors.verticalCenter:parent.verticalCenter;name:"search";size:21}
                TextField{
                    id:field;objectName:"finderInput";anchors.left:parent.left;anchors.leftMargin:42;anchors.right:parent.right;anchors.rightMargin:10;anchors.verticalCenter:parent.verticalCenter;height:37
                    padding:0;font.pixelSize:16;color:desk.ink;placeholderTextColor:desk.muted;background:null;selectByMouse:true
                    placeholderText:finder.launcher?"查找应用或生成的窗口":"搜索应用、文件和窗口"
                    onTextChanged:{
                        if(desk.browserLinks.source===finder)desk.browserLinks.cancel()
                        finder.queueDisk();finder.selected=-1;grid.reset();results.positionViewAtBeginning()
                    }
                    Keys.onPressed:{
                        if(inputMethodComposing)return
                        if(finder.launcher&&grid.navigate(event.key)){event.accepted=true;return}
                        if(event.key===Qt.Key_Down){finder.move(1);event.accepted=true}
                        else if(event.key===Qt.Key_Up){finder.move(-1);event.accepted=true}
                        else if(event.key===Qt.Key_Return||event.key===Qt.Key_Enter){if(finder.matches.length)finder.pick(Math.max(0,finder.selected));else if(!finder.launcher&&field.text.trim())finder.openWhenReady=finder.seq;event.accepted=true}
                        else if(event.key===Qt.Key_Escape){finder.leaveFolder();event.accepted=true}
                    }
                }
            }
        }
        ListView {
            id:results;objectName:"finderResults";visible:!finder.launcher&&count>0
            x:22;y:headAndField.y+headAndField.height+9;width:parent.width-44;height:Math.max(0,parent.height-y-14);clip:true;spacing:1
            model:finder.launcher?[]:finder.matches;ScrollBar.vertical:ScrollBar{}
            delegate:Rectangle{
                id:row;objectName:modelData.terminal?"finder-terminal":modelData.browser?"finder-browser":
                    modelData.arg==="trash:///"?"finder-trash":String(modelData.arg||"").startsWith("show:")?"finder-file-"+modelData.title:""
                width:results.width;height:50;radius:10
                color:finder.selected===index||rowArea.containsMouse?(desk.dark?"#4b617d":"#dbe8f8"):"transparent"
                Image{
                    readonly property var photo:modelData.photo||null
                    objectName:photo&&status===Image.Ready?"finder-photo-"+modelData.title:""
                    x:10;anchors.verticalCenter:parent.verticalCenter;width:34;height:34
                    visible:!modelData.terminal
                    source:photo?(finder.activeGrant && finder.visible?
                        fileSupport.image(photo.path,photo.modified||0):""):modelData.iconSource||desk.icon(modelData.icon)
                    sourceSize:photo?Qt.size(96,96):Qt.size(-1,-1)
                    asynchronous:!!photo;cache:!photo
                    fillMode:Image.PreserveAspectFit;mipmap:true
                }
                TerminalIcon{x:10;anchors.verticalCenter:parent.verticalCenter;width:34;visible:!!modelData.terminal}
                Caption{x:57;anchors.verticalCenter:parent.verticalCenter;width:Math.max(10,meta.x-x-12);text:modelData.title;px:14}
                Caption{id:meta;anchors.right:parent.right;anchors.rightMargin:12;anchors.verticalCenter:parent.verticalCenter;width:Math.min(implicitWidth,parent.width*.37);text:modelData.category;color:desk.muted;px:12}
                Accessible.name:modelData.title+"，"+modelData.category;Accessible.role:Accessible.Button;Accessible.onPressAction:finder.pick(index)
                MouseArea{id:rowArea;anchors.fill:parent;hoverEnabled:true;onClicked:finder.pick(index)}
            }
        }
        LaunchGrid {
            id:grid;x:22;y:headAndField.y+headAndField.height+8;width:parent.width-44;height:Math.max(0,parent.height-y-13)
            visible:finder.launcher&&finder.matches.length>0
            apps:finder.launcher?finder.matches:[]
            filtering:!!field.text.trim()
            onReturnFocus:field.forceActiveFocus()
            onTerminalRequested:finder.openTerminal()
            onBrowserRequested:desk.browserLinks.openBrowser(finder)
        }
        Caption{
            objectName:"finder-status";visible:finder.matches.length===0
            x:24;width:parent.width-48;horizontalAlignment:Text.AlignHCenter;y:110;height:45;px:13;color:desk.muted
            text:finder.launcher?"没有找到匹配的项目":
                 !fileIndex.online&&fileIndex.remote?"文件索引未连接，正在重试":
                 finder.searchingFiles?"正在搜索文件…":finder.diskError||"没有找到匹配的项目"
        }
    }
}
