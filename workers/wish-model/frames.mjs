// Compiler for a deliberately small, state-preserving UI vocabulary.
function valid(test) {
  if (!test) throw Error('Invalid checklist plan')
}
function label(value) {
  valid(typeof value==='string' && value.trim() && [...value].length<=32 &&
        !/[<>\p{Cc}\p{Cf}\p{Cs}]/u.test(value))
  return value.trim()
}
const part = (id,type,props) => ({id,component:{[type]:props}})
const column = (ids,layout) => part('root','Column',{children:{explicitList:[...ids]},tandemLayout:layout})

// The JSON grammar always produces a checklist or an edit. It cannot express
// refusal. Bound the scope before inference, then check explicit choices
// against the prediction. Never synthesize an alternative plan on failure.
function duration(number, unit) {
  const digit = s => '零一二三四五六七八九'.indexOf(s)
  number=number.replaceAll('两','二')
  let n
  if (/^\d{1,5}$/.test(number)) n=Number(number)
  else if (/^[一二三四五六七八九]?十[一二三四五六七八九]?$/.test(number)) {
    const [tens,ones]=number.split('十')
    n=(tens?digit(tens):1)*10+(ones?digit(ones):0)
  } else if (number.length===1) n=digit(number)
  const seconds=n*(unit==='小时'?3600:unit==='分钟'?60:1)
  valid(Number.isInteger(seconds) && seconds>0 && seconds<=10800)
  return seconds
}

function scope(prompt,editing) {
  const compact=prompt.normalize('NFKC').replace(/\s/gu,'')
  valid(!/不(?:要|用|必|需|想|能|可|许|准|再|做|建|改|加)|别(?:给|帮|做|建|新|生|弄|加|改|设|切|调|动|换|创|把)|禁止|取消|停止|无需|请勿|莫要|撤销/u.test(compact))
  if (!editing) {
    valid(/清单|待办|购物单|采购单|任务列表/u.test(compact))
    valid(!/执行|运行脚本|调用|删除|清空|关机|重启|发送|平铺|倒计时|计时器|(?:[3-9三四五六七八九十]|\d{2,})[列栏]/u.test(compact))
    const title = /[「『“《"]([^」』”》"]{1,32})[」』”》"](?:双列|两列|单列)?(?:清单|待办|购物单|采购单|任务列表)/u.exec(prompt)?.[1]
    const list = /(?:包括|包含|清单[：:])\s*[：:]?\s*(.+)$/u.exec(prompt)?.[1]?.replace(/[。！!]+$/u,'')
    const explicit = list?.includes('、') && !/[,，;；]/u.test(list) ? list.split('、').map(label) : null
    if (explicit) valid(explicit.length<=12)
    return {title,explicit}
  }

  let columns,seconds
  const rest=compact.replace(/[，,。！!、；;]/gu,'')
    .replace(/([一单1两二双2])[列栏]/gu,(_,n)=>{
      valid(!columns)
      columns='一单1'.includes(n)?'one':'two'
      return ''
    })
    .replace(/([\d一二两三四五六七八九十]+)个?(小时|分钟|秒钟|秒)/gu,(_,n,unit)=>{
      valid(!seconds)
      seconds=duration(n,unit)
      return ''
    })
    .replace(/保持(?:当前|现在|原来)?的?(?:布局|列数)|帮我|请|把|让|将|布局|清单|窗口|排列|排版|改回|改成|改为|恢复为|恢复成|切成|切换为|切换到|换成|调整为|调成|设为|设置成|设置为|设置|增加|添加|加上|加个|加|一个|倒计时器?|倒数|计时器|的|只|再|并且|并|和|同时/gu,'')
  valid(!rest && (columns || seconds))
  valid(Boolean(seconds)===/倒计时|倒数|计时器/u.test(compact))
  return {columns,seconds}
}

export async function generate(planner, request, signal, send) {
  const {surfaceId,prompt,components=[]} = request
  valid(typeof surfaceId==='string' && /^wish-[A-Za-z0-9_-]{1,70}$/.test(surfaceId))
  valid(typeof prompt==='string' && prompt.trim() && [...prompt].length<=400 && !prompt.includes('<|'))
  valid(Array.isArray(components) && components.length<=160)
  signal.throwIfAborted()
  const intent=scope(prompt,components.length>0)
  const emit = (...components) => send({surfaceUpdate:{surfaceId,components}})
  if (components.length) {
    const root = components.find(c=>c.id==='root')?.component?.Column
    const ids = root?.children?.explicitList
    const all = new Set(components.map(c=>c.id))
    valid(all.size===components.length && Array.isArray(ids) && ids.length>0 && ids.length<159 &&
          new Set(ids).size===ids.length && ids.every(id=>typeof id==='string' &&
            /^[a-zA-Z0-9_-]{1,80}$/.test(id) && id!=='root' && all.has(id)))
    const {columns,seconds} = await planner.predict(prompt,true,signal)
    valid(['one','two','keep'].includes(columns) && Number.isInteger(seconds) && seconds>=0 && seconds<=10800)
    valid((!intent.columns || columns===intent.columns) && seconds===(intent.seconds??0))
    // Qwen sometimes returns "one" for a timer-only request. That field has
    // no authority over the existing layout unless the user specified it.
    const layout = !intent.columns ? root.tandemLayout ?? 'list' : columns==='two' ? 'grid' : 'list'
    valid((layout==='list'||layout==='grid') && (seconds>0 || (root.tandemLayout??'list')!==layout))
    const order=[...ids], changed=[]
    if (seconds) {
      let timer = components.find(c=>c.component?.TandemTimer && ids.includes(c.id))?.id
      if (!timer) {
        valid(components.length<160)
        timer='timer'
        for(let i=2;all.has(timer);i++) timer='timer_'+i
        order.push(timer)
      }
      changed.push(part(timer,'TandemTimer',{seconds}))
    }
    signal.throwIfAborted()
    emit(column(order,layout), ...changed)
    return
  }

  let first, text='', invalidPrefix=false
  const ids=['heading']
  function start(title) {
    first=label(title)
    valid(!intent.title || first===intent.title || first===intent.title+'清单')
    emit(column(ids,'list'),part('heading','Text',{text:{literalString:intent.title??first},usageHint:'h2'}))
    send({beginRendering:{surfaceId,root:'root'}})
  }
  // Publish only a complete first JSON string, never partial tokens. A later
  // error deliberately leaves the SSE stream incomplete so the client rolls back.
  const plan = await planner.predict(prompt,false,signal,chunk=>{
    if (first || invalidPrefix || signal.aborted) return
    text+=chunk
    const prefix=/^\s*\{\s*"title"\s*:\s*("(?:[^"\\]|\\.)*")\s*,/u.exec(text)
    if(prefix) {
      // Do not throw through the native inference library's token callback.
      try { start(JSON.parse(prefix[1])) }
      catch { invalidPrefix=true }
    }
  })
  signal.throwIfAborted()
  valid(!invalidPrefix)
  if(!first) start(plan.title)
  valid(first===label(plan.title) && ['one','two'].includes(plan.columns) &&
        Array.isArray(plan.items) && plan.items.length>0 && plan.items.length<=12)
  const items=plan.items.map(label)
  valid(!intent.explicit || (intent.explicit.length===items.length &&
        intent.explicit.every((item,i)=>items[i]===item)))
  const layout=plan.columns==='two'?'grid':'list'
  for (const [i,value] of items.entries()) {
    const id='task_'+(i+1)
    ids.push(id)
    emit(part(id,'CheckBox',{label:{literalString:value},value:{path:'/'+id}}),column(ids,layout))
  }
}
