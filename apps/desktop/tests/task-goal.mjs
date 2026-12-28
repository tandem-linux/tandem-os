// Exercise the exact QML JavaScript sources without an index, a model or a VM.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import vm from 'node:vm'

function load(name) {
    const scope=vm.createContext({})
    vm.runInContext(fs.readFileSync(new URL('../qml/'+name+'.js',import.meta.url),'utf8'),scope,{filename:name+'.js'})
    return scope
}
const {propose,needsApps,asksDeliveries}=load('TaskGoal')
for (const text of ["这份清单交给了哪些应用？","当前清单交给过哪些应用","请帮我查看当前清单的交付记录。"])
    assert.equal(asksDeliveries(text),true,text)
for (const text of [null,"清单","把当前清单交给出行备忘","这份清单交给了哪些应用，再交给其他应用",
                    "查看当前清单的交付记录\n", "不要查看这份清单的交付记录","查看所有清单的交付记录"])
    assert.equal(asksDeliveries(text),false,text)
const {route}=load('TaskIntent')
const {plan}=load('TaskPlan')
const caps=Object.freeze({images:true,index:true,selected:2,hasSelection:true,currentList:false,inbox:true})
const noSearch=()=>assert.fail('Unexpected search or expansion of the current scope')
function ask(text,changes={},router=noSearch,planner=noSearch) {
    const result=propose(text,Object.freeze({...caps,...changes}),router,planner)
    return result && JSON.parse(JSON.stringify(result))
}
function blocked(result) {
    assert.ok(result && result.question && /[\u4e00-\u9fff]/.test(result.question))
    assert.deepEqual(result.choices,[])
}
function one(result) {
    assert.equal(result.choices.length,1,JSON.stringify(result))
    assert.equal(result.choices[0].id,'inbox')
    assert.equal(result.choices[0].label,'本机待办')
    return result.choices[0]
}
const none={hasSelection:false,selected:0}
const current={...none,currentList:true,images:false,index:false}
for(const text of ['整理一下','帮我整理一下','整理这些图片','整理选中的图片','请帮我整理这些照片。']) {
    const {question,choices}=ask(text)
    assert.match(question,/所选 2 张/)
    assert.deepEqual(choices.map(c=>c.id),['note','list','both','inbox'])
    assert.deepEqual(choices.map(c=>c.label),['手记','核对清单','手记和清单','本机待办'])
    for(const c of choices){
        assert.ok(c.detail && c.steps.length>=3 && c.steps.every(s=>typeof s==='string' && s))
        assert.match(c.steps[0],/所选 2 张/)
        assert.doesNotMatch(c.steps.join(''),/检索/)
        assert.deepEqual(c.intent,c.id==='inbox'?{kind:'selection',output:'list',inbox:true}:
                                                 {kind:'selection',output:c.id})
    }
    assert.deepEqual(choices[3].steps.slice(0,-1),choices[1].steps)
    assert.match(choices[3].detail,/先生成清单.*单独核对/)
    assert.deepEqual(ask(text,{inbox:false}).choices.map(c=>c.id),['note','list','both'])
    for(const state of [none,{selected:0,currentList:true},{hasSelection:false},{selected:151},
                        {selected:-1},{selected:1.5},{selected:'2'},{index:false},{images:false}])
        blocked(ask(text,state))
}
assert.equal(ask('整理一下',{selected:150}).choices.length,4)
const manual={index:false,indexOnline:false,manual:true}
assert.deepEqual(ask('整理一下',manual),ask('整理一下'))
assert.deepEqual(ask('把这些图片加入本机待办',manual),ask('把这些图片加入本机待办'))
for(const state of [none,{selected:151},{images:false},{hasSelection:false},{manual:1}])
    blocked(ask('整理一下',{...manual,...state}))
