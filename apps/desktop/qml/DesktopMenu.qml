import QtQuick 2.15
Item {
    id:fly
    property string key:""
    property var items:[]
    property int selected:-1
    property int armed:-1
    property point anchorPoint
    // Count separators explicitly. A virtual list can overestimate the height
    // while opening at an edge, before the shorter rows have been laid out.
    readonly property int actions:items.filter(function(row){return !!row}).length
    readonly property int dividers:items.length-actions
    readonly property int room:Math.max(0,desk.height-desk.barH-11)
    readonly property int dividerH:actions*36+dividers*10+12<=room?10:6
    readonly property int rowH:desk.clamp(Math.floor((room-12-dividers*dividerH)/Math.max(1,actions)),26,36)
    readonly property int fullHeight:actions*rowH+dividers*dividerH+12
    readonly property bool overflow:fullHeight>room
    readonly property int arrowH:overflow?Math.min(22,Math.max(0,(room-12-rowH)/2)):0
    width:Math.min(234,desk.width-14);height:Math.min(fullHeight,room)
    x:desk.clamp(anchorPoint.x-(key==="layout"||key==="file-more"?width:0),7,desk.width-width-7)
    y:desk.clamp(anchorPoint.y-(key==="tasks"||key.indexOf("dock:")===0?height+10:0),
                 desk.barH+3,desk.height-height-7)
    onHeightChanged:armed=-1
    onWidthChanged:armed=-1
    visible:!!key
    readonly property var menuLayer:typeof systemMenuLayer==="undefined"?null:systemMenuLayer
    property bool lifted:false
    onSelectedChanged:if(lifted)menuLayer.highlight(selected)
    // The native menu gets a snapshot. Retire it when assistant access changes.
    Connections {
        target:desk
        function onAssistantEnabledChanged(){if(fly.key==="brand")fly.hide()}
        function onTaskCenterEnabledChanged(){if(fly.key==="brand")fly.hide()}
    }
    Connections {
        target:fly.menuLayer
        function onHovered(i){if(fly.lifted)fly.selected=i}
        function onChosen(i){
            if(fly.lifted && fly.selected===i)fly.invokeRow(i)
        }
        function onCancelled(){if(fly.lifted)fly.hide()}
    }
    function hide(){
        if(lifted){lifted=false;menuLayer.dismiss()}
        var files=desk.fileMenuOpen
        key="";selected=-1;armed=-1;focus=false
        if(files){
            items=[]
            if(desk.active && desk.active.appId==="files")desk.focusFrame(desk.active)
        }
    }
    function present(name,left,top){
        if(key===name){hide();return}
        if(lifted)hide()
        list.cancelFlick()
        items=rows(name);key=name;selected=-1;armed=-1
        anchorPoint=Qt.point(left,top)
        list.contentY=0;forceActiveFocus()
        // Keep the in-window fallback outside a verified native pairing.
        // Never hand the layer a callable function or a task handle.
        if(menuLayer && top<=desk.barH+5){
            var labels=items.map(function(r){
                return r?{text:r.text,hint:r.hint,disabled:r.disabled}:{divider:true}
            })
            lifted=menuLayer.present(Math.round(x),Math.round(y),width,labels,desk.dark)
        }
    }
    function rows(name){
        var f=desk.active, id=f?f.appId:"", doc=[]
        function action(label,fn,hint,disabled){return {text:label,fn:fn,hint:hint||"",disabled:!!disabled}}
        function open(label,which,arg){return action(label,function(){desk.showApp(which,arg)})}
        function op(label,k){
            var disabled=f&&f.content&&f.content.canCommand?!f.content.canCommand(k):false
            return action(label,function(){desk.command(k)},"",disabled)
        }
        var stage=action(desk.stage?"关闭台前调度":"开启台前调度",desk.toggleStage,"Alt S")
        var overview=action("任务总览",desk.toggleOverview,"F3")
        var makeSpace=action("新建桌面",function(){desk.addSpace(true)},"",desk.spaces.length>=desk.spaceLimit)
        var search=action("搜索",function(){desk.openPanel("search")},"Ctrl K")
        var widgets=action("编辑小组件…",function(){desk.widgets.edit()})
        var showCards=action(desk.widgets.cardsVisible?"隐藏桌面小组件":"显示桌面小组件",function(){desk.widgets.toggleDesktopCards()})
        var home=action("显示或恢复桌面",desk.showDesktop,"Alt D")
        var theme=action(desk.dark?"切换到浅色":"切换到深色",desk.toggleTheme)
        var settings=open("系统设置…","settings"),about=open("关于 tandem OS","about"),keys=open("键盘快捷键","keys")
        var minimize=action("最小化",function(){desk.minimize(f)},"Ctrl M"),close=action("关闭窗口",function(){desk.close(f)},"Ctrl W")
        var custom=action("自定义窗口…",function(){desk.customize(id)})
        function launch(label){return action(label,function(){desk.openPanel("launcher")},"Alt L")}
        function task(w){return action(w.title,function(){desk.focusWindow(w,true)},!w.local?desk.spaces[w.space]:w.front?"当前":w.minimized?"已最小化":w.parked?"侧栏":"")}
        if(name.indexOf("dock:")===0){
            var app=name.slice(5),dock=desk.dock,pos=dock.entries.indexOf(app),win=desk.lookup(app)
            doc.push(open("打开"+desk.labels[app],app))
            if(win){
                if(!win.local)doc.push(action("移至当前桌面",function(){desk.moveWindow(win,desk.spaceIndex,true)}))
                else if(!win.minimized)doc.push(action("最小化",function(){desk.minimize(win)}))
                doc.push(action("关闭窗口",function(){desk.close(win)}))
            }
            return doc.concat([null,action("向左移一位",function(){dock.reorder(pos,pos-1)},"",pos<=0),
                action("向右移一位",function(){dock.reorder(pos,pos+1)},"",pos>=dock.entries.length-1),
                action("恢复默认排列",function(){dock.store(dock.defaults.slice())}),null,overview])
        }
        switch(name){
        case "file-more":
        case "file-folder":
        case "file-entry":
            return id==="files" && f.content ? f.content.contextRows(name) : []
        case "brand":
            doc.push(about,settings,keys)
            if(desk.assistantInstalled){
                var assistant=action(desk.localPlanning?"本机助手":"本机助手（已关闭）",function(){
                    if(desk.assistantEnabled)desk.openPanel("assistant")
                },"Ctrl Shift K",!desk.assistantEnabled)
                assistant.objectName="brand-assistant"
                doc.push(assistant)
            }
            if(desk.tasks.available){
                var center=action("任务中心",desk.openTasks,"Ctrl Shift J",!desk.taskCenterEnabled)
                center.objectName="brand-task-center"
                doc.push(center)
            }
            return doc.concat([null,widgets,overview,stage,home,
            action("通知中心",function(){desk.openPanel("notifications")}),null,
            action("欢迎页",desk.welcome),action("锁定屏幕",desk.lockScreen,"Ctrl Alt L",!systemServices.lockAvailable),
            action(systemServices.vmPause?"暂停虚拟机…":"睡眠…",function(){desk.askPower("suspend")},"",!systemServices.canSuspend),
            action("重新启动…",function(){desk.askPower("reboot")},"",!systemServices.canReboot),
            action("关机…",function(){desk.askPower("poweroff")},"",!systemServices.canPowerOff),null,
            action(desk.loginDesktop?"注销…":"退出 tandem OS",desk.requestExit,"Ctrl Q")])
        case "context":return [launch("打开启动器"),open("生成窗口…","studio"),open("打开个人空间","files","local"),null,showCards,widgets,overview,stage,settings,home]
        case "desk":
            if(!f)return [launch("启动器"),open("许愿画室","studio"),search,null,showCards,widgets,stage,home]
            if(id==="files"||id==="notes")doc.push(custom)
            if(desk.card(id)||desk.generated(id))doc.push(action("固定为小组件",function(){desk.pinCard(desk.card(id)?id.slice(5):id)}))
            return doc.concat([settings,null,minimize,close])
        case "file":
            if(f&&f.content&&f.content.archive===false){
                if(id==="files"&&f.content.trash)return [op("还原所选项目","restore"),op("快速查看","quick"),op("手记废纸篓","legacy-trash")]
                if(id==="files"){
                    doc.push(op("新建文件夹","new-folder"),op("新建标签页","tab"),null)
                    if(desk.localPlanning && desk.tasks.available && !f.content.view.trash){
                        if(f.content.view.taskSelection.length)doc.push(op("将所选图片整理成手记…","task-selection"))
                        doc.push(op(f.content.view.query?"带搜索词去任务中心…":"任务中心…","task"),null)
                    }
                    return doc.concat([op("打开","open"),op("快速查看","quick"),op("重命名","rename"),op("信息与权限","info"),op("移入废纸篓…","delete"),null,op("搜索与索引…","index"),op("连接服务器…","connect"),op("手记资料库","library")])
                }
            }
            if(id==="files"&&f.content&&f.content.trash)return [op("还原所选项目","restore"),op("清空手记废纸篓…","empty-trash")]
            if(id==="files")return [op("新建文件夹","new-folder"),op("新建手记","new-note"),op("导入文本…","import"),null,op("打开","open"),op("重命名","rename"),op("导出图片…","export"),op("移入废纸篓","delete")]
            return [op("新建手记","new-note"),op("重命名手记","rename"),op("导出文本…","export"),op("移入废纸篓","delete")]
        case "edit":return id==="files"?[op("全选","all"),null,op("剪切","cut"),op("复制","copy"),op("粘贴","paste"),null,op("搜索此处","search")]:[op("全选正文","select-all"),op("搜索手记","search"),null,custom]
        case "viewApp":return [theme,showCards,widgets,overview]
        case "view":
            if(id==="files")doc.push(op("图标视图","grid"),op("列表视图","list"),op("切换双栏","split"),op("切换隐藏文件","hidden"),op("刷新","refresh"),null)
            return doc.concat([theme,action("显示控制中心",function(){desk.openPanel("controls")}),showCards,widgets,null,overview,home,action("切换全屏",function(){bridge.fullScreen()},"F11")])
        case "go":
            if(id==="files")doc.push(op("后退","back"),op("前进","forward"),op("前往文件夹…","location"),null)
            return doc.concat([search,null,open("个人文件","files","local"),open("手记资料库","files","home"),open("设计资料","files","design"),open("我的手记","notes"),open("废纸篓","files","trash:///")])
        case "wish":
            var create=action("新建许愿窗口",function(){desk.wishes.edit("")})
            if(id==="studio")return [create,op("编辑描述","focus"),op(desk.wishes.busy?"停止生成":desk.wishes.target?"更新窗口":"生成窗口","submit")]
            return [action("固定为小组件",function(){desk.pinCard(id)}),action("改造当前窗口…",function(){desk.wishes.edit(id)}),create]
        case "layout":
            if(!f)return []
            if(f.grouped)return [action("移出当前窗口组",desk.ungroup),overview,stage]
            return [action("靠左平铺",function(){desk.tile(f,"left")},"Alt ←",f.layoutMode==="left"),
                    action("靠右平铺",function(){desk.tile(f,"right")},"Alt →",f.layoutMode==="right"),
                    action(f.layoutMode==="max"?"还原窗口":"最大化",function(){f.maximize()}),
                    action("移到中央",function(){f.center()}),
                    action("恢复自由布局",function(){desk.tile(f,"free")},"",f.layoutMode==="free"),null,
                    overview,stage]
        case "previews":
            desk.previewTasks.forEach(function(channel,i){
                if(channel.running)doc.push(action("预览 "+(i+1),function(){desk.activatePreview(channel)},
                    channel.minimized?"已收起":channel.maximized?"已放大":"",!desk.canActivatePreview))
            })
            return doc.concat([null,overview,stage])
        case "window":
            if(desk.canRevisitLayout)doc.push(action("恢复助手调整前的布局…",desk.revisitLayout),null)
            doc.push(overview,stage,home,null,makeSpace)
            if(desk.spaces.length>1){
                doc.push(action("上一个桌面",function(){desk.stepSpace(-1,false)},"Ctrl Alt ←"),
                         action("下一个桌面",function(){desk.stepSpace(1,false)},"Ctrl Alt →"))
                if(f)desk.spaces.forEach(function(n,i){
                    if(i!==desk.spaceIndex)doc.push(action("将窗口移到「"+n+"」",function(){desk.moveWindow(f,i,true)}))
                })
            }
            if(f&&desk.spaces.length<desk.spaceLimit)doc.push(action("将窗口移到新桌面",function(){desk.moveWindow(f,desk.addSpace(false),true)}))
            if(f){
                doc.push(null,minimize,action(f.layoutMode==="max"?"还原窗口":"最大化",function(){f.maximize()}),
                         action("靠左平铺",function(){desk.tile(f,"left")},"Alt ←"),action("靠右平铺",function(){desk.tile(f,"right")},"Alt →"),
                         action("移到中央",function(){f.center()}))
                if(f.layoutMode!=="free")doc.push(action("恢复自由布局",function(){desk.tile(f,"free")}))
                if(f.grouped)doc.push(action("移出当前窗口组",desk.ungroup))
                doc.push(close)
            }
            if(desk.frames.length)doc.push(null)
            return doc.concat(desk.frames.map(task))
        case "tasks":return [overview,null].concat(desk.frames.map(task))
        case "help":return [keys,open("如何使用台前调度","guide"),about]
        case "date":return [action("通知中心",function(){desk.openPanel("notifications")}),action(Qt.formatDate(desk.today,"yyyy 年 M 月 d 日"),null,"",true),action("打开日历",function(){desk.widgets.calendar()})]
        case "battery":return [action(systemServices.batteryStatus,null,"",true),settings]
        }
        return []
    }
    function invokeRow(i){
        var row=items[i]
        if(!row||row.disabled)return
        hide()
        row.fn()
    }
    function choose(i){
        if(lifted)menuLayer.requestChoice(i)
        else invokeRow(i)
    }
    function advance(step){
        if(!items.length)return
        armed=-1
        var i=selected<0&&step<0?0:selected
        for(var n=0;n<items.length;n++){
            i=(i+items.length+step)%items.length
            if(!items[i]||items[i].disabled)continue
            if(!lifted && overflow){
                list.cancelFlick()
                var row=entries.itemAt(i)
                list.contentY=desk.clamp(list.contentY,row.y+row.height-list.height,row.y)
            }
            selected=i
            break
        }
    }
    Keys.onPressed: {
        if(event.key===Qt.Key_Home||event.key===Qt.Key_End){
            selected=-1
            advance(event.key===Qt.Key_Home?1:-1)
            event.accepted=true
        }
    }
    Keys.onUpPressed:advance(-1)
    Keys.onDownPressed:advance(1)
    Keys.onReturnPressed:choose(selected)
    Keys.onEnterPressed:choose(selected)
    Keys.onEscapePressed:hide()
    Glass {visible:!fly.lifted;anchors.fill:parent;radius:17;texture:desk.overlayMap;tint:desk.dark?"#db222c3e":"#def6f9fe"}
    MouseArea {
        visible:!fly.lifted;anchors.fill:parent;hoverEnabled:true
        // Hit-test from a stationary surface. Scrolling with the keyboard
        // moves rows underneath a still pointer, which is not a new hover.
        function pointToRow(){
            if(list.moving || !list.contains(mapToItem(list,mouseX,mouseY)))return
            var p=mapToItem(column,mouseX,mouseY)
            var row=column.childAt(p.x,p.y)
            if(row && row.enabled)fly.selected=row.rowIndex
        }
        onEntered:pointToRow()
        onPositionChanged:pointToRow()
        onWheel:wheel.accepted=true
    }
    // Keep both targets in place, even at the ends, so a second click on
    // an arrow can never land on an action that just moved underneath it.
    component PageArrow: MouseArea {
        property int step
        visible:fly.overflow&&!fly.lifted
        enabled:step<0?!list.atYBeginning:!list.atYEnd
        x:6;y:step<0?5:fly.height-5-height;width:fly.width-12;height:fly.arrowH
        hoverEnabled:true
        onClicked:{
            list.cancelFlick()
            fly.selected=-1
            list.contentY=desk.clamp(list.contentY+step*Math.max(fly.rowH,list.height-fly.rowH),
                                     0,list.contentHeight-list.height)
        }
        Rectangle {anchors.fill:parent;radius:8;color:parent.containsMouse?desk.hover:"transparent"}
        Item {
            anchors.centerIn:parent;rotation:parent.step<0?180:0;opacity:parent.enabled?1:.24
            Rectangle {x:-6;y:-1;width:7;height:2;radius:1;color:desk.muted;rotation:37}
            Rectangle {x:-1;y:-1;width:7;height:2;radius:1;color:desk.muted;rotation:-37}
        }
    }
    PageArrow {step:-1}
    PageArrow {step:1}
    Flickable {
        id:list;visible:!fly.lifted;interactive:fly.overflow
        anchors.fill:parent;anchors.margins:6
        anchors.topMargin:6+fly.arrowH;anchors.bottomMargin:6+fly.arrowH
        clip:true;contentWidth:width;contentHeight:fly.fullHeight-12
        boundsBehavior:Flickable.StopAtBounds
        onContentYChanged:fly.armed=-1
        onMovementStarted:{fly.armed=-1;fly.selected=-1}
        Column {
            id:column
            width:list.width
            Repeater {id:entries;model:fly.items;delegate:menuEntry}
        }
    }
    Component {
        id:menuEntry
        Item {
            objectName:fly.key==="layout" && modelData ? "layout-option-"+index :
                       modelData && modelData.objectName ? modelData.objectName : ""
            readonly property int rowIndex:index
            width:list.width;height:modelData?fly.rowH:fly.dividerH
            enabled:!!modelData&&!modelData.disabled
            Rectangle {visible:!modelData;anchors.centerIn:parent;width:parent.width-14;height:1;color:desk.line}
            Rectangle {anchors.fill:parent;radius:8;color:fly.selected===index?"#4276ae":"transparent"}
            Caption {x:11;height:parent.height;width:parent.width-keyText.width-30;text:modelData?modelData.text:""
                color:fly.selected===index?"white":desk.ink;opacity:modelData&&modelData.disabled ? .46 : 1}
            Caption {id:keyText;anchors.right:parent.right;anchors.rightMargin:10;height:parent.height;width:Math.min(88,implicitWidth);text:modelData?modelData.hint:"";px:12;color:fly.selected===index?"white":desk.muted}
            MouseArea {
                anchors.fill:parent
                onPressed:{fly.selected=index;fly.armed=list.moving?-1:index}
                onCanceled:fly.armed=-1
                onWheel:{fly.armed=-1;wheel.accepted=false}
                onClicked:if(fly.armed===index){fly.armed=-1;fly.choose(index)}
            }
        }
    }
}
