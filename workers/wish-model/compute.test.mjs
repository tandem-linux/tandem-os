import assert from 'node:assert/strict'
import test from 'node:test'
import {openInference} from './compute.mjs'

function probe(failure='') {
  const steps = []
  const getLlama = async options => {
    const gpu = options.gpu
    steps.push(gpu || 'cpu')
    assert.equal(options.build, 'never')
    assert.equal(options.skipDownload, true)
    if (gpu && failure==='driver') throw Error('no driver')
    return {
      gpu:failure==='unavailable' ? false : gpu,
      async loadModel({gpuLayers, modelPath}) {
        assert.equal(modelPath, 'fixed.gguf')
        assert.deepEqual(gpuLayers, gpu ? {min:1, fitContext:{contextSize:2048}} : 0)
        steps.push('load')
        if (gpu && failure==='weights') throw Error('insufficient memory')
        return {
          gpuLayers:gpu && failure!=='empty' ? 18 : 0,
          async createContext(settings) {
            assert.deepEqual(settings, {contextSize:2048, threads:3})
            steps.push('create')
            if (gpu && failure==='context') throw Error('context too large')
            return {dispose:async () => steps.push('dispose context')}
          },
          dispose:async () => steps.push('dispose model')
        }
      },
      dispose:async () => steps.push('dispose backend')
    }
  }
  return {steps, open:backend => openInference(getLlama, 2, 'fixed.gguf', 2048, backend)}
}

test('CPU is the default, without probing other devices', async () => {
  const {steps, open} = probe()
  const loaded = await open()
  assert.deepEqual(loaded.info, {backend:'cpu', gpuLayers:0, fallback:false})
  await loaded.close()
  assert.deepEqual(steps, ['cpu', 'load', 'create', 'dispose context', 'dispose model', 'dispose backend'])
})

test('CUDA must confirm a nonzero number of layers', async () => {
  for (const mode of ['cuda','prefer-cuda']) {
    const {open, steps} = probe()
    const loaded = await open(mode)
    assert.deepEqual(loaded.info, {backend:'cuda', gpuLayers:18, fallback:false})
    await loaded.close()
    assert.deepEqual(steps, ['cuda', 'load', 'create', 'dispose context', 'dispose model', 'dispose backend'])
  }
})

for (const [failure, before] of [
  ['driver', []],
  ['unavailable', ['dispose backend']],
  ['weights', ['load','dispose backend']],
  ['empty', ['load','dispose model','dispose backend']],
  ['context', ['load','create','dispose model','dispose backend']]
]) {
  test('release CUDA resources before a single CPU retry at '+failure, async () => {
    const hard = probe(failure)
    await assert.rejects(hard.open('cuda'))
    assert.deepEqual(hard.steps, ['cuda', ...before])
    const {open, steps} = probe(failure)
    const loaded = await open('prefer-cuda')
    assert.deepEqual(steps, ['cuda', ...before, 'cpu', 'load', 'create'])
    assert.deepEqual(loaded.info, {backend:'cpu', gpuLayers:0, fallback:true})
    await loaded.close()
  })
}

test('arbitrary backend names are rejected before load', async () => {
  const {open, steps} = probe()
  await assert.rejects(open('invalid'), /Unknown inference backend/)
  assert.deepEqual(steps, [])
})
