// One sandbox, one request. The planner only receives the prompt and edit flag.
import {loadPlanner} from './planner.mjs'
import {generate} from './frames.mjs'

const send = frame => process.stdout.write(JSON.stringify(frame)+'\n')
let body = Buffer.alloc(0)
for await (const chunk of process.stdin) {
  if (body.length+chunk.length > 262144) throw Error('request too large')
  body = Buffer.concat([body,chunk])
}
const request = JSON.parse(body.toString('utf8'))
const planner = await loadPlanner('/model.gguf')
try {
  await generate(planner, request, AbortSignal.timeout(40000), send)
} finally {
  await planner.close()
}
// Qt also requires a normal exit before committing the staged components.
send({done:true})
