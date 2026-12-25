//! Moonshine: how much of a frame's draws are the last frame's again (`LARP_ECHO=1`, and with `LARP_CHANGED_TURNS=1`).
//!
//! The translators spend some 75 ms of processor time a frame, all threads together, and begin from nothing each time. Work
//! kept from the frame before is worth writing only if the title says the same things again. This counts it, half a second
//! in ten, from the words the title's calls were written down as, and changes nothing.
//!
//! Each draw has a key of all that was set for it, by kind; the frame's keys are held against those of the two before it. The
//! `echo:` line says how many draws were there before: word for word; so too in the same order; all but where their buffers
//! lie; and so on. An address that is the same can still hold new numbers (a car's place): "the same" is what a kept
//! translation could be found by, not that nothing moved. A slot the draw does not use counts too, so these are least values.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::*;

const EVERY: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_millis(500);

/// The kinds of things set for a draw.
const PROGRAM: usize = 0;
const VIEWS: usize = 1;
const TABLES: usize = 2;
const NUMBERS: usize = 3;
const SHAPES: usize = 4;
const PLACE: usize = 5;
const KINDS: usize = 6;

/// What is held against the frames before: a name, and the kinds left out of the key.
const ASKS: [(&str, u32); 7] = [
    ("the same", 0),
    ("the same, but for the addresses of their constants and buffers", 1 << VIEWS),
    ("but for their tables", 1 << TABLES),
    ("but for the numbers set by hand", 1 << NUMBERS),
    ("but for both addresses and tables", 1 << VIEWS | 1 << TABLES),
    ("but for all three", 1 << VIEWS | 1 << TABLES | 1 << NUMBERS),
    ("the same program", !(1 << PROGRAM)),
];
/// After the asks: the same as before and behind the same draw as before; the same words since the draw before.
const ORDER: usize = ASKS.len();
const WORDS_SINCE: usize = ORDER + 1;
const COUNTED: usize = WORDS_SINCE + 1;

fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| ["LARP_ECHO", "LARP_CHANGED_TURNS"].iter().any(|v| std::env::var(v).is_ok_and(|v| v.trim() == "1")))
}

/// Looking now.
static LOOKING: AtomicBool = AtomicBool::new(false);
/// The frame, for the keys' age (1 to 255, never 0).
static FRAME: AtomicU32 = AtomicU32::new(1);
/// Frames looked at of which two before were too.
static FRAMES: AtomicU32 = AtomicU32::new(0);
/// Draws, then dispatches: how many, and how many of each ask were there before.
static SEEN: [[AtomicU64; COUNTED + 1]; 2] = [const { [const { AtomicU64::new(0) }; COUNTED + 1] }; 2];

/// Keys by their place, the low byte the frame.
const PLACES: usize = 1 << 19;
static KEYS: OnceLock<Box<[AtomicU64]>> = OnceLock::new();

fn mix(a: u64, b: u64) -> u64 {
    let p = u128::from(a ^ 0x9e37_79b9_7f4a_7c15) * u128::from(b ^ 0xd6e8_feb8_6659_fd93 | 1);
    p as u64 ^ (p >> 64) as u64
}

fn hash(seed: u64, words: &[u64]) -> u64 {
    words.iter().fold(mix(seed, words.len() as u64), |h, &w| mix(h, w))
}

/// Notes `key` for frame `now`; whether one of the two frames before had it.
fn before(keys: &[AtomicU64], key: u64, now: u32) -> bool {
    let (tag, at) = (key & !0xff, (key >> 40) as usize & (PLACES - 1));
    let age = |v: u64| (now + 255 - (v as u32 & 0xff)) % 255;
    let mut oldest = (0, at);
    for place in [at, at ^ 1] {
        let v = keys[place].load(Relaxed);
        if v & !0xff == tag && v & 0xff != 0 {
            // (Seen in this frame already: what it was then counted.)
            let was = age(v);
            if was != 0 {
                keys[place].store(tag | u64::from(now), Relaxed);
            }
            return was <= 2 && was != 0;
        }
        let was = if v & 0xff == 0 { 255 } else { age(v) };
        if was >= oldest.0 {
            oldest = (was, place);
        }
    }
    keys[oldest.1].store(tag | u64::from(now), Relaxed);
    false
}

/// What a recording has set so far.
pub(super) struct Echo {
    /// It was looked at from its first call.
    whole: bool,
    slots: [u64; 512],
    kinds: [u64; KINDS],
    since: u64,
    last: u64,
}

impl Echo {
    fn new() -> Self {
        Self { whole: false, slots: [0; 512], kinds: [0; KINDS], since: 0, last: 0 }
    }

