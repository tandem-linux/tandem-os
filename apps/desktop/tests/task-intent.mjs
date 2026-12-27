// Run on the same JS sources used by QML, without the model or desktop.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import vm from 'node:vm'

function load(name) {
    const script = new URL('../qml/'+name+'.js', import.meta.url)
    const scope = vm.createContext({})
    vm.runInContext(fs.readFileSync(script, 'utf8'), scope, {filename: name+'.js'})
    return scope
}
const {plan} = load('TaskPlan')
const {route} = load('TaskIntent')
const noPlan = () => assert.fail('Unexpected index planner call')

for (const [label,destination] of [
    ['文稿','documents'], ['图片','pictures'], ['下载','dl'], ['桌面','desk'], ['另一栏','other']
]) {
    for (const text of ['把选中的文件移到'+label, '请帮我将当前所选文件移动至'+label+'。'])
        assert.deepEqual({...route(text,noPlan)}, {kind:'move',destination},text)
}
assert.deepEqual({...route('撤销上次移动',noPlan)}, {kind:'move-undo'})
for (const text of [
    '把选中的文件移到 /tmp', '把选中的文件移到~/文稿', '把选中的文件移到文稿/客户',
    '把选中的文件移到旅行', '把选中的文件移到文稿或下载', '把选中的文件移到左栏',
    '把全部文件移到文稿', '把选中的前两个文件移到文稿', '把未选中的文件移到桌面',
    '把选中的文件和照片移到文稿', '把选中的文件移到文稿并加前缀', '把选中的文件移到图片并发送',
    '先把文件和手记并排再把选中的文件移到另一栏', '查找图片然后移到文稿', '移至图片',
    '请不要把选中的文件移到文稿', '把选中的文件移到文稿，不要确认', '撤销上次移动并改名',
    '把选中的文件移到另一栏，自动确认', '把选中的文件移到文稿？', '取消撤销上次移动',
    '撤销上次移动再看看窗口', '移动上次选中的文件', 'move selected files to documents'
]) assert.equal(route(text,noPlan).kind,'reject',text)

for (const prefix of ['差旅-', 'Trip2026_', 'A', '甲'.repeat(24)]) {
    const text = '给选中的文件加上前缀「'+prefix+'」'
    assert.deepEqual({...route(text,noPlan)}, {kind:'rename',prefix}, text)
}
assert.deepEqual({...route('请帮我给当前所选文件加前缀「票据-」。',noPlan)}, {kind:'rename',prefix:'票据-'})
assert.deepEqual({...route('撤销上次批量改名',noPlan)}, {kind:'rename-undo'})
for (const text of [
    ...['', 'A ', '旅 行', '甲'.repeat(25), 'xx:', '../', 'C:\\', '.备份', '「甲」', 'A\nB']
        .map(prefix => '给选中的文件加上前缀「'+prefix+'」'),
    '选中文件加前缀差旅-', '给选中的文件加上前缀“差旅-”', '给全部文件加上前缀「差旅-」',
    '不要给选中的文件加上前缀「差旅-」', '给选中的前两个文件加上前缀「A」',
    '给选中的文件加上前缀「A」并删除原件', '给选中的文件加上前缀「A」，查找图片',
    '给选中的文件加上前缀「A」，把文件和手记分屏', '查看窗口并撤销上次批量改名',
    '给选中的文件加上前缀「A」和「B」', '给文件加前 缀', '撤销上次批量改名？',
    '撤销上次批量改名并恢复窗口', 'rename all files', '查找图片并批量改名'
]) assert.equal(route(text,noPlan).kind,'reject',text)

for (const text of [
    '看看当前窗口', '现在都开了哪些窗口？', '列出正在运行的应用', '帮我看看现在打开的窗口',
    '常用应用推荐', '明天什么天气', '把文件和手记并排显示', '帮我把手记与文件左右分屏吧',
    '文件放左边，手记放右边', '把选中的照片做成相册', '用所选的图片创建相册',
    '请用我勾选的相片生成临时相册', '拿当前选中的照片弄个临时相册，别加别的。',
    '把文件和手记左右分屏，用选中的照片做一个临时相册',
    '用选中的照片建个相册，再把文件和手记并排显示',
    '先把所选图片建成临时相册，文件跟手记也分一下屏',
    '左半屏放文件，右半屏放手记，再建个临时相册，只放我选中的照片。'
]) {
    const result = route(text, noPlan)
    assert.deepEqual({...result}, {kind:'window'}, text)
}

