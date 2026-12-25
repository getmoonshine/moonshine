/**
 * What opens Moonshine: two moons come up behind the water on the two swells of the track, their reflection breaks into
 * ripples, and as the water calms it is the name that is left in it. Drawn on the processor (the launcher leaves the card
 * to the game), so on a canvas of limited size, with nothing blurred. The sound is the clock.
 */
import track from './assets/intro.mp3?inline'
import wordmark from './brand/wordmark.svg?raw'

const KEY = 'moonshine.intro'
const PLAYED = 'moonshine.introPlayed'
/** When the picture may give way to the launcher, and where the sound ends, in milliseconds. */
export const INTRO_MS = 3150
/** The swells of the track, in seconds. */
const FIRST = 0.34
const SECOND = 0.92

export function introOn(): boolean {
  try { return localStorage.getItem(KEY) !== 'off' } catch { return true }
}

export function setIntro(on: boolean): void {
  try {
    if (on) localStorage.removeItem(KEY)
    else localStorage.setItem(KEY, 'off')
  } catch { /* storage unavailable: it plays */ }
}

/** Once each time Moonshine is opened, not when its page is loaded again. */
export function introDue(): boolean {
  if (!introOn()) return false
  try {
    if (sessionStorage.getItem(PLAYED)) return false
    sessionStorage.setItem(PLAYED, '1')
  } catch { /* as above */ }
  return true
}

const clamp = (v: number) => Math.max(0, Math.min(1, v))
const smooth = (from: number, to: number, t: number) => { const k = clamp((t - from) / (to - from)); return k * k * (3 - 2 * k) }
/** Quick off the mark and long to settle, without going over. */
const rise = (from: number, length: number, t: number) => 1 - Math.pow(1 - clamp((t - from) / length), 4)
const swell = (t: number, at: number, decay: number) => t < at ? 0 : Math.min(1, (t - at) / 0.09) * Math.exp(-(t - at) / decay)

const MOONS = [6, 62].map(x => new Path2D(`M${x} 104V58A26 26 0 0 1 ${x + 52} 58V104Z`))
const NAME = new Path2D(/ d="([^"]+)"/.exec(wordmark)![1])
const NAME_W = 479
const NAME_H = 84

function layer(width: number, height: number): CanvasRenderingContext2D {
  const canvas = document.createElement('canvas')
  canvas.width = Math.max(1, Math.round(width))
  canvas.height = Math.max(1, Math.round(height))
  return canvas.getContext('2d')!
}

export interface Scene { draw(seconds: number): void }

