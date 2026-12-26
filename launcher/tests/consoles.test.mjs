import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'

const text = ['console-names', 'consoles'].map(name => readFileSync(new URL(`../src/${name}.ts`, import.meta.url), 'utf8')).join('\n').replace(/^import .*$/gm, '').replace(/^export \{.*$/gm, '').replace(/^export /gm, '')
const js = ts.transpileModule(text, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } }).outputText.replace(/^export \{\};?$/m, '')

function fixture() {
  const app = {
    state: { settingsLoaded: true, hardwarePending: false, hardware: { displayHeight: 1440, vramBytes: 8 * 2 ** 30, arch: 'blackwell' }, definitions: new Map([['lod_scale'], ['gamma'], ['upscaler'], ['big_detail']]), values: { lod_scale: '0.5', texture_quality: 'medium', gamma: '23', panel_key: 'f9', frame_rate: '60', hdr: 'off' },
      config: { activeProfile: 'Profile 1', profiles: { Default: {}, 'Profile 1': {} } } },
    proSettings: { bvh_quality: 'ultra' }, pictureFilters: ['dark_edges', 'screen_overlay', 'vignette', 'aim_vignette', 'lens_flare', 'depth_of_field'], needsMoreVram: () => false, settingValue: k => app.state.values[k] ?? 'default', t: (s, ...a) => s.replace(/\{(\d)\}/g, (_, i) => a[i]), edits: [], actions: [], store: {},
    isBusyProcess: () => false, profileEditBlocked: () => false, isNvidiaGpu: () => true, clearPresetHistory() {},
    applyPreset(edit) { app.edits.push([app.state.config.activeProfile, edit]) },
    async editProfile(action) {
      app.actions.push(action.kind)
      if (app.fail) return
      app.state.config.profiles[action.name] ??= {}
      app.state.config.activeProfile = action.name
    },
  }
  app.localStorage = { getItem: k => app.store[k] ?? null, setItem: (k, v) => { app.store[k] = v } }
  runInNewContext(js + '\nObject.assign(globalThis, { pickConsole, ownProfile, consoleEdit, tuning, suggestedConsole, presetHolds, keepPreset, describeConsole, startWithSuggested, pickStart, pcEdit, pcOutput, suggestedPc })', app)
  return app
}

test('Series S resets the picture, keeps what is personal, and leaves the own profile alone', async () => {
  const app = fixture()
  await app.pickConsole('series-s')
  const [profile, { launch, settings }] = app.edits[0]
  assert.equal(profile, 'Series S')
  assert.equal(launch.console, 'series-s')
  assert.equal(launch.resolution, '1920x1080')
  assert.equal(settings.lod_scale, 'default')
  assert.equal(settings.texture_quality, 'default')
  assert.equal(settings.upscaler_mode, 'quality')
  assert.equal(settings.gamma, 'default')
  for (const key of ['panel_key', 'frame_rate', 'hdr']) assert.ok(!(key in settings), key)
  await app.pickConsole('series-x')
  assert.equal(app.ownProfile(), 'Profile 1')
  await app.pickConsole('own')
  assert.equal(app.state.config.activeProfile, 'Profile 1')
  await app.pickConsole('series-s')
  assert.deepEqual(app.actions, ['create', 'create', 'select', 'select'])
})

test('setup ends on the suggested preset once shaders are done, unless one was picked', async () => {
  const app = fixture()
  app.startWithSuggested()
  app.isBusyProcess = () => true
  app.pickStart()
  assert.equal(app.actions.length, 0)
  app.isBusyProcess = () => false
  app.pickStart()
  await new Promise(setImmediate)
  assert.equal(app.state.config.activeProfile, 'Series S')
  app.pickStart()
  assert.deepEqual(app.actions, ['create'])
})

test('nothing is written when the profile could not be made', async () => {
  const app = fixture()
  app.fail = true
  await app.pickConsole('ps5-pro')
  assert.equal(app.edits.length, 0)
})

