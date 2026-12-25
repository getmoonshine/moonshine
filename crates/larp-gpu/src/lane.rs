//! Moonshine: what the compute queue's lists wait for of the layer's own
//! sends to the graphics queue.
//!
//! A send lies behind every list the graphics queue was given before it, and
//! upstream every later compute submission goes behind the newest send
//! (`crate::host` `compute_lists`, `WHY_SEND`), whatever it wrote. With
//! `LARP_ASYNC_FREE` a submission waits only for the sends that wrote a host
//! copy or a texture it names, and for every send whose writes are not known
//! by name ([`Book::note`] with no keys: textures picked from a heap, tile
//! mappings, the fed heap, preludes). What a shader reads through a view it
//! picks by a computed index is not named: that is the rule's risk, and why
//! it is off unless asked for.
//!
//! `LARP_ASYNC_FREE=1`: on. `LARP_ASYNC_TEST=1`: on and off in turns of
//! [`TURN_S`] seconds, and an `async test:` line with the frames of each side.
//! Only waits differ between the two, so it can turn at any submission.
//! Either keeps the title's own five recording threads, as it sends no compute
//! with more (`subrender`).
//!
//! The `async:` line says, a frame, how many compute submissions there were,
//! how often the queue was made to wait and for what, and what kinds of send
//! left a mark.

//! The second lane (`LARP_GAME_LANE=1`). The title sends some of its compute to
//! a queue of its own beside the draws, on five recording threads; upstream has
//! it off, as the title has twelve places for contexts and more threads take
//! them. Here it is on again, with the title's five. `larp`'s `gamecode`
//! (`lane`) writes which jobs go there, once a frame, at the title's own place
//! for it. With `LARP_LANE_TRUST=1` a submission of one queue no longer waits
//! for one of the other because both name a texture or a range that one of them
//! writes: such pairs the title orders by its fences, as on the console, and
//! those waits stay. Neither do the layer's sends hold up what does not name
//! what they write ([`free`]).
//!
//! `LARP_GAME_LANE_TURNS=1`: the lane, and the lane so trusted, in turns with
//! plain frames (`crate::lab`); `LARP_GAME_LANE_ALL_TURNS=1`: that and the jobs
//! too that the title can send there and does not. The `second lane:` lines
//! count each on its own.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const TURN_S: u64 = 10;
/// Frames of a turn not counted: they were on their way at the change.
const SETTLE_MS: u128 = 1000;
/// A longer frame is a load, not play.
const LOAD_MS: f64 = 1000.0;

/// Kinds of send besides `crate::queues`' `SEND_` places.
pub(crate) const SCATTER: usize = 7;
pub(crate) const UPLOADS: usize = 8;
const KINDS: usize = 9;
const NAMES: [&str; KINDS] =
    ["readbacks", "event_textures", "mips", "object_textures", "copies", "tiles", "layer_passes", "heap", "uploads"];

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Off,
    On,
    Turns,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let set = |key| std::env::var(key).is_ok_and(|v| v.trim() == "1");
        let mode = pick(set("LARP_ASYNC_FREE"), set("LARP_ASYNC_TEST"));
        if mode != Mode::Off && !crate::queues::async_compute() {
            tracing::warn!("async: asked for, but the compute queue is off (LARP_ASYNC_COMPUTE)");
        }
        match mode {
            Mode::Off => {}
            Mode::On => tracing::info!("async: compute waits only for the sends it may read (LARP_ASYNC_FREE=1)"),
            Mode::Turns => tracing::info!(turn_s = TURN_S, "async: that rule on and off in turns (LARP_ASYNC_TEST=1)"),
        }
        mode
    })
}

fn pick(on: bool, test: bool) -> Mode {
    match (on, test) {
        (_, true) => Mode::Turns,
        (true, false) => Mode::On,
        _ => Mode::Off,
    }
}

fn started() -> Instant {
    static AT: OnceLock<Instant> = OnceLock::new();
    *AT.get_or_init(Instant::now)
}

/// Whether the turn at `s` seconds has the rule on.
fn turn_on(s: u64) -> bool {
    (s / TURN_S) % 2 == 1
}

/// Which of the title's jobs go to its second lane.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Jobs {
    None,
    /// Those the title sends there itself.
    Its,
    /// Every one it can.
    All,
}

