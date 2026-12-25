//! Moonshine: `LARP_PARTS_TURNS=1`, a race of the ways to write the world's dearest surfaces.
//!
//! `crate::judge` races compute programs by running a dispatch twice; a draw cannot run twice. So [`PICKED`], the pixel
//! programs that cost most on Series S (cars, clothes and other skinned things, terrain, walls, far trees), are written in
//! the [`WAYS`] that change them, and `crate::lab` takes turns, plain frames between. No way changes the picture but for
//! the last bits of a number. (In 4.21 this raced four car paints alone: reads joined gave them nothing.)
//!
//! The frame's time says little about a few programs, so each draw of theirs is timed on the card
//! (`crate::cardzones`) under the turn it was recorded in, and a turn is set against the plain ones beside it. A
//! pipeline counts once all its twins are there, in every kind of turn alike.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use larp_shader::emit::{HostShader, tricks};

use crate::lab::Idea;
use crate::pipeline::Shader;
use crate::plainpaint::{Made, Recipe};

const PICKED: [&str; 12] = [
    "3b8e20bfbc47af72", // VehicleLiveryOffOnlyDeferred: the player's car
    "19acd330dacc8f32", // VehicleLiveryOffDetailMapsOffDeferred_NoDeform
    "2af15279e972b948", // VehicleLiveryOffOnlyDeferred_NoDeform
    "8866d7d19733564c", // VehicleLiveryOffDetailMapsOffDeferred
    "fb93cb23cbe58dc0", // TexturedDeferred: skinned things
    "43e24028d4a1faef", // DeferredTextured
    "b0e293b1b8fa5a77", // DeferredTextured
    "47ec43235084505f", // DeferredTextured
    "d9fcb8a4425fc59b", // DeferredTexturedStdNC: terrain
    "43fc2af1f70920f1", // DeferredTexturedStdNC
    "48e74d16cbfa45e3", // PBR_MATERIAL_STANDARD
    "59b1ba494f18c894", // OctaSLODReZ: flat trees far off
];
/// The ideas, in the order of [`Twins`]'s pipelines, and how each is written.
const IDEAS: [Idea; MANY + 2] =
    [Idea::FreeMath, Idea::ShapedLoops, Idea::MathAndLoops, Idea::JoinedReads, Idea::CarsPlain, Idea::CarsUnseen];
const WAYS: [(u32, &str); MANY] =
    [(tricks::FAST, "free math"), (tricks::LOOPS, "shaped loops"), (tricks::FAST | tricks::LOOPS, "both"), (tricks::JOINED, "joined reads")];
const MANY: usize = 4;
/// Frames a turn needs to count.
const LEAST: u32 = 20;

#[inline]
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_PARTS_TURNS").is_ok_and(|v| v.trim() == "1") || cars())
}

/// `LARP_CAR_TURNS=1`, a race of its own, over the first [`CARS`] of [`PICKED`]: where the time of a car goes. Its pixels
/// painted plain leave out the paint; a depth test nothing passes leaves out all behind the triangles, so what stays is
/// the shaping of the car. (Cars look wrong in one kind of turn and are gone in the other.)
fn cars() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_CAR_TURNS").is_ok_and(|v| v.trim() == "1"))
}

const CARS: usize = 4;

/// The ideas that take turns.
pub(crate) fn ideas() -> &'static [Idea] {
    if cars() { &IDEAS[MANY..] } else { &IDEAS[..MANY] }
}

fn car_twins(recipe: &Recipe, used: &[u8]) -> windows::core::Result<[Option<Made>; MANY]> {
    use windows::Win32::Graphics::Direct3D12::{D3D12_COMPARISON_FUNC_NEVER, D3D12_DEPTH_WRITE_MASK_ZERO};
    let plain = Made::new(crate::plainpaint::make(recipe, crate::plainpaint::PLAIN)?);
    let mut unseen = recipe.clone();
    unseen.depth.DepthEnable = true.into();
    unseen.depth.DepthFunc = D3D12_COMPARISON_FUNC_NEVER;
    unseen.depth.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ZERO;
    unseen.depth.StencilEnable = false.into();
    let unseen = Made::new(crate::plainpaint::make(&unseen, used)?);
    Ok([Some(plain), Some(unseen), None, None])
}

