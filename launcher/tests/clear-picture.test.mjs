import assert from 'node:assert/strict'
import test from 'node:test'

test('the filters of Clear picture are the six rows below it, and no preset names one', async () => {
  const { readFileSync } = await import('node:fs')
  const read = name => readFileSync(new URL('../src/' + name, import.meta.url), 'utf8').replaceAll('\r\n', '\n')
  const filters = [...read('graphics-presets.ts').match(/export const pictureFilters = \[([^\]]+)\]/)[1].matchAll(/'(\w+)'/g)].map(m => m[1])
  assert.equal(filters.length, 6)
  const effects = [...read('pages/settings/sections.ts').match(/\['Effects', \[([^\]]+)\]/)[1].matchAll(/'(\w+)'/g)].map(m => m[1])
  assert.equal(effects[0], 'clear_picture')
  assert.deepEqual(effects.slice(1, 7), filters)
  // Presets, of the PC and of the consoles, leave them and Neural Rendering out.
  const presets = read('consoles.ts')
  const edits = presets.slice(presets.indexOf('export function pcEdit'))
  for (const key of filters) assert.doesNotMatch(edits, new RegExp(`\\b${key}:`), key)
  assert.equal(edits.match(/neural_rendering: 'off'/g).length, 2)
  assert.doesNotMatch(edits, /neural_rendering: 'on'/)
  assert.doesNotMatch(read('graphics-presets.ts').split('export const pictureFilters')[0], /neural_rendering: 'on'/)
  // In Custom alone.
  assert.match(read('pages/settings/rows.ts'), /function renderClearPicture\(\): string \{\n  if \(activeConsole\(\)\) return ''/)
  assert.match(read('main.ts'), /target\.id === 'clear-picture'\) \{\n      toggleClearPicture\(\)/)
})
