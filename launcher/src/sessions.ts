import { activeConsole } from './console-names'
import { matchesPreset, graphicsPresets } from './graphics-presets'
import { state } from './state'

/** What one play session measured, from the game's own log lines. */
export interface Session {
  at: number
  seconds: number
  /** Presented frames, generated ones included, over the measured time. */
  fps: number
  /** The same where the most is drawn: busy streets. Null where the run had none. */
  busy?: number | null
  /** The slowest few seconds after the first minute. */
  low: number | null
  hitches: number
  worstMs: number
  vramMb: number
  budgetMb: number
  /** Frame rate through the session, evenly thinned. */
  series: number[]
  off: string[]
  look: string
}

const KEY = 'moonshine.sessions'
const MOST = 40
// Loading and the first shaders are not how the game plays.
const SETTLE_MS = 60_000

// Fewer draws than any place in the world has: a menu, the map, a pause. They run at the cap and are not the game.
const WORLD = 2000
const BUSY = 8000

type Live = Session & { frames: number; us: number; busyFrames: number; busyUs: number; report?: { frames: number; us: number; longest: number } }
let live: Live | undefined

export function sessions(): Session[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? '[]')
    return Array.isArray(list) ? list : []
  } catch { return [] }
}

function store(list: Session[]): void {
  try { localStorage.setItem(KEY, JSON.stringify(list.slice(0, MOST))) } catch { /* This run only. */ }
}

export function clearSessions(): void {
  store([])
}

export function liveSession(): Session | undefined {
  return live
}

export function beginSession(): void {
  const preset = graphicsPresets().find(matchesPreset)
  live = {
    at: Date.now(), seconds: 0, fps: 0, low: null, hitches: 0, worstMs: 0, vramMb: 0, budgetMb: 0,
    series: [], off: [...state.config.launch.engineOff ?? []], look: activeConsole()?.name ?? preset?.label ?? 'Custom', frames: 0, us: 0, busyFrames: 0, busyUs: 0,
  }
}

export function measureSession(text: string): void {
  if (!live) return
  const settled = Date.now() - live.at > SETTLE_MS
  const report = /times between presents over (\d+) frames:.*?longest ([\d.]+).*?total interval (\d+) us/.exec(text)
  if (report) {
    const frames = Number(report[1])
    const us = Number(report[3])
    if (!us) return
    // What was drawn in them comes a line later.
    live.report = { frames, us, longest: Number(report[2]) }
    return
  }
  const draws = /\bms\/frame .*?, (\d+) draws\/frame/.exec(text)
  if (draws && live.report) {
    const { frames, us, longest } = live.report
    live.report = undefined
    if (Number(draws[1]) < WORLD) return
    const fps = frames * 1e6 / us
    live.series.push(Math.round(fps * 10) / 10)
    if (!settled) return
    live.frames += frames
    live.us += us
    live.fps = live.frames * 1e6 / live.us
    if (Number(draws[1]) >= BUSY) {
      live.busyFrames += frames
      live.busyUs += us
      live.busy = live.busyFrames * 1e6 / live.busyUs
    }
    live.low = Math.min(live.low ?? Infinity, fps)
    live.worstMs = Math.max(live.worstMs, longest)
    return
  }
  if (settled && text.includes('hitch: frame interval exceeded')) {
    live.hitches++
    return
  }
  const card = /\bcard_mb=(\d+) budget_mb=(\d+)/.exec(text)
  if (card) {
    live.vramMb = Math.max(live.vramMb, Number(card[1]))
    live.budgetMb = Number(card[2])
  }
}

export function endSession(): void {
  if (!live) return
  const { frames, us: _, busyFrames: _f, busyUs: _u, report: _r, ...session } = live
  live = undefined
  session.seconds = Math.round((Date.now() - session.at) / 1000)
  if (!frames) return
  while (session.series.length > 120) session.series = session.series.filter((_, i) => i % 2 === 0)
  store([session, ...sessions()])
}

/** What the last run with `look` was like, and whether the card had too little memory for it. */
export function lastRun(look: string, list = sessions()): { fps: number; low: number; short: boolean; needed: number; had: number } | undefined {
  const run = list[0]
  // (A look around and out again says nothing.)
  if (!run || run.look !== look || run.series.length < 6) return
  // The card is asked for more than it has, and it shows: Windows moves the rest over the bus.
  const short = run.budgetMb > 0 && run.vramMb > run.budgetMb * 1.03 && run.fps < 40
  return { fps: Math.round(run.fps), low: Math.round(run.low ?? run.fps), short, needed: run.vramMb, had: run.budgetMb }
}

/** A line of the frame rate in a 300 × 60 view. */
export function sparkline(values: number[]): string {
  if (values.length < 2) return ''
  const top = Math.max(...values) * 1.05 || 1
  const points = values.map((v, i) => `${(i * 300 / (values.length - 1)).toFixed(1)} ${(60 - v / top * 56).toFixed(1)}`)
  return `<svg class="spark" viewBox="0 0 300 60" preserveAspectRatio="none" aria-hidden="true">
    <path class="spark-fill" d="M0 60L${points.join('L')}L300 60Z"/><path class="spark-line" d="M${points.join('L')}"/></svg>`
}
