/**
 * Moonshine: four consoles, one click each.
 *
 * Each has a settings profile of its own by its name. Picking one goes to that profile, made the first time from the
 * one in use, and puts the picture there to what the console has: every picture setting back to the game's own for it,
 * at the console's resolution inside (720p on Series S, 1440p on the others), with DLSS or the game's own upscaler (TAAU) to the size it puts out. What belongs
 * to the player's screen, hands and overlay is left alone. The profile that was in use keeps all it had.
 */
import { pictureFilters, proSettings, applyPreset, clearPresetHistory, type GraphicsPreset } from './graphics-presets'
import { activeConsole, consoles, pcPresets } from './console-names'
import { t } from './i18n'
import { editProfile, profileEditBlocked } from './profiles'
import { isBusyProcess, isNvidiaGpu, settingValue } from './render'
import { state } from './state'
import type { Hardware, Values } from './types'

export { activeConsole, consoles, pcPresets }

// The player's own: their screen, hands and overlay. Not gamma: it is most of how the world's colours look, and the
// consoles' is 15 (2.4). HUD colours are the same as a console's at any gamma.
const mine = /^(?:panel_|controller_|hdr|left_stick_|right_stick_|menu_scale$|overlay_opacity$|perf_alerts$|frame_rate$|frame_pacing$|display_mode$|sync_interval$|rain_fix$|first_person)/
// On PC the looks that are a matter of taste are theirs too. (Not the overlay and the lens flare: those are for Custom.)
const taste = /^(?:gamma$|motion_blur|depth_of_field$|vignette$|aim_vignette$|dark_edges$|heat_haze$|color_filter$|upscaler_sharpen)/
const theirs = (key: string, pc: boolean) => mine.test(key) || pc && taste.test(key)
const held = ['console', 'resolution', 'aspectRatio', 'ultrawide', 'mipBias', 'dlssPreset']
const isPc = (id: string | undefined) => pcPresets.some(p => p.id === id)

export interface Tuning { upscaler: 'dlss' | 'fsr' | 'off'; mode: string; output: string }

/**
 * How this PC gets to the console's picture. The pixels rendered inside are the same on every PC.
 * The card decides what sharpens them, except where the console has the game's own do it.
 */
export function tuning(id: string, nvidia: boolean): Tuning {
  const upscaler = nvidia ? 'dlss' : 'fsr'
  // As the console: 720p inside, 1080p out, on any PC.
  if (id === 'series-s') return { upscaler, mode: 'quality', output: '1920x1080' }
  // As the console: the game's own upscaler (TAAU) draws two thirds of the output's width and height on every console, so
  // 1440p inside is 4K out, which the screen then shows at its own size. (At 1440p out it would draw 960p.)
  // PS5 Pro has the same pixels inside and its own upscaler (PSSR) to 4K. That was DLSS or FSR here, which keep the grain
  // of soft shadows as detail: they boiled under cars. The game's own blurs it, as on the other two.
  return { upscaler: 'off', mode: 'quality', output: '3840x2160' }
}

/** The one to start with, by how much memory the card has. */
export function suggestedConsole(hardware: Hardware | null | undefined): string {
  const gb = (hardware?.vramBytes ?? 0) / 2 ** 30
  return gb >= 15 ? 'ps5-pro' : gb >= 11 ? 'series-x' : 'series-s'
}

/** The PC preset to start with, likewise. */
export function suggestedPc(hardware: Hardware | null | undefined): string {
  const gb = (hardware?.vramBytes ?? 0) / 2 ** 30
  return gb >= 15 ? 'pc-ultra' : gb >= 11 ? 'pc-high' : gb >= 7 ? 'pc-medium' : 'pc-low'
}

/** The size put out: the preset's lines, or as near as the screen's shape and size allow. */
export function pcOutput(lines: number, hardware: Hardware | null | undefined, sizes: readonly string[]): string {
  const width = hardware?.displayWidth || 0, height = hardware?.displayHeight || 0
  const fallback = lines >= 2160 ? '3840x2160' : lines >= 1440 ? '2560x1440' : '1920x1080'
  if (!width || !height) return fallback
  const fits = sizes.map(size => size.split('x').map(Number)).filter(([w, h]) =>
    // (1200 lines of a 16:10 screen are a 1080 one's.)
    w <= width && h <= Math.min(height, lines * 1.12) && Math.abs(w / h - width / height) < 0.04)
  const best = fits.sort((a, b) => b[1] - a[1] || b[0] - a[0])[0]
  return best ? best.join('x') : height < lines ? '1280x720' : fallback
}

