import QtQuick 2.15

// Isolated from search, document contents, the Agent and system-wide history.
// --fresh routes these preferences to the transient desktop store.
QtObject {
    id:history
    property var entries:load()
    property bool recording:bridge.read("fm.recording","on")==="on"
    readonly property int maxRecent:100
    readonly property int maxMarked:256
    readonly property var names:({"@used":"最近使用","@star":"星标文件","@design":"设计","@travel":"旅行"})
    function load(){
        try {
            var raw=JSON.parse(bridge.read("fm.history.v1","{}")), data={}
            Object.keys(raw).slice(0,356).forEach(function(path){
                var r=raw[path]
                if(path.startsWith("/")&&r&&typeof r.id==="string"&&r.id)
                    data[path]={id:r.id,used:Number(r.used)||0,star:!!r.star,design:!!r.design,travel:!!r.travel}
            })
            return data
        } catch(e) { return {} }
    }
    function marked(item){return item.star||item.design||item.travel}
    function store(data){
        var n=0
        Object.keys(data).sort(function(a,b){return data[b].used-data[a].used}).forEach(function(path){
            var r=data[path]
            if(r.used&&++n>maxRecent)r.used=0
            if(!r.used&&!marked(r))delete data[path]
        })
        entries=Object.assign({},data)
        if(!bridge.write("fm.history.v1",JSON.stringify(data)))desk.toast("最近使用记录未能保存到本机")
    }
    function lookup(path){
        var r=entries[path]
        return r&&r.id===fileOps.historyIdentity(path)?r:null
    }
    function remember(path){
        if(!recording)return
        var id=fileOps.historyIdentity(path)
        if(!id)return
        var data=entries, r=data[path]
        if(!r||r.id!==id)r={id:id}
        r.used=Date.now()
        data[path]=r
        store(data)
    }
    function toggle(path,key){
        var id=fileOps.historyIdentity(path)
        if(!id){desk.toast("仅可标记本机个人目录内的普通文件和文件夹，私密路径除外");return}
        var data=entries, r=data[path]
        if(!r||r.id!==id)r={id:id,used:0}
        if(!marked(r)&&Object.keys(data).filter(function(p){return marked(data[p])}).length>=maxMarked){
            desk.toast("已达到 "+maxMarked+" 个标记项目的上限");return
        }
        r[key]=!r[key]
        data[path]=r
        store(data)
    }
    function renamed(from,to){
        if(!entries[from]||from===to)return
        var data=entries, r=data[from]
        delete data[from]
        if(r.id===fileOps.historyIdentity(to))data[to]=r
        store(data)
    }
    function setRecording(on){
        recording=on
        if(!bridge.write("fm.recording",on?"on":"off"))desk.toast("记录设置未能保存")
    }
    function clear(includeMarks){
        var data=includeMarks?{}:entries
        Object.keys(data).forEach(function(path){data[path].used=0})
        store(data)
    }
    function records(place){
        var key=place.slice(1), list=[]
        Object.keys(entries).forEach(function(path){
            var r=entries[path]
            if(r[key])list.push({path:path,id:r.id,used:r.used||0})
        })
        return list
    }
}
