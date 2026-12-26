import { invoke } from '@tauri-apps/api/core'
import { confirmAction } from '../confirm'
import { icons } from '../controls'
import { t } from '../i18n'
import { compactGpuName, el, formatDuration, tx } from '../render'
import { clearSessions, liveSession, sessions, sparkline, type Session } from '../sessions'
import { state } from '../state'
import { esc } from '../ui'
import { type Page } from '../views'
import { engineRules } from './engine'

const names: Record<string, string> = {
  'dwm.exe': 'Windows desktop', 'chrome.exe': 'Chrome', 'msedge.exe': 'Edge', 'msedgewebview2.exe': 'Web app windows',
  'firefox.exe': 'Firefox', 'discord.exe': 'Discord', 'steamwebhelper.exe': 'Steam', 'explorer.exe': 'File Explorer',
  'claude.exe': 'Claude', 'moonshine-core.exe': 'The game', 'spotify.exe': 'Spotify', 'obs64.exe': 'OBS',
}
const friendly = (name: string) => names[name.toLowerCase()] ?? name.replace(/\.exe$/i, '')

type Holder = { name: string; mb: number }
let holders: Holder[] | undefined
let holdersError = ''
let reading = false
let freeing = false
let freed = ''

export async function readHolders(): Promise<void> {
  if (reading) return
  reading = true
  try {
    holders = await invoke<Holder[]>('gpu_memory')
    holdersError = ''
  } catch (error) {
    holdersError = String(error)
  } finally {
    reading = false
    drawHolders()
    window.dispatchEvent(new Event('vram-read'))
  }
}

/** VRAM as one bar: other programs, the game, and what is free. */
export function vramBar(): string {
  const total = Math.round((state.hardware?.vramBytes ?? 0) / 2 ** 20)
  if (!total || !holders) return ''
  const game = holders.filter(h => /^(moonshine-core|vodka|larp)\.exe$/i.test(h.name)).reduce((sum, h) => sum + h.mb, 0)
  const other = holders.reduce((sum, h) => sum + h.mb, 0) - game
  const free = Math.max(0, total - game - other)
  const gb = (mb: number) => (mb / 1024).toFixed(1) + ' GB'
  const parts = ([['game', 'Game', game], ['other', 'Other apps', other], ['free', 'Free', free]] as const).filter(([, , mb]) => mb)
  return `<div class="vram-split" aria-hidden="true">${parts.map(([kind, , mb]) => `<i class="${kind}" style="flex-grow:${mb}"></i>`).join('')}</div>
    <dl class="vram-key">${parts.map(([kind, label, mb]) => `<div class="${kind}"><dt>${tx(label)}</dt><dd>${gb(mb)}</dd></div>`).join('')}</dl>`
}

export function topHolders(count: number): string {
  if (holdersError) return `<p class="quiet">${esc(holdersError)}</p>`
  if (!holders) return `<p class="quiet">${tx('Reading…')}</p>`
  const list = holders.filter(h => !/^(moonshine-core|vodka|larp)\.exe$/i.test(h.name)).slice(0, count)
  if (!list.length) return `<p class="quiet">${tx('No other app is using VRAM.')}</p>`
  const most = list[0].mb
  return `<ul class="holders">${list.map(h => `<li><span>${esc(friendly(h.name))}</span>
    <i style="--part:${(h.mb / most).toFixed(3)}"></i><b>${h.mb} MB</b></li>`).join('')}</ul>`
}

/** The app that holds the most VRAM besides the game and Windows, if it is worth closing. */
export function biggestOther(): Holder | undefined {
  const top = holders?.find(h => h.mb >= 200 && !/^(moonshine-core|vodka|larp|moonshine|dwm|explorer)\.exe$/i.test(h.name))
  return top && { name: friendly(top.name), mb: top.mb }
}

/** Windows' desktop (dwm.exe) keeps VRAM it lost track of, more each time a game fills the card, until it starts anew. */
export function swollenDesktop(): string {
  const mb = holders?.find(h => /^dwm\.exe$/i.test(h.name))?.mb ?? 0
  return mb >= 1100 ? t('Windows itself is holding {0} of VRAM, more than it should.', (mb / 1024).toFixed(1) + ' GB') : ''
}

/** Starts Windows' desktop anew, after a word about what that does. */
export async function freeDesktop(): Promise<void> {
  if (freeing || state.process?.active) return
  const sure = await confirmAction(t('Free the VRAM Windows is holding?'),
    `<p>${tx('This restarts the Windows desktop. Your screen goes black for a few seconds and comes back.')}</p>
     <p>${tx('Save your work first. Some open apps can flicker or close, and in rare cases Windows signs you out.')}</p>`, t('Free it'))
  if (!sure || state.process?.active) return
  freeing = true
  drawHolders()
  window.dispatchEvent(new Event('vram-read'))
  try {
    const { before, after } = await invoke<{ before: number; after: number }>('free_desktop_vram')
    const gb = (mb: number) => (mb / 1024).toFixed(1) + ' GB'
    freed = before - after >= 50 ? t('Freed {0} of VRAM. Windows now holds {1}.', gb(before - after), gb(after))
      : t('That freed next to nothing. Sign out of Windows and back in to free it.')
  } catch (error) {
    freed = String(error)
  } finally {
    freeing = false
    await readHolders()
    setTimeout(() => { freed = ''; drawHolders(); window.dispatchEvent(new Event('vram-read')) }, 15000)
  }
}

