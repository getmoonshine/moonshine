//! Moonshine: risky ideas tried against plain frames in one run.
//!
//! `LARP_LAB=1` turns an idea on for [`TURN_MS`], then all off for as long,
//! then the next idea, and so on while the title runs. Each turn of an idea is
//! set against the plain turns right before and after it, so that a change of
//! scene counts little. A `lab:` line for each idea says how many milliseconds
//! a frame it saved so far (minus: cost), with the error of that mean, each
//! time its turn has been judged: a crash loses one turn.
//!
//! What was tried and dropped (one run, 22:00 on 12/21): `front`
//! (`LARP_PRELUDE_UPLOADS=all`) cost 1.7 ms, `clamps` (`LARP_CLAMP_HOIST`,
//! `LARP_INDIRECT_ADAPTIVE_SPLIT`), `trim` (a wait an earlier one covers: 5 a
//! frame) and `late` (waits put off while only draws follow: 22 a frame) gave
//! nothing. 1,180 more waits between draws cost 12.3 ms, about 0.01 each; the
//! title makes some 820 calls that wait a frame. Now:
//!
//! - `targets`: `crate::once`, render targets are set once something is drawn to
//!   them.
//!
//! With `LARP_CUT=1` parts of the frame are left out in turns in place of that, to
//! see what each costs: the draws of depth, of the materials, and the others by what
//! they go to ([`cut_of`]). In 2.4 one turn without all others saved 6.2 ms and one
//! without any draw 15.3; the driver stopped the game 11 seconds later (0xc0000409 in
//! nvwgf2umx.dll), so nothing is left out all at once any more. The picture is broken in those turns. What a part
//! costs is more than its draws where later work depends on it, and less where the
//! card does two things at once.
//!
//! With `LARP_FREEZE=1` in place of both ([`Idea::OnePixel`] on): all draws run but
//! may colour one pixel (what is left is the cost of shapes and of setting up), and
//! compute passes stand still, so their pictures stay as the last frame left them:
//! those that trace rays, the big ones, the small ones, those the card sizes itself.
//! Only a pass that writes textures alone is left out ([`freezes`]): a count or an
//! address in a buffer that was never written could hang the card. The
//! `lab passes:` line says how many of each kind there are, and how many run on.
//!
//! With `LARP_PAINT=1` in place of all these, the materials are painted in other ways
//! (`crate::plainpaint`).
//!
//! The `lab waits:` lines count the title's waits a frame and what they name.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// This long in the world before the first idea, for the counters.
const PLAIN_US: u64 = 60_000_000;
const TURN_MS: u128 = 4000;
/// Of a turn, the frames that were on their way at its start.
const SETTLE_MS: u128 = 500;
/// A longer frame is a load, not play.
const LOAD_US: u32 = 500_000;
/// Fewer draws than any place in the world has: a menu.
const WORLD: u64 = 2000;
/// Frames a turn needs to count.
const LEAST: u32 = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum Idea {
    Targets = 1,
    NoEffects,
    NoSeeThrough,
    NoSolid,
    NoSmallPictures,
    NoDepth,
    NoMaterials,
    OnePixel,
    NoRays,
    NoBig,
    NoSmall,
    NoIndirect,
    PlainPaint,
    TinyTextures,
    CoarseMaterials,
    CoarseRows,
    CoarseWorld,
    Herd,
    SharedLists,
    CardPace,
    Waves,
    CarPaint,
    CarModels,
    Lane,
    LaneFree,
    LaneAll,
    Boost,
    LooseTextures,
    Helps,
    FreeMath,
    JoinedReads,
    ShapedLoops,
    MathAndLoops,
    HeapDirect,
    HeapScatter,
    ListHalf,
    JoinWake,
    GameHalves,
    Beside,
    LongLists,
    Changed,
    Amer,
}

