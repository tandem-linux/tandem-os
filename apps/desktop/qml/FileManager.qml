import QtQuick 2.15
import QtQuick.Controls 2.15
FocusScope {
    id:fm
    required property WindowBar windowBar
    readonly property real windowSidebarWidth:archive?(older.item?older.item.windowSidebarWidth:0):side.width
    readonly property string windowTitle:notes?"手记":archive?"":view.reference?"以图搜图":
                                         view.query.trim()?"搜索结果":name(view.place)
    property string appId:"files"
    property bool front:false
    property bool archive:appId==="notes"
    readonly property bool notes:appId==="notes"
    readonly property bool trash:appId==="trash"
    readonly property bool canSplit:width>=640&&height>=305&&!archive
    readonly property bool split:dual&&canSplit
    readonly property bool sidebar:!trash&&width>=(split?910:703)&&!archive
    property bool dual:false
    property bool secondActive:false
    property bool listing:bridge.read("fm.view","grid")==="list"
    property bool hiddenFiles:false
    property string sort:"name"
    property string usedSort:"used"
    property string renameFrom:""
    readonly property alias historyStore:historyStore
    FileHistory{id:historyStore}
    property var tabs:[]
    property int tab:0
    property string overlay:""
    property bool menuForEntry:false
    property bool ready:false
    property string dropPath:""
    property var dragging:[]
    property var transferPaths:[]
    property string destination:""
    property bool moveFiles:false
    property string mountAction:""
    property string mountLabel:""
    property string mountIdentity:""
    property string mountShare:""
    property bool mountOpen:false
    property var knownMounts:[]
    readonly property var volumes:{
        var mobile=[],others=[]
        fileOps.devices.forEach(function(d,i){
            if(d.path==="/"||!d.name)return
            var name=d.name.replace(/[\r\n\t]/g," ")
            if(d.removable && d.device==="/dev/"+name)name="移动卷 "+name
            var row={id:"drive"+i,label:name,icon:d.uri?"server":"drive",path:d.mounted?d.path:"",device:d}
            if(d.removable)mobile.push(row)
            else others.push(row)
        })
        return mobile.concat(others)
    }
    readonly property var view:split&&secondActive?second:first
    readonly property var otherPane:split?(view===first?second:first):null
    readonly property bool dialogOpen:!!overlay || dragging.length>0 || popup.visible || sortMenu.visible ||
        (!!older.item && older.item.dialogOpen)
    // Locating a file must not clear an explicit selection or replace
    // a query, a split pane or an operation that is still in progress.
    function acceptsLocation(manual){
        return ready && !archive && !dual && !dialogOpen && !renameFrom && !mountAction &&
            !first.pending && !first.locating && (manual || (!first.selected.length &&
            !first.query && !first.probe && !first.category))
    }
    function showLocation(directory,marks,detail){
        activate(first)
        first.locate(directory,marks)
        if(detail && detail.path)sheets.showProperties(detail)
    }
    readonly property bool allow:front&&!archive&&!desk.panel&&!desk.inWelcome&&!desk.requestedPower&&!desk.widgets.modalOpen
    readonly property string locationId:archive&&older.item?older.item.locationId:trash?"":first.place
    readonly property bool extension:!archive&&!trash&&desk.wishes&&desk.wishes.extensionVisible("files")
    function testState(){
        return {folder:view.place,folder2:second.place,split:split,tab:tab,tabs:tabs.length,current:secondActive?1:0,
            selected:view.selected,located:view.located,marks:view.marks,taskRefs:view.taskSelection.length,renameRefs:view.renameSelection.length,
            shown:view.shown.length,overlay:overlay,indexed:fileIndex.count,indexRoot:fileIndex.root,indexStatus:fileIndex.status,indexBusy:fileIndex.busy,indexRemote:fileIndex.remote,indexOnline:fileIndex.online,ocr:fileIndex.ocr,ocrReady:fileIndex.ocrAvailable,query:view.query,reference:!!view.reference,category:view.category,reading:view.loading,working:fileOps.busy,error:view.error}
    }
    function networkAddress(p){
        if(!p||p[0]!=="/")return ""
        for(var i=0;i<volumes.length;i++){
            var row=volumes[i]
            if(!row.device.uri||!row.path||(p!==row.path&&p.indexOf(row.path+"/")!==0))continue
            var suffix=p.slice(row.path.length).split("/").map(function(s){return encodeURIComponent(s)}).join("/")
            return row.device.uri+suffix
        }
        return ""
    }
    function name(p){
        if(historyStore.names[p])return historyStore.names[p]
        if(p==="/")return "文件系统"
        if(p==="@recent")return "最近修改"
        if(p==="trash:///")return "废纸篓"
        if(p===fileOps.home())return "个人文件"
        for(var i=0;i<volumes.length;i++){
            var row=volumes[i]
            if(row.device.uri&&row.path===p)return row.label
        }
        return p?p.split("/").pop():"文件"
    }
    function kindName(k){return ({folder:"文件夹",doc:"文稿",photo:"图片",archive:"压缩包",audio:"音频",video:"视频",other:"文件"})[k]||"文件"}
    function sizeText(bytes){
        var n=Number(bytes)||0,labels=["B","KB","MB","GB","TB"],i=0
        while(n>=1024&&i<4){n/=1024;i++}
        return n.toFixed(i?1:0)+" "+labels[i]
    }
    function syncView(){
        field.text=view.query
        if(!trash&&!notes&&!archive&&ready){
            var arr=tabs.slice();arr[tab]=first.saveState();tabs=arr
            desk.setTitle("files",name(view.place))
            desk.saveSoon()
        }
    }
    function activate(v){secondActive=(v===second);v.forceActiveFocus();syncView()}
    function navigate(arg){
        if(notes){if(older.item)older.item.navigate(arg);return}
        if(!arg)return
        if(arg==="local")arg=fileOps.home()
        if(arg==="index")arg="@recent"
        if(arg==="system-trash")arg="trash:///"
        if(arg==="legacy-trash"){archive=true;return}
        if(arg==="recent"&&fileIndex.root)arg="@recent"
        if(arg.startsWith("/")||arg==="@recent"||historyStore.names[arg]||arg==="trash:///"||arg.startsWith("show:")){
            archive=false;activate(first)
            if(arg.startsWith("show:")){var p=arg.slice(5);first.go(fileOps.parent(p),p)}
            else first.go(arg)
        }else{
            archive=true
            if(older.item)older.item.navigate(arg)
        }
    }
    function changeTab(i,add){
        if(i===tab&&!add)return
        var arr=tabs.slice();arr[tab]=first.saveState()
        if(add){arr.push({place:view.virtualPlace?fileOps.home():view.place});i=arr.length-1}
        tab=i;tabs=arr;secondActive=false;first.past=[];first.future=[];first.openState(arr[i]);first.forceActiveFocus()
    }
    function closeTab(){
        if(overlay){sheets.shut();return true}
        if(archive||tabs.length<=1)return false
        var arr=tabs.slice();arr.splice(tab,1);tab=Math.min(tab,arr.length-1);tabs=arr
        secondActive=false;first.past=[];first.future=[];first.openState(arr[tab]);first.forceActiveFocus()
        return true
    }
    function dialog(key){sheets.open(key)}
    function chooseVolume(row,detach){
        var d=row.device
        if(d.mounted&&!detach){
            if(overlay==="devices")sheets.shut()
            view.go(d.path)
            return
        }
        // Freeze the identity the user saw, never resolve by row number after a hotplug.
        mountAction=detach?d.path:d.device
        mountIdentity=d.uri?"":d.identity||""
        mountShare=d.uri||""
        mountLabel=d.uri||row.label+(d.readOnly?"（只读）":"")+"  ·  "+d.device
        dialog(detach?"unmount":"mount")
    }
    function sameVolume(){
        var detach=overlay==="unmount"
        return !!(mountIdentity||mountShare) && fileOps.devices.some(function(d){
            return d.mounted===detach && (detach?d.path:d.device)===mountAction &&
                   (mountShare?d.uri===mountShare:d.identity===mountIdentity)
        })
    }
    function updateMounts(){
        var current=fileOps.devices.filter(function(d){return d.mounted&&d.path&&d.path!=="/"})
        var lost=knownMounts.filter(function(old){
            return !current.some(function(d){
                return d.path===old.path&&d.device===old.device&&d.uri===old.uri&&
                       (!old.identity||!d.identity||d.identity===old.identity)
            })
        })
        knownMounts=current
        if(!notes&&!archive&&!trash&&networkAddress(view.place))desk.setTitle("files",name(view.place))
        if(!lost.length||notes||trash)return
        function removed(path){
            return !!path&&lost.some(function(d){return path===d.path||path.startsWith(d.path+"/")})
        }
        function stale(s){return removed(s.place)||removed(s.selection)||!!s.probe&&removed(s.probe.path)}
        var affected=false
        tabs=tabs.map(function(s){return stale(s)?{place:fileOps.home()}:s})
        ;[first,second].forEach(function(pane){
            pane.past=pane.past.filter(function(s){return !stale(s)})
            pane.future=pane.future.filter(function(s){return !stale(s)})
            if(!removed(pane.place)&&!removed(pane.reference))return
            if(pane.current&&overlay)sheets.shut()
            pane.rows=[]
            pane.rowsGrant=""
            pane.openState({place:fileOps.home()})
            affected=true
        })
        if(affected){
            popup.close();resetDrag()
            desk.toast("设备已断开，已返回个人文件")
        }
    }
    function context(entry){menuForEntry=entry;popup.popup()}
    function canCommand(k){
        if(k==="local"||k==="library")return !notes
        if(archive)return !!older.item&&older.item.canCommand(k)
        if(k==="move" || k==="undo-move")
            return desk.moveAvailable && canCommand(k==="move"?"prefix":"undo-prefix")
        if(k==="prefix" || k==="undo-prefix")
            return !trash && !view.trash && allow && desk.renameEnabled &&
                   (k==="undo-prefix" || (view.renameScope && !!view.renameSelection.length))
        if(k==="task" || k==="task-selection")
            return !trash && !view.trash && !overlay && desk.localPlanning && desk.taskCenterEnabled &&
                   (k==="task" || !!view.taskSelection.length)
        if(k==="back")return view.past.length>0
        if(k==="forward")return view.future.length>0
        if(k==="up")return !view.virtualPlace&&view.place!=="/"
        if(k==="tab")return !trash&&tabs.length<10
        if(k==="split")return !trash&&canSplit
        if(k==="new-folder"||k==="paste")return !fileOps.busy&&!view.virtualPlace
        if(k==="copy"||k==="cut"||k==="delete")return !fileOps.busy&&view.selected.length>0&&!view.trash
        if(k==="restore")return view.trash&&view.selected.length>0&&!fileOps.busy
        if(k==="info"||k==="quick")return !!view.item
        if(k==="rename")return !!view.item&&!view.trash&&!fileOps.busy&&view.selected.length===1
        if(k==="open"||k==="reveal")return !!view.item&&!view.trash
        if(k==="other")return split&&!!view.item&&!view.trash&&!((view===first?second:first).virtualPlace)
        if(k==="history"||k==="used")return !view.trash
        if(k==="star"||k==="design"||k==="travel")return !!view.item&&!view.item.link&&!view.trash&&view.selected.length===1
        if(k==="similar")return view.selected.length===1&&!!view.item&&view.item.kind==="photo"&&!view.item.link
        return ["search","all","list","grid","hidden","index","connect","refresh","location","picture"].indexOf(k)>=0
    }
    function command(k){
        if(k==="local"){archive=false;activate(first);if(!first.place)first.go(trash?"trash:///":fileOps.home());return true}
        if(k==="library"){archive=true;return true}
        if(archive)return older.item&&older.item.command(k)
        if(overlay||!canCommand(k))return false
        var r=view.item
        if(k==="task")desk.openTasks(view.query,[])
        else if(k==="task-selection")desk.openTasks("",view.taskSelection)
        else if(k==="prefix" || k==="undo-prefix")desk.openRename(view,"",k==="undo-prefix")
        else if(k==="move" || k==="undo-move")desk.openRename(view,"",k==="undo-move","choose")
        else if(k==="back"||k==="forward")view.history(k==="forward")
        else if(k==="up")view.go(fileOps.parent(view.place),view.place)
        else if(k==="search"){field.forceActiveFocus();field.selectAll()}
        else if(k==="tab")changeTab(-1,true)
        else if(k==="split"){dual=!dual;activate(first)}
        else if(k==="grid"||k==="list"){listing=k==="list";bridge.write("fm.view",k)}
        else if(k==="hidden"){hiddenFiles=!hiddenFiles;refresh()}
        else if(k==="refresh"){refresh();fileOps.refreshDevices()}
        else if(k==="all")view.selectPaths(view.shown.map(function(e){return e.path}),false)
        else if(k==="copy"||k==="cut")fileOps.copy(view.selected,k==="cut")
        else if(k==="paste")fileOps.paste(view.place)
        else if(k==="open"){if(r.kind==="folder"){historyStore.remember(r.path);view.go(r.path)}else dialog("quick")}
        else if(k==="used")view.go("@used")
        else if(k==="star"||k==="design"||k==="travel")historyStore.toggle(r.path,k)
        else if(k==="reveal")view.go(fileOps.parent(r.path),r.path)
        else if(k==="other")askTransfer(view.selected,(view===first?second:first).place,false)
        else if(k==="similar")view.similar(r.path)
        else if(k==="picture"){
            if(!fileIndex.root)dialog("index")
            else{
                var grant=fileIndex.grantId,pane=view
                var path=fileSupport.chooseImage()
                if(path&&pane===view)pane.similar(path,grant)
            }
        }else dialog(k)
        return true
    }
    function refresh(){if(first.live)first.reload();if(second.live)second.reload()}
    function dragAt(point,paths,label){
        dragging=paths;ghost.x=point.x+9;ghost.y=point.y+9;ghostTitle.text=paths.length>1?paths.length+" 个项目":label
        dropPath=sidebar&&point.x<side.width?side.target(point):first.destination(point)||(split?second.destination(point):"")
        if(paths.indexOf(dropPath)>=0)dropPath=""
    }
    function resetDrag(){dragging=[];dropPath=""}
    function askTransfer(paths,dest,move){
        if(!paths.length||!dest||fileOps.busy)return
        transferPaths=paths.slice();destination=dest;moveFiles=move;dialog("transfer")
    }
    function endDrag(copy){if(dropPath)askTransfer(dragging,dropPath,!copy);resetDrag()}
    onLocationIdChanged:if(ready)desk.saveSoon()
    onSplitChanged:if(ready){
        secondActive=false
        if(split&&!second.place)second.go(fileOps.home())
        syncView()
    }
    onArchiveChanged:if(ready&&!archive)syncView()
    onFrontChanged:if(front&&ready&&!archive&&!overlay)view.forceActiveFocus()
    Component.onCompleted:{
        ready=true
        if(notes)return
        updateMounts()
        if(!first.place)first.go(trash?"trash:///":fileOps.home())
        fileOps.refreshDevices()
    }
    Connections {
        target:fileOps
        function onDevicesChanged(){if(fm.ready)fm.updateMounts()}
        function onFinished(ok,message,path){
            if(fm.notes||fm.archive)return
            if(fm.renameFrom){
                if(ok&&path)historyStore.renamed(fm.renameFrom,path)
                fm.renameFrom=""
            }
            if(fm.mountOpen){
                fm.mountOpen=false
                if(ok&&path)fm.view.go(path)
            }
            if(!ok)return
            if(path&&fileOps.parent(path)===fm.view.place)fm.view.pending=path
            fm.refresh()
        }
    }
    Loader {
        id:older;anchors.fill:parent
        active:fm.archive
        sourceComponent:Component{
            FilesPane{appId:fm.appId;windowBar:fm.windowBar;onReturnToDisk:fm.command("local")}
        }
    }

    // Supply commands to the shared title bar. It owns the title, drag area and window controls.
    Row {
        parent:fm.windowBar.leading;anchors.verticalCenter:parent.verticalCenter
        visible:!fm.archive;enabled:!fm.overlay
        FileButton{objectName:"fm-back";visible:fm.windowBar.availableWidth>=216;iconName:"back";tip:"后退";enabled:fm.canCommand("back");onClicked:fm.command("back")}
        FileButton{objectName:"fm-forward";visible:fm.windowBar.availableWidth>=270;iconName:"next";tip:"前进";enabled:fm.canCommand("forward");onClicked:fm.command("forward")}
    }
    Row {
        id:actions;parent:fm.windowBar.trailing;anchors.verticalCenter:parent.verticalCenter
        readonly property real room:fm.windowBar.availableWidth
        visible:!fm.archive;enabled:!fm.overlay;spacing:room>=480?8:4
        Rectangle {
            visible:actions.room>=358;width:72;height:32;radius:11
            color:desk.dark?"#19aac2e8":"#edf1f6"
            Rectangle {
                x:fm.view.listing?36:3;y:3;width:33;height:26;radius:8
                color:desk.dark?"#535d72":"white";border.color:desk.line
                Behavior on x{enabled:!reduceMotion;NumberAnimation{duration:125;easing.type:Easing.OutCubic}}
            }
            Row {
                x:3
                Repeater {
                    model:["grid","list"]
                    FileButton {
                        readonly property bool current:fm.view.listing===(modelData==="list")
                        objectName:current?"fm-mode-current":"fm-mode"
                        width:33;iconName:modelData;tip:index?"列表视图":"图标视图"
                        Accessible.checkable:true;Accessible.checked:current
                        enabled:index===1||(!fm.view.hits&&fm.view.width>=315)
                        onClicked:fm.command(modelData)
                    }
                }
            }
        }
        FileButton{objectName:"fm-quick";visible:actions.room>=480;iconName:"eye";tip:"快速查看  空格";enabled:fm.canCommand("quick");onClicked:fm.command("quick")}
        TextField {
            id:field;objectName:"fm-search";height:32
            readonly property bool expanded:actions.room>=600 && (activeFocus||text.length>7)
            width:Math.max(32,view.reference?Math.min(112,actions.room-44):0,
                           Math.min(expanded?256:154,Math.round(actions.room*(expanded ? .4 : .26))))
            padding:0;leftPadding:width>=84?30:6;rightPadding:clearSearch.visible?25:5
            font.pixelSize:13;selectByMouse:true;maximumLength:160
            color:desk.ink;placeholderTextColor:desk.muted
            placeholderText:view.reference?(width>=122?"用文字筛选":"筛选"):"搜索"
            Accessible.name:view.reference?"用文字筛选相似图片":view.indexed?"搜索名称、正文和图片":"查找当前文件名"
            background:Rectangle{color:desk.dark?"#19aac2e8":"#edf1f6";border.color:field.activeFocus?desk.accent:"transparent";radius:11}
            Mark{x:9;y:8;size:16;name:"fm-search";visible:field.width>=84}
            FileButton{
                id:clearSearch;visible:field.width>=70&&!!field.text;objectName:"fm-clear"
                anchors.right:parent.right;y:3;width:25;height:26;iconName:"close";tip:"清除搜索文字"
                onClicked:{field.clear();view.search("");if(view.reference)field.forceActiveFocus();else view.forceActiveFocus()}
            }
            onTextEdited:view.search(text)
            onAccepted:{view.forceActiveFocus();view.step(1)}
            Keys.onEscapePressed:{view.escapeSearch();if(!view.reference)view.forceActiveFocus();event.accepted=true}
        }
        FileButton{objectName:"fm-image-search";visible:!fm.trash&&actions.room>=422;iconName:"scan";tip:"以图搜图";onClicked:fm.command("picture")}
        FileButton {
            objectName:"fm-task";visible:desk.localPlanning&&desk.tasks.available&&!fm.trash&&!fm.view.trash&&actions.room>=530
            readonly property bool bound:!!fm.view.taskSelection.length
            text:bound?"整理选图":"任务中心";tip:bound?"仅将所选图片整理成手记":"将搜索文字带入任务中心"
            prominent:true;quiet:true;enabled:fm.canCommand(bound?"task-selection":"task")
            onClicked:fm.command(bound?"task-selection":"task")
        }
        FileButton{objectName:"fm-more";iconName:"more";tip:"更多操作";onClicked:fm.context(false)}
    }
    Item{
        anchors.fill:parent;visible:!fm.archive
        FileSidebar{id:side;host:fm;visible:fm.sidebar;width:fm.sidebar?desk.clamp(Math.round(fm.width*.2),190,218):0;anchors.top:parent.top;anchors.bottom:parent.bottom}
        Item{
            id:mainArea;anchors.left:side.right;anchors.right:parent.right;anchors.top:parent.top;anchors.bottom:parent.bottom
            Row{
                id:tabline;anchors.top:parent.top;x:9;spacing:4;height:fm.tabs.length>1?35:0;visible:height>0
                Repeater{
                    model:fm.tabs
                    delegate:Rectangle{
                        width:Math.max(23,(mainArea.width-18)/fm.tabs.length-4);height:30;radius:9;color:index===fm.tab?desk.hover:"transparent"
                        FileButton{objectName:"fm-tab-"+index;width:Math.max(20,parent.width-26);height:30;text:fm.name(modelData.place);onClicked:fm.changeTab(index,false)}
                        FileButton{objectName:"fm-close-tab-"+index;visible:parent.width>60;anchors.right:parent.right;iconName:"close";width:26;height:30;tip:"关闭标签页";onClicked:{fm.changeTab(index,false);fm.closeTab()}}
                    }
                }
            }
            Item{
                id:filters;anchors.top:tabline.bottom;width:parent.width;height:visible?49:0;visible:!fm.trash&&mainArea.height>270&&(fm.split||!fm.view.reference)
                Flickable{
                    id:filterStrip
                    anchors.fill:parent;anchors.leftMargin:mainArea.width>=560?31:14;anchors.rightMargin:sortButton.width+22;clip:true;contentWidth:chiprow.width;contentHeight:height;boundsBehavior:Flickable.StopAtBounds
                    Row{
                        id:chiprow;spacing:6
                        Repeater{
                            model:["","photo","doc","archive","folder","audio","video"]
                            FileButton{objectName:"fm-filter-"+(modelData||"all");text:modelData?fm.kindName(modelData):"全部";pixels:12;compact:true;quiet:true
                                enabled:!fm.view.reference||modelData==="photo"
                                height:32;iconName:filterStrip.width>=526||(solid&&filterStrip.width>=427)?modelData:"";solid:fm.view.category===modelData;onClicked:{fm.view.updateCategory(modelData);fm.view.forceActiveFocus()}}
                        }
                    }
                }
                FileButton{
                    id:sortButton;anchors.right:parent.right;anchors.rightMargin:14;height:29
                    objectName:"fm-sort";iconName:"sort";tip:"排列方式";pixels:12
                    readonly property string ordering:fm.view.used?fm.usedSort:fm.sort
                    text:mainArea.width<560||fm.view.hits?"":ordering==="time"||ordering==="used"?"按时间":ordering==="size"?"按大小":"按名称"
                    onClicked:sortMenu.popup()
                }
                Rectangle{width:parent.width;height:1;y:height===0?0:parent.height-1;color:desk.line}
            }
            Item{
                anchors.top:filters.bottom;anchors.bottom:bar.top;width:parent.width
                DiskView{id:first;host:fm;side:0;width:fm.split?Math.floor(parent.width*.5)-1:parent.width;height:parent.height;live:!fm.archive&&fm.ready;focus:true}
                DiskView{id:second;host:fm;side:1;visible:fm.split;anchors.left:first.right;anchors.leftMargin:1;anchors.right:parent.right;height:parent.height;live:fm.split&&fm.ready}
                Rectangle{x:first.width;visible:fm.split;width:1;height:parent.height;color:desk.line}
            }
            Item{
                id:bar;anchors.bottom:parent.bottom;width:parent.width;height:visible?34:0;visible:fm.trash||fileOps.busy||fileIndex.busy||fm.extension||!fm.sidebar
                Rectangle{width:parent.width;height:1;color:desk.line}
                FileButton{
                    id:devices;objectName:"fm-devices";visible:!fm.sidebar&&!fm.trash&&fm.volumes.length>0
                    x:9;anchors.verticalCenter:parent.verticalCenter;height:28;iconName:"drive";text:"设备";quiet:true;prominent:true
                    onClicked:fm.dialog("devices")
                }
                Caption{x:devices.visible?devices.x+devices.width+8:15;height:parent.height;width:Math.max(0,parent.width-x-120);px:12;color:desk.muted;text:fileOps.busy?fileOps.progress:fm.trash?"仅还原至原位置":fileIndex.status}
                FileButton{anchors.right:parent.right;anchors.rightMargin:9;text:fileOps.busy?"取消任务":fm.trash?"手记废纸篓":fm.extension?"收起扩展":"搜索设置"
                    onClicked:{if(fileOps.busy)fileOps.cancel();else if(fm.trash)fm.command("library");else if(fm.extension)desk.wishes.toggleExtension("files");else fm.dialog("index")}}
            }
        }
        Loader{
            active:fm.extension;anchors.right:parent.right;anchors.bottom:parent.bottom;anchors.bottomMargin:bar.height;anchors.left:side.right
            height:Math.min(215,parent.height*.42)
            onActiveChanged:if(active)setSource("WishPane.qml",{appId:"files"})
            Component.onCompleted:if(active)setSource("WishPane.qml",{appId:"files"})
        }
    }
    Rectangle{
        id:ghost;visible:fm.dragging.length>0;radius:11;height:34;width:190;z:9;color:desk.dark?"#e9344960":"#ebedf4ff";border.color:desk.accent
        Caption{id:ghostTitle;x:10;width:170;height:parent.height;strong:true;px:13}
    }
    Menu{
        id:popup;palette.window:desk.paper;palette.text:desk.ink;palette.windowText:desk.ink
        MenuItem {
            objectName:"fm-action-prefix";text:"给所选文件加前缀…"
            visible:desk.renameAvailable&&!fm.trash&&!fm.view.trash&&!!fm.view.selected.length
            height:visible?implicitHeight:0
            enabled:visible&&fm.canCommand("prefix")
            onTriggered:fm.command("prefix")
        }
        MenuItem {
            objectName:"fm-action-undo-prefix";text:"撤销上次批量改名…"
            visible:desk.renameAvailable&&!fm.trash&&!fm.view.trash
            height:visible?implicitHeight:0
            enabled:visible&&fm.canCommand("undo-prefix")
            onTriggered:fm.command("undo-prefix")
        }
        MenuItem {
            objectName:"fm-action-move";text:"移动所选文件到…"
            visible:desk.moveAvailable&&!fm.trash&&!fm.view.trash&&!!fm.view.selected.length
            height:visible?implicitHeight:0
            enabled:visible&&fm.canCommand("move")
            onTriggered:fm.command("move")
        }
        MenuItem {
            objectName:"fm-action-undo-move";text:"撤销上次移动…"
            visible:desk.moveAvailable&&!fm.trash&&!fm.view.trash
            height:visible?implicitHeight:0
            enabled:visible&&fm.canCommand("undo-move")
            onTriggered:fm.command("undo-move")
        }
        MenuItem {
            objectName:"fm-action-task-selection";text:"将所选图片整理成手记…"
            visible:desk.localPlanning&&desk.tasks.available&&!fm.trash&&!!fm.view.taskSelection.length
            height:visible?implicitHeight:0
            enabled:visible&&fm.canCommand("task-selection")
            onTriggered:fm.command("task-selection")
        }
        MenuItem {
            objectName:"fm-action-task";text:fm.view.query?"带搜索词去任务中心…":"任务中心…"
            visible:desk.localPlanning&&desk.tasks.available&&!fm.trash&&!fm.view.trash
            height:visible?implicitHeight:0
            enabled:visible&&fm.canCommand("task")
            onTriggered:fm.command("task")
        }
        Repeater{
            model:fm.trash?[["restore","还原"],["quick","快速查看"],["library","手记废纸篓"]]:fm.menuForEntry?
                [["open","打开"],["quick","快速查看"],["reveal","所在文件夹"],["similar","查找相似图片"],
                 ["star",marks.star?"取消星标":"添加星标"],["design",(marks.design?"✓  ":"")+"设计"],["travel",(marks.travel?"✓  ":"")+"旅行"],
                 ["rename","重命名"],["copy","复制"],["cut","剪切"],["paste","粘贴"],["other","复制到另一栏"],["info","信息与权限"],["delete","移入废纸篓…"]]:
                [["back","后退"],["forward","前进"],[fm.listing?"grid":"list",fm.listing?"图标视图":"列表视图"],["new-folder","新建文件夹"],["tab","新建标签页"],["split","切换双栏"],["paste","粘贴"],["location","前往文件夹…"],["used","最近使用"],["history","管理使用记录…"],["hidden",fm.hiddenFiles?"隐藏点文件":"显示隐藏文件"],["refresh","刷新"],["index","搜索与索引…"],["picture","以图搜图…"],["connect","连接服务器…"],["library","手记资料库"]]
            readonly property var marks:fm.menuForEntry&&fm.view.item&&historyStore.lookup(fm.view.item.path)||({})
            MenuItem{objectName:"fm-action-"+modelData[0];text:modelData[1];enabled:fm.canCommand(modelData[0]);onTriggered:fm.command(modelData[0])}
        }
    }
    Menu{
        id:sortMenu;palette.window:desk.paper;palette.text:desk.ink;palette.windowText:desk.ink
        Repeater{model:fm.view.used?[["used","最近使用"],["name","名称"],["size","文件大小"]]:[["name","名称"],["time","最近修改"],["size","文件大小"]]
            MenuItem{text:(sortButton.ordering===modelData[0]?"✓   ":"")+modelData[1];onTriggered:{if(fm.view.used)fm.usedSort=modelData[0];else fm.sort=modelData[0]}}}
    }
    FileSheets{id:sheets;anchors.fill:parent;host:fm;z:30}
    Repeater{
        model:[["Ctrl+L","location"],["Ctrl+T","tab"],["Ctrl+F","search"],["Ctrl+H","hidden"],["Ctrl+Shift+N","new-folder"],["F5","refresh"],["F6","split"],["Ctrl+I","info"],["Ctrl+Up","up"]]
        Item{Shortcut{sequence:modelData[0];enabled:fm.allow&&!fm.overlay&&fm.canCommand(modelData[1]);onActivated:fm.command(modelData[1])}}
    }
}
