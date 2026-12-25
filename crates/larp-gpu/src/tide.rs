//! Moonshine: the card's memory as a cache of the PC's.
//!
//! On the console the title's textures and buffers lie in memory the
//! processor and the card share, and the layer keeps that memory whole in the
//! PC's. What it makes on the card of a texture the title fills, or of a big
//! title buffer, is a copy: it can go whenever nothing is using it, and be
//! made again from the PC's memory at its next use. Upstream keeps such a
//! copy until the title releases the object. Here an idle one goes, sooner
//! the fuller the card is (`LARP_TIDE=0` turns it off).
//!
//! What may go (`crate::resource::ebb`, `crate::shadow::ebb`):
//! - its bytes in title memory are the truth, whole: never one the card
//!   renders to or writes, nor one the title has not said it filled whole;
//! - nobody holds it: no list, no staged view, no descriptor slot (each takes
//!   a reference, `crate::host::references`). Shaders index the descriptor
//!   heap directly, so a slot that still shows a texture is taken as a use of
//!   it, however long ago a draw named it;
//! - it was not asked for lately ([`Pass`]).
//!
//! It goes with the submitting thread's sweep: unlinked under the submission
//! lock, destroyed once every submission begun by then has finished and some
//! more have passed (`crate::host` `sweepfree`). A texture made again starts
//! in the layout the title's barriers left it in.
//!
//! The age tiers and the back-off when copies return soon are adapted from
//! larp-more-better v0.8.1 `cardmem/trim`, after Kelvaroq's
//! `card_budget/trim.rs` (GPL-3.0-or-later).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

const MB: u64 = 1 << 20;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_TIDE").is_ok_and(|v| v.trim() == "1"))
}

/// What one sweep may let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pass {
    /// Not asked for in this long, and in this many frames.
    pub(crate) idle_ms: u64,
    pub(crate) idle_frames: u64,
    /// Bytes left to let go.
    pub(crate) most: u64,
}

/// A copy that had to be made again stays this long at least.
pub(crate) const PROTECT_MS: u64 = 60_000;
/// Made again within this: it went too early.
pub(crate) const SOON_MS: u64 = 30_000;
/// A target nothing asked for in this long counts as idle, for the log.
pub(crate) const TARGET_IDLE_MS: u64 = 10_000;
/// Objects looked at in one sweep, of each kind.
pub(crate) const LOOK: usize = 2048;

/// The pass for `used` of `budget`, with the idle times `stretch` times as long.
fn pass(used: u64, budget: u64, stretch: u64) -> Option<Pass> {
    if budget == 0 {
        return None;
    }
    let full = (u128::from(used) * 100 / u128::from(budget)) as u64;
    let (idle_ms, most) = match full {
        0..60 => return None,
        60..75 => (60_000, 64 * MB),
        75..85 => (20_000, 128 * MB),
        85..95 => (6_000, 256 * MB),
        _ => (3_000, 512 * MB),
    };
    // Down to the first tier: below it there is room for everything.
    let goal = used.saturating_sub(budget / 100 * 60);
    let idle_ms = idle_ms * stretch;
    Some(Pass { idle_ms, idle_frames: idle_ms / 40, most: most.min(goal) })
}

/// The next stretch, from what a window of sweeps let go and what came back soon.
fn stretch(now: u64, gone: u64, soon: u64) -> u64 {
    if soon >= 4 && soon * 4 >= gone { (now * 2).min(4) } else { (now / 2).max(1) }
}

/// Textures, then buffers: copies let go and their bytes, copies made again,
/// and of those the ones made again soon.
static COUNTS: [[AtomicU64; 4]; 2] = [const { [const { AtomicU64::new(0) }; 4] }; 2];
pub(crate) const TEXTURES: usize = 0;
pub(crate) const BUFFERS: usize = 1;

pub(crate) fn gone(kind: usize, bytes: u64) {
    COUNTS[kind][0].fetch_add(1, Relaxed);
    COUNTS[kind][1].fetch_add(bytes, Relaxed);
}

/// A copy let go at `at` (`crate::host::moment`) was made again.
pub(crate) fn back(kind: usize, at: u64) {
    COUNTS[kind][2].fetch_add(1, Relaxed);
    if !crate::host::long_ago(at, SOON_MS, 0) {
        COUNTS[kind][3].fetch_add(1, Relaxed);
    }
}

/// What a whole look at the title's textures found, for the log: how many
/// and their bytes.
#[derive(Clone, Default)]
pub(crate) struct Found {
    /// The card renders to or writes them.
    pub(crate) targets: [u64; 2],
    /// Of those, the ones with memory of their own (not in the title's pool,
    /// where they share it), and of these the ones not asked for in
    /// [`TARGET_IDLE_MS`].
    pub(crate) own_targets: [u64; 2],
    pub(crate) idle_targets: [u64; 2],
    /// Filled by the title and used lately.
    pub(crate) busy: [u64; 2],
    /// Idle, but a descriptor slot or a list holds them.
    pub(crate) held: [u64; 2],
    /// Idle, and their bytes in title memory are not known whole.
    pub(crate) unsure: [u64; 2],
    /// Largest first.
    pub(crate) largest: Vec<(u64, String)>,
    /// The largest idle targets, likewise.
    pub(crate) largest_idle: Vec<(u64, String)>,
}