const IDEAS: usize = 42;
/// Plain frames and the ideas.
pub(crate) const MANY: usize = IDEAS + 1;
const NAMES: [&str; IDEAS + 1] =
    ["plain", "targets", "no full-screen effects", "no see-through draws", "no other solid draws", "no draws to small pictures",
     "no depth draws", "no material draws",
     "draws colour one pixel", "rays stand still", "big passes stand still", "small passes stand still", "indirect passes stand still",
     "materials painted plain", "materials with tiny textures",
     "materials shaded 2x2", "materials shaded 1x2", "world shaded 2x2", "driver threads in a corner",
     "recordings share lists", "frames at the card's pace", "compute jobs in waves", "light paint on far cars", "simpler models for far cars",
     "second lane", "second lane, the game's waits alone", "second lane, every job, the game's waits alone", "boost all the way", "compute textures without waits", "the sending thread helps translate",
     "surfaces with free math", "surfaces with joined reads", "surfaces with shaped loops", "surfaces with free math and shaped loops", "descriptors written straight to the card", "descriptor copies as one job", "translators on a half of their own", "sleeping job workers woken at a wait", "the game's jobs on one half, its lists on the other", "work beside the draws", "long lists cut", "only what changed is sent", "Amer's shaders"];
/// The ideas that cut something out begin after this one.
const BEFORE_CUTS: usize = Idea::Targets as usize;
/// And those that freeze something after this one.
const BEFORE_FREEZES: usize = Idea::NoMaterials as usize;
/// The last of those (4.6 went on to every idea made since).
const AFTER_FREEZES: usize = Idea::NoIndirect as usize;
/// `LARP_PAINT=1`'s, in place of all others (`crate::plainpaint`).
const PAINTS: &[Idea] = &[Idea::PlainPaint, Idea::TinyTextures, Idea::NoMaterials];
/// `LARP_COARSE_TEST=1`'s, in place of all others (`crate::coarse`).
const RATES: &[Idea] = &[Idea::CoarseMaterials, Idea::CoarseRows, Idea::CoarseWorld];

/// The ideas that take turns by a list of their own.
/// Tests asked for together share the run: plain, one, plain, the next.
fn listed() -> Option<&'static [Idea]> {
    static LIST: OnceLock<Vec<Idea>> = OnceLock::new();
    let list = LIST.get_or_init(|| {
        let tests = [
            (crate::host::card_pace_in_turns(), Idea::CardPace),
            (crate::herd::testing(), Idea::Herd),
            (crate::host::carriers_in_turns(), Idea::SharedLists),
            (crate::lazy::waves_in_turns(), Idea::Waves),
            (asked("LARP_CAR_PAINT_TURNS"), Idea::CarPaint),
            (crate::submitahead::helps_in_turns(), Idea::Helps),
            (crate::boost::turns(), Idea::Boost),
            (asked("LARP_LOOSE_TURNS"), Idea::LooseTextures),
            (asked("LARP_CAR_MODELS_TURNS"), Idea::CarModels),
            (asked("LARP_HEAP_DIRECT_TURNS"), Idea::HeapDirect),
            (asked("LARP_HEAP_SCATTER_TURNS"), Idea::HeapScatter),
            (crate::list::half_in_turns(), Idea::ListHalf),
            (asked("LARP_JOIN_WAKE_TURNS"), Idea::JoinWake),
            (crate::list::game_halves_in_turns(), Idea::GameHalves),
            (crate::lane::beside_asked() && asked("LARP_BESIDE_TURNS"), Idea::Beside),
            (crate::list::long_lists_in_turns(), Idea::LongLists),
            (crate::shadow::changed::in_turns(), Idea::Changed),
            (crate::shader_replace::amer_in_turns(), Idea::Amer),
            (asked("LARP_GAME_LANE_TURNS"), Idea::Lane),
            (asked("LARP_GAME_LANE_TURNS") || asked("LARP_GAME_LANE_ALL_TURNS"), Idea::LaneFree),
            (asked("LARP_GAME_LANE_ALL_TURNS"), Idea::LaneAll),
        ];
        if crate::parts::on() {
            // (Alone: it times the card's steps, which costs some speed.)
            return crate::parts::IDEAS.to_vec();
        }
        let list: Vec<Idea> = tests.into_iter().filter(|t| t.0).map(|t| t.1).collect();
        if !list.is_empty() {
            list
        } else if crate::coarse::testing() {
            RATES.to_vec()
        } else if asked("LARP_PAINT") {
            PAINTS.to_vec()
        } else {
            Vec::new()
        }
    });
    (!list.is_empty()).then_some(list)
}

fn asked(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.trim() == "1")
}

/// Whether parts of the frame are cut out in turns.
fn cutting() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| (asked("LARP_CUT") && listed().is_none()) || painting())
}

/// Whether passes stand still in turns.
fn freezing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked("LARP_FREEZE") && listed().is_none())
}