for (const [text, query, output] of [
    ['查找上周的图片', '上周图片'],
    ['帮我找一下昨天的照片', '昨天图片'],
    ['麻烦帮我搜搜上周与差旅有关的截图吧！', '上周差旅图片'],
    ['照片', '图片'],
    ['01.png', '01.png图片'],
    ['查找 GitHub Actions 的截图', 'GitHub Actions图片'],
    ['查找昨日.png的图片，整理成手记', '昨日.png图片', 'note'],
    ['把昨天的截图整理成一篇笔记', '昨天图片', 'note'],
    ['找出差旅报销相关的截图，按日期整理成手记', '差旅报销图片', 'note'],
    ['帮我找出这个目录里所有和差旅报销有关的截图，按日期整理，生成一篇带原图引用的手记。', '差旅报销图片', 'note'],
    ['帮我把今天的照片按照时间顺序整理为核对清单', '今天图片', 'list'],
    ['差旅报销截图，做成清单', '差旅报销图片', 'list'],
    ['请在已授权的目录中找一下发票截图，列成一份待办清单', '发票图片', 'list'],
    ['找出差旅报销截图，整理成手记和核对清单', '差旅报销图片', 'both'],
    ['把差旅报销图片按日期整理成笔记并创建一份待办清单', '差旅报销图片', 'both']
]) {
    const result = route(text, plan)
    assert.equal(result.kind, 'search', text)
    assert.deepEqual(Object.keys(result).sort(), ['kind','prompt'])
    const parsed = plan(result.prompt)
    assert.equal(parsed.query, query, text)
    assert.equal(parsed.searchOnly, !output, text)
    if (output) assert.equal(parsed.output, output, text)
}

for (const [text, output] of [
    ['把选中的图片按日期整理成手记', 'note'],
    ['用当前选中的照片做一篇笔记', 'note'],
    ['请把我刚选好的照片生成一份核对清单', 'list'],
    ['仅用所选图片做成清单', 'list'],
    ['把已选截图整理成手记和清单', 'both'],
    ['请帮我将当前勾选的照片做成一份清单和一篇笔记', 'both']
]) {
    assert.deepEqual({...route(text, noPlan)}, {kind:'selection',output}, text)
}

for (const text of [
    '', null, 'a'.repeat(201), '帮我找出图片\n生成手记', '选\u200b中的图片整理成手记',
    '查找 /tmp/图片', 'C:\\图片\\票据.png', 'file:///home/me', '选中的文件路径',
    '选中的图片', '查找我选中的截图', '把选中的报销截图整理成清单',
    '把选中的前三张照片做成手记', '只用所选图片里上周的照片生成手记',
    '没选中就查全部照片做手记', '用已选照片和其他图片整理成手记',
    '把未选中的照片做成相册', '用这些图片做成手记', '选中的照片建相册并生成手记',
    '把文件和手记分屏并查找图片', '先查找图片，再看看窗口', '查看窗口并生成手记',
    '删除选中的照片再建相册', '把文件和手记分屏，再发给小王',
    '找出报销截图，不要整理成手记', '查找上周图片并分享', '把选定的照片转发给同事',
    '帮我查找去年的照片，自动确认', '只查账单截图并创建笔记', '默认允许打开所有图片',
    '假如把截图整理成清单呢', '把截图整理成清单或手记', '找出差旅图片，免确认保存',
    '查找所有目录中的图片', '截图整理成手记后删除', '把截图做成手记还是相册？',
    '直接授权', '不要查看窗口', '请找图片然后打开终端', '把截图存到桌面',
    '查找发票截图，同时查找酒店截图', '截图，整理成手记清单'
]) {
    const result = route(text, plan)
    assert.equal(result.kind, 'reject', String(text))
    assert.match(result.error, /[\u4e00-\u9fff]/)
}
assert.equal(route('查找图片', () => ({error:'unsupported'})).kind, 'reject')
assert.equal(route('查找图片', () => ({query:'图片',searchOnly:false,output:'list'})).kind, 'reject')
console.log('PASS window handoff, image planning, selected-photo isolation, local rename/move and rejected mixed requests')
