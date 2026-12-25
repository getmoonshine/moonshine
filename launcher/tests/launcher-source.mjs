import { readdirSync, readFileSync } from 'node:fs'
import ts from 'typescript'

// Keep each node attached to its own source file for getText() and parent traversal.
const root = new URL('../src/', import.meta.url)
export const modules = readdirSync(root, { recursive: true })
  .map(path => path.replaceAll('\\', '/'))
  .filter(path => path.endsWith('.ts') && !path.startsWith('locales/'))
  .sort()
  .map(path => ts.createSourceFile(path, readFileSync(new URL(path, root), 'utf8'), ts.ScriptTarget.Latest, true))
export const statements = modules.flatMap(file => [...file.statements])

// Moonshine's own pages and hooks, for fixtures that slice the functions around them.
const moonshine = `for (const name of ['refreshHome', 'keepPreset', 'activeConsole', 'pickConsole', 'presetHolds', 'tuneOnce', 'startWithSuggested', 'pickStart', 'suggestedConsole', 'glyph', 'readHolders', 'clearRuns', 'wireEngine', 'beginSession', 'endSession', 'measureSession', 'cannotRun'])
  globalThis[name] ??= () => {}
globalThis.consoles ??= [{ find: 0 }]
consoles.find = () => ({ id: 'series-s', name: 'Series S' })
globalThis.engineTabs ??= ['Experiments']
for (const name of ['homePage', 'enginePage', 'performancePage']) globalThis[name] ??= { render: () => '' }
globalThis.brand ??= text => text
globalThis.MOONSHINE ??= '1.0'
globalThis.mark ??= globalThis.wordmark ??= ''
`

// The VM fixtures supply both mutable state and redraw callbacks on their global object.
export function launcherScript(source) {
  return ts.transpileModule('const state = globalThis, views = globalThis\n' + moonshine + source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None },
  }).outputText
}
