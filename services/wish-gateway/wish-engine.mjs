/* The browser and the local HTTP provider share the same bounded A2UI catalog. */
const numberFrom = (text, fallback, ceiling = 180) => {
  const value = text.match(/(\d{1,3})\s*(?:分钟|分|min)/i)
  return value ? Math.min(ceiling, Math.max(1, Number(value[1]))) : fallback
}
function timerLength(prompt) {
  const match = prompt.match(/(\d{1,5}|[零〇一二两三四五六七八九十百]+)\s*(?:秒(?:钟)?|seconds?\b|secs?\b)/i)
  if (!match) return { minutes: numberFrom(prompt, 25) }
  const digits = '零一二三四五六七八九'
  const value = term => {
    if (/^\d+$/.test(term)) return Number(term)
    let count=0, part=0
    for(const ch of term.replaceAll('两','二').replaceAll('〇','零')) {
      if(ch==='十'||ch==='百'){count+=(part||1)*(ch==='十'?10:100);part=0}
      else part=digits.indexOf(ch)
    }
    return count+part
  }
  return { seconds: Math.max(1,Math.min(10800,numberFrom(prompt,0)*60+value(match[1]))) }
}
const literal = value => ({ literalString: value })
const heading = value => ({ id: 'heading', component: { Text: { text: literal(value), usageHint: 'h2' } } })
const textPart = (id, label) => ({ id, component: { Text: { text: literal(label) } } })
const field = (id, label) => ({ id, component: { TextField: { label: literal(label), text: { path: '/' + id } } } })
const check = (id, label) => ({ id, component: { CheckBox: { label: literal(label), value: { path: '/' + id } } } })
const widget = (id, type, values = {}) => ({ id, component: { [type]: values } })
const column = (ids, layout = 'list') => ({ id: 'root', component: { Column: { children: { explicitList: ids }, tandemLayout: layout } } })

function listItems(text) {
  return text.split(/[，,、；;\n]/).map(x => x.replace(/^[\s「“"'：:]+|[\s」”"'。！!]+$/g, '')).filter(Boolean).slice(0, 12)
}

export function planWish(request) {
  const { prompt, surfaceId } = request
  const components = Array.isArray(request.components) ? request.components : []
  const original = components.find(item => item.id === 'root')?.component?.Column
  const ids = [...(original?.children?.explicitList || [])]
  let layout = original?.tandemLayout || 'list'
  const savedIds = new Set(components.map(x => x.id))
  const messages = []
  const update = (...parts) => messages.push({ surfaceUpdate: { surfaceId, components: parts } })
  const unique = base => {
    let id = base
    for (let n = 2; savedIds.has(id); n++) id = base + '_' + n
    savedIds.add(id)
    return id
  }
  const append = part => {
    const composer = ids.indexOf('addTask')
    if (composer !== -1) ids.splice(composer, 0, part.id)
    else ids.push(part.id)
    update(part, column([...ids], layout))
  }
  const start = title => {
    ids.push('heading')
    update(heading(title), column([...ids], layout))
    messages.push({ beginRendering: { surfaceId, root: 'root' } })
  }
  const task = label => { const id = unique('task'); append(check(id, label.slice(0, 90))) }
  const timer = () => append(widget(unique('timer'), 'TandemTimer', timerLength(prompt)))
  const counter = () => append(widget(unique('counter'), 'TandemCounter', { label: literal(/喝水|饮水/.test(prompt) ? '喝水次数' : '累计次数') }))
  const notes = () => append(field(unique('memo'), '我的记录'))

  if (original) {
    const renamed = prompt.match(/(?:改名(?:为|叫)?|重命名(?:为)?|(?:标题|名字|名称|窗口名).{0,5}?(?:改成|改为|换成|叫|设为)|(?:名字|标题)叫)\s*[「“"'：:]?(.+?)[」”"'。！!]?$/)
    const additions = prompt.match(/(?:加一项|加一条|新建任务|新增待办|新增任务|添加任务|添加待办|加入清单|增加任务|添加一条|再加一项|追加一项|加上任务|添加一项|再加一条)\s*[：:「“"']?(.+)/)
    if (renamed) {
      const titlePart=heading(renamed[1].trim().slice(0,48))
      if(ids.includes('heading')) update(titlePart)
      else {ids.unshift('heading');update(titlePart,column([...ids],layout))}
    } else {
      if (/两列|双列|双栏|两栏|并排|单列|单栏|一列/.test(prompt)) {
        layout = /单列|单栏|一列/.test(prompt) ? 'list' : 'grid'; update(column([...ids],layout))
      }
      if (/计时|番茄|倒计时/.test(prompt)) {
        const old=components.find(x=>x.component?.TandemTimer)
        if(old && /调|改|换|设置/.test(prompt))update(widget(old.id,'TandemTimer',timerLength(prompt)))
        else timer()
      }
      if (/计数|打卡/.test(prompt)) counter()
      if (additions) listItems(additions[1]).forEach(task)
      else if (/清单|待办列表/.test(prompt)) {
        const after=prompt.match(/(?:包括|包含|[：:])\s*(.+)/)
        ;(after?listItems(after[1]):['确认目标','整理待办']).forEach(task)
        if(!ids.includes('addTask')) append(widget('addTask','TandemAddTask'))
      }
      if (/便签|备注|文本框|笔记|记录栏/.test(prompt)) notes()
      if (!messages.length) throw Error('本地规则可以改标题、切换两列、添加清单、计时器或备注。')
    }
    return messages
  }
  const explicitTitle = prompt.match(/[「“"]([^」”"\n]{1,45})[」”"]/)
  const title = fallback => explicitTitle ? explicitTitle[1] : fallback
  const wantTasks = /待办|清单|任务|行李|备忘录|todo|checklist/i.test(prompt)
  const wantTimer = /计时|倒计时|番茄|专注|timer/i.test(prompt)
  const wantCounter = /计数|打卡|喝水|饮水|counter/i.test(prompt)
  const wantNotes = /便签|笔记|日志|日记|记事|灵感|记录本/.test(prompt)
  if (!wantTasks && !wantTimer && !wantCounter && !wantNotes)
    throw Error('本地生成支持清单、计时器、计数器和便签。可以先试试下方示例。')
  let fallbackTitle = wantTasks ? '我的待办' : wantTimer ? '专注计时' : wantCounter ? '习惯打卡' : '随手记'
  if (wantTasks && /行李|旅行|出行|出差/.test(prompt)) fallbackTitle = '出行清单'
  if (wantTasks && /设计|评审|交付/.test(prompt)) fallbackTitle = '设计评审清单'
  if (wantCounter && !wantTasks && /喝水|饮水/.test(prompt)) fallbackTitle = '喝水打卡'
  start(title(fallbackTitle))
  if (wantTasks) {
    const after = prompt.match(/(?:包括|包含|分别是|项目是|事项是|[：:])\s*(.+)/)
    const defaults = /出行|旅行|行李|出差/.test(prompt) ? ['核对证件和车票', '收好充电器', '检查行李'] :
      /设计|评审|交付/.test(prompt) ? ['核对交互流程', '检查明暗主题', '整理评审反馈'] : ['列出今天要做的事', '完成第一项任务']
    ;(after ? listItems(after[1]) : defaults).forEach(task)
    append(widget('addTask', 'TandemAddTask'))
  }
  if (wantTimer) timer()
  if (wantCounter) counter()
  if (wantNotes) notes()
  return messages
}