/// Whether the materials are painted in other ways in turns.
#[inline]
pub(crate) fn painting() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| listed().is_some_and(|l| l == PAINTS))
}

/// Compute threads of a big pass: a quarter of a 1968x1104 picture's pixels and up.
const BIG: u64 = 500_000;

/// The kinds of compute passes, by the idea that freezes each.
fn pass_kind(rays: bool, threads: Option<u64>) -> Idea {
    match threads {
        _ if rays => Idea::NoRays,
        None => Idea::NoIndirect,
        Some(BIG..) => Idea::NoBig,
        Some(_) => Idea::NoSmall,
    }
}

/// Passes seen: rays, big, small, indirect; then those of each that write buffers
/// too, which always run.
static PASSES: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// Whether a dispatch is left out now. `rays`: it traces them; `pictures`: textures
/// are all it writes; `threads`: how many it runs, where that is known here.
pub(crate) fn freezes(rays: bool, pictures: bool, threads: impl FnOnce() -> Option<u64>) -> bool {
    if !freezing() {
        return false;
    }
    let kind = pass_kind(rays, threads()) as u8;
    PASSES[usize::from(kind - Idea::NoRays as u8) + if pictures { 0 } else { 4 }].fetch_add(1, Relaxed);
    pictures && NOW.load(Relaxed) == kind
}

/// Whether draws may colour one pixel now.
#[inline]
pub(crate) fn one_pixel() -> bool {
    on(Idea::OnePixel)
}

/// What a draw goes to: how many colour targets, whether it writes depth or only
/// reads it (none: no depth bound), the pixels of its viewport and whether that is square.
#[derive(Clone, Copy)]
pub(crate) struct Aim {
    pub(crate) colours: usize,
    pub(crate) writes_depth: Option<bool>,
    pub(crate) pixels: f32,
    pub(crate) square: bool,
}

/// Fewer pixels than this is a small picture (a quarter of 1968x1104 and less).
pub(crate) const SMALL_PICTURE: f32 = 600_000.0;

/// The idea that leaves out a draw; none: a shadow map's, which cost nothing to see.
fn cut_of(aim: Aim) -> Option<Idea> {
    Some(match aim.colours {
        0 if aim.square => return None,
        0 => Idea::NoDepth,
        5.. => Idea::NoMaterials,
        _ if aim.pixels < SMALL_PICTURE => Idea::NoSmallPictures,
        _ => match aim.writes_depth {
            None => Idea::NoEffects,
            Some(false) => Idea::NoSeeThrough,
            Some(true) => Idea::NoSolid,
        },
    })
}

/// The kinds of draws, for `crate::counts`: shadow maps first, then as [`cut_of`] tells them.
pub(crate) const SORTS: [&str; 7] =
    ["shadows", "full-screen effects", "see-through", "other solid", "small pictures", "depth", "materials"];

pub(crate) fn sort_of(aim: Aim) -> usize {
    cut_of(aim).map_or(0, |idea| idea as usize - BEFORE_CUTS)
}

/// Draws seen of each cut, by [`Idea`].
static AIMS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

/// Whether a draw is left out now.
#[inline]
pub(crate) fn cuts(aim: impl FnOnce() -> Aim) -> bool {
    if !cutting() || freezing() {
        return false;
    }
    let Some(idea) = cut_of(aim()) else { return false };
    AIMS[idea as usize - BEFORE_CUTS - 1].fetch_add(1, Relaxed);
    on(idea)
}

/// The idea on now (0: none).
static NOW: AtomicU8 = AtomicU8::new(0);

/// How many ideas take turns; 0: the lab is off.
fn ideas() -> usize {
    static MANY: OnceLock<usize> = OnceLock::new();
    *MANY.get_or_init(|| {
        if let Some(ideas) = listed() {
            let names: Vec<_> = ideas.iter().map(|&i| NAMES[i as usize]).collect();
            tracing::info!(ideas = names.join(", "), "lab: ideas of a test of their own take turns with plain frames");
            return ideas.len();
        }
        if freezing() {
            tracing::info!(freezes = NAMES[BEFORE_FREEZES + 1..=AFTER_FREEZES].join(", "), "lab: parts of the frame stand still in turns (LARP_FREEZE=1)");
            return AFTER_FREEZES - BEFORE_FREEZES;
        }
        if cutting() {
            tracing::info!(cuts = NAMES[BEFORE_CUTS + 1..=BEFORE_FREEZES].join(", "), "lab: parts of the frame are left out in turns (LARP_CUT=1)");
            return BEFORE_FREEZES - BEFORE_CUTS;
        }
        if !asked("LARP_LAB") {
            return 0;
        }
        tracing::info!(ideas = NAMES[1..=BEFORE_CUTS].join(", "), "lab: ideas take turns with plain frames (LARP_LAB=1)");
        BEFORE_CUTS
    })
}