/** What came of it, for a while, or that it is at it. */
export function freeingLine(): string {
  return freeing ? t('Restarting the Windows desktop…') : freed
}

export function canFree(): boolean {
  return !freeing && !freed && !state.process?.active && Boolean(swollenDesktop())
}

function drawHolders(): void {
  const free = el('vram-free')
  if (free) free.hidden = !canFree()
  const swollen = el('vram-swollen')
  if (swollen) swollen.textContent = freeingLine() || swollenDesktop()
  const bar = el('vram-now')
  if (bar) bar.innerHTML = vramBar()
  const list = el('vram-holders')
  if (list) list.innerHTML = topHolders(Number(list.dataset.count))
}

function when(at: number): string {
  return new Date(at).toLocaleString(document.documentElement.lang, { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' })
}

function ruleNames(off: string[]): string {
  if (!off.length) return tx('All on')
  const all = engineRules.flatMap(group => group.rules)
  return tx('{0} off', off.map(key => all.find(rule => rule.key === key)?.label ?? key).join(', '))
}

function row(s: Session): string {
  return `<tr><td>${esc(when(s.at))}</td><td>${esc(t(s.look))}</td><td>${esc(formatDuration(s.seconds * 1000))}</td><td><b>${Math.round(s.fps)}</b></td><td>${s.busy == null ? '—' : Math.round(s.busy)}</td>
    <td>${s.low == null ? '—' : Math.round(s.low)}</td><td>${s.hitches}</td>
    <td>${s.vramMb ? (s.vramMb / 1024).toFixed(1) + ' GB' : '—'}</td>${state.boot?.publicVersion ? '' : `<td class="run-rules">${ruleNames(s.off)}</td>`}</tr>`
}

function history(): string {
  const list = sessions()
  if (!list.length) return `<p class="quiet">${tx('Play for a few minutes and the run shows up here. Play again with another preset and compare.')}</p>`
  return `<div class="runs"><table><thead><tr><th>${tx('Played')}</th><th>${tx('Preset')}</th><th>${tx('Length')}</th><th>${tx('Average FPS')}</th><th>${tx('Busy streets')}</th>
    <th>${tx('Slowest moment')}</th><th>${tx('Hitches')}</th><th>${tx('Most VRAM')}</th>${state.boot?.publicVersion ? '' : `<th>${tx('Switches')}</th>`}</tr></thead>
    <tbody>${list.slice(0, 20).map(row).join('')}</tbody></table></div>`
}

function lastRun(): string {
  const now = liveSession()
  const run = now?.fps ? now : sessions()[0]
  if (!run) return `<header><h2>${tx('Last run')}</h2></header><p class="quiet">${tx('Your frame rate, hitches and VRAM show up here after you play.')}</p>`
  const fact = (label: string, value: string) => `<div><dt>${tx(label)}</dt><dd>${esc(value)}</dd></div>`
  return `<header><h2>${now?.fps ? tx('This run') : tx('Last run')}</h2><p>${esc(t(run.look))}, ${esc(when(run.at))}</p></header>
    <div class="run-hero"><b>${Math.round(run.fps)}</b><span>${tx('FPS on average in the world')}</span></div>${sparkline(run.series)}
    <dl class="facts">${fact('Busy streets', run.busy == null ? '—' : t('{0} FPS', Math.round(run.busy)))}${fact('Slowest moment', run.low == null ? '—' : t('{0} FPS', Math.round(run.low)))}${fact('Hitches', String(run.hitches))}${fact('Most VRAM', run.vramMb ? (run.vramMb / 1024).toFixed(1) + ' GB' : '—')}${fact('Length', formatDuration(run.seconds * 1000))}</dl>`
}

function render(): string {
  return `<div class="performance-page">
    <div class="page-head"><div><h1>${tx('Performance')}</h1></div></div>
    <div class="performance-top">
      <section class="panel" id="last-run">${lastRun()}</section>
      <section class="panel engine-vram"><header><h2>${tx('VRAM right now')}</h2><p>${esc(compactGpuName(state.hardware?.gpu))}</p></header>
        <div id="vram-now">${vramBar()}</div>
        <div id="vram-holders" data-count="6">${topHolders(6)}</div>
        <p class="quiet" id="vram-swollen" role="status">${esc(freeingLine() || swollenDesktop())}</p>
        <button type="button" class="btn sm" id="vram-free" data-action="vram-free"${canFree() ? '' : ' hidden'}>${tx('Free it now')}</button>
        <p class="quiet">${tx('Closing the big ones before you play frees that much for the game.')}</p>
        <button type="button" class="btn sm" data-action="vram-refresh">${icons.refresh}${tx('Refresh')}</button>
      </section>
    </div>
    <section class="panel"><header><h2>${tx('Your runs')}</h2>
      ${sessions().length ? `<button type="button" class="btn sm ghost" data-action="runs-clear">${tx('Clear')}</button>` : ''}</header>${history()}</section>
  </div>`
}

let drawn = ''
function update(): void {
  const node = el('last-run')
  const html = lastRun()
  if (node && html !== drawn) node.innerHTML = drawn = html
}

export async function clearRuns(): Promise<boolean> {
  if (!await confirmAction(t('Clear your runs?'), tx('The list on this page is emptied. Saves and logs stay.'), t('Clear'))) return false
  clearSessions()
  return true
}

export const performancePage: Page = { render, restoreFocus: true, update, mounted: () => { drawn = ''; void readHolders() } }