for(const text of ['把这些图片加入本机待办','把选中的图片加入本机待办']){
    const choice=one(ask(text))
    assert.deepEqual(choice.intent,{kind:'selection',output:'list',inbox:true})
    assert.match(choice.steps.join(''),/生成清单.*单独核对未完成项/)
    for(const state of [none,current,{images:false},{index:false},{inbox:false},{selected:0,currentList:true}])
        blocked(ask(text,state))
}
for(const text of ['整理一下','把未完成项加入本机待办']){
    const choice=one(ask(text,current))
    assert.deepEqual(choice.intent,{kind:'inbox-current'})
    assert.match(choice.steps.join(''),/当前清单.*单独核对/)
    assert.doesNotMatch(choice.steps.join(''),/生成清单|图片/)
    blocked(ask(text,{...current,inbox:false}))
}
blocked(ask('整理这些图片',current))
blocked(ask('把未完成项加入本机待办'))
assert.equal(one(ask('把未完成项加入本机待办',{currentList:true})).intent.kind,'inbox-current')

const search='把差旅报销截图加入本机待办'
for(const text of [search,'把上周的图片加入本机待办','把这周的截图加入本机待办','把今天的照片加入本机待办']){
    const choice=one(ask(text,none,route,plan))
    assert.equal(choice.intent.kind,'search')
    assert.equal(choice.intent.inbox,true)
    const parsed=plan(choice.intent.prompt)
    assert.equal(parsed.inbox,true)
    assert.equal(parsed.output,'list')
    assert.equal(parsed.searchOnly,false)
    assert.equal(parsed.query,plan(text.slice(1,-'加入本机待办'.length)).query)
    assert.match(choice.steps.join(''),/授权检索.*生成清单.*单独核对/)
    assert.deepEqual(one(ask(text,{},route,plan)),choice)
}
assert.equal(one(ask(search,{},route,plan)).intent.prompt,
             '查找差旅报销截图，整理成核对清单，再把未完成项加入本机待办')
for(const state of [{index:false},{images:false},{inbox:false}])
    blocked(ask(search,state,route,plan))
blocked(ask(search,manual,route,plan))
blocked(ask(search,{...manual,indexOnline:true},route,plan))
const offline=ask(search,{index:false,indexOnline:false},route,plan)
blocked(offline)
assert.match(offline.question,/索引暂不可用/)
assert.doesNotMatch(offline.question,/授权/)
assert.match(ask(search,{index:false,indexOnline:true},route,plan).question,/授权/)
assert.equal(one(ask('把未完成项加入本机待办',{...current,indexOnline:false})).intent.kind,'inbox-current')
blocked(ask(search,{},()=>({kind:'selection',output:'list'}),plan))
blocked(ask(search,{},route,()=>({error:'unavailable'})))
blocked(ask(search,{},route,t=>({...plan(t),inbox:false})))
blocked(ask(search,{},route,t=>t.endsWith('本机待办')?{...plan(t),query:'其他图片'}:plan(t)))

// Existing commands are still owned by the previous router, even if they
// mention the same checklist, selected pictures or destination application.
for(const text of [
    null,'','继续上次任务','把当前清单的未完成项加入本机待办','找出差旅报销截图',
    '把选中的照片做成相册','查看窗口','把选中的文件移到文稿','给选中的文件加上前缀「差旅-」',
    '给选中的文件加上前缀「手记文字」','查找手记文本截图',
    '把选中的图片整理成清单','把选中的图片整理成清单，再把未完成项加入本机待办',
    '找出差旅报销截图，整理成手记和核对清单，再把未完成项加入本机待办',
    '不要整理一下','整理一下并分享','整理这些图片，删除原图','整理一下？','整理一\n下'
])assert.equal(ask(text),null,String(text))
for(const text of [
    '把图片加入本机待办','把所有图片加入本机待办','把这些发票截图加入本机待办',
    '把选中的三张图片加入本机待办','把那些截图加入本机待办','把未选中的图片加入本机待办',
    '把差旅报销截图加入本机待办并导出','把差旅或发票截图加入本机待办','把发给同事的图片加入本机待办',
    '把删除截图加入本机待办','把分享截图加入本机待办','把自动确认截图加入本机待办',
    '把这些图片和其他图片加入本机待办','把选中图片加入本机待办','把查找发票截图加入本机待办',
    '把截图加入本机待办','把../截图加入本机待办','把 /tmp/发票截图加入本机待办',
    '把此图片加入本机待办','把找差旅截图加入本机待办','把搜差旅截图加入本机待办',
    '把前两张截图加入本机待办','把继续上次任务的截图加入本机待办','把差旅\u200b截图加入本机待办'
]){
    const result=ask(text,{},route,plan)
    if(result)blocked(result)
}