    /// `slot` of `kind` now holds what hashes to `value`.
    fn set(&mut self, kind: usize, slot: usize, value: u64) {
        let slot = slot & 511;
        let value = mix(value, (kind * 512 + slot) as u64);
        self.kinds[kind] ^= std::mem::replace(&mut self.slots[slot], value) ^ value;
        self.since = mix(self.since, value);
    }

    fn key(&self, without: u32, draw: u64) -> u64 {
        (0..KINDS).filter(|k| without >> k & 1 == 0).fold(mix(draw, u64::from(without)), |h, k| mix(h, self.kinds[k]))
    }

    fn call(&mut self, op: u64, w: &[u64], keys: &[AtomicU64], now: u32) {
        let first = w.first().copied().unwrap_or(0);
        let side = (first & 1) as usize;
        match op {
            plain_op::SET_PIPELINE => self.set(PROGRAM, 0, first),
            // Slots of the array: 1-15 what there is one of, 32-159 views, 160-287 tables, 288-511 numbers.
            ROOT_VIEW => self.set(VIEWS, 32 + side * 64 + ((first >> 32) as usize & 63), word(w, 1)),
            plain_op::GRAPHICS_VIEW => self.set(VIEWS, 32 + (first as usize & 63), word(w, 1)),
            plain_op::COMPUTE_VIEW => self.set(VIEWS, 96 + (first as usize & 63), word(w, 1)),
            TABLE => self.set(TABLES, 160 + side * 64 + ((first >> 32) as usize & 63), word(w, 1)),
            plain_op::GRAPHICS_CONSTANT => self.set(NUMBERS, 288 + ((first * 16 + word(w, 2)) as usize % 112), word(w, 1)),
            plain_op::COMPUTE_CONSTANT => self.set(NUMBERS, 400 + ((first * 16 + word(w, 2)) as usize % 112), word(w, 1)),
            GRAPHICS_CONSTANTS | COMPUTE_CONSTANTS => {
                let base = if op == GRAPHICS_CONSTANTS { 288 } else { 400 };
                self.set(NUMBERS, base + ((first as u32 as usize * 16 + (first >> 32) as usize) % 112), hash(1, &w[1..]));
            }
            INDEX_BUFFER => self.set(SHAPES, 1, hash(2, w)),
            VERTEX_BUFFERS => self.set(SHAPES, 2 + (first as u32 as usize & 7), hash(3, w)),
            plain_op::TOPOLOGY => self.set(SHAPES, 10, first),
            TARGETS => self.set(PLACE, 11, hash(4, w)),
            VIEWPORTS => self.set(PLACE, 12, hash(5, w)),
            SCISSORS => self.set(PLACE, 13, hash(6, w)),
            plain_op::STENCIL_REF => self.set(PLACE, 14, first),
            BLEND_FACTOR => self.set(PLACE, 15, hash(7, w)),
            plain_op::DRAW_INDEXED | plain_op::DRAW | plain_op::DISPATCH_MESH | plain_op::DISPATCH_MESH_X | plain_op::EXECUTE_INDIRECT => {
                self.work(0, hash(op, w), keys, now);
            }
            plain_op::DISPATCH | plain_op::DISPATCH_X => self.work(1, hash(op, w), keys, now),
            _ => {}
        }
    }

    fn work(&mut self, sort: usize, draw: u64, keys: &[AtomicU64], now: u32) {
        let seen = &SEEN[sort];
        let look = |at: usize, key: u64| {
            if before(keys, mix(key, (at + 100 * sort) as u64), now) {
                seen[1 + at].fetch_add(1, Relaxed);
            }
        };
        let whole = self.key(0, draw);
        look(0, whole);
        for (at, (_, without)) in ASKS.iter().enumerate().skip(1) {
            look(at, self.key(*without, draw));
        }
        look(ORDER, mix(whole, self.last));
        look(WORDS_SINCE, mix(self.since, draw));
        seen[0].fetch_add(1, Relaxed);
        (self.last, self.since) = (whole, 0);
    }
}

/// A chunk of a recording is about to be translated; `echo`: what the recording keeps.
#[inline]
pub(super) fn look(stream: &[u64], echo: &Mutex<Option<Box<Echo>>>) {
    if LOOKING.load(Relaxed) {
        look_at(stream, echo);
    }
}

#[cold]
fn look_at(stream: &[u64], echo: &Mutex<Option<Box<Echo>>>) {
    let Some(keys) = KEYS.get() else { return };
    let mut echo = held(echo);
    let echo = echo.get_or_insert_with(|| Box::new(Echo::new()));
    let now = FRAME.load(Relaxed);
    for (op, w) in commands(stream) {
        if op == RESET {
            **echo = Echo::new();
            echo.whole = true;
            echo.set(PROGRAM, 0, word(w, 0));
        } else if echo.whole {
            echo.call(op, w, keys, now);
        }
    }
}

