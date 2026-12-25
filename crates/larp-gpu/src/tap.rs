//! Moonshine: what of the card's memory nothing of ours names, and who
//! takes it.
//!
//! The system says how much this process uses; `crate::hostmem` names what
//! the layer made. The rest ([`dark`]) is the driver's, the runtime's and
//! DLSS's. In a run before Moonshine it was 1.3 to 1.5 GB on an 8 GB card and
//! rose at every reading. This reads it each second and logs it every half
//! minute beside the counts of what may feed it: pipelines bound for the
//! first time, command allocators alive. What can be asked about by itself
//! is: the use is read right before and after ([`probe`]), and other threads
//! allocate meanwhile, so one reading is rough and a sum less so.
//! `LARP_TAP=0` turns it off.
//!
//! Frame generation can be told to give its memory back while the card is
//! full (`LARP_FG_YIELD=1`, off by default): [`generation_yields`].

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

const MB: u64 = 1 << 20;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::enabled_by_default("LARP_TAP"))
}

/// The process's use of the card's own memory, asked of the system now.
fn used_now() -> Option<u64> {
    Some(crate::host::host()?.video_memory_groups()?[0][1])
}

/// Runs `f`, a rare thing that takes or gives memory, and logs by how much
/// the use changed over it.
pub(crate) fn probe<R>(what: &'static str, f: impl FnOnce() -> R) -> R {
    if !on() {
        return f();
    }
    let before = used_now();
    let result = f();
    if let (Some(before), Some(after)) = (before, used_now()) {
        tracing::info!(what, change_mb = (after as i64 - before as i64) / MB as i64, used_mb = after / MB, "tap: VRAM over one event");
    }
    result
}

/// Pipelines bound for the first time since the start.
static FIRST_BINDS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn first_bind() {
    FIRST_BINDS.fetch_add(1, Relaxed);
}

/// What the use fell by over the release of command allocators, in bytes.
static ALLOCATORS_GAVE: AtomicI64 = AtomicI64::new(0);

/// Releases a command allocator (by `release`), and counts what it gave.
pub(crate) fn allocator_goes(release: impl FnOnce()) {
    let before = if on() { used_now() } else { None };
    release();
    if let Some(before) = before
        && let Some(after) = used_now()
    {
        ALLOCATORS_GAVE.fetch_add(before as i64 - after as i64, Relaxed);
    }
}

/// `used` less what the layer names and holds free.
fn dark(used: u64, account: &crate::hostmem::Account) -> u64 {
    let card = crate::hostmem::Place::Card as usize;
    let named: u64 = account.pools.iter().map(|p| p[card]).sum();
    used.saturating_sub(named + account.free[card])
}

struct State {
    seconds: u64,
    first: Option<u64>,
    last: u64,
    peak: u64,
    binds: u64,
    generation: Yield,
}

/// Once a second, from the submitting thread's sweep.
pub(crate) fn second() {
    static STATE: Mutex<State> = Mutex::new(State {
        seconds: 0, first: None, last: 0, peak: 0, binds: 0, generation: Yield::NEW,
    });
    let Some(f) = crate::cardmem::figures() else { return };
    let Ok(mut s) = STATE.try_lock() else { return };
    if yield_on() {
        let was = YIELDS.load(Relaxed);
        let now = s.generation.step(f.used, f.budget);
        YIELDS.store(now, Relaxed);
        if was != now {
            tracing::info!(
                yields = now, used_mb = f.used / MB, budget_mb = f.budget / MB, gave_mb = s.generation.gave / MB,
                "tap: frame generation gives its memory back while the card is full (LARP_FG_YIELD)"
            );
        }
    }
    if !on() {
        return;
    }
    let dark = dark(f.used, &crate::hostmem::now());
    s.peak = s.peak.max(dark);
    s.seconds += 1;
    if !s.seconds.is_multiple_of(30) {
        return;
    }
    let first = *s.first.get_or_insert(dark);
    let binds = FIRST_BINDS.load(Relaxed);
    let [alive, idle, released] = crate::allocators::pool_counts();
    tracing::info!(
        untracked_mb = dark / MB,
        change_mb = (dark as i64 - s.last as i64) / MB as i64,
        since_first_mb = (dark as i64 - first as i64) / MB as i64,
        peak_mb = s.peak / MB,
        used_mb = f.used / MB,
        first_binds = binds,
        new_binds = binds - s.binds,
        allocators = alive,
        allocators_idle = idle,
        allocators_released = released,
        allocators_gave_mb = ALLOCATORS_GAVE.load(Relaxed) / MB as i64,
        generation_yields = YIELDS.load(Relaxed),
        "tap: VRAM nothing of the layer's names (LARP_TAP)"
    );
    s.last = dark;
    s.binds = binds;
}