// Only discovered identities may be carried into the next review. Selection
// and current-list requests must not consult the image parser at all.
const inbox={id:'org.example.Inbox',name:'本机待办',binding:'1'.repeat(64)}
const markdown={id:'org.tandem.Markdown',name:'Markdown 清单',binding:'2'.repeat(64)}
const travel={id:'net.example.Travel',name:'出行备忘',binding:'3'.repeat(64)}
const apps=Object.freeze([inbox,markdown,travel].map(a=>Object.freeze(a)))
const currentApps={...current,apps}
const note={...none,noteSelection:true,images:false,index:false,indexOnline:false}
for(const text of ["把手记选中的文字整理成清单","请把手记里选中的文本转成核对清单。",
                  "把手记中所选的文字保存为清单"]){
    const [c]=ask(text,note).choices
    assert.deepEqual(c.intent,{kind:"note-list",inbox:false})
    assert.match(c.steps.join(""),/授权读取手记选区.*生成清单/)
    blocked(ask(text,currentApps))
}
assert.deepEqual(one(ask("把手记选中的文字加入本机待办",note)).intent,{kind:"note-list",inbox:true})
assert.deepEqual(target("把手记选中的文字交给 Markdown 清单",markdown,note).intent,
                 {kind:"note-list",inbox:true,checklistTarget:markdown})
assert.deepEqual(target("把手记选中的文字交给出行备忘",travel,note).intent,
                 {kind:"note-list",inbox:true,checklistTarget:travel})
for(const text of ["把手记选中的文字整理成清单并发送","不要把手记选中的文字整理成清单",
                  "把手记正文交给清单应用","把手记选中的文字交给不存在的应用",
                  "把手记选中的文字加入本机待办再打开文件"])
    blocked(ask(text,{...note,apps}))
blocked(ask("把手记选中的文字交给清单应用",{apps}))
blocked(ask("把手记选中的文字交给清单应用",{...note,apps,inbox:false}))
function target(text,app,changes={},router=noSearch,planner=noSearch) {
    assert.equal(needsApps(text),true,text)
    const result=ask(text,{apps,...changes},router,planner)
    assert.equal(result.choices.length,1,text+' '+result.question)
    const c=result.choices[0]
    assert.equal(c.id,'app-'+app.id)
    assert.equal(c.label,app.name)
    assert.ok(c.detail.includes(app.id))
    assert.match(c.steps.at(-1),/核对未完成项/)
    assert.deepEqual(c.intent.checklistTarget,app.id===inbox.id?undefined:app)
    return c
}
for(const text of ['把这些图片保存为 Markdown 清单','把所选照片保存为markdown清单',
                   '请帮我把选中的图片交给 MARKDOWN 清单。','把这些截图交给org.tandem.Markdown']){
    const c=target(text,markdown)
    assert.deepEqual(c.intent,{kind:'selection',output:'list',inbox:true,checklistTarget:markdown})
    assert.match(c.steps.join(''),/所选 2 张.*生成清单.*单独核对/)
    for(const state of [none,current,{hasSelection:false},{selected:0},{selected:151},
                        {index:false},{images:false},{inbox:false}])blocked(ask(text,{apps,...state}))
}
assert.deepEqual(target('把选中的图片交给 net.example.Travel',travel).intent,
                 {kind:'selection',output:'list',inbox:true,checklistTarget:travel})
for(const [text,app] of [['把当前清单保存为 Markdown 清单',markdown],['把未完成项交给出行备忘',travel],
                         ['把当前清单的未完成项交给 net.example.Travel',travel]]){
    const c=target(text,app,currentApps)
    assert.deepEqual(c.intent,{kind:'inbox-current',checklistTarget:app})
    assert.doesNotMatch(c.steps.join(''),/检索|图片|生成清单/)
    blocked(ask(text,{apps}))
}
assert.deepEqual(target('把这些图片保存为 Markdown 清单',markdown,manual).intent,
                 {kind:'selection',output:'list',inbox:true,checklistTarget:markdown})
