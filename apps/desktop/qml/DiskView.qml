import QtQuick
import QtQuick.Window
import QtQuick.Controls
FocusScope {
    id:v
    property var host
    property string place:""
    property int side:0
    property bool live:false
    property var rows:[]
    property var selected:[]
    // A location is visual feedback only. No selection, anchor, task
    // reference or file operation can be derived from this path.
    property var marks:[]
    readonly property string located:marks.length?marks[0]:""
    property var locating:null
    Timer{id:fadeLocation;interval:6500;onTriggered:v.marks=[]}
    onRequestChanged:{locating=null;marks=[]}
    // In-memory only. Reloading a directory or restoring navigation history
    // must not grant access to a replacement at an old selection's path.
    property var photoIds:({})
    // The visible rows, not the current query field, establish provenance.
    // Query updates are debounced. Never infer a grant from a pathname.
    property string rowsGrant:""
    property string selectionGrant:""
    property var selectedProbe:null
    // Separate from the four-photo album grant. Only an explicit selection
    // can bind task references, never a pathname restored by navigation.
    property var taskSelection:[]
    readonly property bool allowNewTasks:desk.localPlanning!==false
    onAllowNewTasksChanged:if(!allowNewTasks && taskSelection.length)taskSelection=[]
    property int taskEpoch:0
    onTaskSelectionChanged:taskEpoch++
    // Only a fresh, unfiltered directory listing may offer a manual
    // selection. Never reinterpret query rows or a revoked index grant.
    property string manualRequestKey:""
    property string manualRowsKey:""
    readonly property bool manualFolder:!inScope && !virtualPlace && !hits && !detachedPlace &&
        !!place && (place===fileOps.home() || place.startsWith(fileOps.home()+"/"))
    readonly property bool manualScope:manualFolder && !!manualRowsKey && !rowsGrant &&
        desk.taskView===v && visible && live && Window.active && !error
    onManualFolderChanged:if(!manualFolder)forgetManualRows()
    onManualScopeChanged:if(!manualScope)forgetManualSelection()
    function forgetManualSelection(){
        if(taskSelection.length && taskSelection[0].manual===true)taskSelection=[]
    }
    function forgetManualRows(){
        manualRequestKey="";manualRowsKey=""
        forgetManualSelection()
    }
    // A directory highlight (including back/forward) is never a grant.
    // Only this foreground pane's explicit selection can bind file versions.
    property var renameSelection:[]
    property int renameEpoch:0
    readonly property bool renameScope:desk.renameEnabled && desk.taskView===v &&
        visible && !virtualPlace && !hits && !rowsGrant && !!place && !detachedPlace
    onRenameScopeChanged:if(!renameScope)forgetRename()
    onPlaceChanged:{forgetRename();forgetManualRows()}
    onRenameSelectionChanged:renameEpoch++
    function forgetRename(){if(renameSelection.length)renameSelection=[]}
    Connections {
        target:systemServices
        function onTaskSessionInvalidated(){v.forgetRename();v.forgetManualSelection()}
    }
    onSelectedChanged:{
        if(selected.length){locating=null;marks=[]}
        if(renameSelection.length && (selected.length!==renameSelection.length ||
            renameSelection.some(function(ref,i){return ref.path!==v.selected[i]})))forgetRename()
        if(!selected.length){photoIds=({});selectionGrant="";selectedProbe=null}
        if(taskSelection.length && (selected.length!==taskSelection.length ||
            taskSelection.some(function(ref,i){return ref.path!==v.selected[i]})))taskSelection=[]
    }
    property int anchor:-1
    property string query:""
    property string category:""
    // Only this local pane and its in-memory navigation state retain the
    // reference. A pathname alone must never restore a search.
    property var probe:null
    readonly property string reference:probe?probe.path:""
    property string pending:""
    property string error:""
    property bool loading:false
    property var past:[]
    property var future:[]
    readonly property string token:fileSupport.token()
    property int serial:0
    property string request:""
    readonly property bool trash:place==="trash:///"
    readonly property bool recent:place==="@recent"
    readonly property bool used:place==="@used"
    readonly property bool collection:!!host.historyStore.names[place]
    readonly property bool virtualPlace:collection||trash||recent
    readonly property bool grouped:used&&host.usedSort==="used"
    readonly property bool inScope:fileIndex.root!==""&&(recent||place===fileIndex.root||place.indexOf(fileIndex.root+"/")===0)
    readonly property bool indexed:inScope&&fileIndex.online&&!!fileIndex.grantId
    readonly property string scopeGrant:fileIndex.grantId
    property string detachedPlace:""
    onScopeGrantChanged:{
        var lost=forgetReferences()
        var obsolete=lost||(rowsGrant&&rowsGrant!==scopeGrant)||(selectionGrant&&selectionGrant!==scopeGrant)
        if(!place||(!obsolete&&(!live||!inScope||scopeGrant)))return
        // A regular directory view can still hold the old thumbnails even
        // when the search service has already revoked the entire root.
        request="";pending="";selected=[];anchor=-1;photoIds=({})
        if(live&&current&&host.overlay&&host.overlay!=="index")host.closeTab()
        detachedPlace=scopeGrant||!fileIndex.root?"":place
        if(detachedPlace){debounce.stop();apply([],"目录已变化，请重新打开或授权")}
        else {apply([],"");debounce.restart()}
    }
    readonly property bool serviceOnline:fileIndex.online
    onServiceOnlineChanged:if(!serviceOnline&&(forgetReferences()||rowsGrant||selectionGrant||(live&&inScope&&hits))){
        debounce.stop();request="";pending="";selected=[]
        apply([],"索引服务未连接")
    }
    readonly property bool hits:!!reference||!!query.trim()||recent
    readonly property bool listing:host.listing||hits||width<315
    readonly property bool current:host.view===v
    readonly property var shown:{
        var a=rows.filter(function(r){return (!category||category===r.kind)})
        var order=used?host.usedSort:host.sort
        if(grouped)a.sort(function(a,b){return b.used-a.used})
        else if(!hits&&order==="time")a.sort(function(a,b){return b.modified-a.modified})
        else if(!hits&&order==="size")a.sort(function(a,b){return b.size-a.size})
        else if(collection)a.sort(function(a,b){return a.name.localeCompare(b.name)})
        return a
    }
    readonly property var item:selected.length?shown.find(function(r){return r.path===selected[0]})||null:null
    readonly property string header:host.name(place)
    property string watched: live&&visible&&!virtualPlace&&!detachedPlace?place:""
    onWatchedChanged:if(token)fileSupport.watch(token,watched)
    Component.onDestruction:fileSupport.watch(token,"")
    function saveState(){return {place:place,category:category,query:query,probe:probe,selection:selected[0]||""}}
    function forgetReferences(){
        function revoked(p){return p&&(!fileIndex.online||p.grant!==fileIndex.grantId)}
        function scrub(s){return revoked(s.probe)?{place:"@recent"}:s}
        if(past.length)past=past.map(scrub)
        if(future.length)future=future.map(scrub)
        if(host&&side===0&&host.tabs&&host.tabs.length)host.tabs=host.tabs.map(scrub)
        if(revoked(selectedProbe))selectedProbe=null
        if(!revoked(probe))return false
        probe=null;query="";category="";selected=[];pending=""
        if(current&&host.ready)host.syncView()
        return true
    }
    function openState(o){
        detachedPlace=""
        request=""
        if(probe||o.probe||trash||o.place==="trash:///"){rows=[];rowsGrant=""}
        place=o.place;category=o.category||"";query=o.query||"";probe=o.probe||null
        selected=[];pending=o.selection||"";anchor=-1;grid.positionViewAtBeginning();groups.positionViewAtBeginning()
        if(current)host.syncView()
        reload()
    }
    function go(p,focusPath){
        if(!p)return
        if(p==="~")p=fileOps.home()
        if(p.indexOf("~/")===0)p=fileOps.home()+p.slice(1)
        if(!p.startsWith('/')&&p!=="trash:///"&&p!=="@recent"&&!host.historyStore.names[p]){desk.toast("请输入完整路径");return}
        if(place&&p!==place||query||reference||category)past=past.slice(-39).concat([saveState()])
        future=[]
        openState({place:p,selection:focusPath||""})
        forceActiveFocus()
    }
    function locate(directory,paths){
        rows=[];rowsGrant=""
        go(directory)
        if(loading)locating={request:request,directory:directory,paths:paths}
    }
    function history(forward){
        var list=forward?future:past
        if(!list.length)return
        if(forward){past=past.concat([saveState()]);future=future.slice(0,-1)}
        else{future=future.concat([saveState()]);past=past.slice(0,-1)}
        openState(list[list.length-1]);forceActiveFocus()
    }
    function bindTaskPictures(paths,extend){
        var manual=manualScope && !desk.panel
        if(!allowNewTasks || !desk.tasks.available || (!indexed && !manual) || loading || !paths.length || paths.length>150 ||
           (hits && !rowsGrant) || (rowsGrant && rowsGrant!==fileIndex.grantId))return []
        var root=manual?place:fileIndex.root, key=fileIndex.directoryKey(root), refs=[]
        if(!key || (manual && key!==manualRowsKey))return []
        var visibleRows=Object.create(null)
        shown.forEach(function(r){if(r.kind==="photo"&&!r.link)visibleRows[r.path]=r})
        for(var i=0;i<paths.length;++i){
            var path=paths[i], row=visibleRows[path]
            if(!row || !path.startsWith(root+"/") ||
               (manual && (row.hidden || !fileOps.historyIdentity(path))))return []
            // Remote and embedded index rows must carry the version the
            // index actually checked. A plain folder uses the same native
            // ReferenceImage version at the moment of selection.
            var version=rowsGrant?row.sourceVersion:fileOps.referenceIdentity(path)
            if(!version)return []
            if(!rowsGrant){
                var info=fileOps.info(path)
                if(!info.regular || info.modified!==row.modified || info.size!==row.size)return []
            }
            var oldIndex=extend?selected.indexOf(path):-1
            if(oldIndex>=0 && (!taskSelection[oldIndex] || taskSelection[oldIndex].version!==version ||
               (taskSelection[oldIndex].manual===true)!==manual))return []
            var ref={path:path,version:version,root:root,directoryKey:key}
            if(manual){
                ref.manual=true
                if(!taskSession.manualValid(ref))return []
            }else{
                ref.grant=fileIndex.grantId
                ref.indexRevision=fileIndex.revision
                if(!taskSession.valid(ref))return []
            }
            refs.push(ref)
        }
        return refs
    }
    function taskScopeCurrent(){
        if(!allowNewTasks)return false
        var ref=taskSelection[0]
        if(!ref || taskSelection.length!==selected.length)return false
        if(ref.manual===true)return manualScope && ref.root===place && ref.directoryKey===manualRowsKey
        return indexed && ref.root===fileIndex.root && ref.grant===fileIndex.grantId &&
               ref.indexRevision===fileIndex.revision
    }
    function verifyTaskSelection(){
        if(!taskScopeCurrent() || taskSelection.some(function(ref,i){
            return v.selected[i]!==ref.path ||
                   !(ref.manual===true?taskSession.manualValid(ref):taskSession.valid(ref))
        })){
            if(taskSelection.length)taskSelection=[]
            return false
        }
        return true
    }
    function bindRenameFiles(paths,extend){
        if(!renameScope || desk.panel || loading || error || !paths.length || paths.length>32)return []
        var refs=[], visibleRows=Object.create(null)
        shown.forEach(function(row){visibleRows[row.path]=row})
        for(var i=0;i<paths.length;++i){
            var path=paths[i], row=visibleRows[path]
            if(!row || row.link || row.kind==="folder" || fileOps.parent(path)!==place)return []
            var old=extend?selected.indexOf(path):-1
            // Never renew an earlier selection when Ctrl/Shift adds a file.
            if(old>=0){
                if(!renameSelection[old] || renameSelection[old].path!==path)return []
                refs.push(renameSelection[old])
                continue
            }
            var ref=desk.renameChannel.bindFile(path)
            if(!ref || ref.path!==path || !ref.version)return []
            var info=fileOps.info(path)
            if(!info.regular || info.size!==row.size || info.modified!==row.modified)return []
            refs.push({path:ref.path,version:ref.version})
        }
        return refs
    }
    function selectPaths(paths,extend){
        if((rowsGrant&&(!fileIndex.online||rowsGrant!==fileIndex.grantId))||
           (extend&&selected.length&&selectionGrant!==rowsGrant)){
            selected=[];return
        }
        var ids=Object.create(null)
        if(paths.length<=4){
            for(var i=0;i<paths.length;i++){
                var path=paths[i]
                ids[path]=extend && selected.indexOf(path)>=0 ? photoIds[path]||"" : fileOps.photoIdentity(path)
            }
        }
        if(paths.length===1){
            var key=paths[0]
            if(!extend||selected.indexOf(key)<0)selectedProbe=makeProbe(key)
        }else selectedProbe=null
        var taskRefs=bindTaskPictures(paths,extend)
        var renameRefs=bindRenameFiles(paths,extend)
        photoIds=ids
        selectionGrant=paths.length?rowsGrant:""
        selected=paths
        taskSelection=taskRefs
        renameSelection=renameRefs
    }
    function choose(path,mods){
        var i=shown.findIndex(function(r){return r.path===path})
        if((mods&Qt.ShiftModifier)&&anchor>=0&&anchor<shown.length){
            selectPaths(shown.slice(Math.min(anchor,i),Math.max(anchor,i)+1).map(function(r){return r.path}),true);return
        }
        anchor=i
        if(mods&Qt.ControlModifier)selectPaths(selected.indexOf(path)<0?selected.concat([path]):selected.filter(function(p){return p!==path}),true)
        else selectPaths([path],false)
    }
    function step(n){
        if(!shown.length)return
        var i=shown.findIndex(function(r){return r.path===selected[0]})
        i=i===-1?0:Math.min(shown.length-1,Math.max(0,i+n))
        choose(shown[i].path,0);revealIndex(i)
    }
    function revealIndex(i){
        if(!grouped){grid.positionViewAtIndex(i,GridView.Contain);return}
        var line=groups.lines.findIndex(function(l){return i>=l.start&&i<l.start+l.items.length})
        if(line>=0)groups.positionViewAtIndex(line,ListView.Contain)
    }
    function updateCategory(k){
        category=k;selected=[];anchor=-1;grid.positionViewAtBeginning();groups.positionViewAtBeginning()
    }
    function search(s){
        query=s;selected=[];pending="";anchor=-1;request=""
        if(probe){rows=[];rowsGrant="";loading=true;error=""}
        debounce.restart()
    }
    function removeReference(){
        if(!probe)return
        probe=null;category="";selected=[];pending="";anchor=-1;request=""
        rows=[];rowsGrant=""
        if(current)host.syncView()
        reload()
    }
    function escapeSearch(){
        if(query.length)search("")
        else if(probe){removeReference();return}
        else selected=[]
        if(current)host.syncView()
    }
    function makeProbe(path){
        if(!fileIndex.online||!fileIndex.grantId||!(/\.(jpe?g|png|webp)$/i.test(path)))return null
        // Search accepts WebP and larger images. It cannot mint album IDs.
        var id=fileOps.referenceIdentity(path)
        return id?{path:path,id:id,grant:fileIndex.grantId}:null
    }
    function validProbe(p){
        return p&&fileIndex.online&&p.grant===fileIndex.grantId&&p.id===fileOps.referenceIdentity(p.path)
    }
    function verifyReference(){
        if(!probe||validProbe(probe))return true
        request="";probe=null;category="";query="";pending="";selected=[];anchor=-1
        apply([],"参考图或授权已变化，请重新选择")
        if(current)host.syncView()
        return false
    }
    function similar(path,pickerGrant){
        if(!fileIndex.root){host.dialog("index");return}
        var p=selectedProbe
        if(pickerGrant!==undefined){
            if(!pickerGrant||pickerGrant!==fileIndex.grantId){desk.toast("目录授权已变化，请重新选择");return}
            p=makeProbe(path)
        }else if(!p&&selected.length===1&&item&&item.path===path&&!item.link){
            // History restores a highlight only. An explicit "Find similar"
            // can select the visible row again, never refresh a stale probe.
            const candidate=makeProbe(path)
            const currentInfo=candidate?fileOps.info(path):null
            if(currentInfo&&currentInfo.regular&&currentInfo.size===item.size&&currentInfo.modified===item.modified)
                p=candidate
        }
        if(!p||p.path!==path||!validProbe(p)){desk.toast("请重新选择可读取的 JPEG、PNG 或 WebP 图片");return}
        past=past.slice(-39).concat([saveState()]);future=[]
        openState({place:"@recent",probe:p,category:"photo"})
    }
    function displayFolder(path){
        const dir=fileOps.parent(path),home=fileOps.home()
        if(dir===home)return host.name(dir)
        return dir.indexOf(home+"/")===0?"~"+dir.slice(home.length):dir
    }
    function match(name,key){
        var j=0,s=name.toLowerCase()
        for(var i=0;i<s.length&&j<key.length;i++)if(s[i]===key[j])j++
        return j===key.length
    }
    function apply(a,err,origin,folderKey){
        manualRowsKey=folderKey || ""
        rowsGrant=origin||""
        if(selected.length&&selectionGrant!==rowsGrant)selected=[]
        loading=false;error=err;rows=a
        var valid=Object.create(null)
        shown.forEach(function(r){valid[r.path]=true})
        // Keep an album selection atomic. Do not silently shrink it or
        // accept another image in a vacated slot.
        var stale=selected.length<=4 && selected.some(function(p){
            return !!v.photoIds[p] && (!valid[p] || fileOps.photoIdentity(p)!==v.photoIds[p])
        })
        selected=stale?[]:selected.filter(function(p){return valid[p]})
        if(taskSelection.length)verifyTaskSelection()
        if(pending){
            var target=pending;pending=""
            var idx=shown.findIndex(function(r){return r.path===target})
            if(idx>=0){anchor=idx;photoIds=({});selected=[target];revealIndex(idx)}
        }
    }
    function reload(){
        debounce.stop()
        if(!live||!place||!verifyReference())return
        request=token+"#"+(++serial);loading=true;error=""
        if(detachedPlace&&place===detachedPlace){apply([],"目录已变化，请重新打开或授权");return}
        if(recent&&!indexed){apply([],fileIndex.root?fileIndex.status:"");return}
        if(inScope&&hits&&!fileIndex.online){apply([],"索引服务未连接");return}
        if(collection)fileOps.listCollection(request,place,host.historyStore.records(place))
        else if(hits&&indexed)fileIndex.search(request,query.trim(),recent?"":place,reference,probe?probe.id:"")
        else {
            manualRequestKey=manualFolder?fileIndex.directoryKey(place):""
            fileOps.list(request,place,host.hiddenFiles)
        }
    }
    Timer{id:debounce;interval:175;onTriggered:v.reload()}
    Connections{
        target:host.historyStore
        function onEntriesChanged(){if(v.live&&v.collection&&!host.overlay)v.reload()}
    }
    Connections{
        target:host
        function onOverlayChanged(){if(v.live&&v.collection&&!host.overlay)debounce.restart()}
    }
    Connections{
        target:fileSupport
        function onUpdated(path){if(v.watched===path){v.forgetRename();debounce.restart()}}
    }
    Connections{
        target:fileOps
        function onListed(tag,path,entries,err){
            if(tag!==v.request)return
            var marker=v.locating
            v.locating=null
            var q=v.query.trim().toLowerCase()
            if(q)entries=entries.filter(function(r){return v.match(r.name,q)})
            if(!err&&path&&path!==v.place&&!v.trash){v.place=path;if(v.current)v.host.syncView()}
            var key=v.manualRequestKey
            v.manualRequestKey=""
            v.apply(entries,err,"",!err && path===v.place && v.manualFolder && key &&
                    fileIndex.directoryKey(path)===key ? key : "")
            if(!marker || marker.request!==tag || !marker.paths.length || err || path!==marker.directory ||
               v.place!==path || !v.current || !v.host.front || v.selected.length)return
            var i=-1,found=0
            for(var j=0;j<v.shown.length;j++){
                var row=v.shown[j]
                if(row.link || marker.paths.indexOf(row.path)<0)continue
                if(row.path===marker.paths[0])i=j
                if(++found===marker.paths.length)break
            }
            if(i<0 || found!==marker.paths.length){desk.toast("文件位置已变化");return}
            v.marks=marker.paths
            fadeLocation.restart()
            v.revealIndex(i)
        }
    }
    Connections{
        target:fileIndex
        function onChanged(){if(v.taskSelection.length && !v.taskScopeCurrent())v.taskSelection=[]}
        function onResults(tag,entries,err){if(tag===v.request&&v.verifyReference())v.apply(entries,err,err?"":fileIndex.grantId)}
        function onRefreshed(){if(v.hits)debounce.restart()}
    }
    onIndexedChanged:if(live&&hits)debounce.restart()
    onVisibleChanged:if(live&&visible)debounce.restart()
    Keys.onPressed:{
        if(!v.current||host.overlay)return
        var mod=event.modifiers&Qt.ControlModifier,cmd=""
        if(mod){
            if(event.key===Qt.Key_C)cmd="copy"
            if(event.key===Qt.Key_X)cmd="cut"
            if(event.key===Qt.Key_V)cmd="paste"
            if(event.key===Qt.Key_A)cmd="all"
        }else{
            if(event.key===Qt.Key_F2)cmd="rename"
            if(event.key===Qt.Key_Delete)cmd="delete"
            if(event.key===Qt.Key_Backspace)cmd=trash?"back":"up"
            if(event.key===Qt.Key_Return)cmd=trash?"restore":"open"
            if(event.key===Qt.Key_Space)cmd="quick"
            if(event.key===Qt.Key_Escape){escapeSearch();event.accepted=true;return}
            var delta=event.key===Qt.Key_Left?-1:event.key===Qt.Key_Right?1:event.key===Qt.Key_Down?grid.columns:event.key===Qt.Key_Up?-grid.columns:0
            if(delta){step(delta);event.accepted=true;return}
        }
        if(cmd&&host.command(cmd))event.accepted=true
    }
    // A single pane has its path in the footer. Split panes need individual paths above their grids.
    Item {
        id:trail;visible:host.split||status.visible
        x:0;y:host.split?0:status.y;width:host.split?v.width:status.x;height:host.split?39:status.height
        Rectangle{anchors.fill:parent;color:v.current&&host.split?"#17528dee":"transparent"}
        Rectangle{width:parent.width;height:1;y:host.split?parent.height-1:0;color:desk.line}
        Row {
            id:nav;x:10;anchors.verticalCenter:parent.verticalCenter
            FileButton{objectName:"fm-home";iconName:"home";tip:"个人文件";visible:v.current&&trail.width>=218;onClicked:v.go(fileOps.home())}
            FileButton{objectName:"fm-up-"+v.side;iconName:"arrowup";tip:"上一级";visible:!v.collection;enabled:!v.virtualPlace&&v.place!=="/";onClicked:{host.activate(v);host.command("up")}}
        }
        FileButton {
            readonly property string remoteAddress:host.networkAddress(v.place)
            objectName:"fm-path-"+v.side;leading:true;prominent:v.current&&host.split;tip:(remoteAddress||v.place)+"  ·  输入路径"
            anchors.verticalCenter:parent.verticalCenter;anchors.left:nav.right;anchors.right:folderTools.left;pixels:12
            text:v.collection?v.header:v.recent?(v.reference?"以图搜图":v.query?"全部索引":"最近修改"):v.trash?"废纸篓":v.place===fileOps.home()?"个人文件":v.place.indexOf(fileOps.home()+"/")===0?"~"+v.place.slice(fileOps.home().length):remoteAddress||v.place
            onClicked:{host.activate(v);host.dialog("location")}
        }
        Row {
            id:folderTools;anchors.right:parent.right;anchors.rightMargin:host.split?10:0;anchors.verticalCenter:parent.verticalCenter
            FileButton{visible:v.collection;objectName:"fm-history-"+v.side;iconName:"clock";tip:"管理使用记录";onClicked:{host.activate(v);host.dialog("history")}}
            FileButton{visible:!v.virtualPlace;objectName:"fm-favorite-"+v.side;iconName:"star";on:fileOps.favorites.indexOf(v.place)>=0;tip:on?"从收藏移除":"收藏此文件夹";onClicked:fileOps.favorite(v.place,!on)}
            FileButton{visible:!v.virtualPlace;objectName:"fm-new-"+v.side;width:32;text:"＋";pixels:19;tip:"新建文件夹";onClicked:{host.activate(v);host.command("new-folder")}}
        }
    }
    Item {
        id:referenceBar;objectName:"fm-reference-"+v.side
        visible:!!v.reference
        y:host.split?trail.height:0;width:v.width;height:visible?(host.split||v.height<300?38:46):0
        Rectangle {
            anchors.left:parent.left;anchors.right:parent.right;anchors.leftMargin:12;anchors.rightMargin:12
            anchors.verticalCenter:parent.verticalCenter;height:32;radius:11
            color:desk.dark?"#2084baff":"#edf4fd"
            Mark{id:scan;name:"fm-scan";size:16;x:10;anchors.verticalCenter:parent.verticalCenter}
            Caption{
                anchors.left:scan.right;anchors.leftMargin:7;anchors.right:removeProbe.left;anchors.rightMargin:8
                height:parent.height;px:12;elide:Text.ElideMiddle
                text:v.reference?"参考图 · "+host.name(v.reference):""
                Accessible.name:text
            }
            FileButton{
                id:removeProbe;objectName:"fm-remove-reference-"+v.side
                anchors.right:parent.right;anchors.rightMargin:3;anchors.verticalCenter:parent.verticalCenter
                height:28;text:v.width>=330?"移除参考图":v.width>=218?"移除":""
                pixels:12;iconName:"close";tip:"移除参考图";prominent:true
                onClicked:{host.activate(v);v.removeReference()}
            }
        }
    }
    MouseArea{
        // Keep empty-space clicks below the delegates but inside the Flickable.
        readonly property var viewport:v.grouped?groups:grid
        parent:viewport.contentItem
        x:viewport.contentX;y:viewport.contentY;width:viewport.width;height:viewport.height
        z:-1;acceptedButtons:Qt.LeftButton|Qt.RightButton
        onClicked:function(mouse){
            host.activate(v)
            v.selected=[]
            if(mouse.button===Qt.RightButton){
                var p=mapToItem(desk,mouse.x,mouse.y)
                desk.openMenu("file-folder",p.x,p.y)
            }
        }
    }
    GridView {
        id:grid;objectName:"fm-grid-"+v.side;clip:true;visible:!v.grouped;model:visible?v.shown:[]
        readonly property bool spacious:!host.split&&!v.listing&&v.width>=626&&v.height>=425
        readonly property int columns:v.listing?1:Math.max(1,Math.floor(width/(spacious?146:132)))
        anchors.top:referenceBar.bottom;anchors.topMargin:host.split||v.reference?0:spacious?18:8;anchors.bottom:status.top
        anchors.left:parent.left;anchors.right:parent.right;anchors.leftMargin:spacious?26:12;anchors.rightMargin:anchors.leftMargin
        cellWidth:Math.max(1,width/columns);cellHeight:v.listing?(v.hits?66:51):spacious?151:135
        boundsBehavior:Flickable.StopAtBounds;keyNavigationEnabled:false;cacheBuffer:80
        ScrollBar.vertical:ScrollBar{width:7;active:grid.moving}
        delegate:Tile{row:modelData}
    }
    // A day header spans the pane. Virtualize rows instead of instantiating
    // the entire history, and preserve the same keyboard and drag targets.
    ListView {
        id:groups;visible:v.grouped;anchors.fill:grid;clip:true
        objectName:"fm-groups-"+v.side
        property date today:new Date()
        Timer{running:groups.visible;repeat:true;interval:60000;onTriggered:{
            var now=new Date()
            if(now.toDateString()!==groups.today.toDateString())groups.today=now
        }}
        readonly property var lines:{
            if(!v.grouped)return []
            var d=new Date(today.getTime())
            d.setHours(0,0,0,0)
            var midnight=d.getTime(), weekday=(d.getDay()+6)%7
            var yesterday=d.setDate(d.getDate()-1)
            d.setTime(midnight)
            var monday=d.setDate(d.getDate()-weekday)
            var result=[],start=0
            v.shown.forEach(function(r,i){
                var label=r.used>=midnight?"今天":r.used>=yesterday?"昨天":r.used>=monday?"本周":"更早"
                if(!result.length||result[start].label!==label){
                    start=result.length
                    result.push({label:label,start:i,count:0,items:[]})
                }else if(result[result.length-1].items.length>=grid.columns)
                    result.push({label:"",start:i,items:[]})
                ++result[start].count
                result[result.length-1].items.push(r)
            })
            return result
        }
        model:lines;boundsBehavior:Flickable.StopAtBounds;keyNavigationEnabled:false;cacheBuffer:80
        ScrollBar.vertical:ScrollBar{width:7;active:groups.moving}
        delegate:Item{
            id:line;readonly property var dataRow:modelData
            width:groups.width;height:heading.height+grid.cellHeight
            readonly property real offset:heading.height
            Row{
                id:heading;x:4;spacing:8;height:line.dataRow.label?36:0;visible:height>0
                Caption{objectName:"fm-date-"+line.dataRow.label;text:line.dataRow.label;height:parent.height;px:15;strong:true}
                Caption{height:parent.height;text:line.dataRow.count||"";px:11;color:desk.muted}
            }
            Row{
                y:heading.height
                Repeater{model:line.dataRow.items;Tile{row:modelData}}
            }
        }
    }
    component Tile:Item{
            id:entry;property var row
            width:grid.cellWidth;height:grid.cellHeight
            readonly property var marks:host.historyStore.lookup(row.path)
            readonly property bool chosen:v.selected.indexOf(row.path)>=0
            readonly property bool dest:row.kind==="folder"&&!row.link&&!v.trash
            readonly property bool hoverDrop:host.dropPath===row.path&&dest
            Rectangle{anchors.fill:parent;anchors.margins:3;radius:12
                color:entry.chosen||entry.hoverDrop?(desk.dark?"#374968":"#dceaff"):hit.containsMouse?desk.hover:"transparent"
                border.color:entry.hoverDrop||v.marks.indexOf(entry.row.path)>=0?desk.accent:"transparent";border.width:2}
            FilePicture{
                id:pic;entry:entry.row
                height:v.listing?(v.hits?46:34):80;width:v.listing?(v.hits?59:44):104
                x:v.listing?12:(parent.width-width)/2;y:v.listing?(parent.height-height)/2:9
            }
            Caption{
                id:label;px:14;strong:entry.chosen
                x:v.listing?pic.x+pic.width+12:7;y:v.listing?(v.hits?7:4):grid.spacious?98:91;height:23
                width:Math.max(25,parent.width-x-(v.listing&&entry.width>=415?165:9))
                text:entry.row.name;horizontalAlignment:v.listing?Text.AlignLeft:Text.AlignHCenter;elide:Text.ElideMiddle
            }
            Caption{
                x:label.x;y:label.y+label.height;height:17;px:11;width:label.width;color:desk.muted
                horizontalAlignment:label.horizontalAlignment
                elide:v.trash?Text.ElideMiddle:Text.ElideRight
                text:v.trash&&entry.row.original?v.displayFolder(entry.row.original):v.collection?host.name(fileOps.parent(entry.row.path)):entry.row.snippet||(v.hits?v.displayFolder(entry.row.path):v.listing?host.kindName(entry.row.kind):entry.row.kind==="folder"?"文件夹":host.sizeText(entry.row.size))
            }
            Column{
                visible:v.listing&&entry.width>=415;width:140
                anchors.right:parent.right;anchors.rightMargin:16;anchors.verticalCenter:parent.verticalCenter
                Caption{
                    visible:!!entry.row.reason;px:12;height:21;width:parent.width
                    horizontalAlignment:Text.AlignRight
                    text:entry.row.reason||""
                    color:text.indexOf("语义")>=0?(desk.dark?"#9dc5ff":"#2e61a4"):desk.muted
                }
                Caption{
                    px:entry.row.reason?11:12;width:parent.width;height:18;horizontalAlignment:Text.AlignRight
                    text:Qt.formatDateTime(new Date(v.used?entry.row.used:entry.row.modified),"MM-dd hh:mm")
                    color:desk.muted
                }
            }
            Row{
                x:v.listing?4:parent.width-width-9;y:10;spacing:3
                Rectangle{visible:!!entry.marks&&!!entry.marks.design;width:8;height:8;radius:4;y:5;color:"#ec9450"}
                Rectangle{visible:!!entry.marks&&!!entry.marks.travel;width:8;height:8;radius:4;y:5;color:"#4b8fea"}
                Caption{visible:!!entry.marks&&!!entry.marks.star;text:"★";color:"#e5a229";px:16}
            }
            MouseArea{
                id:hit;anchors.fill:parent;objectName:"fm-entry-"+v.side+"-"+entry.row.name;hoverEnabled:true;acceptedButtons:Qt.LeftButton|Qt.RightButton;preventStealing:true
                property point down
                property bool dragged:false
                onPressed:{
                    host.activate(v)
                    dragged=false;down=mapToItem(host,mouse.x,mouse.y)
                    if(!entry.chosen||mouse.modifiers&(Qt.ShiftModifier|Qt.ControlModifier)
                       ||(mouse.button===Qt.LeftButton && v.selected.length===1 &&
                          (entry.row.kind==="photo" || (v.renameScope && !v.renameSelection.length))))
                        v.choose(entry.row.path,mouse.modifiers)
                    if(mouse.button===Qt.RightButton){
                        var p=mapToItem(desk,mouse.x,mouse.y)
                        desk.openMenu("file-entry",p.x,p.y)
                    }
                }
                onPositionChanged:{
                    if(!pressed||v.trash||!(mouse.buttons&Qt.LeftButton))return
                    var pt=mapToItem(host,mouse.x,mouse.y)
                    if(!dragged&&Math.abs(pt.x-down.x)+Math.abs(pt.y-down.y)>9)dragged=true
                    if(dragged)host.dragAt(pt,v.selected,entry.row.name)
                }
                onReleased:{
                    if(dragged)host.endDrag(!!(mouse.modifiers&Qt.ControlModifier))
                    else if(mouse.button===Qt.LeftButton&&!mouse.modifiers&&v.selected.length>1)v.choose(entry.row.path,0)
                }
                onCanceled:host.resetDrag()
                onDoubleClicked:if(mouse.button===Qt.LeftButton)host.command(v.trash?"restore":"open")
            }
    }
    function destination(point){
        var pos=grid.mapFromItem(host,point.x,point.y)
        if(pos.x<0||pos.x>=grid.width||pos.y<0||pos.y>=grid.height||trash)return ""
        var i=-1
        if(grouped){
            var line=groups.itemAt(pos.x,pos.y+groups.contentY)
            var col=Math.floor(pos.x/grid.cellWidth)
            if(line&&pos.y+groups.contentY-line.y>=line.offset&&col<line.dataRow.items.length)i=line.dataRow.start+col
        }else i=grid.indexAt(pos.x+grid.contentX,pos.y+grid.contentY)
        if(i>=0&&shown[i].kind==="folder"&&!shown[i].link)return shown[i].path
        return virtualPlace?"":place
    }
    DropArea{
        anchors.fill:grid;enabled:!v.trash
        onEntered:drag.accepted=drag.hasUrls
        onDropped:{
            var p=mapToItem(host,drop.x,drop.y),dest=v.destination(p)
            if(drop.hasUrls&&dest){host.askTransfer(fileOps.localPaths(drop.urls),dest,false);drop.accept(Qt.CopyAction)}
        }
    }
    Rectangle{anchors.fill:grid;radius:12;color:"transparent";border.width:2;border.color:desk.accent;visible:host.dropPath===v.place&&!!v.place}
    Column{
        visible:!v.shown.length;anchors.centerIn:grid;spacing:8;width:Math.max(45,v.width-40)
        Mark{name:v.hits?"fm-search":v.trash?"fm-trash":"fm-folder";size:32;visible:grid.height>=108;anchors.horizontalCenter:parent.horizontalCenter}
        Caption{width:parent.width;horizontalAlignment:Text.AlignHCenter;strong:true;text:v.error|| (v.loading?"正在读取…":v.recent&&!fileIndex.root?"选择文件夹后可搜索正文和图片":v.hits||v.category?"没有匹配的项目":v.trash?"废纸篓为空":v.used?host.historyStore.recording?"打开或预览个人文件后会显示在这里":"使用记录已关闭":v.collection?"右键文件可添加星标和标签":"此文件夹为空")}
        FileButton{anchors.horizontalCenter:parent.horizontalCenter;visible:grid.height>=67&&!v.loading&&(!!v.error||v.hits&&!v.indexed||!!v.category||!!v.query||v.used)
            readonly property bool suggestIndex:v.hits&&!v.indexed&&!v.collection&&!v.trash
            text:v.error?"返回个人文件":suggestIndex?"设置搜索索引":v.reference?(v.query?"清除文字":"移除参考图"):v.used&&!v.query&&!v.category?"管理使用记录":"清除筛选"
            onClicked:{if(v.error)v.go(fileOps.home());else if(suggestIndex)host.dialog("index");else if(v.reference)v.escapeSearch();else if(v.used&&!v.query&&!v.category)host.dialog("history");else{v.category="";v.search("");host.syncView()}}}
    }
    Item {
        id:status;anchors.bottom:parent.bottom;anchors.right:parent.right
        visible:!v.reference||v.height>=148;height:visible?43:0
        // Keep the history button still while a collection refreshes after a sheet closes.
        width:host.split?v.width:Math.min(v.width*.5,viewTools.width+(v.collection?180:Math.min(215,count.implicitWidth))+(show.visible?show.width:0)+38)
        Rectangle{height:1;width:parent.width;color:desk.line}
        Row {
            id:viewTools;anchors.verticalCenter:parent.verticalCenter;x:host.split?10:0
            FileButton{objectName:"fm-tab-add";visible:v.current&&v.width>=440;iconName:"folder";tip:"新标签页  Ctrl+T";enabled:host.canCommand("tab");onClicked:host.command("tab")}
            FileButton{objectName:"fm-split";visible:v.current&&host.canSplit;iconName:"split";tip:"双栏  F6";on:host.split;onClicked:host.command("split")}
        }
        Caption {
            id:count;px:12;color:desk.muted;height:parent.height
            anchors.left:viewTools.right;anchors.leftMargin:10;anchors.right:parent.right;anchors.rightMargin:show.visible?show.width+13:20
            horizontalAlignment:Text.AlignRight
            text:v.loading?"正在读取…":v.error||((v.selected.length?"已选 "+v.selected.length+" / ":"")+v.shown.length+" 项"+(v.hits&&!v.indexed?"  ·  当前文件名":v.item?"  ·  "+host.sizeText(v.item.size):v.indexed?(fileIndex.paused?"  ·  已暂停":"  ·  已索引"):v.trash?"  ·  可还原":""))
        }
        FileButton{id:show;objectName:"fm-show-"+v.side;anchors.right:parent.right;anchors.rightMargin:9;anchors.verticalCenter:parent.verticalCenter;prominent:true;visible:!!v.item
            text:v.trash?"还原":v.hits?"所在文件夹":"快速查看";onClicked:{host.activate(v);host.command(v.trash?"restore":v.hits?"reveal":"quick")}}
    }
}