/// A frame was presented.
pub(super) fn frame(now: Instant) {
    if !wanted() {
        return;
    }
    static SINCE: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
    let mut since = held(&SINCE);
    let (begun, frames) = since.get_or_insert((now, 0));
    let looking = LOOKING.load(Relaxed);
    if !looking {
        if now.duration_since(*begun) >= EVERY {
            KEYS.get_or_init(|| (0..PLACES).map(|_| AtomicU64::new(0)).collect());
            (*begun, *frames) = (now, 0);
            clear();
            LOOKING.store(true, Relaxed);
        }
        return;
    }
    FRAME.store(FRAME.load(Relaxed) % 255 + 1, Relaxed);
    *frames += 1;
    if *frames == 3 {
        // The first frames had nothing before them.
        clear();
    } else if *frames > 3 {
        FRAMES.store(*frames - 3, Relaxed);
    }
    if now.duration_since(*begun) >= LOOK && *frames >= 8 {
        LOOKING.store(false, Relaxed);
        *begun = now;
        line();
    }
}

fn clear() {
    SEEN.iter().flatten().for_each(|c| c.store(0, Relaxed));
    FRAMES.store(0, Relaxed);
}

fn line() {
    let frames = f64::from(FRAMES.load(Relaxed).max(1));
    for (sort, seen) in ["draws", "compute jobs"].iter().zip(&SEEN) {
        let all = seen[0].load(Relaxed);
        if all == 0 {
            continue;
        }
        let share = |at: usize| 100.0 * seen[1 + at].load(Relaxed) as f64 / all as f64;
        let asks = ASKS.iter().enumerate().map(|(at, (name, _))| format!("{name} {:.0}%", share(at))).collect::<Vec<_>>().join(", ");
        tracing::info!(
            "echo: {:.0} {sort} a frame, there in the two frames before: {asks}; the same behind the same one {:.0}%; the same calls since the one \
             before {:.0}% (LARP_ECHO)",
            all as f64 / frames,
            share(ORDER),
            share(WORDS_SINCE),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Vec<AtomicU64> {
        (0..PLACES).map(|_| AtomicU64::new(0)).collect()
    }

    #[test]
    fn a_key_is_known_for_two_frames_and_once_a_frame() {
        let keys = keys();
        let key = mix(3, 4);
        assert!(!before(&keys, key, 254));
        assert!(!before(&keys, key, 254), "of the same frame");
        assert!(before(&keys, key, 255));
        assert!(before(&keys, key, 1), "the frames go round");
        assert!(before(&keys, key, 3));
        assert!(!before(&keys, key, 6), "too long ago");
        assert!(before(&keys, key, 7));
    }

    #[test]
    fn a_draw_is_told_by_what_was_set_and_not_by_when() {
        let (keys, mut a, mut b) = (keys(), Echo::new(), Echo::new());
        let set = |e: &mut Echo, op: u64, w: &[u64]| e.call(op, w, &keys, 9);
        set(&mut a, plain_op::SET_PIPELINE, &[7]);
        set(&mut a, plain_op::GRAPHICS_VIEW, &[1, 0x1000]);
        set(&mut a, plain_op::GRAPHICS_VIEW, &[2, 0x2000]);
        // The same in another order, over other things set before.
        set(&mut b, plain_op::GRAPHICS_VIEW, &[2, 0x9000]);
        set(&mut b, plain_op::GRAPHICS_VIEW, &[2, 0x2000]);
        set(&mut b, plain_op::SET_PIPELINE, &[6]);
        set(&mut b, plain_op::GRAPHICS_VIEW, &[1, 0x1000]);
        set(&mut b, plain_op::SET_PIPELINE, &[7]);
        assert_eq!(a.key(0, 5), b.key(0, 5));
        assert_ne!(a.key(0, 5), a.key(0, 6));
        // Another address: the same but for the views alone.
        set(&mut b, plain_op::GRAPHICS_VIEW, &[1, 0x1100]);
        assert_ne!(a.key(0, 5), b.key(0, 5));
        assert_eq!(a.key(1 << VIEWS, 5), b.key(1 << VIEWS, 5));
        assert_ne!(a.key(1 << TABLES, 5), b.key(1 << TABLES, 5));
        // Another program.
        set(&mut b, plain_op::SET_PIPELINE, &[8]);
        assert_ne!(a.key(!(1 << PROGRAM), 5), b.key(!(1 << PROGRAM), 5));
    }

    #[test]
    fn kinds_do_not_share_places() {
        // 128 views, 128 tables and twice 112 numbers fit behind the first 32.
        assert_eq!((32 + 128, 160 + 128, 288 + 112, 400 + 112), (160, 288, 400, 512));
    }
}
