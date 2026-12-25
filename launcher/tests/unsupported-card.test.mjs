import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import ts from 'typescript'

const read = name => readFileSync(new URL('../src/' + name, import.meta.url), 'utf8')
const js = ts.transpileModule(read('unsupported-card.ts'), { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } }).outputText
const { cannotRun } = await import('data:text/javascript,' + encodeURIComponent(js))

test('cards without hardware ray tracing are told so, and no other', () => {
  for (const gpu of ['NVIDIA GeForce GTX 1080 Ti', 'NVIDIA GeForce GTX 1660 SUPER', 'NVIDIA GeForce GTX 970', 'NVIDIA GeForce GT 1030', 'NVIDIA GeForce MX450',
    'NVIDIA Quadro P2000', 'AMD Radeon RX 5700 XT', 'AMD Radeon RX 5500M', 'Radeon RX 580 Series', 'Radeon (TM) RX 480 Graphics', 'Radeon RX Vega',
    'AMD Radeon(TM) Vega 8 Graphics', 'AMD Radeon R9 390 Series', 'Intel(R) UHD Graphics 770', 'Intel(R) HD Graphics 620', 'Intel(R) Iris(R) Xe Graphics']) assert.equal(cannotRun(gpu), true, gpu)
  for (const gpu of ['NVIDIA GeForce RTX 5060', 'NVIDIA GeForce RTX 2060', 'NVIDIA GeForce RTX 2050', 'NVIDIA GeForce RTX 4090 Laptop GPU', 'NVIDIA TITAN RTX', 'Quadro RTX 4000',
    'NVIDIA RTX A4500', 'NVIDIA RTX 5000 Ada Generation', 'AMD Radeon RX 6600', 'AMD Radeon RX 6500 XT', 'AMD Radeon RX 7900 XTX', 'AMD Radeon RX 9070 XT', 'AMD Radeon 780M Graphics',
    'AMD Radeon(TM) Graphics', 'Intel(R) Arc(TM) A770 Graphics', 'Intel(R) Arc(TM) B580 Graphics', '', null, undefined]) assert.equal(cannotRun(gpu), false, String(gpu))
})

test('setup says it above its steps, and offers no preset then', () => {
  const page = read('pages/first-run.ts').replaceAll('\r\n', '\n')
  assert.ok(page.indexOf('${noRayTracing()}') < page.indexOf('<ol class="setup-steps">'))
  assert.match(page, /function tuned\(\): string \{\n  if \(cannotRun\(state\.hardware\?\.gpu\)\) return ''/)
})
