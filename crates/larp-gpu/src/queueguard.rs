//! Moonshine: the graphics queue is not used while a frame is presented.
//!
//! Direct3D lets any thread use a queue at any time, and `Present` runs on the
//! title's thread while others send lists, signals, waits and tile mappings to the
//! same queue. NVIDIA's driver (621.47, RTX 3060 Ti to 5090) reads address 0x1a8 at
//! `nvwgf2umx.dll+0xb1722c` inside `Present` now and then. Larp #5673 put one lock
//! around both for frame generation, whose own thread presents; this is that idea
//! for every present (`LARP_QUEUE_GUARD=0`: off). Not proven to be the cause here:
//! the `queue guard:` line counts how often the two would have met.
//!
//! The lock is a leaf: nothing is locked under it but the driver's own. A present
//! can block until the card has caught up, and the card may need what a thread
//! waiting here has yet to send, so nobody waits longer than [`MOST`].

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

const MOST: Duration = Duration::from_millis(20);

static QUEUE: AtomicUsize = AtomicUsize::new(0);
static LOCK: Mutex<()> = Mutex::new(());
static PRESENTING: AtomicBool = AtomicBool::new(false);

static PRESENTS: AtomicU64 = AtomicU64::new(0);
/// Uses of the queue that came during a present, presents that came during a use,
/// those that gave up waiting, and the longest wait in microseconds.
static DURING_PRESENT: AtomicU64 = AtomicU64::new(0);
static DURING_USE: AtomicU64 = AtomicU64::new(0);
static GAVE_UP: AtomicU64 = AtomicU64::new(0);
static LONGEST_US: AtomicU64 = AtomicU64::new(0);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_QUEUE_GUARD").map_or(true, |v| v.trim() != "0");
        tracing::info!(on, "queue guard: nothing is sent to the graphics queue during a present (LARP_QUEUE_GUARD)");
        on
    })
}

/// The graphics queue, by its address.
pub(crate) fn is(queue: usize) {
    QUEUE.store(queue, Relaxed);
}

/// The lock, or none after `most`; and whether it had to be waited for.
fn take(lock: &Mutex<()>, most: Duration) -> (Option<MutexGuard<'_, ()>>, bool) {
    let mut began = None;
    loop {
        match lock.try_lock() {
            Ok(held) => return (Some(held), began.is_some()),
            Err(TryLockError::Poisoned(e)) => return (Some(e.into_inner()), began.is_some()),
            Err(TryLockError::WouldBlock) => {}
        }
        if began.get_or_insert_with(Instant::now).elapsed() >= most {
            return (None, true);
        }
        std::thread::yield_now();
    }
}

fn guarded<R>(met: &AtomicU64, run: impl FnOnce() -> R) -> R {
    let began = Instant::now();
    let (held, waited) = take(&LOCK, MOST);
    if waited {
        met.fetch_add(1, Relaxed);
        LONGEST_US.fetch_max(began.elapsed().as_micros() as u64, Relaxed);
    }
    if held.is_none() {
        GAVE_UP.fetch_add(1, Relaxed);
    }
    run()
}

/// Runs `run`, which uses the queue at address `queue`.
#[inline]
pub(crate) fn using<R>(queue: usize, run: impl FnOnce() -> R) -> R {
    if queue != QUEUE.load(Relaxed) || !on() {
        // (Off: the meetings are counted all the same.)
        if queue == QUEUE.load(Relaxed) && PRESENTING.load(Relaxed) {
            DURING_PRESENT.fetch_add(1, Relaxed);
        }
        return run();
    }
    static OTHERS: AtomicU64 = AtomicU64::new(0);
    guarded(if PRESENTING.load(Relaxed) { &DURING_PRESENT } else { &OTHERS }, run)
}

/// Runs `run`, a present.
pub(crate) fn presenting<R>(run: impl FnOnce() -> R) -> R {
    PRESENTS.fetch_add(1, Relaxed);
    let run = || {
        PRESENTING.store(true, Relaxed);
        let result = run();
        PRESENTING.store(false, Relaxed);
        result
    };
    if on() { guarded(&DURING_USE, run) } else { run() }
}

/// With the frame-rate line.
pub(crate) fn line() {
    static LINES: AtomicU64 = AtomicU64::new(0);
    if LINES.fetch_add(1, Relaxed) % 10 != 9 {
        return;
    }
    let [presents, sends_met, presents_met, gave_up, longest_us] =
        [&PRESENTS, &DURING_PRESENT, &DURING_USE, &GAVE_UP, &LONGEST_US].map(|n| n.load(Relaxed));
    tracing::info!(
        presents, sends_met, presents_met, gave_up, longest_us,
        "queue guard: presents since the start, sends that met one, presents that met a send"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_lock_is_taken_at_once() {
        let lock = Mutex::new(());
        let (held, waited) = take(&lock, MOST);
        assert!(held.is_some() && !waited);
    }

    #[test]
    fn nobody_waits_for_ever() {
        let lock = Mutex::new(());
        let _held = lock.lock().unwrap();
        let (none, waited) = take(&lock, Duration::from_millis(3));
        assert!(none.is_none() && waited);
    }

    #[test]
    fn a_present_and_a_send_never_overlap() {
        static INSIDE: AtomicU64 = AtomicU64::new(0);
        fn inside() {
            assert_eq!(INSIDE.fetch_add(1, Relaxed), 0);
            std::thread::sleep(Duration::from_micros(50));
            INSIDE.fetch_sub(1, Relaxed);
        }
        is(8);
        std::thread::scope(|s| {
            s.spawn(|| (0..100).for_each(|_| presenting(inside)));
            s.spawn(|| (0..100).for_each(|_| using(8, inside)));
        });
        using(16, || assert!(LOCK.try_lock().is_ok(), "another queue takes no lock"));
        assert_eq!(GAVE_UP.load(Relaxed), 0);
    }
}
