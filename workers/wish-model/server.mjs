// Optional localhost-only adapter for the tandem Go gateway. No model download,
// write permissions, tool endpoints or non-loopback listeners.
import {createServer} from 'node:http'
import {createHash} from 'node:crypto'
import {createReadStream} from 'node:fs'
import {resolve} from 'node:path'
import {loadPlanner} from './planner.mjs'
import {generate} from './frames.mjs'

const key=process.env.TANDEM_MODEL_API_KEY
delete process.env.TANDEM_MODEL_API_KEY
if (!/^[a-zA-Z0-9_-]{32,128}$/.test(key??'')) throw Error('Set a random private TANDEM_MODEL_API_KEY')
const path=resolve(process.argv[2] ?? './Qwen3-0.6B-Q4_K_M.gguf')
const sha=createHash('sha256')
for await (const buf of createReadStream(path)) sha.update(buf)
if(sha.digest('hex')!=='ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a')
  throw Error('Unexpected Qwen3 GGUF digest')
// CUDA may compile kernels the first time the process decodes a token.
// Do this before announcing readiness, without consuming a user request.
async function ready(backend) {
  const planner=await loadPlanner(path,backend)
  if(planner.info.backend!=='cuda') return planner
  try {
    await planner.predict('做一个「预热」清单，包括铅笔、橡皮',false,AbortSignal.timeout(180000))
    return planner
  } catch(error) {
    await planner.close()
    if(backend!=='prefer-cuda') throw error
    const cpu=await loadPlanner(path,'cpu')
    return {...cpu,info:{...cpu.info,fallback:true}}
  }
}
const planner=await ready(process.env.TANDEM_MODEL_BACKEND)
let busy=false
const server=createServer({maxHeaderSize:8192,headersTimeout:5000,requestTimeout:12000},async (req,res)=>{
  res.setHeader('Cache-Control','no-store')
  function end(status) { res.writeHead(status,{'Connection':'close'}); res.end() }
  if(req.method!=='POST'||req.url!=='/v1/chat/completions'||req.headers.origin!==undefined||
     req.headers.authorization!=='Bearer '+key||req.headers['content-type']!=='application/json') return end(403)
  if(busy) return end(503)
  const size=Number(req.headers['content-length'])
  if(!Number.isInteger(size)||size<=0||size>600000) return end(413)
  busy=true
  const abort=new AbortController()
  res.on('close',()=>abort.abort())
  const timer=setTimeout(()=>{abort.abort(); res.destroy()},38000)
  try {
    const chunks=[]
    for await(const chunk of req) chunks.push(chunk)
    const body=JSON.parse(Buffer.concat(chunks))
    if(body.model!=='tandem-qwen3' || body.stream!==true || !Array.isArray(body.messages) ||
        body.messages.length!==2 || body.messages[0].role!=='system' || body.messages[1].role!=='user')
      return end(400)
    const request=JSON.parse(body.messages[1].content)
    res.setHeader('Content-Type','text/event-stream')
    await generate(planner,request,abort.signal,frame=>{
      const event={choices:[{delta:{content:JSON.stringify(frame)+'\n'}}]}
      res.write('data: '+JSON.stringify(event)+'\n\n')
    })
    res.end('data: [DONE]\n\n')
  } catch {
    if (!res.destroyed) {
      if(res.headersSent) res.end('data: {"error":"generation failed"}\n\n')
      else end(422)
    }
  } finally {
    clearTimeout(timer)
    busy=false
  }
})
server.maxConnections=6
server.setTimeout(42000)
const port=Number(process.env.TANDEM_WISH_MODEL_PORT??0)
server.listen(port,'127.0.0.1',()=>{
  console.log(JSON.stringify({url:'http://127.0.0.1:'+server.address().port+'/v1/chat/completions',model:'tandem-qwen3',inference:planner.info}))
})
for (const name of ['SIGTERM','SIGINT']) process.once(name,()=>{
  server.close(()=>planner.close())
  server.closeAllConnections()
})