/// The ideas before the first that takes turns.
fn before() -> usize {
    if freezing() {
        BEFORE_FREEZES
    } else if cutting() {
        BEFORE_CUTS
    } else {
        0
    }
}

pub(crate) fn now() -> usize {
    usize::from(NOW.load(Relaxed)).min(IDEAS)
}

pub(crate) fn name(idea: usize) -> &'static str {
    NAMES[idea]
}

/// Whether cars far off have their light paint this turn (the game's side is in `larp`'s `gamecode`).
pub fn car_paint_turn() -> bool {
    on(Idea::CarPaint)
}

/// Whether cars take their simpler models sooner this turn.
pub fn car_models_turn() -> bool {
    on(Idea::CarModels)
}

/// Whether the game's sleeping job workers are woken as its main thread waits this turn (`larp-hle`'s `joinwake`).
pub fn join_wake_turn() -> bool {
    on(Idea::JoinWake)
}

#[inline]
pub(crate) fn on(idea: Idea) -> bool {
    NOW.load(Relaxed) == idea as u8
}

/// The idea of turn `n`: plain on even ones.
fn idea_of(n: u64, many: usize) -> usize {
    if n % 2 == 0 { 0 } else { (n / 2) as usize % many + 1 }
}

#[derive(Clone, Copy, Default)]
struct Turn {
    idea: usize,
    frames: u32,
    us: u64,
    draws: u64,
}

impl Turn {
    fn ms(&self) -> Option<f64> {
        (self.frames >= LEAST).then(|| self.us as f64 / 1e3 / f64::from(self.frames))
    }
}

/// Of numbers: how many, their sum and that of their squares.
#[derive(Clone, Copy, Default)]
struct Mean(u32, f64, f64);

impl Mean {
    fn add(&mut self, v: f64) {
        *self = Mean(self.0 + 1, self.1 + v, self.2 + v * v);
    }

    /// The mean and its error.
    fn read(&self) -> (f64, f64) {
        let n = f64::from(self.0);
        if self.0 < 2 {
            return (self.1 / n.max(1.0), f64::NAN);
        }
        let mean = self.1 / n;
        (mean, ((self.2 / n - mean * mean).max(0.0) / (n - 1.0)).sqrt())
    }
}

struct Book {
    /// The turn running, and the two before it.
    turns: [Turn; 3],
    saved: [Mean; IDEAS + 1],
    draws: [Mean; IDEAS + 1],
    plain: Mean,
    ms: [Vec<f32>; IDEAS + 1],
}

impl Default for Book {
    fn default() -> Self {
        Book {
            turns: Default::default(),
            saved: [Mean::default(); IDEAS + 1],
            draws: [Mean::default(); IDEAS + 1],
            plain: Mean::default(),
            ms: std::array::from_fn(|_| Vec::new()),
        }
    }
}

impl Book {
    /// The turn running ends and `idea`'s begins: the idea judged now, if one.
    fn turn(&mut self, idea: usize) -> Option<usize> {
        let mut judged = None;
        if let Some(ms) = self.turns[0].ms().filter(|_| self.turns[0].idea == 0) {
            self.plain.add(ms);
        }
        let [after, tried, before] = self.turns;
        if after.idea == 0 && before.idea == 0 && tried.idea != 0
            && let (Some(a), Some(t), Some(b)) = (after.ms(), tried.ms(), before.ms())
        {
            self.saved[tried.idea].add((a + b) / 2.0 - t);
            let draws = |t: Turn| t.draws as f64 / f64::from(t.frames);
            self.draws[tried.idea].add(draws(tried) - (draws(after) + draws(before)) / 2.0);
            judged = Some(tried.idea);
        }
        self.turns = [Turn { idea, ..Turn::default() }, after, tried];
        judged
    }