pub(crate) struct Twins {
    pick: usize,
    made: OnceLock<Option<[Option<Made>; MANY]>>,
}

pub(crate) fn pick(hash: &str) -> Option<usize> {
    if !on() {
        return None;
    }
    PICKED.iter().position(|p| *p == hash).filter(|p| !cars() || *p < CARS)
}

static ASKED: AtomicU64 = AtomicU64::new(0);
static MADE: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

type Codes = [Option<Vec<u8>>; MANY];

/// The program written in each of [`WAYS`], if `used` is what the translator makes of this shader now, either way it writes
/// pixel programs. None where a way changes nothing.
fn without(shader: &Shader, used: &[u8]) -> Result<Codes, String> {
    let bare = |mut h: HostShader| {
        let code = std::mem::take(&mut h.dxil);
        (code, h)
    };
    for (linked, lean) in [(true, false), (false, false), (true, true)] {
        let write = |tricks| shader.pixel_with(tricks, linked, lean).map(bare);
        let (code, host) = write(0)?;
        if code != used {
            continue;
        }
        let mut codes: Codes = Default::default();
        for (to, (tricks, what)) in codes.iter_mut().zip(WAYS) {
            let (way, with) = write(tricks)?;
            if with != host {
                return Err(format!("{what}: it binds other things"));
            }
            if way != code {
                *to = Some(way);
            }
        }
        return Ok(codes);
    }
    Err("the pipeline's program is not one the translator makes".into())
}

/// The twins of a pipeline whose pixel program is picked, to be made soon.
pub(crate) fn twins(pick: usize, shader: Arc<Shader>, used: Vec<u8>, recipe: Recipe) -> Arc<Twins> {
    type Job = (Arc<Shader>, Vec<u8>, Recipe, Arc<Twins>);
    static JOBS: OnceLock<Option<Mutex<mpsc::Sender<Job>>>> = OnceLock::new();
    let twins = Arc::new(Twins { pick, made: OnceLock::new() });
    let jobs = JOBS.get_or_init(|| {
        let (send, jobs) = mpsc::channel::<Job>();
        std::thread::Builder::new().name("parts".into()).stack_size(64 << 20).spawn(move || {
            let mut codes: HashMap<(usize, Vec<u8>), Option<Codes>> = HashMap::new();
            for (shader, used, recipe, twins) in jobs {
                // Nobody else holds it: the title let its pipeline go.
                if Arc::strong_count(&twins) == 1 {
                    continue;
                }
                if cars() {
                    let made = car_twins(&recipe, &used)
                        .inspect_err(|error| tracing::warn!(program = %shader.hash, %error, "parts: a car's pipeline was refused"))
                        .ok();
                    if made.is_some() { &MADE } else { &REFUSED }.fetch_add(1, Relaxed);
                    let _ = twins.made.set(made);
                    continue;
                }
                let codes = codes.entry((twins.pick, used)).or_insert_with_key(|(_, used)| {
                    without(&shader, used).inspect_err(|error| tracing::warn!(program = %shader.hash, %error, "parts: left alone")).ok()
                });
                let made = codes.as_ref().and_then(|codes| {
                    let mut made: [Option<Made>; MANY] = Default::default();
                    for (to, code) in made.iter_mut().zip(codes) {
                        if let Some(code) = code {
                            let pso = crate::plainpaint::make(&recipe, code)
                                .inspect_err(|error| tracing::warn!(program = %shader.hash, %error, "parts: a pipeline was refused"))
                                .ok()?;
                            *to = Some(Made::new(pso));
                        }
                    }
                    Some(made)
                });
                if made.is_some() { &MADE } else { &REFUSED }.fetch_add(1, Relaxed);
                let _ = twins.made.set(made);
            }
        }).ok().map(|_| Mutex::new(send))
    });
    if let Some(jobs) = jobs {
        ASKED.fetch_add(1, Relaxed);
        let _ = jobs.lock().unwrap_or_else(|e| e.into_inner()).send((shader, used, recipe, twins.clone()));
    }
    twins
}

