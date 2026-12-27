// Exercise the exact QML JavaScript sources without an index, a model or a VM.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import vm from 'node:vm'

function load(name) {
    const scope=vm.createContext({})
    vm.runInContext(fs.readFileSync(new URL('../qml/'+name+'.js',import.meta.url),'utf8'),scope,{filename:name+'.js'})
    return scope
}
const {propose}=load('TaskGoal')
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
blocked(ask(search,{},()=>({kind:'selection',output:'list'}),plan))
blocked(ask(search,{},route,()=>({error:'unavailable'})))
blocked(ask(search,{},route,t=>({...plan(t),inbox:false})))
blocked(ask(search,{},route,t=>t.endsWith('本机待办')?{...plan(t),query:'其他图片'}:plan(t)))

// Existing commands are still owned by the previous router, even if they
// mention the same checklist, selected pictures or destination application.
for(const text of [
    null,'','继续上次任务','把当前清单的未完成项加入本机待办','找出差旅报销截图',
    '把选中的照片做成相册','查看窗口','把选中的文件移到文稿','给选中的文件加上前缀「差旅-」',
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
console.log('PASS offline goals, scoped choices, checklist prerequisites, checked search and legacy routing')
