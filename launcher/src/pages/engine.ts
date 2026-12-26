import { invoke } from '@tauri-apps/api/core'
import { setNotice } from '../feedback'
import { t } from '../i18n'
import { saveConfig } from '../persistence'
import { tx } from '../render'
import { state } from '../state'
import { type Page } from '../views'

/** `part`: the heading a rule is under, where a tab has headings. */
type Rule = { part?: string; key: string; label: string; about: string; startsOff?: boolean }

// Every rule is on unless listed in `engineOff` (config.rs, ENGINE_RULES).
export const engineRules: { title: string; about: string; rules: Rule[] }[] = [
  { title: 'Experiments', about: 'For testing, and a few things that are not for everyone.', rules: [
    { key: 'LARP_DRIVE_BENCH', label: 'Self-driving test', startsOff: true,
      about: 'The game loads by itself, sets the clock to noon and flies the same 4.7 km loop twice, so every test covers the same road. About 10 minutes, hands off. Your player is moved around the city, so back up your saves first and turn this off to play.' },
    { key: 'LARP_RAIN_NOW', label: 'Rain test', startsOff: true,
      about: 'A storm rolls in about a minute after you are free to walk around, stays for about five minutes, then the weather goes on by itself. Shows that rain works. Not during a self-driving test.' },
    { key: 'LARP_CHANGED_TURNS', label: 'Size-down test', startsOff: true,
      about: 'For a self-driving run, not for play. Every few seconds the game sends your graphics card only the data that changed, not all of it again. It also counts how many draws repeat from frame to frame. Watch for broken shapes or flicker. The log has the results.' },
    { key: 'LARP_AMER_TURNS', label: 'New shaders test', startsOff: true,
      about: 'For a self-driving run, not for play. Every few seconds the game swaps to shaders from the Amer fork for car paint, main lighting, leaves and fences, people and fog, then back. The first start compiles both. Watch for anything that blinks, goes black or disappears. The log says what it saves.' },
    { key: 'LARP_GUARDS', label: 'Crash guards', startsOff: true,
      about: 'Seven fixes for rare crashes in the game itself. Off because runs with them froze for a moment more often. Try them if the game keeps crashing.' },
    { key: 'LARP_TREE_FIND', label: 'Aim test', startsOff: true,
      about: 'To find what the game says of trees, for their ray traced shadows. Point the middle of the screen at a shadow in the sun. A number shows at the top, and the log gets what throws it. Needs Ray-traced sun shadows on High. Turn it off again after.' },
    { key: 'LARP_LOOK', label: 'Look for wasted VRAM', startsOff: true,
      about: 'Starts off. Changes nothing in the game. Twice a minute it writes to the log which pictures sit unused, which could share memory, and what is stored twice.' },
    { key: 'LARP_CARD_TIMES', label: 'Time every GPU step', startsOff: true,
      about: 'Starts off. Logs what your graphics card spends each frame on. It costs some speed, so turn it off again after testing.' },
    { key: 'LARP_COLLECT', label: 'Save shaders for rewriting', startsOff: true,
      about: 'Starts off. After 90 seconds in the world it saves the shaders you used into one file on your PC, so faster ones can be written by hand. The file holds parts of the game, so do not share it publicly. Expect one hitch.' },
    { key: 'LARP_LOCK_30', label: 'Locked 30', startsOff: true,
      about: 'A frame every 33 ms, evenly spaced, with the full picture. What the consoles aim for. Lets the game run ahead by itself.' },
    { key: 'LARP_DLSS_STABILISE', label: 'Clean up DLSS grain', startsOff: true,
      about: 'Smooths the sandy speckle DLSS leaves on cars and wet roads. From LarpCity. Costs a little graphics card time and about 50 MB of VRAM. Only works with DLSS, not with Ray Reconstruction. If moving things leave trails, turn it off.' },
  ] },
  { title: 'Permanent', about: 'Tested, and on from the start. Leave these on. Turn one off only to find what causes a problem.', rules: [
    { part: 'Shared memory', key: 'LARP_STEADY', label: 'Stop texture shuffling',
      about: 'Keeps the engine from moving and blurring textures over and over to free VRAM it can’t get back.' },
    { part: 'Shared memory', key: 'LARP_BREATHING_BUDGETS', label: 'Let go when VRAM is overfull',
      about: 'When the card holds more than Windows gives it, the game keeps fewer far and unused things until there is room again. Does nothing on a card with room.' },
    { part: 'Frame pipeline', key: 'LARP_CARD_AWAKE', label: 'Keep the card awake',
      about: 'In menus and on black screens an NVIDIA card slows down and wakes up late, which stutters. This keeps it up for at most three minutes. From Tequila.' },
    { part: 'Frame pipeline', key: 'LARP_QUICK_SHADERS', label: 'Quicker shaders',
      about: 'Seven of the game’s shaders, rewritten to cost the graphics card less for the same picture. NVIDIA only. From Tequila.' },
    { part: 'Game code', key: 'LARP_HOLD_DISTANCE', label: 'Hold the draw distance',
      about: 'The game forgets the Draw distance setting for objects each time a world loads. This puts it back. From LMB and Tequila.' },
    { part: 'Shared memory', key: 'LARP_SHELF', label: 'Keep idle geometry in RAM',
      about: 'For cards under 13 GB. Moves 3D models nothing is drawing into RAM, more or less of them to suit your card and PC.' },
    { part: 'Shared memory', key: 'LARP_TIDY', label: 'Pack geometry tighter',
      about: 'For cards under 13 GB. Keeps 3D models in small blocks and closes the gaps between them, so less VRAM sits empty.' },
    { part: 'Shared memory', key: 'LARP_SHARED_CORNERS', label: 'Store shared corners once',
      about: 'Keeps each corner of the ray traced scene once instead of once for every triangle that touches it.' },
    { part: 'Shared memory', key: 'LARP_ALLOCATOR_RESETS', label: 'Recycle command memory',
      about: 'Gives back the memory the graphics driver keeps from busy scenes, which otherwise only grows.' },
    { part: 'Shared memory', key: 'LARP_POOL_SQUEEZE', label: 'Pack render targets tighter',
      about: 'Frees up to 240 MB on cards under 10 GB. Turn it off if water shows blue or cyan patches.' },
    { part: 'Shared memory', key: 'LARP_RT_COMPACT_PREBUILT', label: 'Shrink ray tracing data',
      about: 'Has crashed some RTX 50 cards. If the graphics driver crashes, it stays off from the next start.' },
    { part: 'Shared memory', key: 'LARP_CLAIM', label: 'Hold VRAM for the game',
      about: 'Tells Windows what the game needs, so browsers and other apps give up VRAM first.' },
    { part: 'Shared memory', key: 'LARP_RESIDENCY_IDLE_LOW', label: 'Pick what Windows moves first',
      about: 'Marks idle textures, so if VRAM still runs out Windows takes those and not the ones on screen.' },
    { part: 'Shared memory', key: 'LARP_CLEAN_START', label: 'Clean RAM when you press Play',
      about: 'From Hoptimode. Moves idle memory of your other apps out of the way before the game starts. Nothing is closed or deleted.' },
    { part: 'Shared memory', key: 'LARP_IDLE_TARGETS', label: 'Move unused images out of VRAM',
      about: 'When VRAM is full, Windows moves images nothing has used for 10 seconds to RAM first, so faraway textures stay sharp for longer. Nothing is deleted. Turn it off if shadows or reflections hitch as they come back.' },
    { part: 'Shared memory', key: 'LARP_MEMORY_AHEAD', label: 'Get VRAM ready early',
      about: 'Asks for the next block of VRAM before it is needed, so a frame does not wait for it. Stops when VRAM runs short.' },
    { part: 'Frame pipeline', key: 'LARP_HEAP_PASS_HELPERS', label: 'Share the work of drawing a weapon',
      about: 'Raising a gun updates thousands of small GPU records at once. Several threads do it, not one.' },
    { part: 'Frame pipeline', key: 'LARP_SKIP_AIM_PREFETCH', label: 'Load less while aiming',
      about: 'The game grabs extra scenery when you aim. This leaves it out. Turn it off if things pop in while you aim.' },
    { part: 'Frame pipeline', key: 'LARP_STEADY_SYNC', label: 'Steady VSync',
      about: 'Stops the picture freezing for a moment when your frame rate dips. Works with VSync on and frame generation off.' },
    { part: 'Frame pipeline', key: 'LARP_SUBMIT_AHEAD', label: 'Submit on a separate thread',
      about: 'The game keeps going while finished GPU work is handed over.' },
    { part: 'Frame pipeline', key: 'LARP_QUEUE_COALESCE', label: 'Merge GPU submissions', about: 'Sends neighbouring batches to the card together.' },
    { part: 'Frame pipeline', key: 'LARP_STRIPED_SWEEP', label: 'Spread out cleanup', about: 'Splits descriptor cleanup into small steps so it does not land in one frame.' },
    { part: 'Frame pipeline', key: 'LARP_UPLOAD_TAILS', label: 'Fill upload buffers', about: 'Uses the space left at the end of upload buffers, which saves RAM.' },
    { part: 'Frame pipeline', key: 'LARP_TEXTURE_AT_CACHE', label: 'Remember texture lookups', about: 'Skips repeated searches for the same texture.' },
    { part: 'Frame pipeline', key: 'LARP_TEXTURE_LEAK_FIX', label: 'Fix the small texture leak', about: 'The game never gives back some small textures it makes. This has it use its own memory for them, which it does clean up.' },
    { part: 'Frame pipeline', key: 'LARP_CBV_SCRATCH_REUSE', label: 'Reuse draw constants', about: 'Keeps one work area for shader constants instead of making one per draw.' },
    { part: 'Frame pipeline', key: 'LARP_TEXTURE_HELP', label: 'Textures shared out',
      about: 'When textures have not been unpacked in time, several threads unpack them instead of the one that sends frames. Meant to shorten the worst hitches. The picture should not change.' },
    { part: 'Frame pipeline', key: 'LARP_VIEWS_AHEAD', label: 'Buffers checked early',
      about: 'A side thread checks the buffers the frame will need before the frame asks, so fewer threads stand waiting. Meant to shorten stutters, most of all on slower processors. The picture should not change.' },
    { part: 'Frame pipeline', key: 'LARP_QUEUE_GUARD', label: 'NVIDIA crash guard', about: 'Keeps other work off the graphics card for the moment a frame is handed to the screen. Meant to stop a known crash inside the NVIDIA driver.' },
    { part: 'Frame pipeline', key: 'LARP_DRIVE_STREAM', label: 'Faster loading while driving',
      about: 'From Vodka 0.9.1. Textures load in the order the game asks for them, so less arrives late at speed. Turn it off if driving stutters more.' },
    { part: 'Frame pipeline', key: 'LARP_LEAN_DRAWS', label: 'Lighter draws',
      about: 'Less processor work for every object drawn. The picture does not change. Switching it prepares the shaders again.' },
    { part: 'Frame pipeline', key: 'LARP_CARD_FIRST', label: 'Game first on the graphics card',
      about: 'Asks Windows to put the game ahead of the desktop, browsers and other apps on the graphics card. Other windows may feel slower while you play.' },
    { part: 'Frame pipeline', key: 'LARP_SNAPSHOT_SCATTER', label: 'Small copies in one go',
      about: 'From Vodka 0.9.1. Thousands of tiny copies a frame become a few jobs on the graphics card. The picture should not change.' },
    { part: 'Frame pipeline', key: 'LARP_HEAP_DIRECT', label: 'Descriptors straight to VRAM',
      about: 'The lists that tell the graphics card what to use are written straight into its memory instead of in thousands of small copies a frame. Tested on an RTX 5060: 0.5 ms a frame faster, and the slowest frames went from 17 to 20 FPS. Needs Resizable BAR and Windows 11 24H2.' },
    { part: 'Frame pipeline', key: 'LARP_CARD_PACE', label: 'Frames at the card\'s pace',
      about: 'A frame is not let out sooner than the graphics card can finish it, so they come more evenly. Tested on an RTX 5060: the time from one frame to the next jumped about half as much.' },
    { part: 'Frame pipeline', key: 'LARP_LAZY_WAITS', label: 'Lazy waits',
      about: 'Stops the graphics card only when something needs the data, not at every wait the game asks for. Turn it off if things flicker.' },
    { part: 'Frame pipeline', key: 'LARP_HELP', label: 'Frame thread helps out',
      about: 'The thread that sends frames to the graphics card helps translate them when the others are all busy, and does not sleep. Meant for dips in heavy traffic.' },
    { part: 'Frame pipeline', key: 'LARP_CARRIERS', label: 'Share command lists',
      about: 'Work for the graphics card is packed into fewer, bigger lists.' },
    { part: 'Picture and sound', key: 'LARP_D16_BIAS', label: 'Console shadow offset',
      about: 'Gives shadows the same small offset the console does, which keeps squares and speckles off lit surfaces.' },
    { part: 'Picture and sound', key: 'LARP_LEAFY_SHADOWS', label: 'Leaves in tree shadows',
      about: 'With Ray-traced sun shadows the game treats a tree as one solid shape. This lets the sun through between made-up leaves. It does nothing without Ray-traced sun shadows.' },
    { part: 'Picture and sound', key: 'LARP_STEADY_LAMPS', label: 'Steady lamp shadows',
      about: 'Ray-traced shadows of street lamps and headlights crawl at their edges, because the game evens them out over three frames only. This makes it eight. It does nothing without Ray-traced local shadows above Low.' },
    { part: 'Picture and sound', key: 'LARP_EVEN_NOISE', label: 'No stripes under lamps',
      about: 'At night the game leaves fine slanted stripes on cars and other things a lamp shines on, with Ray-traced local shadows on Low and above. This evens them out. The first start after switching prepares a few shaders again.' },
    { part: 'Picture and sound', key: 'LARP_CALM_ROAD', label: 'Calmer concrete roads',
      about: 'From Vodka 0.9.1. Reads the grooves in concrete at the sharpness 720p can show, so they shimmer less and headlights leave no rings. The first start after switching prepares a few shaders again.' },
    { part: 'Picture and sound', key: 'LARP_DRY_ECHO', label: 'Full sound with echo',
      about: 'In places that echo, plays the sound itself along with its echo. Try it if engines, horns or voices sound hollow in tunnels and garages. If they sound doubled or too loud, turn it off.' },
    { part: 'Picture and sound', key: 'LARP_LEAVES', label: 'Handwritten leaf shaders',
      about: 'Two shaders for leaves and plants, written by hand to do about a quarter less work. NVIDIA only. If plants turn red, black or flicker, turn it off.' },
    { part: 'Game code', key: 'LARP_GAME_SPIN', label: 'Quieter waiting', about: 'Game threads that wait for each other stop fighting over the same memory, so the busy one finishes sooner.' },
    { part: 'Game code', key: 'LARP_GAME_MARKS', label: 'Skip repeated texture marks', about: 'The game marks textures as in use thousands of times. This writes a mark only when it is not there yet.' },
    { part: 'Game code', key: 'LARP_WORKER_ORDER', label: 'Do not sleep through work', about: 'A worker thread could go to sleep just as a new job arrived. Now it looks once more first.' },
    { part: 'Game code', key: 'LARP_STEADY_CULL', label: 'Steady detail nearby', about: 'Fixes a rounding error that made plants and small things near you drop out for single frames.' },
    { part: 'Game code', key: 'LARP_LOAD_GUARDS', label: 'Loading crash guards', about: 'Three guards against crashes while the world loads.' },
    { part: 'Game code', key: 'LARP_SMALL_CONDITIONS', label: 'Short shader conditions', about: 'Yes-or-no checks in some big shaders are written in far fewer steps. The answer is the same. Changing this makes some shaders build again.' },
    { part: 'Game code', key: 'LARP_HERD', label: 'Box in driver work', about: 'The graphics driver rebuilds shaders while you play and can take several processor threads for it. This keeps that work on a small part of your processor, so frames come more evenly.' },
    { part: 'Game code', key: 'LARP_BIG_SHARP', label: 'Big things stay sharp', about: 'When Object distance is below 1, trees, cars and buildings keep the detail they have at 1. Only small things are simplified.' },
    { part: 'Game code', key: 'LARP_CLEAR_CARS', label: 'Cars stay sharp', about: 'Only used when the switch above is off. When Object distance is below 1, cars keep the detail they have at 1. Everything else is simplified as you chose. Takes effect the next time you play.' },
    { part: 'Game code', key: 'LARP_GAME_HALVES', label: 'Game jobs and drawing on separate halves',
      about: 'For Ryzen chips with two 6-core halves, like the 5900X. The game\'s jobs stay on one half and the threads that draw on the other. Tested on a 5900X: about 1.8 ms a frame faster. Other processors are left alone.' },
    { part: 'Game code', key: 'LARP_JOBS', label: 'Faster jobs',
      about: 'Animation, the order things are drawn in, light glows, roads and overlap checks. Every one was tested against the game\'s own code and gave the same answers.' },
    { part: 'Game code', key: 'LARP_PROVEN', label: 'Proven faster shaders',
      about: 'Shaders for hair, cars, scenery and bounced light, written the way that won when they were raced on an RTX 5060. The picture should not change. NVIDIA only. The first start after switching prepares them again.' },
    { part: 'Logs', key: 'LARP_TAP', label: 'Track down hidden VRAM',
      about: 'Logs the VRAM nothing here accounts for, and what might be taking it. It costs almost nothing.' },
    { part: 'Logs', key: 'LARP_STALLS', label: 'Log slow frames',
      about: 'Writes a line to the log when a frame waited too long, and what it waited for.' },
  ] },
]