const namedSearch='把差旅报销截图保存为 Markdown 清单'
blocked(ask(namedSearch,{...manual,apps},route,plan))
const listPrompt='查找差旅报销截图，整理成核对清单'
for(const [text,app] of [[namedSearch,markdown],['把差旅报销截图交给出行备忘',travel]]){
    const calls=[]
    const c=target(text,app,none,(s,p)=>{calls.push(s);return route(s,p)},plan)
    assert.deepEqual(c.intent,{kind:'search',prompt:listPrompt,inbox:true,checklistTarget:app})
    assert.deepEqual({...plan(c.intent.prompt)},{query:'差旅报销图片',title:'差旅报销 · 核对清单',
                                                output:'list',searchOnly:false})
    assert.match(c.steps.join(''),/授权检索.*生成清单.*单独核对/)
    assert.doesNotMatch(calls.join(''),/交给|Markdown|出行备忘|保存为|net\.example/)
    for(const state of [{index:false},{images:false},{inbox:false}])
        blocked(ask(text,{apps,...state},route,plan))
    for(const changed of [{error:'no'},{inbox:true},{query:'全部图片'},{output:'both'},{searchOnly:true}])
        blocked(ask(text,{apps},route,s=>s===listPrompt?{...plan(s),...changed}:plan(s)))
}

for(const [source,kind,state] of [['当前清单','inbox-current',currentApps],
                                  ['选中的图片','selection',{apps}],['这些图片','selection',{apps}],
                                  ['差旅报销截图','search',{...none,apps}]]){
    const text='把'+source+'交给清单应用'
    assert.equal(needsApps(text),true)
    const isSearch=kind==='search'
    const {choices}=ask(text,state,isSearch?route:noSearch,isSearch?plan:noSearch)
    assert.deepEqual(choices.map(c=>c.id),apps.map(a=>'app-'+a.id))
    choices.forEach(({label,detail,intent},i)=>{
        assert.equal(label,apps[i].name)
        assert.ok(detail.includes(apps[i].id))
        assert.equal(intent.kind,kind)
        assert.deepEqual(intent.checklistTarget,i===0?undefined:apps[i])
        if(isSearch)assert.equal(intent.prompt,i===0?listPrompt+'，再把未完成项加入本机待办':listPrompt)
    })
    blocked(ask(text,{...state,apps:[]}))
}
const duplicate={...travel,id:'org.example.Other',binding:'4'.repeat(64)}
const twins={...current,apps:[travel,duplicate]}
blocked(ask('把未完成项交给出行备忘',twins))
target('把未完成项交给 net.example.Travel',travel,twins)
for(const bad of [undefined,null,[],[travel],[{...markdown,binding:''}],[markdown,markdown],
                  [markdown,{...travel,name:'markdown清单'}],
                  [...apps,...apps,...apps],[{...travel,name:'Markdown 清单'}]])
    blocked(ask(namedSearch,{apps:bad}))
const temporary={...travel,extra:'not part of the intent'}
const observed=propose('把这些图片交给出行备忘',{...caps,apps:[temporary]},noSearch,noSearch)
temporary.binding='new'
assert.deepEqual({...observed.choices[0].intent.checklistTarget},travel)

// A request for a capability is a filter over this discovery, never a
// destination name, a stored capability, or permission to read the copy.
const capable=Object.freeze({...travel,read_copy:true})
const mixed=Object.freeze([inbox,markdown,capable])
const filter='能核对副本的清单应用'
const compare='把当前清单交给'+filter
const ordinary=ask('把当前清单交给清单应用',{...current,apps:mixed}).choices
assert.deepEqual(ordinary.map(c=>c.intent),ask('把当前清单交给清单应用',currentApps).choices.map(c=>c.intent))
for(const choice of ordinary.slice(0,2))assert.match(choice.detail,/仅可核对副本状态/)
assert.match(ordinary[2].detail,/可核对副本内容/)
for(const text of [compare,'把未完成项交给可核对副本的清单应用',
                   '请帮我把当前清单的未完成项交给支持核对副本内容的清单应用。',
                   '把当前清单交给可以对照副本的清单应用','把当前清单交给出行备忘']){
    const choice=target(text,travel,{...current,apps:mixed})
    assert.deepEqual(choice,ordinary[2])
    assert.deepEqual(choice.intent,{kind:'inbox-current',checklistTarget:travel})
}
const selected='把选中的图片交给'+filter
assert.deepEqual(target(selected,travel,{...manual,apps:mixed}).intent,
                 {kind:'selection',output:'list',inbox:true,checklistTarget:travel})