/** The picture at any moment of the track, on a canvas already of its size. */
export function scene(canvas: HTMLCanvasElement): Scene {
  const g = canvas.getContext('2d', { alpha: false })!
  const { width: w, height: h } = canvas
  const unit = Math.min(w * 0.3, h * 0.44) / 120
  const water = Math.round(h * 0.54)
  const tall = 78 * unit
  const wide = 120 * unit
  const moons = layer(wide, tall)
  const nameScale = wide * 1.5 / NAME_W
  const name = layer(NAME_W * nameScale, NAME_H * nameScale)
  name.setTransform(nameScale, 0, 0, nameScale, 0, 0)
  name.fillStyle = '#fff'
  name.fill(NAME)
  const nameTop = Math.round(34 * unit)
  const slice = Math.max(1, Math.round(h / 540))

  const draw = (t: number) => {
    const ups = [rise(FIRST - 0.04, 1.15, t), rise(SECOND - 0.04, 1.15, t)]
    const light = clamp(0.95 * swell(t, FIRST, 0.55) + 0.85 * swell(t, SECOND, 0.7)) * 0.62 + 0.2 * smooth(FIRST, SECOND, t)
    // It comes from the first moon, then from both.
    const lit = w / 2 - 28 * unit * (1 - smooth(SECOND - 0.05, SECOND + 0.5, t))
    const settle = smooth(1.35, 2.35, t)
    g.globalAlpha = 1
    g.fillStyle = '#000'
    g.fillRect(0, 0, w, h)

    // Light on the air above the water, then a little of it on the water.
    if (light > 0.004) {
      const reach = Math.min(w * 0.46, h * 0.72)
      const air = g.createRadialGradient(lit, water - 20 * unit, 0, lit, water - 20 * unit, reach)
      air.addColorStop(0, `rgba(196,212,236,${0.8 * light})`)
      air.addColorStop(0.35, `rgba(150,172,206,${0.3 * light})`)
      air.addColorStop(1, 'rgba(120,145,185,0)')
      g.fillStyle = air
      g.fillRect(lit - reach, water - 20 * unit - reach, reach * 2, reach + 20 * unit)
      g.save()
      g.translate(lit, water)
      g.scale(1, 0.34)
      g.translate(-lit, 20 * unit - water)
      g.globalAlpha = 0.55
      g.fillRect(lit - reach, water - 20 * unit, reach * 2, reach)
      g.restore()
    }

    // The two moons, cut off by the water.
    moons.setTransform(1, 0, 0, 1, 0, 0)
    moons.clearRect(0, 0, moons.canvas.width, moons.canvas.height)
    MOONS.forEach((moon, i) => {
      if (ups[i] <= 0) return
      moons.setTransform(unit, 0, 0, unit, 0, (-26 + (1 - ups[i]) * 76) * unit)
      const face = moons.createLinearGradient(0, 32, 0, 104)
      const low = Math.round(150 + 105 * smooth(0.1, 1.3, t - (i ? SECOND : FIRST)))
      face.addColorStop(0, '#fff')
      face.addColorStop(1, `rgb(${low},${low},${Math.min(255, low + 6)})`)
      moons.fillStyle = face
      moons.fill(moon)
    })
    const left = Math.round((w - wide) / 2)
    g.drawImage(moons.canvas, left, water - moons.canvas.height)

    // Rings go out over the water from each swell.
    g.save()
    g.beginPath()
    g.rect(0, water, w, h - water)
    g.clip()
    g.strokeStyle = '#dfe8f6'
    g.lineWidth = Math.max(1, h / 900)
    for (const at of [FIRST, SECOND]) for (let ring = 0; ring < 3; ring++) {
      const age = t - at - ring * 0.16
      if (age <= 0 || age > 1.9) continue
      const out = 1 - Math.pow(1 - age / 1.9, 2.2)
      g.globalAlpha = 0.55 * (1 - age / 1.9) ** 1.6 / (1 + ring * 0.6)
      g.beginPath()
      g.ellipse(w / 2, water, wide * 0.35 + out * w * 0.44, (wide * 0.35 + out * w * 0.44) * 0.17, 0, 0, Math.PI)
      g.stroke()
    }
    g.restore()

    // What the water shows, line by line: the moons, and out of them the name.
    const rough = (0.25 + 1.0 * swell(t, FIRST, 0.5) + 1.1 * swell(t, SECOND, 0.65)) * unit * 6
    const mirror = moons.canvas.height
    for (let y = 0; y < mirror; y += slice) {
      const depth = y / mirror
      const show = (1 - depth) * 0.42 * (1 - settle * 0.86)
      if (show < 0.01) break
      const gap = Math.sin(y / slice * 0.9 - t * 9) * 0.5 + 0.5
      g.globalAlpha = show * (0.45 + 0.55 * gap)
      const shift = Math.sin(y * 0.16 / unit - t * 10) * rough * (0.3 + depth) + Math.sin(y * 0.41 / unit + t * 6) * rough * 0.35 * depth
      g.drawImage(moons.canvas, 0, mirror - y - slice, wide, slice, left + shift, water + y + 1, wide, slice)
    }
    const come = smooth(1.3, 2.2, t)
    if (come > 0) {
      const loose = Math.pow(1 - clamp((t - 1.3) / 1.15), 2) * unit * 15
      const { width: nw, height: nh } = name.canvas
      const nx = Math.round((w - nw) / 2)
      if (loose < 0.2) {
        g.globalAlpha = come
        g.drawImage(name.canvas, nx, water + nameTop)
      } else for (let y = 0; y < nh; y += slice) {
        const wave = Math.sin(y * 0.3 / unit - t * 8)
        g.globalAlpha = clamp(come * (1 - 0.6 * (1 - come) * (0.5 + 0.5 * Math.sin(y / slice * 1.7 + t * 5))))
        g.drawImage(name.canvas, 0, y, nw, slice, nx + wave * loose, water + nameTop + y, nw, slice)
      }
    }

    // The line of the water, drawn out from the middle.
    const half = w * 0.42 * rise(0.02, 1.5, t)
    if (half > 1) {
      const line = g.createLinearGradient(w / 2 - half, 0, w / 2 + half, 0)
      line.addColorStop(0, 'rgba(255,255,255,0)')
      line.addColorStop(0.5, `rgba(255,255,255,${0.5 + 0.5 * light})`)
      line.addColorStop(1, 'rgba(255,255,255,0)')
      g.globalAlpha = 1
      g.fillStyle = line
      g.fillRect(w / 2 - half, water, half * 2, Math.max(1, Math.round(h / 720)))
    }
  }
  return { draw }
}