    fn frame(&mut self, us: u32, draws: u64) {
        let t = &mut self.turns[0];
        t.frames += 1;
        t.us += u64::from(us);
        t.draws += draws;
        self.ms[t.idea].push(us as f32 / 1e3);
    }
}

/// A frame was presented `us` after the last, with `draws`.
pub(crate) fn frame(us: u32, draws: u64) {
    struct Lab {
        started: Instant,
        turn: u64,
        /// Time in the world so far.
        world_us: u64,
        book: Book,
    }
    static LAB: Mutex<Option<Lab>> = Mutex::new(None);
    let many = ideas();
    if many == 0 {
        return;
    }
    let mut lab = LAB.lock().unwrap_or_else(|e| e.into_inner());
    let lab = lab.get_or_insert_with(|| Lab { started: Instant::now(), turn: 0, world_us: 0, book: Book::default() });
    let at = lab.started.elapsed().as_millis();
    let turn = (at / TURN_MS) as u64;
    // Nothing is tried in menus and loads.
    // (A cut leaves too few draws to tell: the turn goes on as it began.)
    let world = us < LOAD_US && (draws >= WORLD || NOW.load(Relaxed) as usize > BEFORE_CUTS);
    if world {
        let before = lab.world_us;
        lab.world_us += u64::from(us);
        // Named before anything risky runs.
        if before < PLAIN_US / 2 && lab.world_us >= PLAIN_US / 2 {
            crate::joins::twins(crate::pipeline::each_console_program);
        }
    }
    if turn != lab.turn {
        lab.turn = turn;
        let idea = if lab.world_us < PLAIN_US {
            0
        } else {
            let idea = idea_of(turn, many);
            match (idea, listed()) {
                (0, _) => 0,
                (n, Some(ideas)) => ideas[n - 1] as usize,
                (n, None) => n + before(),
            }
        };
        // The minute before the first idea has the load's slow frames in it: the lows are told from here on.
        if idea != 0 && lab.book.ms.iter().skip(1).all(Vec::is_empty) {
            lab.book.ms[0].clear();
            crate::waits::restart();
        }
        let judged = lab.book.turn(idea);
        crate::parts::turn(turn, idea);
        NOW.store(if world { idea as u8 } else { 0 }, Relaxed);
        if let Some(idea) = judged {
            say(&lab.book, idea);
        }
    } else if !world {
        NOW.store(0, Relaxed);
    }
    crate::parts::frame(world);
    if world && at % TURN_MS >= SETTLE_MS && NOW.load(Relaxed) as usize == lab.book.turns[0].idea {
        lab.book.frame(us, draws);
    }
}

fn say(book: &Book, i: usize) {
    let (saved, error) = book.saved[i].read();
    tracing::info!(
        idea = NAMES[i], saved_ms = format_args!("{saved:.2}"), error_ms = format_args!("{error:.2}"),
        turns = book.saved[i].0, more_draws = format_args!("{:.0}", book.draws[i].read().0),
        low_fps = format_args!("{:.1}", low(&book.ms[i])), plain_ms = format_args!("{:.2}", book.plain.read().0),
        plain_low_fps = format_args!("{:.1}", low(&book.ms[0])),
        uneven_ms = format_args!("{:.2}", uneven(&book.ms[i])), plain_uneven_ms = format_args!("{:.2}", uneven(&book.ms[0])),
        "lab: an idea against the plain turns beside it"
    );
}

/// How much a frame's time differs from the one before, on average.
fn uneven(ms: &[f32]) -> f64 {
    ms.windows(2).map(|w| f64::from((w[1] - w[0]).abs())).sum::<f64>() / ms.len().saturating_sub(1).max(1) as f64
}

/// The rate of the slowest 1% of frames.
fn low(ms: &[f32]) -> f64 {
    let mut sorted = ms.to_vec();
    sorted.sort_unstable_by(|a, b| b.total_cmp(a));
    sorted.truncate(ms.len().div_ceil(100));
    if sorted.is_empty() { 0.0 } else { 1000.0 * sorted.len() as f64 / sorted.iter().map(|&m| f64::from(m)).sum::<f64>() }
}

