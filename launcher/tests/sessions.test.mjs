import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'

const text = readFileSync(new URL('../src/sessions.ts', import.meta.url), 'utf8').replace(/^import .*$/gm, '').replace(/^export /gm, '')
const js = ts.transpileModule(text, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } }).outputText.replace(/^export \{\};?$/m, '')

test('a run counts the world alone, and busy streets by themselves', () => {
  let now = 0
  const store = {}
  const app = {
    Date: { now: () => now }, Math, JSON, Number, Array, Infinity, state: { config: { launch: {} } },
    activeConsole: () => ({ name: 'Series S' }), graphicsPresets: () => [], matchesPreset: () => false,
    localStorage: { getItem: k => store[k] ?? null, setItem: (k, v) => { store[k] = v } },
  }
  runInNewContext(js + '\nObject.assign(globalThis, { beginSession, measureSession, endSession, sessions })', app)
  app.beginSession()
  now = 61_000
  const five = (frames, draws) => {
    app.measureSession(`INFO larp_gpu::host: times between presents over ${frames} frames: shortest 1.0 ms, median 2.0, longest 60.9; total interval 5000000 us`)
    app.measureSession(`INFO larp_gpu::host: ${frames / 5}.0 fps, 20.0 ms/frame (8.3 ms preparing: copies 0.1 ms 0.2 MB; 1.5 ms on the GPU), ${draws} draws/frame; dropped per frame: 0`)
  }
  five(300, 399) // The map.
  five(300, 11) // The menu.
  five(250, 5000)
  five(150, 14000)
  app.endSession()
  const [run] = app.sessions()
  assert.equal(run.fps, 40)
  assert.equal(run.busy, 30)
  assert.equal(run.low, 30)
  assert.equal(run.series.join(), '50,30')
  assert.ok(!('busyUs' in run) && !('report' in run))
})

test('a run the card was too small for says so, and only that one', () => {
  const app = { localStorage: { getItem: () => null, setItem() {} }, Date, Math, JSON, Number, Array, Infinity }
  runInNewContext(js + '\nObject.assign(globalThis, { lastRun })', app)
  const run = { look: 'PC Ultra', fps: 11.6, low: 7, vramMb: 8485, budgetMb: 6875, series: [12, 12, 11, 12, 9, 7] }
  assert.deepEqual({ ...app.lastRun('PC Ultra', [run]) }, { fps: 12, low: 7, short: true, needed: 8485, had: 6875 })
  assert.equal(app.lastRun('PC Medium', [run]), undefined)
  assert.equal(app.lastRun('PC Ultra', [{ ...run, series: [12] }]), undefined)
  assert.equal(app.lastRun('PC Ultra', [{ ...run, vramMb: 6500 }]).short, false)
  assert.equal(app.lastRun('PC Ultra', [{ ...run, fps: 58 }]).short, false)
})