test('PS5 is the picture of Series X, and Pro adds to it', () => {
  const app = fixture()
  const edit = id => JSON.stringify(app.consoleEdit(id, {}, true))
  assert.equal(edit('ps5'), edit('series-x'))
  assert.equal(app.consoleEdit('ps5-pro', {}, true).settings.bvh_quality, 'ultra')
})

test('the shadows of PS5 Pro and PC Ultra are those of Series X, also in a profile made before', () => {
  const source = readFileSync(new URL('../src/graphics-presets.ts', import.meta.url), 'utf8')
  const pro = source.match(/export const proSettings: Values = \{([\s\S]*?)\n\}/)[1]
  assert.match(pro, /global_illumination_quality: 'high'/)
  assert.doesNotMatch(pro, /shadow/)
  const app = fixture()
  const old = { rt_directional_shadows: 'high', directional_shadow_quality: 'low', upscaler: 'dlss' }
  const { settings } = app.consoleEdit('ps5-pro', old, true)
  assert.deepEqual([settings.rt_directional_shadows, settings.directional_shadow_quality, settings.upscaler], ['default', 'default', 'off'])
})

test('the pixels inside stay the same on every PC, and only the way to the screen changes', () => {
  const app = fixture()
  const inside = { performance: 0.5, quality: 2 / 3, native: 1 }
  for (const nvidia of [true, false]) for (const displayHeight of [1080, 1440, 2160]) for (const gb of [8, 12, 16]) {
    for (const [id, lines] of [['series-s', 720], ['series-x', 1440], ['ps5', 1440], ['ps5-pro', 1440]]) {
      const tuned = app.tuning(id, nvidia, { displayHeight, vramBytes: gb * 2 ** 30 })
      assert.equal(Math.round(Number(tuned.output.split('x')[1]) * inside[tuned.mode]), lines, id + displayHeight)
      assert.equal(tuned.upscaler, id !== 'series-s' ? 'off' : nvidia ? 'dlss' : 'fsr')
    }
  }
  assert.deepEqual([8, 12, 16].map(gb => app.suggestedConsole({ vramBytes: gb * 2 ** 30 })), ['series-s', 'series-x', 'ps5-pro'])
})

test('a preset holds the picture, leaves the rest, and comes back after an edit elsewhere', async () => {
  const app = fixture()
  assert.equal(app.presetHolds('lod_scale'), false)
  await app.pickConsole('series-s')
  assert.deepEqual(['lod_scale', 'upscaler', 'resolution', 'gamma', 'big_detail', 'vsync'].map(app.presetHolds), [true, true, true, true, true, false])
  const [, { launch, settings }] = app.edits[0]
  app.state.config.launch = { ...launch }
  Object.assign(app.state.values, settings)
  app.keepPreset()
  assert.equal(app.edits.length, 1)
  app.state.values.lod_scale = '2'
  app.keepPreset()
  assert.equal(app.edits.length, 2)
})

test('every console draws as far as the console does', () => {
  const app = fixture()
  for (const id of ['series-s', 'series-x', 'ps5', 'ps5-pro']) assert.equal(app.consoleEdit(id, { big_detail: '2x' }, true).settings.big_detail, '1x')
})

test('the cards say what each console draws and puts out', () => {
  const app = fixture()
  assert.deepEqual(['series-s', 'series-x', 'ps5', 'ps5-pro'].map(app.describeConsole),
    ['1080p', '1440p to 4K', '1440p to 4K', '1440p to 4K, richer lighting'])
})