/// What the `lab waits:` line counts.
#[derive(Clone, Copy)]
pub(crate) enum Count {
    /// Calls that wait for buffers alone, for textures alone, for both.
    Buffers,
    Textures,
    Both,
    /// Calls of which nothing was recorded.
    CallsGone,
    /// The title's dispatches, and those with a buffer wait right before.
    Dispatches,
    Waited,
    /// Settings of render targets: all, of those the list had, and of others
    /// with nothing drawn since the last.
    Targets,
    TargetsSame,
    TargetsUndrawn,
    /// Barrier calls recorded that wait for all work; those that move textures,
    /// and the textures' entries.
    Stops,
    TextureCalls,
    TextureMoves,
}

static COUNTS: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];

pub(crate) fn running() -> bool {
    ideas() != 0
}

pub(crate) fn count(what: Count, n: u64) {
    COUNTS[what as usize].fetch_add(n, Relaxed);
}

/// The title's buffer waits by what they name, since the last line.
static KINDS: Mutex<std::collections::BTreeMap<[u32; 4], u32>> = Mutex::new(std::collections::BTreeMap::new());

pub(crate) fn kinds(waits: impl Iterator<Item = [u32; 4]>) {
    let mut kinds = KINDS.lock().unwrap_or_else(|e| e.into_inner());
    for wait in waits {
        *kinds.entry(wait).or_default() += 1;
    }
}