/** The track, ready to begin. Never more than a moment's wait, and without it when there is no sound to be had. */
async function sound(): Promise<{ context: AudioContext, source: AudioBufferSourceNode, volume: GainNode } | undefined> {
  try {
    const bytes = Uint8Array.from(atob(track.slice(track.indexOf(',') + 1)), c => c.charCodeAt(0))
    const context = new AudioContext()
    const buffer = await context.decodeAudioData(bytes.buffer)
    if (context.state !== 'running') await context.resume()
    const source = context.createBufferSource()
    const volume = context.createGain()
    volume.gain.value = 0.7
    source.buffer = buffer
    source.connect(volume).connect(context.destination)
    source.onended = () => void context.close().catch(() => {})
    return { context, source, volume }
  } catch {
    return undefined
  }
}

/**
 * Plays it in `splash`. `begun` is told when the clock starts. Any key or click ends it (`skip`), and so does the
 * splash's own removal.
 */
export function playIntro(splash: HTMLElement, begun: () => void, skip: () => void): void {
  const canvas = document.createElement('canvas')
  canvas.className = 'boot-splash-intro'
  splash.classList.add('has-intro')
  splash.append(canvas)
  let picture: Scene
  let size = ''
  const fit = () => {
    // The page's zoom may be set while it plays: the same window keeps the same picture.
    const [wide, high] = [innerWidth * devicePixelRatio, innerHeight * devicePixelRatio]
    const scale = Math.min(1, 1600 / wide)
    const next = `${Math.round(wide * scale / 8)}x${Math.round(high * scale / 8)}`
    if (next === size) return
    size = next
    canvas.width = Math.round(wide * scale)
    canvas.height = Math.round(high * scale)
    picture = scene(canvas)
  }
  fit()
  picture!.draw(0)

  let now: (() => number) | undefined
  let stop = () => {}
  const frame = () => {
    if (!splash.isConnected) return
    const t = now!()
    fit()
    picture.draw(t)
    if (t < 4) requestAnimationFrame(frame)
  }
  const start = (clock: () => number) => {
    if (now || !splash.isConnected) return
    now = clock
    begun()
    requestAnimationFrame(frame)
  }
  const silent = () => { const from = performance.now(); start(() => (performance.now() - from) / 1000) }
  const wait = window.setTimeout(silent, 700)
  void sound().then(played => {
    clearTimeout(wait)
    if (!played) { silent(); return }
    if (now || !splash.isConnected) { void played.context.close().catch(() => {}); return }
    const { context, source, volume } = played
    const from = context.currentTime + 0.03
    source.start(from)
    stop = () => {
      volume.gain.setTargetAtTime(0, context.currentTime, 0.05)
      try { source.stop(context.currentTime + 0.3) } catch { /* ended */ }
    }
    // Heard a little after it is played. A device that stands still must not hold the picture.
    const late = Math.min(0.2, context.outputLatency || context.baseLatency || 0)
    const began = performance.now()
    start(() => {
      const heard = context.currentTime - from - late
      const passed = (performance.now() - began) / 1000 - 0.03 - late
      return Math.max(0, Math.abs(heard - passed) > 0.12 ? passed : heard)
    })
  })

  const end = (event: Event) => {
    event.preventDefault()
    event.stopPropagation()
    removeEventListener('keydown', end, true)
    stop()
    if (!now) silent()
    skip()
  }
  addEventListener('keydown', end, true)
  splash.addEventListener('pointerdown', end)
  // The keys are the launcher's again as soon as it shows.
  new MutationObserver((_, watch) => {
    if (splash.isConnected && !splash.classList.contains('is-leaving')) return
    watch.disconnect()
    removeEventListener('keydown', end, true)
  }).observe(splash.parentElement!, { childList: true, subtree: true, attributes: true, attributeFilter: ['class'] })
}
