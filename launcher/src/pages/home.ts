import { activeConsole, consoles, consolesLocked, describeConsole, pcPresets, suggestedConsole, suggestedPc } from '../consoles'
import { glyph } from '../glyphs'
import { t } from '../i18n'
import { moon } from '../moon'
import { shadersReady } from '../preparation'
import { compactGpuName, el, formatDuration, settingValue, tx } from '../render'
import { lastRun, sessions } from '../sessions'
import { state } from '../state'
import { esc } from '../ui'
import { type Page } from '../views'
import { isOff } from './engine'
import { biggestOther, canFree, freeingLine, readHolders, swollenDesktop } from './performance'
import { playHeading } from './play'

function heading(): string {
  if (state.process?.active && state.process.kind === 'play') {
    const start = state.telemetry.startedAt
    const fps = state.telemetry.fps
    // The game says how fast it runs once it does.
    if (!fps) return t('Booting {0}', activeConsole()?.name ?? 'PC')
    return [t('Playing'), start ? formatDuration(Date.now() - start) : '', fps ? t('{0} FPS', Math.round(fps)) : ''].filter(Boolean).join(', ')
  }
  return playHeading()[0]
}

function presets(): string {
  const current = activeConsole()
  const locked = consolesLocked() ? ' disabled' : ''
  const known = !!state.hardware && !state.hardwarePending
  const suggested = known ? suggestedConsole(state.hardware) : ''
  const card = (id: string, icon: string, name: string, line: string, hint: string, on: boolean) => `<button type="button"
      class="preset ${id}" role="radio" id="home-${id}" data-action="pick-console" data-console="${id}" title="${tx(hint)}" aria-checked="${on}"${locked}>
      ${glyph(icon)}<span class="preset-text"><strong>${tx(name)}</strong><small>${esc(line)}</small></span>
      ${id === suggested ? `<em>${tx('Suggested')}</em>` : ''}</button>`
  return consoles.map(c => card(c.id, c.id, c.name, known ? describeConsole(c.id) : c.inside, c.hint, c === current)).join('')
}

/** The PC presets, lightest first, and the player's own. */
function pcs(): string {
  const current = activeConsole()
  const locked = consolesLocked() ? ' disabled' : ''
  const known = !!state.hardware && !state.hardwarePending
  const suggested = known ? suggestedPc(state.hardware) : ''
  const card = (id: string, picture: string, name: string, line: string, hint: string, on: boolean) => `<button type="button"
      class="preset pc" role="radio" id="home-${id}" data-action="pick-console" data-console="${id}" title="${tx(hint)}" aria-checked="${on}"${locked}>
      ${picture.replace(/moon-lit-\d+/g, 'moon-' + id)}<span class="preset-text"><strong>${tx(name)}</strong><small>${esc(line)}</small></span>
      ${id === suggested ? `<em>${tx('Suggested')}</em>` : ''}</button>`
  return pcPresets.map(p => card(p.id, moon(p.moon), p.name, describeConsole(p.id), p.hint, p === current)).join('')
    + card('own', glyph('pc'), 'Custom', t('Yours to change'), 'Your own settings. The presets never touch them.', !current)
}

type Family = 'console' | 'pc'
/** Which half is in use: a console, or this PC with settings of its own. */
const playing = (): Family => (consoles.some(c => c === activeConsole()) ? 'console' : 'pc')
/** The half that is looked at, while it is not the one in use. */
let looking: Family | undefined
const shown = (): Family => looking ?? playing()

/** One or the other: a PC preset stands in for a console, it does not adjust it. */
function families(): string {
  const tab = (id: Family, name: string) => `<button type="button" role="tab" id="home-tab-${id}" class="seg-btn" data-family="${id}"
      aria-controls="home-looks" aria-selected="${shown() === id}">${tx(name)}</button>`
  return tab('console', 'Play like a console') + tab('pc', 'Built for PC')
}

function familyLine(): string {
  const now = activeConsole()?.name ?? t('Custom')
  if (shown() !== playing()) return t('You are set to {0}. Pick one here to switch to it.', now)
  return shown() === 'console'
    ? t('The picture and the frame rate that console has.')
    : t('Made for your graphics card, in place of a console.')
}

const cards = () => (shown() === 'console' ? presets() : pcs())

const boosted = () => !isOff('LARP_BOOST')

/** What Boost holds: the console's rate (`boost.rs`), or the player's own. */
export function boostRate(): number | undefined {
  const console = activeConsole()
  if (console?.id.startsWith('pc-')) return 60
  if (console) return console.id === 'series-s' && !state.boot?.publicVersion ? 45 : 30
  const own = Number.parseInt(String(settingValue('frame_rate') ?? ''), 10)
  return own > 0 ? own : undefined
}

function boostLine(): string {
  const swollen = state.process?.active ? '' : freeingLine() || swollenDesktop()
  if (swollen) return swollen
  if (!boosted()) return t('Holds a steady frame rate when things get heavy')
  const rate = boostRate()
  const line = rate ? t('Holding {0} FPS', rate) : t('Holding your frame rate')
  const top = state.process?.active ? undefined : biggestOther()
  return top ? `${line}. ${t('{0} is using {1} of VRAM. Close it to give the game more.', top.name, top.mb >= 1000 ? (top.mb / 1024).toFixed(1) + ' GB' : top.mb + ' MB')}` : line
}