/// The turn running, times 256, and its idea; 0: none.
static TURN: AtomicU64 = AtomicU64::new(0);

/// A draw of a picked program as it is recorded.
#[derive(Clone, Copy)]
pub(crate) struct Now<'a> {
    /// For the mark's key.
    pub(crate) turn: u64,
    pick: usize,
    /// The pipeline in place of the title's.
    pub(crate) instead: Option<&'a Made>,
}

impl Twins {
    #[inline]
    pub(crate) fn now(&self) -> Option<Now<'_>> {
        let turn = TURN.load(Relaxed);
        let made = self.made.get()?.as_ref()?;
        let idea = turn & 255;
        (turn != 0).then(|| Now { turn, pick: self.pick, instead: made.iter().zip(ideas()).find(|(_, i)| **i as u64 == idea).and_then(|(m, _)| m.as_ref()) })
    }
}

impl Now<'_> {
    /// The mark's name, with what [`strip`] reads behind the title's.
    pub(crate) fn name(&self, name: &str) -> String {
        format!("{name}\u{1}{} {}", self.pick, self.turn)
    }
}

/// A mark's name without what was put behind it; its time goes to its turn.
pub(crate) fn strip(name: &str, ticks: u64) -> &str {
    if !on() {
        return name;
    }
    let Some((name, rest)) = name.split_once('\u{1}') else { return name };
    if let Some((pick, turn)) = rest.split_once(' ')
        && let (Ok(pick), Ok(turn)) = (pick.parse::<usize>(), turn.parse::<u64>())
        && pick < PICKED.len()
    {
        let mut book = BOOK.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = book.turns.get_mut(&(turn >> 8)) {
            t.ticks[pick] += ticks;
        }
    }
    name
}

#[derive(Default, Clone, Copy)]
struct Turn {
    idea: u64,
    frames: u32,
    /// Of them those of no play: a load, a menu, or one whose draws were counted with another's.
    odd: u32,
    ticks: [u64; PICKED.len()],
}

/// Of turns judged: how many, the milliseconds a frame in them and in the plain ones beside them, and the squares of
/// the difference.
#[derive(Default, Clone, Copy)]
struct Sums {
    turns: u32,
    tried: f64,
    plain: f64,
    squares: f64,
}

struct Book {
    turns: BTreeMap<u64, Turn>,
    /// By idea, then by program and all together.
    sums: [[Sums; PICKED.len() + 1]; IDEAS.len()],
}

static BOOK: Mutex<Book> =
    Mutex::new(Book { turns: BTreeMap::new(), sums: [[Sums { turns: 0, tried: 0.0, plain: 0.0, squares: 0.0 }; PICKED.len() + 1]; IDEAS.len()] });

impl Book {
    /// Milliseconds a frame of turn `n`: each program's, and all.
    fn ms(&self, n: u64, hz: u64) -> Option<(u64, [f64; PICKED.len() + 1])> {
        let t = self.turns.get(&n).filter(|t| t.frames >= LEAST && t.odd * 5 < t.frames)?;
        let mut ms = [0.0; PICKED.len() + 1];
        for (to, ticks) in ms.iter_mut().zip(t.ticks) {
            *to = ticks as f64 * 1e3 / hz as f64 / f64::from(t.frames);
        }
        ms[PICKED.len()] = ms[..PICKED.len()].iter().sum();
        Some((t.idea, ms))
    }

    /// Turn `n` against those beside it, if it can be: its idea's place.
    fn judge(&mut self, n: u64, hz: u64) -> Option<usize> {
        let (idea, tried) = self.ms(n, hz)?;
        let place = IDEAS.iter().position(|i| *i as u64 == idea)?;
        let ((0, before), (0, after)) = (self.ms(n.checked_sub(1)?, hz)?, self.ms(n + 1, hz)?) else { return None };
        // Nothing of theirs in sight tells nothing.
        if before[PICKED.len()] <= 0.0 || after[PICKED.len()] <= 0.0 || tried[PICKED.len()] <= 0.0 {
            return None;
        }
        for (p, s) in self.sums[place].iter_mut().enumerate() {
            let plain = (before[p] + after[p]) / 2.0;
            s.turns += 1;
            s.tried += tried[p];
            s.plain += plain;
            s.squares += (plain - tried[p]).powi(2);
        }
        Some(place)
    }
}