struct Asked {
    lane: bool,
    turns: bool,
    trust: bool,
    /// With more recording threads than the title's five (`larp`'s `beside`).
    beside: bool,
}

fn asked() -> &'static Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    ASKED.get_or_init(|| {
        let set = |key| std::env::var(key).is_ok_and(|v| v.trim() == "1");
        let turns = set("LARP_GAME_LANE_TURNS") || set("LARP_GAME_LANE_ALL_TURNS");
        let lent_turns = set("LARP_BESIDE_TURNS");
        let beside = lent_turns || set("LARP_BESIDE");
        let turns = turns && !beside || lent_turns;
        let lane = turns || beside || set("LARP_GAME_LANE");
        let on = lane && crate::queues::async_compute();
        if lane && !on {
            tracing::warn!("second lane: asked for, but async compute is off (LARP_ASYNC_COMPUTE, LARP_ONE_QUEUE)");
        }
        Asked { lane: on, turns, trust: set("LARP_LANE_TRUST"), beside }
    })
}

/// Whether the title keeps its five recording threads and its second lane.
pub fn game_lane_asked() -> bool {
    asked().lane && !asked().beside
}

/// Whether the title sends some of its compute to that lane with all of our recording threads (`LARP_BESIDE=1`; `LARP_BESIDE_TURNS=1`: in turns
/// with plain frames), the title's fences alone between the two queues.
pub fn beside_asked() -> bool {
    asked().lane && asked().beside
}

/// Whether the frame the title begins now does.
pub fn beside_now() -> bool {
    beside_asked() && state() > 0
}

/// What the lane does now: 0 nothing, 1 the title's jobs, 2 with fewer waits, 3 and every job.
fn state() -> usize {
    use crate::lab::Idea;
    let a = asked();
    match () {
        () if !a.lane => 0,
        // (Always with the title's fences alone between the queues: with the layer's waits too it was slower and less even, 4.77.)
        () if a.beside => if !a.turns || crate::lab::on(Idea::Beside) { 2 } else { 0 },
        () if a.turns => [Idea::Lane, Idea::LaneFree, Idea::LaneAll].iter().position(|&i| crate::lab::on(i)).map_or(0, |i| i + 1),
        () => 1 + usize::from(a.trust),
    }
}

/// The jobs the frame the title begins now sends there.
pub fn game_lane_jobs() -> Jobs {
    [Jobs::None, Jobs::Its, Jobs::Its, Jobs::All][state()]
}

/// Whether what both queues name is left to the title's fences now.
pub(crate) fn trusts() -> bool {
    state() >= 2
}

/// Whether the sends are written down: not where nothing asks about them.
fn books() -> bool {
    mode() != Mode::Off || asked().lane
}

/// Whether the rule holds now.
pub(crate) fn free() -> bool {
    if trusts() {
        return true;
    }
    match mode() {
        Mode::Off => false,
        Mode::On => true,
        Mode::Turns => turn_on(started().elapsed().as_secs()),
    }
}

/// The sends made since the last signal behind them, and those behind a
/// signal the graphics queue may not have reached.
#[derive(Default)]
struct Book {
    pending: Option<Written>,
    sent: VecDeque<(u64, Written)>,
}

/// `None`: something not known by name.
type Written = Option<Vec<usize>>;

impl Book {
    fn note(&mut self, keys: Written) {
        self.pending = Some(match (self.pending.take(), keys) {
            (None, keys) => keys,
            (Some(Some(mut had)), Some(more)) => {
                had.extend(more);
                Some(had)
            }
            _ => None,
        });
    }

    fn signal(&mut self, value: u64) {
        // A mark with nothing noted is one this does not know of.
        let written = self.pending.take().unwrap_or(None);
        self.sent.push_back((value, written));
    }

    /// The mark lists that name what `names` says go behind; `done`: what
    /// the graphics queue has reached.
    fn needed(&mut self, done: u64, names: impl Fn(usize) -> bool) -> u64 {
        while self.sent.front().is_some_and(|(value, _)| *value <= done) {
            self.sent.pop_front();
        }
        self.sent
            .iter()
            .rev()
            .find(|(_, written)| written.as_ref().is_none_or(|keys| keys.iter().any(|&k| names(k))))
            .map_or(0, |(value, _)| *value)
    }
}