function boost(): string {
  return `<label class="boost"><span class="boost-text"><strong>${tx('Boost')}</strong><small id="home-boost-line">${esc(boostLine())}</small></span>
    <button type="button" class="btn sm" id="home-free" data-action="vram-free"${canFree() ? '' : ' hidden'}>${tx('Free it now')}</button>
    <span class="switch"><input type="checkbox" id="home-boost" data-engine="LARP_BOOST"${boosted() ? ' checked' : ''}><span class="switch-track"></span></span></label>`
}

/** A lighter preset of the same kind, by what the card has. */
function lighter(): { id: string; name: string } | undefined {
  const now = activeConsole()
  const list = now && consoles.some(c => c === now) ? consoles : pcPresets
  const fits = list === consoles ? suggestedConsole(state.hardware) : suggestedPc(state.hardware)
  // (Yours to change, or already the one that fits: one step down.)
  const at = list.findIndex(p => p === now), to = Math.min(list.findIndex(p => p.id === fits), at < 0 ? Infinity : at - 1)
  return list[to]
}

/** How the last run with this preset went, and the way out where the card was too small for it. */
function last(): string {
  if (state.process?.active) return ''
  const run = lastRun(activeConsole()?.name ?? 'Custom')
  if (!run) return ''
  const gb = (mb: number) => (mb / 1024).toFixed(1) + ' GB'
  const line = t('Last run: {0} FPS, {1} at its slowest.', run.fps, run.low)
  if (!run.short) return `<span>${esc(line)}</span>`
  const pick = consolesLocked() || !state.hardware ? undefined : lighter()
  return `<span>${esc(line)} ${tx('It wanted {0} of VRAM and your card had {1} to give.', gb(run.needed), gb(run.had))}</span>${
    pick ? `<button type="button" class="btn sm" id="home-lighter" data-action="pick-console" data-console="${pick.id}">${tx('Switch to {0}', pick.name)}</button>` : ''}`
}

/** Until a run is on the books, what the first one is like. (`make.rs` says the same in the game.) */
function firstStart(): string {
  if (sessions().length || state.process?.active && state.process.kind !== 'play') return ''
  return t('The first start builds shaders for your graphics card. That can take 30 minutes or more, longer on an older processor. Leave it running. After that the game starts quickly, until you update your graphics driver.')
}

function render(): string {
  return `<div class="home">
    <header class="home-head"><h1 id="home-title">${esc(heading())}</h1>
      <p id="home-card">${esc(compactGpuName(state.hardware?.gpu))}</p>
      <button type="button" class="btn ghost" id="home-prepare" data-action="prepare-play">${tx('Prepare shaders, then play')}</button></header>
    <p class="first-start" id="home-first">${esc(firstStart())}</p>
    <div class="families"><div class="family-tabs" id="home-families" role="tablist" aria-label="${tx('Play as')}">${families()}</div>
      <p id="home-family-line">${esc(familyLine())}</p></div>
    <div class="presets" id="home-looks" data-family="${shown()}" role="radiogroup" aria-labelledby="home-tab-${shown()}">${cards()}</div>
    <div class="last-run" id="home-last">${last()}</div>
    ${boost()}
  </div>`
}

const drawn: Record<string, string> = {}
export function refreshHome(): void {
  if (state.tab !== 'Home') return
  const set = (id: string, text: string) => { const node = el(id); if (node && node.textContent !== text) node.textContent = text }
  set('home-title', heading())
  set('home-card', compactGpuName(state.hardware?.gpu))
  set('home-boost-line', boostLine())
  const free = el('home-free')
  if (free) free.hidden = !canFree()
  set('home-first', firstStart())
  const toggle = el<HTMLInputElement>('home-boost')
  if (toggle && toggle.checked !== boosted()) toggle.checked = boosted()
  set('home-family-line', familyLine())
  const looks = el('home-looks')
  if (looks) {
    looks.dataset.family = shown()
    looks.setAttribute('aria-labelledby', 'home-tab-' + shown())
  }
  for (const [id, html] of [['home-families', families()], ['home-looks', cards()], ['home-last', last()]]) {
    const host = el(id)
    if (!host || html === drawn[id]) continue
    drawn[id] = html
    const focused = document.activeElement?.id
    host.innerHTML = html
    if (focused) el(focused)?.focus({ preventScroll: true })
  }
  const prepare = el<HTMLButtonElement>('home-prepare')
  if (prepare) {
    prepare.hidden = !!state.process?.active || shadersReady()
    prepare.disabled = !!el<HTMLButtonElement>('prepare-play')?.disabled
  }
}

/** Looks at a half; the one in use is followed again. */
function look(family: Family): void {
  looking = family === playing() ? undefined : family
  refreshHome()
}

let listening = false
function mounted(): void {
  looking = undefined
  for (const id of Object.keys(drawn)) delete drawn[id]
  if (!listening) {
    listening = true
    window.addEventListener('vram-read', refreshHome)
    document.addEventListener('click', event => {
      const tab = (event.target as HTMLElement | null)?.closest<HTMLElement>('#home-families [data-family]')
      if (tab) look(tab.dataset.family as Family)
    })
    document.addEventListener('keydown', event => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
      if (!(event.target as HTMLElement | null)?.closest('#home-families')) return
      event.preventDefault()
      look(shown() === 'console' ? 'pc' : 'console')
      el('home-tab-' + shown())?.focus()
    })
    document.addEventListener('change', event => {
      if ((event.target as HTMLElement | null)?.id !== 'home-boost') return
      void readHolders()
      refreshHome()
    })
  }
  void readHolders()
}

export const homePage: Page = { render, restoreFocus: true, update: refreshHome, mounted }