/**
 * The PC presets. What fits which card is by the launcher's own VRAM estimate (budget.ts), so that each leaves room on the
 * card it is for. Frames are generated 2x where that fits: not on a 6 GB card, which has nothing left for it.
 */
export function pcEdit(id: string, values: Values, nvidia: boolean, hardware: Hardware | null | undefined, sizes: readonly string[]): GraphicsPreset {
  const preset = pcPresets.find(p => p.id === id)!
  const output = pcOutput(preset.lines, hardware, sizes)
  const lines = Number(output.split('x')[1])
  const vram = hardware?.vramBytes ?? 0
  const small = vram > 0 && vram < 7 * 2 ** 30
  const settings: Values = {}
  for (const key of Object.keys(values)) if (!theirs(key, true)) settings[key] = 'default'
  Object.assign(settings, {
    'pc-low': { upscaler_mode: 'performance', texture_detail: small ? '2 levels down' : '1 level down', draw_scale: '70%',
      crowd_density: '50%', traffic_density: '50%', big_detail: '1x', directional_shadow_quality: 'low' },
    'pc-medium': { upscaler_mode: 'quality', texture_detail: 'full', draw_scale: '90%', crowd_density: '75%', traffic_density: '75%', big_detail: '1x' },
    'pc-high': { upscaler_mode: lines > 1250 ? 'quality' : 'ultra quality', texture_detail: 'full', draw_scale: '100%',
      crowd_density: '100%', traffic_density: '100%', big_detail: '1.5x' },
    'pc-ultra': { ...proSettings, motion_blur_scale: undefined, reflection_quality: 'high', lighting_quality: 'high',
      upscaler_mode: lines > 1700 ? 'balanced' : 'ultra quality', texture_detail: 'full', draw_scale: '100%',
      crowd_density: '100%', traffic_density: '100%', big_detail: '2x' },
  }[id])
  delete (settings as Record<string, string | undefined>).motion_blur_scale
  Object.assign(settings, {
    upscaler: nvidia ? 'dlss' : 'fsr',
    frame_generation: small ? 'off' : '2x',
    // NVIDIA's own runs on RTX 40 and 50. AMD's runs on every card.
    frame_generator: nvidia && ['ada', 'blackwell'].includes(hardware?.arch ?? '') ? 'dlss' : 'fsr',
    reflex: nvidia ? 'on' : 'off', frame_warp: 'off', neural_rendering: 'off', ray_reconstruction: 'off',
  })
  return {
    launch: {
      console: id === 'pc-low' || id === 'pc-medium' ? 'series-s' : 'series-x', resolution: output, ultrawide: false, mipBias: null,
      dlssPreset: 'default', streamBudget: id === 'pc-low' && small ? 1800 : null,
    },
    settings,
  }
}

/** Once, as a PC preset is made: no cap on its frames, and the game's own look, whatever Custom had. After that they are the player's. */
function pcStart(edit: GraphicsPreset): GraphicsPreset {
  // VSync counts generated frames too: on a 60 Hz screen it left 30 real ones.
  const on = (state.config.launch.engineOn ?? []).filter(key => key === 'LARP_BOOST')
  return { launch: { ...edit.launch, vsync: false, engineOn: on }, settings: { ...edit.settings, ...Object.fromEntries(pictureFilters.map(key => [key, 'default'])), frame_rate: 'unlimited' } }
}

/** Once, as a console is made in the public version, which holds them all to 30: at that rate without VSync a tear stands in nearly the same place. */
function consoleStart(edit: GraphicsPreset): GraphicsPreset {
  return state.boot?.publicVersion ? { ...edit, launch: { ...edit.launch, vsync: true } } : edit
}

const resolutions = () => state.definitions.get('resolution')?.choices ?? []

/** What `id` puts in on this PC. */
function editOf(id: string): GraphicsPreset {
  return isPc(id) ? pcEdit(id, state.values, isNvidiaGpu(), state.hardware, resolutions()) : consoleEdit(id, state.values, isNvidiaGpu())
}