static BOOK: Mutex<Book> = Mutex::new(Book { pending: None, sent: VecDeque::new() });

fn book() -> std::sync::MutexGuard<'static, Book> {
    BOOK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A send of `kind` is made on the graphics queue; `keys`: the host copies
/// and textures it writes, by address, or `None` where that is not known.
pub(crate) fn note(kind: usize, keys: Option<Vec<usize>>) {
    MARKS[kind].fetch_add(1, Relaxed);
    if books() {
        book().note(keys);
    }
}

/// The sends noted so far lie behind the graphics queue's `value`. With
/// `by_compute` a compute submission made them: their lists and staging are
/// let go when that submission has run, so it must not run before them.
pub(crate) fn signal(value: u64, by_compute: bool) {
    if books() {
        let mut book = book();
        if by_compute {
            book.note(None);
        }
        book.signal(value);
    }
}

/// They were waited for on the processor: nothing goes behind them.
pub(crate) fn landed() {
    if books() {
        book().pending = None;
    }
}

/// The mark compute lists go behind: `latest`, or under the rule the newest
/// they may read.
pub(crate) fn needed(latest: u64, done: u64, names: impl Fn(usize) -> bool) -> u64 {
    if !books() {
        return latest;
    }
    let needed = book().needed(done, names);
    if !free() {
        return latest;
    }
    if latest > done && needed < latest {
        FREED.fetch_add(1, Relaxed);
    }
    needed.min(latest)
}

static MARKS: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
static WAITS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static SUBMITTED: AtomicU64 = AtomicU64::new(0);
static FREED: AtomicU64 = AtomicU64::new(0);

/// By [`state`]: frames, compute submissions, those that share something the title's fences alone order,
/// then the waits the compute queue was told by their reasons, and those the graphics queue was.
static LANE: [[AtomicU64; 9]; 4] = [const { [const { AtomicU64::new(0) }; 9] }; 4];

pub(crate) fn submitted() {
    SUBMITTED.fetch_add(1, Relaxed);
    LANE[state()][1].fetch_add(1, Relaxed);
}

/// The graphics queue was told to wait for the compute queue.
pub(crate) fn graphics_waited() {
    LANE[state()][8].fetch_add(1, Relaxed);
}

/// Two submissions were left to the title's fences.
pub(crate) fn trusted() {
    LANE[state()][2].fetch_add(1, Relaxed);
}

/// Since the start, for each state that ran.
fn lane_line() {
    static LINES: AtomicU64 = AtomicU64::new(0);
    if !asked().lane || LINES.fetch_add(1, Relaxed) % 6 != 5 {
        return;
    }
    for (what, counts) in ["off", "the game's jobs", "fewer waits", "every job"].iter().zip(&LANE) {
        let counts = counts.each_ref().map(|c| c.load(Relaxed) as f64);
        if counts[0] < 1.0 {
            continue;
        }
        let [submissions, left_to_game, title, shared, sends, untold, other, graphics_waits] =
            std::array::from_fn(|i| format!("{:.1}", counts[i + 1] / counts[0]));
        tracing::info!(
            lane = what, frames = counts[0], submissions, title, shared, sends, untold, other, graphics_waits, left_to_game,
            "second lane: a frame's compute submissions beside the draws, and the waits between the two queues"
        );
    }
}

pub(crate) fn waited(why: usize) {
    WAITS[why].fetch_add(1, Relaxed);
    LANE[state()][3 + why.min(4)].fetch_add(1, Relaxed);
}

/// With the frame-rate line; nothing while the title sends no compute.
pub(crate) fn line(frames: f64) {
    lane_line();
    let a_frame = |c: &AtomicU64| c.swap(0, Relaxed) as f64 / frames;
    let submissions = a_frame(&SUBMITTED);
    let waits = WAITS.each_ref().map(a_frame);
    let marks = MARKS.each_ref().map(a_frame);
    let freed = a_frame(&FREED);
    if submissions == 0.0 {
        return;
    }
    let [title, shared, sends, untold, setup, fetch] = waits.map(|w| format!("{w:.1}"));
    let marks = NAMES.iter().zip(marks).filter(|(_, n)| *n > 0.0).map(|(k, n)| format!("{k} {n:.1}")).collect::<Vec<_>>();
    tracing::info!(
        submissions = format_args!("{submissions:.1}"), title, shared, sends, untold, setup, fetch,
        freed = format_args!("{freed:.1}"), marks = marks.join(", "),
        "async: compute a frame, and what it was made to wait for"
    );
}

