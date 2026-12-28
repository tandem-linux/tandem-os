// Keep model output separate from A2UI. The grammar contains no surface IDs,
// bindings, code, action names or paths. The trusted adapter owns all of them.
import {getLlama, LlamaChatSession, QwenChatWrapper, LlamaLogLevel} from 'node-llama-cpp'
import {openInference} from './compute.mjs'

const label = {type:'string', minLength:1, maxLength:32}
const create = {type:'object', properties:{
  title:label,
  items:{type:'array', items:label, minItems:1, maxItems:12},
  columns:{enum:['one','two']}
}, additionalProperties:false}
const edit = {type:'object', properties:{
  columns:{enum:['one','two','keep']},
  seconds:{type:'integer', minimum:0, maximum:10800}
}, additionalProperties:false}
const createGuide = '你是中文清单助手。只输出 JSON。title 是书名号或引号内的名称，不含引号。items 逐一照抄用户列举的各个事项，每项一个字符串，不要合并或增加，不要解释。columns 为 one，除非要求双列才用 two。'
const editGuide = '将用户的界面修改要求转换为 JSON。columns 表示列数，一列用 one，两列或双栏用 two，没要求用 keep。seconds 为要求的倒计时总秒数，没要求用 0。只输出 JSON。'

export async function loadPlanner(modelPath, backend='cpu') {
  const {llama,context,info,close} = await openInference(getLlama, LlamaLogLevel.error, modelPath, 2048, backend)
  let grammars
  try {
    grammars = await Promise.all([create,edit].map(schema => llama.createGrammarForJsonSchema(schema)))
  } catch (error) {
    await close()
    throw error
  }
  return {
    info,
    async predict(prompt, editing, signal, onTextChunk) {
      const grammar = grammars[Number(editing)]
      const session = new LlamaChatSession({
        contextSequence:context.getSequence(),
        chatWrapper:new QwenChatWrapper({variation:'3',thoughts:'discourage'}),
        systemPrompt: editing ? editGuide : createGuide
      })
      try {
        const answer = await session.prompt(prompt+' /no_think',
          {grammar,maxTokens:240,temperature:0,seed:13,signal,onTextChunk})
        signal.throwIfAborted()
        return grammar.parse(answer)
      } finally {
        session.dispose({disposeSequence:true})
      }
    },
    close
  }
}
