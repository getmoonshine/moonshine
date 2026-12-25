//! Moonshine: the PC's memory and the card's as one, as near as D3D12 lets
//! them be. Windows already moves memory between the two; what it lacks is
//! who may stay and what may go. Two rules say so:
//!
//! - **Claim** (`LARP_CLAIM=0` turns it off). `SetVideoMemoryReservation`
//!   tells the system how much of the card this process cannot do without:
//!   what it uses, within what the system offers. Under contention the
//!   desktop, browsers and launchers are then moved out first and this
//!   process's budget holds. Asked again when the use has moved by
//!   [`STEP`], never more often than [`EVERY`].
//! - **Drift** (`crate::resource` `idle`, `LARP_RESIDENCY_IDLE_LOW=0`).
//!   Textures of the title's no list has named for a while are given the
//!   lowest residency priority, so they are what the system takes to the
//!   PC's memory first when it needs room.
//!
//! What really leaves the card is `crate::tide`'s. Neither rule here changes what is drawn or when a resource may be used: priorities
//! and reservations are hints, and a resource stays resident in D3D12's
//! terms throughout.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(4);
const STEP: u64 = 128 << 20;

/// Bytes of the textures marked to go first.
static DRIFTING: AtomicU64 = AtomicU64::new(0);

pub(crate) fn drifted(bytes: u64) {
    DRIFTING.fetch_add(bytes, Relaxed);
}

pub(crate) fn returned(bytes: u64) {
    let _ = DRIFTING.fetch_update(Relaxed, Relaxed, |now| Some(now.saturating_sub(bytes)));
}

pub(crate) fn drifting() -> u64 {
    DRIFTING.load(Relaxed)
}

/// Images the card draws into, among those marked: bytes and how many now, marked so far, and used again so far.
static TARGETS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn target_drifted(bytes: u64) {
    TARGETS[0].fetch_add(bytes, Relaxed);
    TARGETS[1].fetch_add(1, Relaxed);
    TARGETS[2].fetch_add(1, Relaxed);
}

/// One marked is gone for good.
pub(crate) fn target_gone(bytes: u64) {
    for (of, less) in TARGETS.iter().zip([bytes, 1]) {
        let _ = of.fetch_update(Relaxed, Relaxed, |now| Some(now.saturating_sub(less)));
    }
}

/// One marked is used again.
pub(crate) fn target_returned(bytes: u64) {
    target_gone(bytes);
    TARGETS[3].fetch_add(1, Relaxed);
}

/// No more than this is trusted to have left.
const RELIEF_MOST: u64 = 600 << 20;

/// Bytes of the card's use that need no room of their own (`LARP_IDLE_TARGETS`): nothing has used them for a while, and
/// Windows takes them first. The streamed textures are thinned for what is left, so far ones keep their detail.
pub(crate) fn relief() -> u64 {
    if crate::resource::idle_targets() { drifting().min(RELIEF_MOST) } else { 0 }
}

/// Every half minute: what may go, and how often what went came back.
fn say(used: u64, budget: u64) {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    if !crate::resource::idle_targets() || !CALLS.fetch_add(1, Relaxed).is_multiple_of(8) {
        return;
    }
    let [bytes, now, marked, back] = [0, 1, 2, 3].map(|i| TARGETS[i].load(Relaxed));
    tracing::info!(
        idle_targets = now,
        idle_targets_mb = bytes >> 20,
        all_idle_mb = drifting() >> 20,
        marked,
        used_again = back,
        relief_mb = relief() >> 20,
        used_mb = used >> 20,
        budget_mb = budget >> 20,
        level = crate::cardmem::pressure_level(),
        "idle targets: images nothing uses, first to leave VRAM (LARP_IDLE_TARGETS)"
    );
}

fn claim_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::enabled_by_default("LARP_CLAIM"))
}

/// What to reserve: the use, within what is offered (`available`, beside
/// the `current` reservation) and nine tenths of the budget. `None`: the
/// reservation is near enough.
fn claim(used: u64, budget: u64, available: u64, current: u64) -> Option<u64> {
    let offered = available.max(current);
    let want = used.min(budget / 10 * 9).min(offered) >> 20 << 20;
    (want != 0 && want.abs_diff(current) >= STEP).then_some(want)
}

struct Claimed {
    at: Option<Instant>,
    refused: u32,
}

/// Once a frame, from the frame's thread; a clock read but every [`EVERY`].
pub(crate) fn tick() {
    static STATE: Mutex<Claimed> = Mutex::new(Claimed { at: None, refused: 0 });
    if !claim_enabled() {
        return;
    }
    let Ok(mut state) = STATE.try_lock() else { return };
    if state.refused >= 3 || state.at.is_some_and(|at| at.elapsed() < EVERY) {
        return;
    }
    state.at = Some(Instant::now());
    let Some(host) = crate::host::host() else { return };
    let Some([[budget, used, available, current], _]) = host.video_memory_groups() else { return };
    say(used, budget);
    let Some(want) = claim(used, budget, available, current) else { return };
    match host.reserve_video_memory(want) {
        Ok(()) => {
            state.refused = 0;
            tracing::info!(
                reserved_mb = want >> 20,
                used_mb = used >> 20,
                budget_mb = budget >> 20,
                offered_mb = available >> 20,
                drifting_mb = drifting() >> 20,
                "unified memory: VRAM claimed for the game (LARP_CLAIM)"
            );
        }
        Err(error) => {
            state.refused += 1;
            tracing::info!(%error, asked_mb = want >> 20, offered_mb = available >> 20, "unified memory: claim refused");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn a_claim_follows_the_use_and_stays_within_the_offer() {
        assert_eq!(claim(6000 * MB, 6900 * MB, 3400 * MB, 0), Some(3400 * MB));
        assert_eq!(claim(2000 * MB, 6900 * MB, 3400 * MB, 0), Some(2000 * MB));
        // Near enough, or nothing on offer: no call.
        assert_eq!(claim(2100 * MB, 6900 * MB, 3400 * MB, 2000 * MB), None);
        assert_eq!(claim(2000 * MB, 6900 * MB, 0, 0), None);
        // A fall in use lets go.
        assert_eq!(claim(1000 * MB, 6900 * MB, 400 * MB, 3000 * MB), Some(1000 * MB));
        assert_eq!(claim(9000 * MB, 1000 * MB, 9000 * MB, 0), Some(900 * MB));
    }

    #[test]
    fn targets_are_counted_out_and_back() {
        target_drifted(30);
        target_drifted(12);
        target_returned(30);
        target_gone(12);
        assert_eq!([0, 1, 2, 3].map(|i| TARGETS[i].load(Relaxed)), [0, 0, 2, 1]);
    }

    #[test]
    fn a_return_past_what_drifted_stops_at_zero() {
        drifted(10);
        returned(25);
        assert_eq!(drifting(), 0);
    }
}
