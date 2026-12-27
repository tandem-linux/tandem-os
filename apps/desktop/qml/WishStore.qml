import QtQuick 2.15
import "WishEngine.js" as Engine

Item {
    id: store
    width: 0; height: 0
    property var records: ({})
    // Live records include previews. Only IDs backed by the saved library
    // may be written into the desktop session or reopened on the next login.
    property var savedWindows: ({})
    property var documents: []
    property string target: ""
    property string draft: ""
    property string feedback: ""
    property int schemaRevision: 0
    property int dataRevision: 0
    property double clockNow: Date.now()
    property string streamId: ""
    property var pending: []
    property var working: null
    property bool surfaced: false
    property int step: 0
    property var expanded: ({})
    property int expansionRevision: 0
    property bool activeTimers: false
    readonly property var gateway: typeof wishStream !== "undefined" ? wishStream : null
    readonly property bool gatewayConfigured: !!gateway && gateway.configured
    readonly property bool onDevice: !!gateway && gateway.onDevice === true
    property bool makeWidget:false
    property bool pinOnRender:false
    property bool networkJob: false
    property var previousSchema: null
    property var modelDefaults: []
    property var touchedData: ({})
    readonly property bool busy: streamId.length > 0
    function controlled(id) { return id==="notes"||id==="files" }
    function hostName(id) { return id==="notes"?"手记":"文件" }
    function rememberSaved(docs) {
        var ids={}, added=false
        for(var id in docs){
            var doc=docs[id]
            if(controlled(id)||doc.root!=="root")continue
            if(!doc.components.some(function(p){return p&&p.id==="root"&&p.component&&p.component.Column}))continue
            ids[id]=true
            if(!savedWindows[id])added=true
        }
        savedWindows=ids
        // A long preview can outlive the window manager's autosave timer.
        if(added&&desk.ready)desk.saveSession()
    }
    function save() {
        // A partially received remote layout must not become the recovered layout.
        var output=records
        if(networkJob&&working){
            output=Object.assign({},records)
            if(previousSchema)output[streamId]=rollbackView()
            else delete output[streamId]
        }
        if(bridge.write("tandem.native.wishes.v1",JSON.stringify(output)))rememberSaved(output)
    }
    Timer { id: autosave; interval: 230; onTriggered: store.save() }
    Component.onCompleted: {
        try {
            var data=JSON.parse(bridge.read("tandem.native.wishes.v1","{}"))
            for(var id in data)if((controlled(id)||/^generated:[\w-]+$/.test(id))&&data[id]&&Array.isArray(data[id].components)&&data[id].data)records[id]=data[id]
        } catch(err){}
        rememberSaved(records); publish(); discoverTimers(); Qt.callLater(checkTimers)
    }
    Component.onDestruction: { if(autosave.running)save() }
    function publish(){
        var list=Object.keys(records).filter(function(id){return !controlled(id)&&records[id].root}).map(function(id){return {id:id,title:records[id].title}})
        documents=list.sort(function(a,b){return records[b.id].modified-records[a.id].modified})
        schemaRevision++
    }
    function extensionExists(id) { var rev=schemaRevision;return controlled(id)&&Boolean(records[id]&&records[id].root) }
    function extensionVisible(id){var rev=expansionRevision;return extensionExists(id)&&expanded[id]!==false}
    function toggleExtension(id){expanded[id]=!extensionVisible(id);expansionRevision++}
    function edit(id) { selectTarget(id||"");desk.showApp("studio") }
    function selectTarget(id){if(id && !controlled(id) && !records[id])id="";target=id;draft="";feedback="";makeWidget=!!id&&!controlled(id)&&desk.widgets.isPinned(id)}
    function titleFor(id) { var rev=schemaRevision;return records[id]?records[id].title:controlled(id)?hostName(id)+"扩展":"新建窗口" }
    function lookup(id,key){var rev=schemaRevision;return records[id]?Engine.find(records[id].components,key):null}
    function rows(id){
        var rev=schemaRevision, doc=records[id], root=doc?Engine.find(doc.components,"root"):null
        if(!root)return []
        var seen={},visible=[]
        function visit(key){
            if(seen[key])return
            seen[key]=true
            var p=Engine.find(doc.components,key)
            if(!p)return
            if(p.component.Column)p.component.Column.children.explicitList.forEach(visit)
            else if(key!=="heading")visible.push(p)
        }
        visit("root");return visible
    }
    function grid(id){var root=lookup(id,"root");return root&&root.component.Column.tandemLayout==="grid"}
    function value(id,key,fallback){var rev=dataRevision,doc=records[id];return doc&&typeof doc.data[key]!=="undefined"?doc.data[key]:fallback}
    function setValue(id,key,v){
        var doc=records[id];if(!doc||doc.data[key]===v)return
        if(networkJob && id===streamId)touchedData[key]=true
        doc.data[key]=v;doc.modified=Date.now();dataRevision++;autosave.restart()
    }
    function bound(id,spec){
        if(!spec)return ""
        if(typeof spec.literalString==="string")return spec.literalString
        return spec.path?String(value(id,spec.path,"")):""
    }
    function activateButton(id,key){
        var p=lookup(id,key), conf=p&&p.component.Button
        if(!conf)return
        if(conf.action.name==="save_record"){save();desk.toast("记录已保存。")}
        if(conf.action.name==="clear_fields")rows(id).forEach(function(row){
            if(row.component.TextField)setValue(id,row.component.TextField.text.path,"")
        })
    }
    function progress(id) {
        var data=dataRevision, all=rows(id).filter(function(p){return p.component.CheckBox})
        return {total:all.length,done:all.filter(function(p){return Boolean(value(id,p.component.CheckBox.value.path,false))}).length}
    }
    function addTask(id,label){
        var d=records[id];label=label.trim().slice(0,90)
        if(!d||!label)return false
        if(d.components.length>=156){desk.toast("窗口组件已达上限");return false}
        var key="user_"+Date.now().toString(36)+"_"+Math.floor(Math.random()*1000)
        var p=Engine.taskPart(key,label),root=Engine.find(d.components,"root"),ids=root.component.Column.children.explicitList
        var before=ids.indexOf("addTask");ids.splice(before<0?ids.length:before,0,key)
        d.components.push(p);d.userTasks=d.userTasks||[];d.userTasks.push(key);d.modified=Date.now();publish();save();return true
    }
    function nativeCards(prompt) {
        // System data originates in trusted, built-in cards only. A prompt
        // may request the card, never grant a permission or control a device.
        var catalog=[
            [/CPU|处理器/i,"cpu"],[/内存|RAM/i,"memory"],[/GPU|显卡/i,"gpu"],[/电池|电量/,"battery"],
            [/储存|存储|磁盘/,"storage"],[/天气/,"weather"],[/日历/,"calendar"],
            [/音乐|正在播放/,"media"],[/剪贴板/,"clipboard"],[/智能家庭|智能家居/,"home"],
            [/照片|相册/,"photos"],[/世界时钟|世界时间/,"world"],[/最近文件/,"recent"],
            [/新闻|RSS/i,"news"],[/快捷指令/,"shortcuts"],[/实时活动/,"activity"],
            [/速记|快速笔记/,"note"],[/提醒事项/,"tasks"],[/专注|番茄钟/,"focus"],
            [/AI\s*许愿|许愿画室/i,"wish"],[/(^|[^界])时钟|模拟钟/,"clock"]
        ]
        if(/清单|勾选|打卡|计数|倒计时|计时器/.test(prompt))return false
        var matches=catalog.filter(function(pair){return pair[0].test(prompt)}).map(function(pair){return pair[1]})
        if(/系统监控|系统性能/.test(prompt)&&!matches.length)matches=["cpu","memory","gpu"]
        if(!matches.length)return false
        matches.forEach(function(k){desk.pinCard(k)})
        if(/叠放|叠在|叠成|一张|组合/.test(prompt))for(var j=1;j<matches.length;++j)desk.widgets.stack(matches[0],matches[j])
        feedback="已固定 "+matches.map(function(k){return desk.widgets.label(k)}).join("、")
        draft=""
        desk.toast(feedback)
        return true
    }
    function submit(prompt, id) {
        if(busy)return false
        prompt=String(prompt||"").trim()
        if(!prompt){feedback="先描述想做的窗口。";return false}
        if(prompt.length>800){feedback="描述请控制在 800 字以内。";return false}
        var selected=typeof id==="string"?id:target, isHost=controlled(selected)
        if(selected&&!isHost&&!records[selected]){feedback="目标窗口已不存在。";return false}
        if(onDevice&&isHost){feedback="本机模型只支持新建或改造清单窗口。";return false}
        if(!onDevice&&!selected&&/相册/.test(prompt)&&/图片|照片|壁纸|本周|今天|上周|上个月|昨天|色/.test(prompt)){
            var query=prompt.split(/[，,。]/)[0].replace(/(创建|生成|做一?个|新建|给我|放到桌面|放在桌面上?|桌面|智能|小组件|相册|一个|把|的所有)/g,"").trim()
            if(!/图片|照片|壁纸/.test(query))query+="图片"
            if(!desk.widgets.useAlbum(query)){
                feedback=!fileIndex.online?"索引服务未连接，请稍后重试。":
                    fileIndex.root?"请在文件窗口的「搜索与索引」中重选目录并重新授权。":"先在文件窗口的「搜索与索引」中选目录并建立索引。"
                desk.toast(feedback);return false
            }
            desk.pinCard("photos");draft="";feedback="已固定索引相册 · "+query;desk.toast(feedback);return true
        }
        pinOnRender=!isHost&&(makeWidget||(!onDevice&&/小组件|桌面卡片|固定到桌面|widget/i.test(prompt)))
        if(!onDevice&&pinOnRender&&!selected&&nativeCards(prompt)){pinOnRender=false;return true}
        var doc=records[selected]
        if(!doc){
            var key=selected||"generated:"+Date.now().toString(36)+"-"+Math.floor(Math.random()*65536).toString(36)
            doc={id:key,title:isHost?hostName(key)+"扩展":"许愿窗口",root:isHost?"root":"",components:isHost?[Engine.column([],"list")]:[],data:{},modified:Date.now()}
        }
        if(gatewayConfigured){
            // Showing an existing frame on another space would switch desktops
            // from inside the first patch and cancel this same edit recursively.
            var frame=selected&&desk.lookup?desk.lookup(selected):null
            if(frame&&frame.space!==desk.spaceIndex){
                feedback="请把目标窗口和许愿画室移到同一桌面后重试。"
                return false
            }
            previousSchema=records[doc.id]?JSON.parse(JSON.stringify(doc)):null
            modelDefaults=[];touchedData={};networkJob=true;streamId=doc.id;working=doc;step=0;surfaced=false
            feedback=onDevice?"正在本机生成，随时可以停止…":"正在连接许愿网关…"
            var request={prompt:prompt,components:doc.components,data:doc.data}
            if(isHost)request.hostTitle=hostName(doc.id)
            var problem=gateway.start(doc.id,request)
            if(problem){failNetwork(problem);return false}
            return true
        }
        try {pending=Engine.plan(doc.id,prompt,doc.components)}catch(e){feedback=e.message||"暂时不能生成这个窗口。";return false}
        if(!pending.length||doc.components.length+pending.length>160){pending=[];feedback="窗口组件已达上限。";return false}
        streamId=doc.id;working=doc;step=0;surfaced=false;feedback="正在逐步生成…";stream.start();return true
    }
    function stop(){
        if(!busy)return;stream.stop()
        if(networkJob){gateway.cancel();failNetwork("已停止生成。");return}
        if(surfaced){working.modified=Date.now();target=streamId;save();publish()}
        clearJob();feedback="已停止生成。"
    }
    function clearJob(){pinOnRender=false;networkJob=false;previousSchema=null;modelDefaults=[];touchedData={};streamId="";working=null;pending=[];surfaced=false;step=0}
    function rollbackView(){
        var base=JSON.parse(JSON.stringify(previousSchema))
        base.data=Object.assign({},working.data)
        modelDefaults.forEach(function(k){if(!touchedData[k])delete base.data[k]})
        var column=Engine.find(base.components,"root")
        if(column&&working.userTasks){
            var ids=column.component.Column.children.explicitList
            working.userTasks.forEach(function(k){
                if(ids.indexOf(k)>=0)return
                var p=Engine.find(working.components,k);if(!p)return
                base.components.push(p);var i=ids.indexOf("addTask");ids.splice(i<0?ids.length:i,0,k)
            })
            base.userTasks=working.userTasks.slice()
        }
        return base
    }
    function failNetwork(reason){
        if(!networkJob)return
        var id=streamId, wasVisible=surfaced
        var discardWindow=!previousSchema&&wasVisible&&!controlled(id)
        if(previousSchema){records[id]=rollbackView();if(wasVisible&&!controlled(id))desk.setTitle(id,records[id].title)}
        else delete records[id]
        clearJob()
        if(discardWindow&&desk.lookup&&desk.close){var frame=desk.lookup(id);if(frame)desk.close(frame)}
        publish();dataRevision++;discoverTimers();save()
        feedback=reason||"网关连接失败。";desk.toast(feedback)
    }
    function apply(message){
        var update=message.surfaceUpdate,begin=message.beginRendering,doc=working
        if(update&&update.surfaceId===streamId){
            update.components.forEach(function(p){
                if(p.id==="root"&&p.component.Column&&doc.userTasks){
                    var ids=p.component.Column.children.explicitList, at=ids.indexOf("addTask")
                    doc.userTasks.forEach(function(k){if(ids.indexOf(k)<0){ids.splice(at<0?ids.length:at,0,k);if(at>=0)at++}})
                }
                var found=-1;for(var i=0;i<doc.components.length;i++)if(doc.components[i].id===p.id){found=i;break}
                if(found<0)doc.components.push(p);else doc.components[found]=p
                if(p.id==="heading"&&p.component.Text){
                    var binding=p.component.Text.text
                    doc.title=(binding.literalString||doc.data[binding.path]||doc.title).toString().slice(0,72)
                }
            })
        }
        if(begin&&begin.surfaceId===streamId)doc.root=begin.root
        if(doc.root){
            records[streamId]=doc;publish()
            if(!surfaced){
                surfaced=true
                if(controlled(streamId)){expanded[streamId]=true;expansionRevision++}
                // Network and local-model previews are provisional. Pinning
                // closes the original window, so defer it until after commit.
                if(pinOnRender&&!networkJob) {
                    makeWidget=desk.pinCard(streamId)
                    if(!makeWidget)desk.showApp(streamId)
                } else if(!pinOnRender||!desk.widgets.isPinned(streamId))desk.showApp(streamId)
            }
            if(!controlled(streamId))desk.setTitle(streamId,doc.title)
        }
    }
    Timer {
        id: stream; interval: 190; repeat: true
        onTriggered:{
            if(!store.busy){stop();return}
            if(store.step<store.pending.length){store.apply(store.pending[store.step]);store.step++}
            if(store.step>=store.pending.length){
                stop();store.working.modified=Date.now();store.target=store.streamId;store.draft=""
                store.feedback="已更新「"+store.working.title+"」。"
                store.save();store.clearJob();store.publish();store.discoverTimers()
            }
        }
    }
    function invalid(){throw Error("网关返回了不兼容的窗口组件。")}
    function validId(k){return typeof k==="string"&&/^[A-Za-z0-9_-]{1,80}$/.test(k)&&!(k in Object.prototype)}
    function validPath(k){
        return typeof k==="string"&&/^\/(?:[A-Za-z0-9_-]+\/)*[A-Za-z0-9_-]+$/.test(k)&&k.length<=120&&
            !/^\/(timer|count)\//.test(k)&&k.slice(1).split("/").every(validId)
    }
    function cleanText(s){
        if(typeof s!=="string"||s.length>4000||/<\s*\/?\s*[A-Za-z][^>]*>/.test(s))invalid()
        return s
    }
    function binding(b,literalAllowed){
        if(b&&literalAllowed&&typeof b.literalString==="string")return {literalString:cleanText(b.literalString)}
        if(b&&validPath(b.path))return {path:b.path}
        return invalid()
    }
    function normalize(part){
        if(!part||!validId(part.id)||!part.component||Object.keys(part.component).length!==1)invalid()
        var k=Object.keys(part.component)[0],c=part.component[k],v={}
        if(!c||typeof c!=="object"||(part.id==="root"&&k!=="Column")||(part.id==="heading"&&k!=="Text"))invalid()
        if(k==="Column"){
            var children=c.children&&c.children.explicitList
            if(!Array.isArray(children)||children.length>160||!children.every(validId))invalid()
            if(children.some(function(id,n){return children.indexOf(id)!==n}))invalid()
            v={children:{explicitList:children.slice()},tandemLayout:c.tandemLayout==="grid"?"grid":"list"}
        }else if(k==="Text")v={text:binding(c.text,true),usageHint:c.usageHint==="h2"?"h2":"body"}
        else if(k==="TextField")v={label:binding(c.label,true),text:binding(c.text,false)}
        else if(k==="CheckBox")v={label:binding(c.label,true),value:binding(c.value,false)}
        else if(k==="Button"){
            if(!validId(c.child)||!c.action||["save_record","clear_fields"].indexOf(c.action.name)<0)invalid()
            v={child:c.child,action:{name:c.action.name}}
        }else if(k==="TandemCounter")v={label:binding(c.label||{literalString:"累计次数"},true)}
        else if(k==="TandemTimer"){
            var seconds=typeof c.seconds==="number"?c.seconds:typeof c.minutes==="number"?c.minutes*60:1500
            if(!isFinite(seconds)||seconds<1||seconds>10800)invalid()
            v={seconds:Math.round(seconds)}
        }else if(k!=="TandemAddTask"&&k!=="Divider")invalid()
        return Engine.part(part.id,k,v)
    }
    function acceptRemote(op){
        var u=op.surfaceUpdate, b=op.beginRendering, m=op.dataModelUpdate, doc=working
        if(u){
            if(!Array.isArray(u.components)||u.components.length>160)invalid()
            var changed=u.components.map(normalize), liveIds=doc.components.map(function(p){return p.id})
            changed.forEach(function(p){if(liveIds.indexOf(p.id)<0)liveIds.push(p.id)})
            if(liveIds.length>160)invalid()
            apply({surfaceUpdate:{surfaceId:streamId,components:changed}})
        }else if(b){
            if(b.root!=="root"||!Engine.find(doc.components,b.root))invalid()
            apply({beginRendering:{surfaceId:streamId,root:b.root}})
        }else if(m){
            if(!Array.isArray(m.contents)||m.contents.length>160)invalid()
            var prefix=m.path||""
            if(prefix==="/")prefix=""
            if(prefix&&!validPath(prefix))invalid()
            m.contents.forEach(function(item){
                if(!item||!validId(item.key))invalid()
                var key=prefix+"/"+item.key,v=item.valueString
                if(!validPath(key))invalid()
                if(typeof v==="string")v=cleanText(v)
                else if(typeof item.valueBoolean==="boolean")v=item.valueBoolean
                else if(typeof item.valueNumber==="number"&&isFinite(item.valueNumber))v=item.valueNumber
                else invalid()
                if(typeof doc.data[key]==="undefined"){doc.data[key]=v;modelDefaults.push(key)}
            })
            var heading=Engine.find(doc.components,"heading")
            var titlePath=heading&&heading.component.Text&&heading.component.Text.text.path
            if(titlePath&&typeof doc.data[titlePath]==="string"){
                doc.title=cleanText(doc.data[titlePath]).slice(0,72)||doc.title
                if(surfaced){publish();if(!controlled(streamId))desk.setTitle(streamId,doc.title)}
            }
            dataRevision++
        }else invalid()
        if(!step)feedback="正在接收窗口组件…"
        step++
    }
    function validTree(){
        var all=working.components,done={},visiting={}
        function visit(id,depth){
            if(depth>16||visiting[id])return false
            if(done[id])return true
            var p=Engine.find(all,id)
            if(!p)return false
            visiting[id]=true
            var c=p.component,ok=true
            if(c.Column)ok=c.Column.children.explicitList.every(function(k){return visit(k,depth+1)})
            else if(c.Button){var child=Engine.find(all,c.Button.child);ok=Boolean(child&&child.component.Text)}
            delete visiting[id];done[id]=true;return ok
        }
        return working.root==="root"&&visit("root",0)
    }
    Connections {
        target:store.gateway
        ignoreUnknownSignals:true
        function onPatchReceived(surface,operation){
            if(surface!==store.streamId||!store.networkJob)return
            try{store.acceptRemote(operation)}catch(e){store.gateway.cancel();store.failNetwork(e.message)}
        }
        function onCompleted(surface){
            if(surface!==store.streamId||!store.networkJob)return
            if(!store.step||!store.surfaced||!store.validTree()){store.failNetwork("网关未完成有效的窗口布局。");return}
            var commitPin=store.pinOnRender&&!desk.widgets.isPinned(surface)
            store.working.modified=Date.now();store.target=surface;store.draft="";store.feedback="已更新「"+store.working.title+"」。"
            store.clearJob();store.publish();store.discoverTimers();store.save()
            if(commitPin)store.makeWidget=desk.pinCard(surface)
        }
        function onFailed(surface,reason){if(surface===store.streamId)store.failNetwork(reason)}
    }
    function timerState(id,key,secs){var val=value(id,"/timer/"+key,null);return val&&val.duration===secs?val:{duration:secs,left:secs,end:0}}
    function remaining(id,key,secs){var now=clockNow;var s=timerState(id,key,secs);return s.end?Math.max(0,Math.ceil((s.end-now)/1000)):s.left}
    function toggleTimer(id,key,secs){
        var now=Date.now();clockNow=now
        var s=timerState(id,key,secs),left=s.end?Math.max(0,Math.ceil((s.end-now)/1000)):s.left
        setValue(id,"/timer/"+key,s.end&&left>0?{duration:secs,left:left,end:0}:{duration:secs,left:left||secs,end:now+(left||secs)*1000})
        save();discoverTimers()
    }
    function resetTimer(id,key,secs){setValue(id,"/timer/"+key,{duration:secs,left:secs,end:0});save();discoverTimers()}
    function discoverTimers(){
        activeTimers=Object.keys(records).some(function(id){
            var d=records[id];return d.components.some(function(p){return p.component.TandemTimer&&timerState(id,p.id,p.component.TandemTimer.seconds).end>0})
        })
    }
    function checkTimers(){
        clockNow=Date.now()
        if(!activeTimers)return
        var alerts=[]
        Object.keys(records).forEach(function(id){
            var d=records[id]
            d.components.forEach(function(p){
                if(!p.component.TandemTimer)return
                var secs=p.component.TandemTimer.seconds,key="/timer/"+p.id,s=timerState(id,p.id,secs)
                if(s.end>0&&s.end<=clockNow){d.data[key]={duration:secs,left:0,end:0};alerts.push({id:id,title:d.title,seconds:secs})}
            })
        })
        if(alerts.length){
            dataRevision++;save();discoverTimers()
            alerts.forEach(function(a){desk.alert(a.id,a.title,a.seconds+" 秒倒计时已结束。")})
        }
    }
    Timer { interval:250; repeat:true; running:store.activeTimers; onTriggered:store.checkTimers() }
}
