//! Moonshine: a word in the log when falling rain is painted.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// Falling rain is being painted. Said the first time, and again at most every two minutes, so that a log shows
/// whether drops reached the card while the title's weather was wet.
#[cold]
pub(crate) fn rain_drawn() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    static BINDS: AtomicU64 = AtomicU64::new(0);
    let binds = BINDS.fetch_add(1, Relaxed) + 1;
    let now = START.get_or_init(Instant::now).elapsed().as_secs();
    if now >= NEXT.load(Relaxed) && NEXT.fetch_max(now + 120, Relaxed) <= now {
        tracing::info!(binds, "weather: falling rain is painted");
    }
}
