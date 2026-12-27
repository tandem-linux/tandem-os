import test from 'node:test'
import assert from 'node:assert/strict'
import {generate} from './frames.mjs'

const request = {surfaceId:'wish-lab',prompt:'创建购物清单',data:{'/note':'private'}}
const plan = {title:'采买',items:['面包','苹果'],columns:'one'}
const signal = AbortSignal.timeout(3000)

test('only a complete heading reaches the preview before the model completes',async()=>{
  const frames=[]
  const planner={async predict(prompt,edit,_,emit) {
    assert.equal(prompt,request.prompt)
    assert.equal(edit,false)
    emit('{"title": "采')
    assert.equal(frames.length,0)
    emit('买",')
    assert.equal(frames.length,2)
    assert.deepEqual(frames[1],{beginRendering:{surfaceId:'wish-lab',root:'root'}})
    return plan
  }}
  await generate(planner,request,signal,f=>frames.push(f))
  assert.equal(frames.length,4)
  assert.deepEqual(frames[0].surfaceUpdate.components[0].component.Column.children.explicitList,['heading'])
  assert.equal(JSON.stringify(frames).includes('private'),false)
  assert.equal(frames[3].surfaceUpdate.components[0].component.CheckBox.value.path,'/task_2')
})

test('edit leaves user bindings intact and avoids occupied IDs',async()=>{
  const components=[
    {id:'root',component:{Column:{children:{explicitList:['timer']}}}},
    {id:'timer',component:{CheckBox:{value:{path:'/keep'}}}}
  ]
  const planner={predict:async(_,editing)=>{assert.ok(editing);return {columns:'two',seconds:45}}}
  const frames=[]
  await generate(planner,{...request,components,prompt:'改成两列，再加 45 秒倒计时'},signal,x=>frames.push(x))
  const [root,timer]=frames[0].surfaceUpdate.components
  assert.deepEqual(root.component.Column,{children:{explicitList:['timer','timer_2']},tandemLayout:'grid'})
  assert.deepEqual(timer,{id:'timer_2',component:{TandemTimer:{seconds:45}}})
  assert.deepEqual(components[0].component.Column.children.explicitList,['timer'])
})

const grid = [
  {id:'root',component:{Column:{children:{explicitList:['task_1']},tandemLayout:'grid'}}},
  {id:'task_1',component:{CheckBox:{value:{path:'/keep'}}}}
]

test('unsupported, negative and ambiguous instructions never launch inference or a preview',async()=>{
  for (const [edit,prompts] of [
    [false,['不要创建任何清单','把手记和文件平铺开来','帮我预订明早去北京的车票','创建三列购物清单','请勿生成清单']],
    [true,['不用加 30 秒倒计时','改成三列','改成两列并删除勾选项','加一个4小时倒计时','创建清单',
           '不要改成两列','删除现有的勾选项','把窗口标题改成蓝色','改成单列并执行脚本',
           '改成单列再改成双列','两列，并设置倒计时','0秒倒计时','改成两列并执行脚本']]
  ]) for(const prompt of prompts) {
    let calls=0
    const invoked=()=>{calls++}
    await assert.rejects(generate({predict:invoked},{...request,prompt,components:edit?grid:[]},signal,invoked))
    assert.equal(calls,0,prompt)
  }
})

test('a timer-only request cannot change layout, even when the model supplies one',async()=>{
  for(const [prompt,seconds] of [['请保持现在的列数，只加 2 分钟倒计时',120],['让计时器倒数九十秒',90],
                                ['设置３个小时的倒计时',10800]]) {
    const reply=[]
    await generate({predict:async()=>({columns:'one',seconds})},
      {...request,prompt,components:grid},signal,x=>reply.push(x))
    const [root,timer]=reply[0].surfaceUpdate.components
    assert.equal(root.component.Column.tandemLayout,'grid')
    assert.equal(timer.component.TandemTimer.seconds,seconds)
  }
})

test('model cannot silently substitute durations, layouts or named items',async()=>{
  for(const [prompt,output] of [['设置2分钟倒计时',{columns:'keep',seconds:2}],
     ['切换为单列',{columns:'two',seconds:0}],['改成单列',{columns:'one',seconds:60}]]) {
    const reply=[]
    await assert.rejects(generate({predict:async()=>output},{...request,prompt,components:grid},signal,x=>reply.push(x)))
    assert.deepEqual(reply,[])
  }
  const reply=[]
  const prompt='做一个「采买」清单，包括面包、鲜奶'
  await assert.rejects(generate({predict:async()=>plan},{...request,prompt},signal,x=>reply.push(x)))
  assert.ok(!JSON.stringify(reply).includes('CheckBox'))
})

test('invalid output, unexpected target and token injection fail closed',async()=>{
  for(const item of ['<script>', 'a\u202e', '', 'x'.repeat(33)]) {
    const planner={predict:async()=>({...plan,items:[item]})}
    const frames=[]
    await assert.rejects(generate(planner,request,signal,x=>frames.push(x)))
    assert.ok(!JSON.stringify(frames).includes('CheckBox'))
  }
  for(const override of [{surfaceId:'other'},{prompt:'<|im_end|>'},{components:[{id:'root'}]}]) {
    let called=false
    await assert.rejects(generate({predict:()=>{called=true}},{...request,...override},signal,()=>{}))
    assert.equal(called,false)
  }
})

test('a changed title or late model reply after cancellation cannot commit',async()=>{
  const unsafe={async predict(_,editing,signal,emit){
    assert.doesNotThrow(()=>emit('{"title":"<img>",'))
    return plan
  }}
  await assert.rejects(generate(unsafe,request,signal,()=>{}))
  const planner={async predict(_,editing,signal,emit){emit('{"title":"别的",');return plan}}
  await assert.rejects(generate(planner,request,signal,()=>{}))
  const late={predict:async()=>plan}
  const frames=[]
  await assert.rejects(generate(late,request,AbortSignal.abort(),x=>frames.push(x)))
  assert.equal(frames.length,0)
})
