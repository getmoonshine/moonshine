//! Moonshine: every wait of a submission for the translators, and what those did meanwhile (on with `LARP_STAGES`).
//!
//! `crate::list`'s `stall:` lines tell of waits of 25 ms and more. Most of the 8 to 10 ms a frame waits come in small
//! pieces that never get there. `translators:` lines add all of them up, for plain frames and for each idea of a test
//! that takes turns (`crate::lab`) by itself: the time waited, how much of it the submitting thread translated in, and,
//! of the time the translators had a list in hand, the share they had a processor in. What they stood at is timed where
//! they block: a table's lock, a pipeline, the guards' and the journal's.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// Per idea: frames, waits, microseconds waited, own work in it, asleep in it.
const FIELDS: usize = 5;
static WAITS: [[AtomicU64; FIELDS]; crate::lab::MANY] = [const { [const { AtomicU64::new(0) }; FIELDS] }; crate::lab::MANY];
/// Per idea: microseconds at work, cycles in it, then by [`Inside`].
const PARTS: usize = 2 + INSIDES.len();
static WORK: [[AtomicU64; PARTS]; crate::lab::MANY] = [const { [const { AtomicU64::new(0) }; PARTS] }; crate::lab::MANY];

/// What a translator stands at.
#[derive(Clone, Copy)]
pub(crate) enum Inside {
    Table,
    PipelineWait,
    PipelineMake,
    Watch,
}
const INSIDES: [&str; 4] = ["a table's lock", "another's pipeline", "making a pipeline", "the memory watch"];

/// A submission waited `total` microseconds, `own` of it translating, `asleep` of it asleep.
pub(crate) fn waited(total: u64, own: u64, asleep: u64) {
    if crate::stages::on() {
        for (to, n) in WAITS[crate::lab::now()][1..].iter().zip([1, total, own, asleep]) {
            to.fetch_add(n, Relaxed);
        }
    }
}

/// A translator had a list in hand for `us`, and got `cycles`.
pub(crate) fn worked(us: u64, cycles: u64) {
    if crate::stages::on() {
        let to = &WORK[crate::lab::now()];
        to[0].fetch_add(us, Relaxed);
        to[1].fetch_add(cycles, Relaxed);
    }
}

/// Times a translator's stand at something until dropped; nothing on other threads.
#[must_use]
pub(crate) struct Stand(Option<(Inside, Instant)>);

pub(crate) fn stand(at: Inside) -> Stand {
    Stand((crate::stages::on() && crate::list::translating()).then(|| (at, Instant::now())))
}

impl Drop for Stand {
    fn drop(&mut self) {
        if let Some((at, since)) = self.0 {
            WORK[crate::lab::now()][2 + at as usize].fetch_add(since.elapsed().as_micros() as u64, Relaxed);
        }
    }
}

/// Forgets the plain frames so far: the load.
pub(crate) fn restart() {
    WAITS[0].iter().chain(&WORK[0]).for_each(|n| n.store(0, Relaxed));
}

fn counter() -> u64 {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: reads the processor's clock.
    return unsafe { core::arch::x86_64::_rdtsc() };
    #[cfg(not(target_arch = "x86_64"))]
    0
}

/// A frame was presented.
pub(crate) fn frame() {
    if crate::stages::on() {
        WAITS[crate::lab::now()][0].fetch_add(1, Relaxed);
    }
}

/// With every sixth frame-rate line.
pub(crate) fn line() {
    static SINCE: OnceLock<(Instant, u64)> = OnceLock::new();
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let &(at, ticks) = SINCE.get_or_init(|| (Instant::now(), counter()));
    if !crate::stages::on() || CALLS.fetch_add(1, Relaxed) % 6 != 5 {
        return;
    }
    // What a thread that never stops gets in a microsecond.
    let full = (counter() - ticks) as f64 / at.elapsed().as_micros().max(1) as f64;
    for idea in 0..crate::lab::MANY {
        let n: [f64; FIELDS] = std::array::from_fn(|i| WAITS[idea][i].load(Relaxed) as f64);
        let w: [f64; PARTS] = std::array::from_fn(|i| WORK[idea][i].load(Relaxed) as f64);
        if n[0] < 20.0 {
            continue;
        }
        let ms = |us: f64| format!("{:.2}", us / 1e3 / n[0]);
        let stood = INSIDES.iter().zip(&w[2..]).map(|(name, &us)| format!("{name} {}", ms(us))).collect::<Vec<_>>().join(", ");
        tracing::info!(
            idea = crate::lab::name(idea), frames = n[0], waits = format_args!("{:.1}", n[1] / n[0]), waited_ms = ms(n[2]),
            own_ms = ms(n[3]), asleep_ms = ms(n[4]), at_work_ms = ms(w[0]), ran_percent = format_args!("{:.0}", share(w[1], w[0], full)),
            stood_ms = stood, "translators: a frame's waits for them, and what they did, all of them together"
        );
    }
}

/// Of `us`, the percent in which `cycles` were got, at `full` a microsecond.
fn share(cycles: f64, us: f64, full: f64) -> f64 {
    let most = us * full;
    if most > 0.0 { cycles * 100.0 / most } else { 0.0 }
}

#[test]
fn a_thread_with_half_its_cycles_ran_half_the_time() {
    assert_eq!(share(1850.0, 1.0, 3700.0), 50.0);
    assert_eq!(share(1.0, 0.0, 3700.0), 0.0);
}
