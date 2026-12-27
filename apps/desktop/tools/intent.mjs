// One-shot classifier. No tools, user files, network or window state.
import {getLlama, LlamaChatSession, QwenChatWrapper, LlamaLogLevel} from 'node-llama-cpp'

const prompt = JSON.parse(await new Response(process.stdin).text())
if (typeof prompt !== 'string' || !prompt.trim() || [...prompt].length > 160) process.exit(2)
// Normalize synonyms only. Preserve app names, sides, selection scope and
// every clause. The host checks the unmodified request against the answer.
const wording = prompt.replace(/平铺(?:开来|一下|显示|展示)?|并排放好|左右排列|(?:排成|分成)左右两栏|一左一右排好/gu,'并排显示')
  .replace(/分一下屏/gu,'分屏')
  .replace(/(文件|手记)靠([左右])/gu,'$1在$2')
  .replace(/(?:刚选中|刚选|选好|勾选)的(?=照片|图片|相片)/gu,'选中的')
// A second compound example helps mixed requests, but biases simple
// album requests towards the compound label. Include it only when the
// text mentions both windows and an album. All five choices remain open.
const extraExample = ['文件', '手记', '相册'].every(word => wording.includes(word))
  ? '分屏显示文件与手记，再将所选相片建成相册 → 组合\n' : ''
const intents = {
  '拒绝':'reject', '查看窗口':'status', '左右分屏':'split', '临时相册':'album', '组合':'split-album'
}
const llama = await getLlama({gpu:false,build:'never',logLevel:LlamaLogLevel.error,progressLogs:false})
const model = await llama.loadModel({modelPath:'/model.gguf',gpuLayers:0})
const context = await model.createContext({contextSize:1024,threads:3})
try {
  const grammar = await llama.createGrammarForJsonSchema({
    type:'object',properties:{task:{enum:Object.keys(intents)}},additionalProperties:false
  })
  const session = new LlamaChatSession({
    contextSequence:context.getSequence(),
    chatWrapper:new QwenChatWrapper({variation:'3',thoughts:'discourage'}),
    systemPrompt:'根据用户的话选择唯一任务。只输出 JSON。示例：\n把文件和手记并排显示 → 左右分屏\n文件在左手记在右 → 左右分屏\n把选中的照片做成相册 → 临时相册\n用选中的图片生成相册并把文件和手记分屏 → 组合\n' + extraExample + '查看当前打开的应用 → 查看窗口\n含糊、否定、无关请求 → 拒绝\n文件与手记并排、左右排列、平铺都是左右分屏。如同时要求组合，只能选组合。单独要求创建相册时选临时相册。'
  })
  try {
    const output=await session.prompt(wording+' /no_think',{grammar,maxTokens:32,temperature:0,seed:13})
    const task=intents[grammar.parse(output).task]
    if(!task) throw Error('no intent')
    process.stdout.write(task+'\n')
  } finally {session.dispose({disposeSequence:true})}
} finally {
  await context.dispose()
  await model.dispose()
  await llama.dispose()
}
