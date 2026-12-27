import QtQuick 2.15
import "ChecklistTarget.js" as Targets

Item {
    id: store
    visible: false
    width: 0; height: 0
    property var entries: []
    property bool ready: false
    property int revision: 0
    property string error: ""
    property string clipboardId: ""
    property string clipboardMode: ""
    property string newlyCreatedNote: ""
    readonly property string storageKey: "tandem.files.v1"
    property string savedPayload: ""

    function initial() {
        var now=Date.now()
        var rows=[
            ["design","home","设计资料","folder"],["notebook","home","我的手记","folder"],["gallery","home","桌面壁纸","folder"],
            ["design-notes","design","桌面设计手记","note","tandem 的桌面\n\n应用拥有各自的颜色。文件夹、个人空间和废纸篓保留独立的轮廓。\n\n明暗主题共用一套图形，切换时微调亮度。"],
            ["review","design","评审清单","note","桌面评审\n\n检查任务栏图标在实际尺寸下的辨识度。\n对照浅色、深色壁纸确认文字对比度。\n试用窗口的拖动、缩放和还原。"],
            ["ideas","notebook","灵感草稿","note","下一次想做的窗口\n\n一个能把今天的想法收在一起的小工具。"],
            ["coast","gallery","瓷白海岸","image","wallpaper-light.jpg"],["mountain","gallery","墨蓝雪山","image","wallpaper-dark.jpg"]
        ]
        return rows.map(function(r,i) {
            var item={id:r[0],parent:r[1],name:r[2],type:r[3],modified:now-i*60000,trashed:false}
            if(r[3]==="note")item.text=r[4]
            if(r[3]==="image")item.src=r[4]
            return item
        })
    }
    Component.onCompleted: {
        try {
            // Only seed a missing key. An existing empty or malformed value
            // may contain the user's only copy of a notebook.
            var payload=bridge.read(storageKey,"")
            if(payload==="" && bridge.read(storageKey,"missing")==="missing"){
                payload=JSON.stringify(initial())
                if(!bridge.write(storageKey,payload))throw Error("storage")
            }
            var existing=JSON.parse(payload), ids=Object.create(null), tasks=Object.create(null)
            if(!Array.isArray(existing) || !existing.every(function(i){
                if(!i || typeof i.id!=="string" || !i.id || ids[i.id] || typeof i.name!=="string" ||
                   typeof i.parent!=="string" || ["folder","image","note"].indexOf(i.type)<0)return false
                ids[i.id]=true
                if(i.taskReceipt!==undefined && (i.taskReceipt!==i.id || !i.taskId))return false
                if(i.taskInboxRequested!==undefined && (i.taskInboxRequested!==true || i.taskWantsList!==true ||
                   i.taskReceipt!==i.id || i.taskUndone || i.trashed || i.parent!=="notebook" ||
                   typeof i.taskCreated!=="number" || i.taskCreated!==i.modified))return false
                if(i.taskChecklistTarget!==undefined &&
                   (i.taskInboxRequested!==true || !Targets.valid(i.taskChecklistTarget)))return false
                if(i.taskId!==undefined){
                    if(i.type!=="note" || typeof i.taskId!=="string" || !i.taskId || tasks[i.taskId])return false
                    tasks[i.taskId]=true
                }
                return true
            }))throw Error("invalid library")
            entries=existing
            savedPayload=payload
        } catch(e) { error="本地资料无法读取，已停止写入，请先检查资料库" }
        ready=true
        revision++
    }
    function commit(next) {
        try {
            if(!savedPayload || bridge.read(storageKey,"")!==savedPayload){
                error="本地资料无法读取或已更改，请检查资料库并重新打开桌面"
                return false
            }
            var payload=JSON.stringify(next)
            if(!bridge.write(storageKey,payload))throw Error("storage")
            savedPayload=payload
        } catch(e) {error="无法保存本地资料";return false}
        error="";entries=next;revision++
        return true
    }
    function clone(x) { return JSON.parse(JSON.stringify(x)) }
    function uid() { return "entry-"+Date.now().toString(36)+"-"+Math.random().toString(36).slice(2,10) }
    function get(key) {for(var i=0;i<entries.length;i++)if(entries[i].id===key)return entries[i];return null}
    function hidden(item) {
        var seen={}
        while(item) {
            if(item.trashed || seen[item.id])return true
            seen[item.id]=true;item=get(item.parent)
        }
        return false
    }
    function label(type){return type==="folder"?"文件夹":type==="note"?"手记":"图像"}
    function parentName(key){var a=get(key);return key==="home"||!a?"个人空间":a.name}
    function folderOK(key){var o=get(key);return key==="home" || !!(o&&o.type==="folder"&&!hidden(o))}
    function sortLatest(a,b){return b.modified-a.modified}
    function children(where,query) {
        var needle=String(query||"").trim().toLowerCase()
        return entries.filter(function(o){return !hidden(o) && (where==="recent"?o.type!=="folder":o.parent===where) && o.name.toLowerCase().indexOf(needle)!==-1}).sort(function(a,b){
            if(where!=="recent"&&a.type!==b.type){if(a.type==="folder")return -1;if(b.type==="folder")return 1}
            return sortLatest(a,b)
        })
    }
    function notes(query) {
        var needle=String(query||"").trim().toLowerCase()
        return entries.filter(function(o){return o.type==="note"&&!hidden(o)&&(o.name+"\n"+(o.text||"")).toLowerCase().indexOf(needle)!==-1}).sort(sortLatest)
    }
    function trash() {
        return entries.filter(function(o){return o.trashed&&!hidden(get(o.parent))}).sort(function(a,b){return (b.removed||0)-(a.removed||0)})
    }
    function search(query) {
        var needle=String(query||"").trim().toLowerCase()
        return entries.filter(function(o){return !hidden(o)&&(o.name+"\n"+(o.text||"")).toLowerCase().indexOf(needle)!==-1}).sort(function(a,b){
            return Number(b.name.toLowerCase().indexOf(needle)!==-1)-Number(a.name.toLowerCase().indexOf(needle)!==-1)||sortLatest(a,b)
        }).map(function(o){
            return {title:o.name,category:label(o.type)+" · "+parentName(o.parent),appId:o.type==="note"?"notes":"files",arg:o.id}
        })
    }
    function availableName(parent,name,except) {
        var used={}
        entries.forEach(function(o){if(o.id!==except&&o.parent===parent&&!hidden(o))used["$"+o.name.toLowerCase()]=true})
        var output=name,n=1
        while(used["$"+output.toLowerCase()])output=name+" "+(++n)
        return output
    }
    function checkName(parent,input,except) {
        var name=String(input||"").trim()
        if(!name)return "请输入名称"
        if(name.length>100)return "名称最长为 100 个字符"
        if(/[\\/]/.test(name))return "名称不能包含斜杠"
        if(availableName(parent,name,except)!==name)return "这个位置已有同名项目"
        return ""
    }
    function create(parent,name,type,text) {
        if(!folderOK(parent)){error="目标文件夹不存在";return ""}
        error=checkName(parent,name,"")
        if(error)return ""
        var o={id:uid(),name:name.trim(),parent:parent,type:type,modified:Date.now(),trashed:false}
        if(type==="note")o.text=text||""
        return commit(entries.concat([o]))?o.id:""
    }
    function createNote(parent,name,text) {
        if(!folderOK(parent))parent="home"
        var key=create(parent,availableName(parent,String(name||"未命名手记").trim(),""),"note",text||"")
        newlyCreatedNote=key
        return key
    }
    // Write the document, source links and creation receipt in the same commit.
    // A retry of the same task must never create a second document.
    function createTaskNote(title,body,refs,taskId,wantsList,inboxRequested,checklistTarget) {
        if((inboxRequested!==undefined && typeof inboxRequested!=="boolean") ||
           (inboxRequested===true && wantsList!==true) ||
           (checklistTarget!=null && (inboxRequested!==true || !Targets.valid(checklistTarget)))){
            error="请重新核对清单的待办选项";return ""
        }
        if(typeof taskId!=="string" || !taskId || !Array.isArray(refs) || !refs.length || !String(body||"").trim()){
            error="草稿不完整，请重新查找";return ""
        }
        for(var i=0;i<entries.length;i++){
            var previous=entries[i]
            if(previous.taskId!==taskId)continue
            if(!taskUndoable(previous.id) || previous.name!==title.trim() || previous.text!==body ||
               !!previous.taskWantsList!==!!wantsList ||
               (previous.taskInboxRequested===true)!==(inboxRequested===true) ||
               !Targets.equal(previous.taskChecklistTarget,checklistTarget) ||
               JSON.stringify(previous.sources)!==JSON.stringify(refs)){
                error="这份草稿已经保存或撤销，请查看手记";return ""
            }
            error="";return previous.id
        }
        if(!folderOK("notebook")){error="请先从废纸篓还原「我的手记」";return ""}
        error=checkName("notebook",title,"")
        if(error)return ""
        var now=Date.now(),key=uid()
        var doc={id:key,parent:"notebook",type:"note",name:title.trim(),text:body,
                 modified:now,trashed:false,sources:clone(refs),taskId:taskId,
                 taskCreated:now,taskReceipt:key,taskWantsList:!!wantsList}
        // A reminder for resuming a partial save, never an Inbox grant.
        if(inboxRequested===true)doc.taskInboxRequested=true
        if(checklistTarget!=null)doc.taskChecklistTarget=Targets.copy(checklistTarget)
        return commit(entries.concat([doc]))?key:""
    }
    function lastTaskNote() {
        for(var i=entries.length-1;i>=0;--i){
            var o=entries[i]
            if(o.type==="note" && o.taskId && !o.taskUndone && !hidden(o))return o
        }
        return null
    }
    function taskUndoable(key) {
        var o=get(key)
        return !!(o && o.type==="note" && o.taskId && o.taskReceipt===key &&
                  o.modified===o.taskCreated && o.parent==="notebook" && !hidden(o))
    }
    function undoTaskNote(key) {
        if(!taskUndoable(key)){error="手记已修改或移走，无法撤销创建";return false}
        // Keep it recoverable in the same trash as a manually removed note.
        return change(key,function(n){n.trashed=true;n.removed=Date.now();n.taskUndone=true})
    }
    function createFolder(parent,name) {return create(parent,name,"folder","")}
    function change(key,fun) {
        var next=entries.slice(),i=next.findIndex(function(o){return o.id===key})
        if(i<0){error="项目不存在";return false}
        var o=clone(next[i]);fun(o)
        // Discard even when an edit is later reverted or a note moved back.
        delete o.taskReceipt
        delete o.taskInboxRequested
        delete o.taskChecklistTarget
        next[i]=o
        return commit(next)
    }
    function checkSource(key,index,done) {
        var note=get(key)
        if(!note || note.type!=="note" || hidden(note) || !Array.isArray(note.sources) ||
           !Number.isInteger(index) || index<0 || index>=note.sources.length || typeof done!=="boolean")return false
        return change(key,function(n){
            if(!Array.isArray(n.sourceChecks))n.sourceChecks=[]
            n.sourceChecks[index]=done
            n.modified=Date.now()
        })
    }
    function saveNote(key,text) {
        var o=get(key);if(!o||o.type!=="note"||hidden(o))return false
        if(o.text===text)return true
        return change(key,function(n){n.text=text;n.modified=Date.now()})
    }
    function rename(key,input) {
        var o=get(key);if(!o||hidden(o))return false
        var name=String(input||"").trim()
        error=checkName(o.parent,name,key);if(error)return false
        if(o.name===name)return true
        return change(key,function(n){n.name=name;n.modified=Date.now()})
    }
    function remove(key) {var o=get(key);return o&&!hidden(o)&&change(key,function(n){n.trashed=true;n.removed=Date.now()})}
    function restore(key) {
        var o=get(key);if(!o||!o.trashed)return false
        var dest=folderOK(o.parent)?o.parent:"home"
        return change(key,function(n){n.trashed=false;n.parent=dest;n.name=availableName(dest,n.name,n.id);delete n.removed})
    }
    function emptyTrash() {return commit(entries.filter(function(o){return !hidden(o)}))}
    function copy(key,mode) {
        var o=get(key);if(!o||hidden(o))return false
        clipboardId=key;clipboardMode=mode;return true
    }
    function canPaste(dest) {
        var o=get(clipboardId)
        if(!o||hidden(o)||!folderOK(dest)||(clipboardMode==="cut"&&o.parent===dest))return false
        var par=get(dest),seen={}
        while(par){if(par.id===o.id||seen[par.id])return false;seen[par.id]=true;par=get(par.parent)}
        return true
    }
    function paste(dest) {
        if(!canPaste(dest)){error="请选择其他目标文件夹";return ""}
        var source=get(clipboardId),copied
        if(clipboardMode==="cut"){
            copied=change(source.id,function(n){n.name=availableName(dest,n.name,n.id);n.parent=dest;n.modified=Date.now()})
            if(copied){clipboardId="";clipboardMode="";return source.id}
            return ""
        }
        var next=entries.slice(),queue=[{item:source,parent:dest}],rootId=""
        while(queue.length){
            var a=queue.pop(),n=clone(a.item)
            n.id=uid();n.parent=a.parent;n.modified=Date.now()
            delete n.taskReceipt;delete n.taskId;delete n.taskCreated;delete n.taskUndone;delete n.taskWantsList
            delete n.taskInboxRequested
            delete n.taskChecklistTarget
            if(!rootId){rootId=n.id;n.name=availableName(dest,n.name,"")}
            next.push(n)
            if(n.type==="folder"){
                for(var i=0;i<entries.length;i++)if(entries[i].parent===a.item.id&&!entries[i].trashed)queue.push({item:entries[i],parent:n.id})
            }
        }
        return commit(next)?rootId:""
    }
    function imageUrl(o){
        if(!o || o.type!=="image")return ""
        var base=String(desk.icon("files"))
        var iconDir=base.indexOf("/icons/")
        if(iconDir!==-1)return base.slice(0,iconDir+1)+String(o.src).split("/").pop()
        return Qt.resolvedUrl("../assets/"+String(o.src).split("/").pop())
    }
}
