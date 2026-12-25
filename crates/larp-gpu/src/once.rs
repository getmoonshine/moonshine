//! Moonshine: the card is told of render targets once something is drawn to them
//! (`LARP_TARGETS_ONCE=1`, or the turns of `crate::lab`).
//!
//! The cost race (December 2026, RTX 5060): a change of targets costs the card
//! 2.8 microseconds also where nothing is drawn before the next one; setting the
//! same ones again costs nothing. The title's targets were set on the host list
//! as it named them. With this a draw's bind sets them
//! (`State::flush_replay` in `crate::draw`), as it did already for the first
//! draw of each recording.
//!
//! The list keeps a key of what was set last, for the lab's counts. A pass of the
//! layer's that sets other targets forgets it.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use crate::lab::{Count, count};

/// What a host list knows of its targets.
#[derive(Default)]
pub(crate) struct Targets {
    /// Of those set last (0: not known).
    key: AtomicU64,
    /// Something was drawn since.
    drawn: AtomicBool,
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_TARGETS_ONCE").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("render targets: set once something is drawn to them (LARP_TARGETS_ONCE=1)");
        }
        on
    }) || crate::lab::on(crate::lab::Idea::Targets)
}

impl Targets {
    pub(crate) fn forget(&self) {
        self.key.store(0, Relaxed);
    }

    pub(crate) fn drawn(&self) {
        self.drawn.store(true, Relaxed);
    }

    /// Targets with `key` are to be set: whether they must be.
    pub(crate) fn set(&self, key: u64) -> bool {
        self.set_with(key, on())
    }

    fn set_with(&self, key: u64, on: bool) -> bool {
        let key = key.max(1);
        let same = self.key.swap(key, Relaxed) == key;
        if crate::lab::running() {
            count(Count::Targets, 1);
            count(Count::TargetsSame, u64::from(same));
            count(Count::TargetsUndrawn, u64::from(!same && !self.drawn.load(Relaxed)));
        }
        if !same {
            self.drawn.store(false, Relaxed);
        }
        !(same && on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_targets_are_left_out() {
        let t = Targets::default();
        assert!(t.set_with(7, true));
        assert!(!t.set_with(7, true) && t.set_with(7, false));
        assert!(t.set_with(8, true) && t.set_with(7, true));
        t.forget();
        assert!(t.set_with(7, true));
        // A key of nothing is a key too.
        assert!(t.set_with(0, true) && !t.set_with(0, true));
    }
}
