.pragma library

// A2UI v0.8 surface messages; timer, counter and task input use the tandem catalog.
function lit(s) { return {literalString: s} }
function part(id, type, props) {
    var schema = {}; schema[type] = props
    return {id:id, component:schema}
}
function column(ids, layout) {
    return part("root","Column",{children:{explicitList:ids.slice()},tandemLayout:layout})
}
function typeOf(p) { return p ? Object.keys(p.component)[0] : "" }
function find(parts, id) {
    for(var i=0;i<parts.length;i++) if(parts[i].id===id)return parts[i]
    return null
}
function taskPart(id, text) { return part(id,"CheckBox",{label:lit(text.slice(0,90)),value:{path:"/"+id}}) }
// Local A2UI projection of a saved note. Paths and OCR text stay in Notes.
// Neither metadata nor user text is interpreted as a generation prompt.
function sourceChecklist(id, sources, checked) {
    var components=[], ids=[], values=[]
    sources.forEach(function(source, i){
        var key="source_"+i
        var name=String(source.name||"").replace(/[\x00-\x1f\x7f-\x9f\u2028\u2029\u202a-\u202e\u2066-\u2069]/g," ")
            .replace(/</g,"＜").replace(/>/g,"＞")
        var date=/^\d{4}-\d{2}-\d{2}$/.test(source.date)?source.date+"   ":""
        ids.push(key)
        components.push(taskPart(key,(i+1)+".  "+date+name))
        values.push({key:key,valueBoolean:checked[i]===true})
    })
    components.push(column(ids,"list"))
    return [{surfaceUpdate:{surfaceId:id,components:components}},
            {dataModelUpdate:{surfaceId:id,path:"/",contents:values}},
            {beginRendering:{surfaceId:id,root:"root"}}]
}
function numberWord(s) {
    if(/^\d+$/.test(s))return Number(s)
    var digits="零一二三四五六七八九", count=0, unit=0
    s=s.replace(/两/g,"二").replace(/〇/g,"零")
    for(var i=0;i<s.length;i++) {
        if(s[i]==="十"||s[i]==="百"){count+=(unit||1)*(s[i]==="十"?10:100);unit=0}
        else unit=Math.max(0,digits.indexOf(s[i]))
    }
    return count+unit
}
function duration(prompt) {
    var minutes=prompt.match(/(\d{1,4}|[零〇一二两三四五六七八九十百]+)\s*(?:分钟|分|min)/i)
    var seconds=prompt.match(/(\d{1,5}|[零〇一二两三四五六七八九十百]+)\s*(?:秒钟?|seconds?\b|secs?\b)/i)
    return Math.min(10800,Math.max(1,minutes||seconds?(minutes?60*numberWord(minutes[1]):0)+(seconds?numberWord(seconds[1]):0):1500))
}
function items(text) {
    return text.split(/[，,、；;\n]/).map(function(x){return x.replace(/^[\s「“"'：:]+|[\s」”"'。！!]+$/g,"")}).filter(function(x){return x.length>0}).slice(0,12)
}
function plan(id, prompt, existing) {
    var original=find(existing,"root")
    var root=original?original.component.Column:null
    var ids=root?root.children.explicitList.slice():[], layout=root?root.tandemLayout:"list", seen={}
    existing.forEach(function(p){seen[p.id]=true})
    var out=[]
    function change(parts){out.push({surfaceUpdate:{surfaceId:id,components:parts}})}
    function unique(base){var key=base;for(var n=2;seen[key];n++)key=base+"_"+n;seen[key]=true;return key}
    function append(p){var pos=ids.indexOf("addTask");if(pos<0)ids.push(p.id);else ids.splice(pos,0,p.id);change([p,column(ids,layout)])}
    function heading(text){return part("heading","Text",{text:lit(text),usageHint:"h2"})}
    function addTasks(labels){
        labels.forEach(function(label){append(taskPart(unique("task"),label))})
        if(ids.indexOf("addTask")<0)append(part("addTask","TandemAddTask",{}))
    }
    function addTimer(){append(part(unique("timer"),"TandemTimer",{seconds:duration(prompt)}))}
    function addCounter(){append(part(unique("counter"),"TandemCounter",{label:lit(/喝水|饮水/.test(prompt)?"喝水次数":"累计次数")}))}
    function addMemo(){var key=unique("memo");append(part(key,"TextField",{label:lit("我的记录"),text:{path:"/"+key}}))}
    var titleQuoted=prompt.match(/[「“"]([^」”"\n]{1,48})[」”"]/)
    var tasks=/待办|清单|任务|行李|checklist|todo/i.test(prompt)
    var timer=/倒计时|计时|番茄|专注|timer/i.test(prompt)
    var counter=/计数|打卡|喝水|饮水|counter/i.test(prompt)
    var memo=/便签|备注|笔记|日志|日记|文本框|记录栏|灵感/.test(prompt)
    var subjects=prompt.match(/(?:包括|包含|分别是|清单[：:]|任务[：:])\s*(.+)/)
    if(root) {
        var renamed=prompt.match(/(?:改名(?:为|叫)?|重命名(?:为)?|(?:标题|名称|名字).{0,4}(?:改为|改成|设为|叫))\s*[「“"'：:]?(.+?)[」”"'。！!]?$/)
        if(renamed) {
            if(ids.indexOf("heading")<0)ids.unshift("heading")
            change([heading(renamed[1].trim().slice(0,48)),column(ids,layout)])
        } else {
            if(/两列|双列|双栏|两栏|并排|单列|单栏|一列/.test(prompt)){
                layout=/单列|单栏|一列/.test(prompt)?"list":"grid";change([column(ids,layout)])
            }
            var added=prompt.match(/(?:加一项|加一条|添加任务|新增任务|添加待办|新增待办|添加一项|再加一项|追加一项|添加一条)\s*[：:「“"']?(.+)/)
            if(added) addTasks(items(added[1]))
            else if(tasks)addTasks(subjects?items(subjects[1]):["确认目标","记录进展"])
            if(timer) {
                var old=existing.filter(function(p){return typeOf(p)==="TandemTimer"})[0]
                if(old && /(?:把|将)?(?:倒?计时器?|番茄).{0,6}(?:调为|改为|改成|设为)/.test(prompt))change([part(old.id,"TandemTimer",{seconds:duration(prompt)})])
                else addTimer()
            }
            if(counter)addCounter()
            if(memo)addMemo()
            if(!out.length)throw Error("可改标题、切换单双列，或添加任务、计时器和备注。")
        }
        return out
    }
    if(!tasks&&!timer&&!counter&&!memo)throw Error("本地规则支持清单、计时器、计数器和便签。")
    var title=titleQuoted?titleQuoted[1]:tasks?(/旅行|出行|行李/.test(prompt)?"出行清单":/评审|设计/.test(prompt)?"设计评审清单":"我的待办"):timer?"专注计时":counter?(/喝水|饮水/.test(prompt)?"喝水打卡":"习惯打卡"):"随手记"
    ids.push("heading")
    change([heading(title),column(ids,layout)])
    out.push({beginRendering:{surfaceId:id,root:"root"}})
    if(tasks)addTasks(subjects?items(subjects[1]):/旅行|出行|行李/.test(prompt)?["核对证件和车票","收好充电器","检查行李"]:/设计|评审/.test(prompt)?["核对流程","检查明暗主题","整理评审反馈"]:["列出今天要做的事","完成第一项任务"])
    if(timer)addTimer()
    if(counter)addCounter()
    if(memo)addMemo()
    return out
}