/// With the frame-rate line.
pub(crate) fn line(frames: f64) {
    if !running() {
        return;
    }
    static LINES: AtomicU64 = AtomicU64::new(0);
    static FRAMES: Mutex<f64> = Mutex::new(0.0);
    let idea = NAMES[NOW.load(Relaxed) as usize];
    let [buffers, textures, both, calls_gone, dispatches, waited, targets, same, undrawn, stops, texture_calls, texture_moves] =
        COUNTS.each_ref().map(|c| format!("{:.0}", c.swap(0, Relaxed) as f64 / frames));
    tracing::info!(
        idea, buffers, textures, both, calls_gone, dispatches, waited,
        "lab waits: calls of the title's a frame, and waits left out"
    );
    tracing::info!(
        idea, targets, same, undrawn, stops, texture_calls, texture_moves,
        "lab stops: targets set a frame, those the list had, those nothing was drawn to before; full waits; texture barriers"
    );
    if freezing() {
        let [rays, big, small, indirect, rays_run, big_run, small_run, indirect_run] =
            PASSES.each_ref().map(|c| format!("{:.0}", c.swap(0, Relaxed) as f64 / frames));
        tracing::info!(
            idea, rays, big, small, indirect, rays_run, big_run, small_run, indirect_run,
            "lab passes: compute passes a frame that can stand still; those that write buffers too and run on"
        );
    }
    if painting() {
        crate::plainpaint::line();
    }
    if cutting() && !freezing() {
        let [effects, see_through, solid, small, depth, materials] =
            AIMS.each_ref().map(|c| format!("{:.0}", c.swap(0, Relaxed) as f64 / frames));
        tracing::info!(idea, effects, see_through, solid, small, depth, materials, "lab cuts: draws a frame by what may be left out");
    }
    let mut since = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
    *since += frames;
    if LINES.fetch_add(1, Relaxed) % 20 == 19 {
        let mut kinds: Vec<_> = std::mem::take(&mut *KINDS.lock().unwrap_or_else(|e| e.into_inner())).into_iter().collect();
        kinds.sort_unstable_by_key(|(_, n)| std::cmp::Reverse(*n));
        let text = kinds.iter().take(14)
            .map(|([sb, sa, ab, aa], n)| format!("{:.0}x sync {sb:#x}>{sa:#x} access {ab:#x}>{aa:#x}", f64::from(*n) / *since))
            .collect::<Vec<_>>().join("; ");
        *since = 0.0;
        tracing::info!(kinds = text, "lab waits: the title's buffer waits a frame by what they name");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_turns_lie_between_ideas() {
        let turns: Vec<usize> = (0..9).map(|n| idea_of(n, 3)).collect();
        assert_eq!(turns, [0, 1, 0, 2, 0, 3, 0, 1, 0]);
        assert_eq!(idea_of(7, 4), 4);
    }

    #[test]
    fn a_cut_leaves_out_its_own_draws_alone() {
        let full = 1968.0 * 1104.0;
        let of = |colours, writes_depth, pixels, square| cut_of(Aim { colours, writes_depth, pixels, square });
        assert_eq!(of(0, Some(true), full, true), None, "a shadow map");
        assert_eq!(of(0, Some(true), full, false), Some(Idea::NoDepth));
        assert_eq!(of(6, Some(true), full, false), Some(Idea::NoMaterials));
        assert_eq!(of(1, None, full, false), Some(Idea::NoEffects));
        assert_eq!(of(2, Some(false), full, false), Some(Idea::NoSeeThrough));
        assert_eq!(of(1, Some(true), full, false), Some(Idea::NoSolid));
        assert_eq!(of(1, None, full / 4.0, false), Some(Idea::NoSmallPictures));
        assert_eq!(BEFORE_FREEZES - BEFORE_CUTS, AIMS.len());
        let sort = |colours, writes_depth| SORTS[sort_of(Aim { colours, writes_depth, pixels: full, square: colours == 0 })];
        assert_eq!([sort(0, Some(true)), sort(6, Some(true)), sort(1, None)], ["shadows", "materials", "full-screen effects"]);
        assert_eq!(Idea::Amer as usize, IDEAS);
        assert_eq!(NAMES[Idea::Amer as usize], "Amer's shaders");
        assert_eq!(NAMES[Idea::Changed as usize], "only what changed is sent");
        assert_eq!(NAMES[Idea::GameHalves as usize], "the game's jobs on one half, its lists on the other");
        assert_eq!(NAMES[Idea::Beside as usize], "work beside the draws");
        assert_eq!(NAMES[Idea::LongLists as usize], "long lists cut");
        assert_eq!(NAMES[Idea::ListHalf as usize], "translators on a half of their own");
        assert_eq!(NAMES[Idea::HeapDirect as usize], "descriptors written straight to the card");
        assert_eq!(NAMES[Idea::LooseTextures as usize], "compute textures without waits");
        assert_eq!(NAMES[Idea::Boost as usize], "boost all the way");
        assert_eq!(NAMES[Idea::LaneAll as usize], "second lane, every job, the game's waits alone");
        assert_eq!(NAMES[Idea::Lane as usize], "second lane");
        assert_eq!(NAMES[Idea::CarModels as usize], "simpler models for far cars");
        assert_eq!(NAMES[Idea::CarPaint as usize], "light paint on far cars");
        assert_eq!(NAMES[Idea::Waves as usize], "compute jobs in waves");
        assert_eq!(NAMES[Idea::CardPace as usize], "frames at the card's pace");
        assert_eq!(NAMES[Idea::Herd as usize], "driver threads in a corner");
        assert_eq!(NAMES[Idea::SharedLists as usize], "recordings share lists");
        assert_eq!(NAMES[Idea::TinyTextures as usize], "materials with tiny textures");
        assert_eq!(NAMES[Idea::NoMaterials as usize], "no material draws");
        assert_eq!(NAMES[Idea::OnePixel as usize], "draws colour one pixel");
    }

    #[test]
    fn passes_are_told_apart() {
        let kinds = [(true, None), (true, Some(9)), (false, None), (false, Some(BIG)), (false, Some(BIG - 1))];
        assert_eq!(
            kinds.map(|(rays, threads)| pass_kind(rays, threads)),
            [Idea::NoRays, Idea::NoRays, Idea::NoIndirect, Idea::NoBig, Idea::NoSmall]
        );
        assert_eq!(Idea::NoIndirect as usize - Idea::NoRays as usize, 3);
    }

    #[test]
    fn an_idea_is_set_against_its_neighbours() {
        let mut b = Book::default();
        let mut run = |idea: usize, us: u32| {
            b.turn(idea);
            (0..100).for_each(|_| b.frame(us, 6000));
        };
        // The scene grows heavier by 2 ms a turn; the idea saves 1.
        for (idea, us) in [(0, 20_000), (1, 21_000), (0, 24_000), (1, 25_000), (0, 28_000)] {
            run(idea, us);
        }
        b.turn(1);
        let (saved, error) = b.saved[1].read();
        assert_eq!(b.saved[1].0, 2);
        assert!((saved - 1.0).abs() < 1e-9 && error < 1e-6);
        assert_eq!(b.plain.0, 3);
    }

    #[test]
    fn short_turns_do_not_count() {
        let mut b = Book::default();
        for idea in [0, 1, 0] {
            b.turn(idea);
            (0..if idea == 1 { 5 } else { 100 }).for_each(|_| b.frame(30_000, 6000));
        }
        b.turn(1);
        assert_eq!(b.saved[1].0, 0);
    }
}