fn yield_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_FG_YIELD").is_ok_and(|v| v.trim() == "1"))
}

static YIELDS: AtomicBool = AtomicBool::new(false);

/// Whether frame generation is to be off and hold no memory now.
pub(crate) fn generation_yields() -> bool {
    YIELDS.load(Relaxed)
}

/// When frame generation goes and comes back, in seconds of [`step`]s.
struct Yield {
    away: bool,
    /// Seconds the card has been full (at work) or had room (away).
    held: u64,
    /// Seconds since it last went or came back.
    since: u64,
    /// The use when it went, and what it gave.
    at: u64,
    gave: u64,
    /// The least it stays away: longer each time it had to go again soon.
    least: u64,
}

impl Yield {
    const NEW: Yield = Yield { away: false, held: 0, since: 0, at: 0, gave: 0, least: 60 };

    fn step(&mut self, used: u64, budget: u64) -> bool {
        self.since += 1;
        if budget == 0 {
            return self.away;
        }
        if self.away {
            if self.since == 5 {
                // (The title may have freed a scene meanwhile: that is not
                // what must be free again.)
                self.gave = self.at.saturating_sub(used).min(800 * MB);
            }
            // There must be room for what it gave, and a twentieth more.
            let room = used + self.gave.max(300 * MB) < budget / 20 * 19;
            self.held = if room { self.held + 1 } else { 0 };
            if self.since >= self.least && self.held >= 10 {
                (self.away, self.held, self.since) = (false, 0, 0);
            }
        } else {
            self.held = if used >= budget / 100 * 98 { self.held + 1 } else { 0 };
            if self.held >= 5 {
                self.least = if self.gave != 0 && self.since < 120 { (self.least * 2).min(960) } else { 60 };
                (self.away, self.held, self.since, self.at) = (true, 0, 0, used);
            }
        }
        self.away
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_goes_when_full_for_a_while_and_comes_back_with_room() {
        let (full, budget) = (990 * MB * 7, 1000 * MB * 7);
        let mut y = Yield::NEW;
        assert!((0..4).all(|_| !y.step(full, budget)));
        // One easier second starts the count again.
        assert!(!y.step(budget / 2, budget));
        assert!((0..4).all(|_| !y.step(full, budget)));
        assert!(y.step(full, budget));
        // It gave 400 MB, but its room is not free: it stays away.
        assert!((0..200).all(|_| y.step(full - 400 * MB, budget)));
        assert_eq!(y.gave, 400 * MB);
        assert!((0..9).all(|_| y.step(budget / 2, budget)));
        assert!(!y.step(budget / 2, budget));
        // Full again at once: away for longer.
        assert!((0..5).map(|_| y.step(full, budget)).last().unwrap());
        assert_eq!(y.least, 120);
        assert!((0..119).all(|_| y.step(budget / 2, budget)));
        assert!(!y.step(budget / 2, budget));
        let mut y = Yield::NEW;
        assert!(!y.step(1, 0));
    }
}
