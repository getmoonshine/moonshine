//! Moonshine: where the time of the thread that hands work to the card goes (on unless `LARP_STAGES=0`).
//!
//! One thread prepares and sends everything the title submits, one submission after another, and at 45 frames a
//! second it has 22.2 ms a frame for it. `crate::submitzones` marks its stages for a profiler; here the same marks
//! are clocked: `stages:` lines give each stage's milliseconds a frame, without what is inside another stage, and a
//! frame that stands out (`crate::bumps`) gets a line of its own. The wait for the translators is a stage too.

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// `submitzones::Place`'s stages, then the translators' wait.
pub(crate) const STAGES: usize = 33;
pub(crate) const TRANSLATORS: usize = STAGES - 1;
const NAMES: [&str; STAGES] = [
    "the lock", "plan", "blocked by flights", "sweep", "make waiting", "write watch", "steps", "preludes", "flush", "snapshots",
    "pieces", "texture copies", "texture reads", "texture upkeep", "texture slots", "small sends", "descriptor sends", "copies handed over", "tile mappings", "card before", "execute", "after the send", "waited-for submission",
    "queue call", "join the line", "under 256 lists", "land", "release", "present", "signal", "wait", "frame wait",
    "wait for translators",
];

static SPENT: [AtomicU64; STAGES] = [const { AtomicU64::new(0) }; STAGES];
/// Of [`SPENT`], what earlier frames had at the last present, and earlier lines at the last line.
static BY_FRAME: [AtomicU64; STAGES] = [const { AtomicU64::new(0) }; STAGES];
static BY_LINE: [AtomicU64; STAGES] = [const { AtomicU64::new(0) }; STAGES];

thread_local! {
    /// The stage this thread is in, and since when.
    static NOW: Cell<Option<(usize, Instant)>> = const { Cell::new(None) };
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_STAGES").map_or(true, |v| v.trim() != "0"))
}

/// This thread is in `stage` from now (none: in none). What it was in.
pub(crate) fn switch(stage: Option<usize>) -> Option<usize> {
    if !on() {
        return None;
    }
    let now = Instant::now();
    let was = NOW.replace(stage.map(|s| (s, now)));
    was.map(|(stage, since)| {
        SPENT[stage].fetch_add((now - since).as_nanos() as u64, Relaxed);
        stage
    })
}

/// In `stage` until the guard goes.
#[must_use]
pub(crate) struct Within(Option<usize>);

pub(crate) fn within(stage: usize) -> Within {
    Within(switch(Some(stage)))
}

impl Drop for Within {
    fn drop(&mut self) {
        switch(self.0);
    }
}

/// Since `before` was last brought up to date, which this does.
fn since(before: &[AtomicU64; STAGES]) -> [u64; STAGES] {
    std::array::from_fn(|i| {
        let now = SPENT[i].load(Relaxed);
        now.saturating_sub(before[i].swap(now, Relaxed))
    })
}

/// The stages of `spent` (nanoseconds) over `frames`, longest first, those of 0.1 ms and more.
fn text(spent: &[u64; STAGES], frames: f64) -> String {
    let mut most: Vec<(usize, f64)> = spent.iter().map(|&ns| ns as f64 / 1e6 / frames).enumerate().filter(|s| s.1 >= 0.1).collect();
    most.sort_by(|a, b| b.1.total_cmp(&a.1));
    most.iter().map(|(i, ms)| format!("{} {ms:.1}", NAMES[*i])).collect::<Vec<_>>().join(", ")
}

/// A frame was presented; `bump`: it stands out.
pub(crate) fn frame(dt_us: u32, bump: bool) {
    if !on() {
        return;
    }
    let spent = since(&BY_FRAME);
    if bump {
        tracing::info!(dt_ms = format_args!("{:.1}", f64::from(dt_us) / 1e3), "stages: in this long frame: {}", text(&spent, 1.0));
    }
}

/// With the frame-rate line.
pub(crate) fn line(frames: f64) {
    if on() && frames > 0.0 {
        let spent = since(&BY_LINE);
        if said() {
            tracing::info!("stages: milliseconds a frame: {}", text(&spent, frames));
        }
    }
}

/// Seconds of a session of which each has its lines in the log, and after them one in how many. (Every second for a whole
/// night made a log of 70 MB, three quarters of it five lines that came each second.)
const EACH: u64 = 15 * 60;
const THEN: u64 = 10;

fn has_lines(second: u64) -> bool {
    second <= EACH || second.is_multiple_of(THEN)
}

static SECOND: AtomicU64 = AtomicU64::new(0);

/// Another second's lines are about to be written.
pub(crate) fn second() {
    SECOND.fetch_add(1, Relaxed);
}

/// Whether the lines that come every second are written this time.
pub(crate) fn said() -> bool {
    has_lines(SECOND.load(Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_session_writes_one_second_in_ten() {
        assert!((0..=EACH).all(has_lines), "a run of a few minutes has all of them");
        let night = (1..=8 * 3600).filter(|s| has_lines(*s)).count();
        assert_eq!(night, 900 + (8 * 3600 - 900) / 10);
    }

    #[test]
    fn a_stage_inside_another_is_not_counted_twice() {
        let nap = || std::thread::sleep(std::time::Duration::from_millis(20));
        let before = [6, 20].map(|s: usize| SPENT[s].load(Relaxed));
        {
            let _outer = within(6);
            nap();
            {
                let _inner = within(20);
                nap();
            }
            nap();
        }
        nap();
        let [outer, inner] = [6, 20].map(|s: usize| SPENT[s].load(Relaxed));
        let [outer, inner] = [outer - before[0], inner - before[1]].map(|ns| ns / 1_000_000);
        assert!((40..56).contains(&outer) && (20..36).contains(&inner), "{outer} {inner}");
        assert!(NOW.get().is_none());
    }

    #[test]
    fn the_longest_come_first() {
        let mut spent = [0; STAGES];
        (spent[6], spent[20], spent[TRANSLATORS]) = (4_000_000, 90_000, 20_000_000);
        assert_eq!(text(&spent, 2.0), "wait for translators 10.0, steps 2.0");
    }
}