test('PC presets fit the card and the screen they are for, and leave taste to the player', async () => {
  const app = fixture()
  const sizes = ['3840x2160', '3440x1440', '2560x1600', '2560x1440', '2560x1080', '1920x1200', '1920x1080', '1280x720']
  app.state.definitions.set('resolution', { choices: sizes })
  Object.assign(app.state, { boot: {} })
  app.state.config.launch = { engineOn: ['LARP_BOOST', 'LARP_LOCK_30', 'LARP_DRIVE_BENCH'] }
  assert.deepEqual([6, 8, 12, 16].map(gb => app.suggestedPc({ vramBytes: gb * 2 ** 30 })), ['pc-low', 'pc-medium', 'pc-high', 'pc-ultra'])
  assert.deepEqual([6, 8, 12, 16].map(gb => app.pcEdit('pc-low', {}, true, { vramBytes: gb * 2 ** 30, arch: 'ampere' }, sizes).settings.frame_generation), ['off', '2x', '2x', '2x'])
  const out = (lines, w, h) => app.pcOutput(lines, { displayWidth: w, displayHeight: h }, sizes)
  assert.deepEqual([out(2160, 3840, 2160), out(2160, 1920, 1080), out(1440, 2560, 1600), out(1440, 3440, 1440), out(1080, 3440, 1440), out(1080, 3840, 2160), out(1080, 1366, 768)],
    ['3840x2160', '1920x1080', '2560x1600', '3440x1440', '2560x1080', '1920x1080', '1280x720'])
  assert.equal(app.pcEdit('pc-high', {}, true, { arch: 'ampere' }, sizes).settings.frame_generator, 'fsr')
  await app.pickConsole('pc-medium')
  const [profile, { launch, settings }] = app.edits[0]
  assert.equal(profile, 'PC Medium')
  assert.deepEqual([launch.vsync, settings.frame_rate, settings.frame_generation, settings.frame_generator, settings.reflex], [false, 'unlimited', '2x', 'dlss', 'on'])
  assert.deepEqual([...launch.engineOn], ['LARP_BOOST'])
  assert.ok(!('gamma' in settings))
  assert.deepEqual(['gamma', 'frame_rate', 'vsync', 'upscaler', 'lod_scale'].map(app.presetHolds), [false, false, false, true, true])
  await app.pickConsole('pc-medium')
  assert.ok(!('frame_rate' in app.edits[1][1].settings), 'a cap set since stays')
  assert.equal(app.ownProfile(), 'Profile 1')
  await app.pickConsole('own')
  assert.equal(app.state.config.activeProfile, 'Profile 1')
})

test('a clear picture in Custom does not come along into a preset', async () => {
  const app = fixture()
  Object.assign(app.state, { boot: {} })
  app.state.config.launch = {}
  for (const key of app.pictureFilters) {
    app.state.definitions.set(key)
    app.state.values[key] = 'off'
  }
  for (const id of ['pc-low', 'pc-medium', 'pc-high', 'pc-ultra', 'series-s', 'series-x', 'ps5', 'ps5-pro']) {
    await app.pickConsole(id)
    const [, { settings }] = app.edits.at(-1)
    for (const key of app.pictureFilters) assert.equal(settings[key], 'default', id + ' ' + key)
    assert.equal(settings.neural_rendering, 'off', id)
    assert.ok(['screen_overlay', 'lens_flare', 'neural_rendering'].every(key => (app.state.definitions.set(key), app.presetHolds(key))), id)
    await app.pickConsole('own')
  }
  // What was changed in a PC preset since stays, but for the two that are for Custom.
  await app.pickConsole('pc-medium')
  assert.deepEqual(app.pictureFilters.filter(key => key in app.edits.at(-1)[1].settings), ['screen_overlay', 'lens_flare'])
  assert.equal(app.presetHolds('depth_of_field'), false)
})

test('The public version makes its consoles with VSync, once, and the own one leaves it alone', async () => {
  const app = fixture()
  app.state.boot = { publicVersion: '1.0.3' }
  app.state.config.launch = {}
  await app.pickConsole('series-s')
  assert.equal(app.edits[0][1].launch.vsync, true)
  await app.pickConsole('own')
  await app.pickConsole('series-s')
  assert.ok(!('vsync' in app.edits.at(-1)[1].launch), 'the choice is the player\'s after that')
  await app.pickConsole('pc-medium')
  assert.equal(app.edits.at(-1)[1].launch.vsync, false)
  const own = fixture()
  await own.pickConsole('series-s')
  assert.ok(!('vsync' in own.edits[0][1].launch))
})
