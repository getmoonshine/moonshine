//! Moonshine: what the translators did while a submission waited long for
//! them (`LARP_STALLS=0`: not logged).
//!
//! Most of a slow frame can be that wait with no more to translate than in
//! any other frame. Either the threads had no processor, or they waited
//! inside their work, or there was one long list. The processor cycles they
//! got beside the time they were at work tell the first two from the third.
//! Read once per recording, not per chunk as [`super::trace`] does.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// A wait from here on is told of.
const LONG_US: u64 = 25_000;
/// Between two lines at least.
const EVERY_MS: u64 = 100;

/// Runs shorter than this hold nobody up.
const NOTED_US: u64 = 1_000;
const KEPT: usize = 128;

/// A recording's stay with a translator.
#[derive(Clone, Copy)]
struct Ran {
    from: Instant,
    us: u64,
    words: u64,
}

static LAST_RUNS: std::sync::Mutex<std::collections::VecDeque<Ran>> = std::sync::Mutex::new(std::collections::VecDeque::new());

/// Of the runs that lasted into a wait begun at `since`, the last to end and the longest: how long each took, how long
/// before (minus) or behind the wait's beginning it began, and its words. Nobody waits for one that was begun early
/// and is short; one that is long, or begun late, is the wait.
fn told(runs: &[Ran], since: Instant) -> String {
    let within = |r: &&Ran| r.from + std::time::Duration::from_micros(r.us) > since;
    let one = |r: &Ran| {
        let begun = if r.from >= since { (r.from - since).as_micros() as f64 } else { -((since - r.from).as_micros() as f64) };
        format!("{:.1} ms, begun at {:+.1}, {} words", r.us as f64 / 1e3, begun / 1e3, r.words)
    };
    let last = runs.iter().filter(within).max_by_key(|r| r.from + std::time::Duration::from_micros(r.us));
    let mut long: Vec<&Ran> = runs.iter().filter(within).collect();
    long.sort_by_key(|r| std::cmp::Reverse(r.us));
    let long: Vec<String> = long.into_iter().take(3).map(one).collect();
    format!("last to end: {}; longest: {}", last.map_or_else(|| "none".into(), one), long.join(" | "))
}

static WORK_US: AtomicU64 = AtomicU64::new(0);
static CYCLES: AtomicU64 = AtomicU64::new(0);
static RUNS: AtomicU64 = AtomicU64::new(0);

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::enabled_by_default("LARP_STALLS"))
}

/// One recording's time on a translator.
pub(super) struct Work<'a>(Option<(Instant, u64, &'a AtomicU64, u64)>);

impl<'a> Work<'a> {
    /// `words`: the recording's count of words translated.
    pub(super) fn begin(worker: bool, words: &'a AtomicU64) -> Self {
        Self((worker && on()).then(|| (Instant::now(), super::trace::thread_cycles().unwrap_or(0), words, words.load(Relaxed))))
    }
}

impl Drop for Work<'_> {
    fn drop(&mut self) {
        let Some((at, cycles, words, had)) = self.0 else { return };
        let (us, cycles) = (at.elapsed().as_micros() as u64, super::trace::thread_cycles().unwrap_or(0).saturating_sub(cycles));
        crate::waits::worked(us, cycles);
        WORK_US.fetch_add(us, Relaxed);
        CYCLES.fetch_add(cycles, Relaxed);
        RUNS.fetch_add(1, Relaxed);
        if us >= NOTED_US {
            let mut last = LAST_RUNS.lock().unwrap_or_else(|e| e.into_inner());
            if last.len() == KEPT {
                last.pop_front();
            }
            last.push_back(Ran { from: at, us, words: words.load(Relaxed).wrapping_sub(had) });
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Seen {
    work_us: u64,
    cycles: u64,
    runs: u64,
}

pub(super) fn seen() -> Seen {
    Seen { work_us: WORK_US.load(Relaxed), cycles: CYCLES.load(Relaxed), runs: RUNS.load(Relaxed) }
}

/// The share of their time at work the threads had a processor in, in
/// percent of what is usual for them.
fn ran(slow: Seen, all: Seen) -> u64 {
    let part = u128::from(slow.cycles) * u128::from(all.work_us) * 100;
    let usual = u128::from(slow.work_us) * u128::from(all.cycles);
    part.checked_div(usual).unwrap_or(0) as u64
}

/// A submission waited `total_us`: `inline_us` of it translating itself,
/// `sleep_us` asleep.
pub(super) fn tell(before: Seen, total_us: u64, inline_us: u64, sleep_us: u64, incomplete: usize, lists: usize) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    static SKIPPED: AtomicU64 = AtomicU64::new(0);
    crate::waits::waited(total_us, inline_us, sleep_us);
    if total_us < LONG_US || !on() {
        return;
    }
    let now = crate::host::now_ms();
    if now < LAST.load(Relaxed) + EVERY_MS {
        SKIPPED.fetch_add(1, Relaxed);
        return;
    }
    LAST.store(now, Relaxed);
    let since = Instant::now().checked_sub(std::time::Duration::from_micros(total_us)).unwrap_or_else(Instant::now);
    let runs: Vec<Ran> = LAST_RUNS.lock().unwrap_or_else(|e| e.into_inner()).iter().copied().collect();
    let all = seen();
    let slow = Seen {
        work_us: all.work_us - before.work_us,
        cycles: all.cycles - before.cycles,
        runs: all.runs - before.runs,
    };
    tracing::info!(
        waited_ms = total_us / 1000,
        own_ms = inline_us / 1000,
        asleep_ms = sleep_us / 1000,
        lists,
        incomplete,
        translators = super::threads(),
        threads_at_work = format_args!("{:.1}", slow.work_us as f64 / total_us as f64),
        ran_percent = ran(slow, all),
        recordings = slow.runs,
        skipped = SKIPPED.swap(0, Relaxed),
        runs = told(&runs, since),
        "stall: a submission waited for the translators (LARP_STALLS); ran_percent far under 100: they had no processor or waited inside"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_to_end_and_the_longest_are_told_and_those_before_the_wait_are_not() {
        let t = Instant::now();
        let at = |ms: u64, us: u64| Ran { from: t + std::time::Duration::from_millis(ms), us, words: us };
        let said = told(&[at(0, 9_000), at(5, 20_000), at(22, 4_000)], t + std::time::Duration::from_millis(10));
        assert_eq!(said, "last to end: 4.0 ms, begun at +12.0, 4000 words; longest: 20.0 ms, begun at -5.0, 20000 words | 4.0 ms, begun at +12.0, 4000 words");
    }

    #[test]
    fn threads_with_half_a_processor_read_as_half_the_usual() {
        let all = Seen { work_us: 1000, cycles: 4_000_000, runs: 9 };
        assert_eq!(ran(Seen { work_us: 100, cycles: 200_000, runs: 1 }, all), 50);
        assert_eq!(ran(Seen { work_us: 100, cycles: 400_000, runs: 1 }, all), 100);
        assert_eq!(ran(Seen::default(), all), 0);
        assert_eq!(ran(Seen::default(), Seen::default()), 0);
    }
}
