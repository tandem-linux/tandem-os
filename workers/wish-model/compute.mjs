// Backend choice belongs to the local launcher, never to model input.
// A failed CUDA start can fall back only before the first prompt is read.
export async function openInference(getLlama, logLevel, modelPath, contextSize, backend='cpu') {
  if (!['cpu', 'prefer-cuda', 'cuda'].includes(backend)) throw Error('Unknown inference backend')
  async function start(gpu) {
    let llama, model, context
    async function close() {
      try { await context?.dispose() }
      finally {
        try { await model?.dispose() }
        finally { await llama?.dispose() }
      }
    }
    try {
      llama = await getLlama({gpu, build:'never', skipDownload:true, logLevel, progressLogs:false})
      if (llama.gpu !== gpu) throw Error('Inference backend unavailable')
      const gpuLayers = gpu ? {min:1, fitContext:{contextSize}} : 0
      model = await llama.loadModel({modelPath, gpuLayers})
      const count = model.gpuLayers
      if (!Number.isInteger(count) || (gpu ? count <= 0 : count !== 0))
        throw Error('Unexpected model offload')
      context = await model.createContext({contextSize, threads:3})
      const info = Object.freeze({backend:gpu || 'cpu', gpuLayers:count, fallback:!gpu && backend==='prefer-cuda'})
      return {llama, context, info, close}
    } catch (error) {
      await close()
      throw error
    }
  }
  if (backend === 'cpu') return start(false)
  if (backend === 'cuda') return start('cuda')
  try { return await start('cuda') }
  catch { return start(false) }
}