/** What picking `id` puts in, over `values`: those not named go back to the game's own. */
export function consoleEdit(id: string, values: Values, nvidia: boolean): GraphicsPreset {
  const tuned = tuning(id, nvidia)
  const settings: Values = {}
  for (const key of Object.keys(values)) if (!mine.test(key)) settings[key] = 'default'
  if (id === 'ps5-pro') Object.assign(settings, proSettings)
  Object.assign(settings, {
    upscaler: tuned.upscaler, upscaler_mode: tuned.mode,
    // As the console, its pop-in too: farther is for PC.
    big_detail: '1x',
    frame_generation: 'off', frame_warp: 'off', neural_rendering: 'off', ray_reconstruction: 'off', reflex: 'off',
  })
  return {
    launch: { console: id === 'series-s' ? 'series-s' : 'series-x', resolution: tuned.output, ultrawide: false, mipBias: null, dlssPreset: 'default' },
    settings,
  }
}

/** Whether the preset in use decides `key`, so nothing else may. */
export function presetHolds(key: string): boolean {
  const active = activeConsole()
  return !!active && (held.includes(key) || isPc(active.id) && key === 'streamBudget' || state.definitions.has(key) && !theirs(key, isPc(active.id)))
}

/** What the card says: "1080p", "1440p to 4K", and what sets PS5 Pro apart. */
export function describeConsole(id: string): string {
  const pc = pcPresets.find(p => p.id === id)
  if (pc) {
    const lines = pcOutput(pc.lines, state.hardware, resolutions()).split('x')[1]
    return t(pc.gb === 16 ? '{0}, 16 GB and up' : '{0}, {1} GB cards', Number(lines) > 2000 ? '4K' : lines + 'p', pc.gb)
  }
  if (id === 'series-s') return '1080p'
  if (id === 'ps5-pro') return t('1440p to 4K, richer lighting')
  return t('{0} to 4K', consoles.find(c => c.id === id)?.inside ?? '')
}

/** Puts the preset in use back in full: after a new card, or an edit made anywhere else. */
export function keepPreset(): void {
  const active = activeConsole()
  if (!active || consolesLocked()) return
  const edit = editOf(active.id)
  const launch = state.config.launch as unknown as Record<string, unknown>
  if (Object.entries(edit.launch).some(([key, value]) => (launch[key] ?? null) !== value) ||
      Object.entries(edit.settings).some(([key, value]) => settingValue(key) !== value)) applyPreset(edit)
}

const LAST = 'moonshine-own-profile'

/** The player's own profile: the one in use before a console was picked. */
export function ownProfile(): string {
  const names = Object.keys(state.config.profiles)
  const own = names.filter(name => ![...consoles, ...pcPresets].some(c => c.name === name))
  let last: string | null = null
  try { last = localStorage.getItem(LAST) } catch { /* Only a convenience. */ }
  return last && own.includes(last) ? last : own.find(name => name !== 'Default') ?? 'Default'
}

export function consolesLocked(): boolean {
  return state.hardwarePending || !state.settingsLoaded || isBusyProcess() || profileEditBlocked()
}

// Setup can end while shaders are still being prepared, and a preset can't be picked until that is done.
let starting = false
export function startWithSuggested(): void {
  starting = !activeConsole()
}

export function pickStart(): void {
  if (starting && !consolesLocked() && state.hardware) void pickConsole(suggestedConsole(state.hardware))
}

export async function pickConsole(id: string): Promise<void> {
  if (consolesLocked()) return
  starting = false
  const before = state.config.activeProfile
  if (id === 'own') {
    if (activeConsole()) await editProfile({ kind: 'select', name: ownProfile() })
    return
  }
  const pick = [...consoles, ...pcPresets].find(c => c.id === id)
  if (!pick) return
  if (!activeConsole()) try { localStorage.setItem(LAST, before) } catch { /* As above. */ }
  const known = Object.hasOwn(state.config.profiles, pick.name) || before === pick.name
  if (before !== pick.name) {
    await editProfile({ kind: known ? 'select' : 'create', name: pick.name })
    // Not there: the edit has said why. Nothing of the player's own is touched.
    if (state.config.activeProfile !== pick.name) return
  }
  clearPresetHistory()
  const edit = editOf(id)
  applyPreset(known ? edit : isPc(id) ? pcStart(edit) : consoleStart(edit), t('Playing as {0}', pick.name))
}