impl Found {
    pub(crate) fn add(to: &mut [u64; 2], bytes: u64) {
        to[0] += 1;
        to[1] += bytes;
    }

    /// Notes one for [`Found::largest`], described only if it is among them.
    pub(crate) fn large(&mut self, bytes: u64, what: impl FnOnce() -> String) {
        keep_large(&mut self.largest, bytes, what);
    }
}

pub(crate) fn keep_large(list: &mut Vec<(u64, String)>, bytes: u64, what: impl FnOnce() -> String) {
    const KEEP: usize = 8;
    if bytes < 4 * MB || list.len() == KEEP && list[KEEP - 1].0 >= bytes {
        return;
    }
    let at = list.partition_point(|(b, _)| *b >= bytes);
    list.insert(at, (bytes, what()));
    list.truncate(KEEP);
}

struct State {
    sweeps: u64,
    stretch: u64,
    /// [`COUNTS`] at the window's start: copies gone, and back soon.
    window: [u64; 2],
}

/// Once a second, from the submitting thread's sweep.
pub(crate) fn sweep() {
    static STATE: Mutex<State> = Mutex::new(State { sweeps: 0, stretch: 1, window: [0; 2] });
    if !on() {
        return;
    }
    let Some(f) = crate::cardmem::figures() else { return };
    let Ok(mut state) = STATE.try_lock() else { return };
    let sum = |i: usize| COUNTS[TEXTURES][i].load(Relaxed) + COUNTS[BUFFERS][i].load(Relaxed);
    state.sweeps += 1;
    if state.sweeps.is_multiple_of(10) {
        let now = [sum(0), sum(3)];
        state.stretch = stretch(state.stretch, now[0] - state.window[0], now[1] - state.window[1]);
        state.window = now;
    }
    if let Some(mut pass) = pass(f.used, f.budget, state.stretch) {
        crate::resource::ebb(&mut pass);
        crate::shadow::ebb(&mut pass);
    }
    if state.sweeps.is_multiple_of(30) {
        let n = |kind: usize, i: usize| COUNTS[kind][i].load(Relaxed);
        let found = crate::resource::ebb_found();
        let of = |[count, bytes]: [u64; 2]| format!("{count} ({} MB)", bytes / MB);
        tracing::info!(
            textures = n(TEXTURES, 0),
            textures_mb = n(TEXTURES, 1) / MB,
            textures_back = n(TEXTURES, 2),
            textures_back_soon = n(TEXTURES, 3),
            buffers = n(BUFFERS, 0),
            buffers_mb = n(BUFFERS, 1) / MB,
            buffers_back = n(BUFFERS, 2),
            buffers_back_soon = n(BUFFERS, 3),
            stretch = state.stretch,
            used_mb = f.used / MB,
            budget_mb = f.budget / MB,
            targets = %of(found.targets),
            own_targets = %of(found.own_targets),
            idle_targets = %of(found.idle_targets),
            busy = %of(found.busy),
            idle_held = %of(found.held),
            idle_unsure = %of(found.unsure),
            "tide: VRAM copies let go to the PC's memory since the start (LARP_TIDE)"
        );
        if state.sweeps.is_multiple_of(120) && !found.largest.is_empty() {
            let list: Vec<_> = found.largest.iter().map(|(bytes, what)| format!("{} MB {what}", bytes / MB)).collect();
            tracing::info!("tide: the largest title textures on the card: {}", list.join("; "));
            let list: Vec<_> = found.largest_idle.iter().map(|(bytes, what)| format!("{} MB {what}", bytes / MB)).collect();
            tracing::info!("tide: the largest render targets nothing asked for in 10 s: {}", list.join("; "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fuller_card_lets_go_sooner_and_never_past_the_goal() {
        let budget = 7000 * MB;
        assert_eq!(pass(1000 * MB, 0, 1), None);
        assert_eq!(pass(4000 * MB, budget, 1), None);
        let mut last = u64::MAX;
        for used in [4400, 5400, 6200, 6800] {
            let p = pass(used * MB, budget, 1).unwrap();
            assert!(p.idle_ms < last && p.most <= used * MB - budget / 100 * 60);
            assert!(p.idle_frames >= 60);
            last = p.idle_ms;
        }
        assert_eq!(pass(6200 * MB, budget, 4).unwrap().idle_ms, 24_000);
        assert_eq!(pass(4210 * MB, budget, 1).unwrap().most, 10 * MB);
    }

    #[test]
    fn copies_that_return_soon_slow_it_and_quiet_eases_it() {
        assert_eq!(stretch(1, 10, 3), 1);
        assert_eq!(stretch(1, 16, 4), 2);
        assert_eq!(stretch(2, 100, 24), 1);
        assert_eq!(stretch(4, 4, 4), 4);
        assert_eq!(stretch(4, 0, 0), 2);
        assert_eq!(stretch(1, 0, 0), 1);
    }

    #[test]
    fn the_largest_are_kept_in_order() {
        let mut found = Found::default();
        for mb in [5, 9, 3, 40, 7, 8, 6, 12, 20, 30, 4] {
            found.large(mb * MB, || mb.to_string());
        }
        let sizes: Vec<_> = found.largest.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(sizes, ["40", "30", "20", "12", "9", "8", "7", "6"]);
    }
}