const startsOff = (key: string) => engineRules.some(group => group.rules.some(rule => rule.key === key && rule.startsOff))
export const isOff = (key: string) => startsOff(key)
  ? !(state.config.launch.engineOn ?? []).includes(key) || (state.config.launch.engineOff ?? []).includes(key)
  : (state.config.launch.engineOff ?? []).includes(key)

/** The groups are the page's tabs. */
export const engineTabs = engineRules.map(group => group.title)

/** Rules the engine turned off by itself after a graphics crash, until someone lets them run again. */
let tripped: string[] = []

function lookForTripped(): void {
  const cacheDir = state.config.paths.cacheDir
  if (!cacheDir) return
  void invoke<string[] | null>('engine_tripped', { cacheDir }).then(found => {
    tripped = found ?? []
    document.querySelectorAll<HTMLElement>('[data-tripped]').forEach(note => { note.hidden = !tripped.includes(note.dataset.tripped!) })
  }, () => { /* Shown as before. */ })
}

const mayTrip = ['LARP_SHELF', 'LARP_RT_COMPACT_PREBUILT']
const trippedNote = (key: string) => mayTrip.includes(key)
  ? `<span class="rule-tripped" data-tripped="${key}"${tripped.includes(key) ? '' : ' hidden'}>${tx('Off since the graphics driver crashed with it on.')}
      <button type="button" data-try-again="${key}">${tx('Try it again')}</button></span>` : ''