/// The frame times of the two sides, off and on.
struct Test {
    side: bool,
    since: Instant,
    ms: [Vec<f32>; 2],
    said: Instant,
}

/// A frame was presented `us` after the last, with `draws`.
pub(crate) fn frame(us: u32, draws: u64) {
    /// Fewer draws than any place in the world has: a menu.
    const WORLD: u64 = 2000;
    if asked().lane && draws >= WORLD {
        LANE[state()][0].fetch_add(1, Relaxed);
    }
    if mode() != Mode::Turns {
        return;
    }
    static TEST: Mutex<Option<Test>> = Mutex::new(None);
    let now = Instant::now();
    let mut test = TEST.lock().unwrap_or_else(|e| e.into_inner());
    let t = test.get_or_insert_with(|| Test { side: free(), since: now, ms: [Vec::new(), Vec::new()], said: now });
    let side = free();
    if side != t.side {
        (t.side, t.since) = (side, now);
    }
    let ms = f64::from(us) / 1e3;
    if draws >= WORLD && ms < LOAD_MS && now.duration_since(t.since).as_millis() >= SETTLE_MS {
        t.ms[usize::from(side)].push(ms as f32);
    }
    if now.duration_since(t.said).as_secs() >= 4 * TURN_S {
        t.said = now;
        let [off, on] = [0, 1].map(|i| sum(&t.ms[i]));
        tracing::info!(
            off_frames = off.0, off_fps = format_args!("{:.2}", off.1), off_low = format_args!("{:.1}", off.2),
            on_frames = on.0, on_fps = format_args!("{:.2}", on.1), on_low = format_args!("{:.1}", on.2),
            "async test: since the start, the rule off and on in turns"
        );
    }
}

/// Of frame times: how many, the average rate, and that of the slowest 1%.
fn sum(ms: &[f32]) -> (usize, f64, f64) {
    if ms.is_empty() {
        return (0, 0.0, 0.0);
    }
    let rate = |of: &[f32]| 1000.0 * of.len() as f64 / of.iter().map(|&m| f64::from(m)).sum::<f64>();
    let mut sorted = ms.to_vec();
    sorted.sort_unstable_by(|a, b| b.total_cmp(a));
    (ms.len(), rate(ms), rate(&sorted[..ms.len().div_ceil(100)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_go_behind_the_newest_send_they_may_read() {
        let mut b = Book::default();
        b.note(Some(vec![1]));
        b.note(Some(vec![2]));
        b.signal(10);
        b.note(Some(vec![3]));
        b.signal(11);
        assert_eq!(b.needed(0, |k| k == 2), 10);
        assert_eq!(b.needed(0, |k| k == 3 || k == 1), 11);
        assert_eq!(b.needed(0, |_| false), 0);
        // One of a mark's sends not known by name: all go behind it.
        b.note(Some(vec![4]));
        b.note(None);
        b.note(Some(vec![5]));
        b.signal(12);
        b.note(Some(vec![6]));
        b.signal(13);
        assert_eq!(b.needed(0, |_| false), 12);
        assert_eq!(b.needed(0, |k| k == 6), 13);
        // Reached marks are let go.
        assert_eq!(b.needed(12, |_| true), 13);
        assert_eq!(b.sent.len(), 1);
        // A mark nothing was noted for is waited for.
        b.signal(14);
        assert_eq!(b.needed(12, |_| false), 14);
    }

    #[test]
    fn turns_and_values() {
        assert!(!turn_on(0) && !turn_on(9) && turn_on(10) && turn_on(19) && !turn_on(20));
        assert!(pick(false, false) == Mode::Off && pick(true, false) == Mode::On);
        assert!(pick(false, true) == Mode::Turns && pick(true, true) == Mode::Turns);
    }

    #[test]
    fn rates_of_frame_times() {
        let mut ms = vec![20.0f32; 99];
        ms.push(100.0);
        let (n, rate, low) = sum(&ms);
        assert_eq!(n, 100);
        assert!((rate - 1000.0 * 100.0 / 2080.0).abs() < 1e-3);
        assert!((low - 10.0).abs() < 1e-3);
    }
}