const filteredSearch='把差旅报销截图交给'+filter
assert.deepEqual(target(filteredSearch,travel,{...none,apps:mixed},route,plan).intent,
                 {kind:'search',prompt:listPrompt,inbox:true,checklistTarget:travel})
blocked(ask(filteredSearch,{apps})) // No matching capability, so no search planning.
blocked(ask(filteredSearch,{...manual,apps:mixed},route,plan))
blocked(ask(selected,{...current,apps:mixed}))
blocked(ask(compare,{apps:mixed}))
blocked(ask(compare,{...current,apps:mixed,inbox:false}))

const multiple=ask(compare,{...current,apps:[...mixed,{...duplicate,read_copy:true}]})
assert.deepEqual(multiple.choices.map(c=>c.intent.checklistTarget),[travel,duplicate])
assert.deepEqual(multiple.choices.map(c=>c.id),[travel,duplicate].map(a=>'app-'+a.id))
for(const list of [[],apps,[{...travel,name:filter}],[capable,travel],
                   [{...markdown,read_copy:true},{...inbox,read_copy:true}],
                   ...[1,'true',null,false].map(read_copy=>[{...travel,read_copy}])]){
    const result=ask(compare,{...current,apps:list})
    blocked(result)
    assert.match(result.question,/未找到能核对副本内容/)
}
for(const text of ['不要'+compare,compare+'并自动创建',compare+'或本机待办',
                   '把这些图片交给不能核对副本的清单应用','把所有图片交给'+filter])
    blocked(ask(text,{...current,apps:mixed},route,plan))

for(const text of ['把这些图片交给未知应用','把差旅报销截图交给 出行','把选中的图片交给 net.example.travel',
                   '把当前清单交给','不要把这些图片交给出行备忘','把这些图片交给出行备忘和本机待办',
                   '把差旅报销截图交给出行备忘，再分享给同事','把这些图片保存为 Markdown 清单并删除原图',
                   '把未完成项交给 /tmp/出行备忘','把这些图片交给 net.example.Travel？',
                   '把这些图片交给\u200b出行备忘','把当前清单交\n给出行备忘','把这些图片保存为未知清单']){
    assert.equal(needsApps(text),true,text)
    blocked(ask(text,{apps,currentList:true}))
}
for(const source of ['所有图片','当前目录的图片','这些发票截图','选中的三张图片','未选中的图片','上面的图片',
                     '刚刚的截图','这些图片和其他图片','分享截图','删除截图','发票或报销截图',
                     '自动确认截图','/tmp/发票截图','../截图','当前清单和已完成项','全部项目']){
    blocked(ask('把'+source+'交给清单应用',{apps,currentList:true},route,plan))
}
for(const text of [null,'','继续上次任务','查看窗口','把选中的图片保存为清单','把选中的图片保存为一篇手记',
                   '把选中的图片保存为手记并整理为清单',
                   '把差旅报销截图保存为手记和核对清单，再把未完成项加入本机待办',
                   '给选中的文件加上前缀「交给」','查找 Markdown 截图','把当前清单的未完成项加入本机待办']){
    assert.equal(needsApps(text),false,text)
    assert.equal(ask(text,{apps}),null,text)
}
assert.equal(needsApps(search),false)
assert.deepEqual(one(ask(search,{apps},route,plan)),one(ask(search,{},route,plan)))
console.log('PASS offline goals, scoped choices, live copy capability, app identity, checked search and legacy routing')