function render(): string {
  lookForTripped()
  const group = engineRules.find(item => item.title === state.subTab) ?? engineRules[0]
  const parts = [...new Set(group.rules.map(rule => rule.part))]
  return `<div class="engine-page">
    <div class="page-head"><div><h1>${tx(group.title)}</h1><p>${tx(group.about)}</p></div></div>
    ${parts.map(part => `${part ? `<h2 class="engine-part">${tx(part)}</h2>` : ''}
    <section class="panel">${group.rules.filter(rule => rule.part === part).map(rule => `<label class="rule"><span><strong>${tx(rule.label)}</strong><small>${tx(rule.about)}</small>${trippedNote(rule.key)}</span>
      <span class="switch"><input type="checkbox" id="engine-${rule.key}" data-engine="${rule.key}"${isOff(rule.key) ? '' : ' checked'}>
      <span class="switch-track"></span></span></label>`).join('')}</section>`).join('')}
  </div>`
}

export function wireEngine(app: HTMLElement): void {
  app.addEventListener('click', event => {
    const key = event.target instanceof HTMLElement ? event.target.dataset.tryAgain : undefined
    if (!key) return
    // (The button is in the switch's label.)
    event.preventDefault()
    void invoke('engine_try_again', { cacheDir: state.config.paths.cacheDir, key }).then(() => {
      setNotice(t('It runs again the next time you play. If the driver crashes, it turns itself off again.'))
      lookForTripped()
    }, error => setNotice(String(error)))
  })
  app.addEventListener('change', event => {
    const input = event.target
    if (!(input instanceof HTMLInputElement) || !input.dataset.engine) return
    const key = input.dataset.engine
    // Each list holds what differs from how its rules start.
    const list = startsOff(key) ? 'engineOn' : 'engineOff'
    const changed = new Set(state.config.launch[list] ?? [])
    if (input.checked === startsOff(key)) changed.add(key)
    else changed.delete(key)
    state.config.launch[list] = [...changed]
    // (Left from when it was on from the start.)
    if (startsOff(key)) state.config.launch.engineOff = (state.config.launch.engineOff ?? []).filter(off => off !== key)
    void saveConfig().then(() => {
      if (state.process?.active) setNotice(t('This applies the next time you play.'))
    }, () => { /* saveConfig already reports errors. */ })
  })
}

export const enginePage: Page = { render, restoreFocus: true }