/// Turn `n` of the lab begins with `idea` (0: plain).
pub(crate) fn turn(n: u64, idea: usize) {
    if !on() {
        return;
    }
    TURN.store(n << 8 | idea as u64, Relaxed);
    let hz = crate::host::host().and_then(|h| h.queue_clock(crate::queues::GRAPHICS)).map_or(0, |c| c.1);
    let mut book = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    // What was recorded two turns ago has landed.
    if hz != 0
        && let Some(place) = n.checked_sub(3).and_then(|n| book.judge(n, hz))
    {
        say(&book, place);
    }
    book.turns.insert(n, Turn { idea: idea as u64, ..Turn::default() });
    book.turns.retain(|&t, _| t + 6 > n);
}

/// A frame was presented; `world`: of play, not a menu or a load.
pub(crate) fn frame(world: bool) {
    if !on() {
        return;
    }
    let n = TURN.load(Relaxed) >> 8;
    let mut book = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = book.turns.get_mut(&n) {
        t.frames += 1;
        t.odd += u32::from(!world);
    }
}

fn say(book: &Book, place: usize) {
    for (p, s) in book.sums[place].iter().enumerate().filter(|(_, s)| s.plain > 0.0) {
        let n = f64::from(s.turns);
        let saved = (s.plain - s.tried) / n;
        let error = if s.turns < 2 { f64::NAN } else { ((s.squares / n - saved * saved).max(0.0) / (n - 1.0)).sqrt() };
        tracing::info!(
            idea = crate::lab::name(IDEAS[place] as usize), program = PICKED.get(p).copied().unwrap_or("all of them"),
            plain_ms = format_args!("{:.3}", s.plain / n), saved_ms = format_args!("{saved:.3}"), error_ms = format_args!("{error:.3}"),
            share = format_args!("{:.0}%", 100.0 * (1.0 - s.tried / s.plain)), turns = s.turns,
            asked = ASKED.load(Relaxed), made = MADE.load(Relaxed), refused = REFUSED.load(Relaxed),
            "parts: the card's time in the dearest surfaces, as they are and written another way"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(idea: usize, frames: u32, ticks: u64) -> Turn {
        Turn { idea: idea as u64, frames, odd: 0, ticks: std::array::from_fn(|p| if p == 0 { ticks } else { 0 }) }
    }

    #[test]
    fn a_turn_is_set_against_the_plain_ones_beside_it() {
        let mut b = Book { turns: BTreeMap::new(), sums: [[Sums::default(); PICKED.len() + 1]; IDEAS.len()] };
        let idea = Idea::JoinedReads as usize;
        // At a thousand ticks a second: 2 ms and 4 ms a frame beside it, 1 ms in it.
        for (n, t) in [(4, turn(0, 100, 200)), (5, turn(idea, 100, 100)), (6, turn(0, 100, 400))] {
            b.turns.insert(n, t);
        }
        assert_eq!(b.judge(5, 1000), Some(3));
        let s = b.sums[3][PICKED.len()];
        assert_eq!((s.turns, s.tried, s.plain), (1, 1.0, 3.0));
        assert_eq!(b.judge(4, 1000), None, "a plain one is not judged");
        b.turns.get_mut(&6).unwrap().odd = 50;
        assert_eq!(b.judge(5, 1000), None);
    }

    #[test]
    fn a_mark_gives_its_name_back() {
        let now = Now { turn: 7 << 8 | 3, pick: 2, instead: None };
        let name = now.name("draws: a + b");
        assert_eq!(name, format!("draws: a + b\u{1}2 {}", 7 << 8 | 3));
        assert_eq!(name.split('\u{1}').next(), Some("draws: a + b"));
    }
}
