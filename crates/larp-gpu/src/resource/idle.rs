//! WDDM priority hints for idle, individually committed textures: what may
//! drift to the PC's memory (`crate::unified`).
//! The frame thread is the only writer of device priorities.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::HostTexture;

/// How long unnamed before a texture may go: soon while the card is short.
const IDLE_MS: u64 = 20_000;
const IDLE_TIGHT_MS: u64 = 6_000;
const SWEEP_MS: u64 = 2_000;
const BATCH: usize = 512;

#[inline]
pub(crate) fn idle_low() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::enabled_by_default("LARP_RESIDENCY_IDLE_LOW"))
}

/// The flags of what the card draws into or writes: target, depth, unordered access.
const WRITTEN: u32 = 7;
/// Such an image may go after this long unused, if it is this large.
const TARGET_IDLE_MS: u64 = 10_000;
const TARGET_LEAST: u64 = 1 << 20;

/// `LARP_IDLE_TARGETS=1`: images the card draws into, unused for a while, may drift to the PC's memory too, and what may
/// drift no longer counts toward thinning the streamed textures ([`crate::unified::relief`]). Their contents are kept:
/// only a priority changes, and Windows moves them.
#[inline]
pub(crate) fn idle_targets() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| idle_low() && std::env::var("LARP_IDLE_TARGETS").is_ok_and(|v| v.trim() == "1"))
}

pub(super) fn eligible(committed: bool, flags: u32, rest: Option<u32>, targets: bool) -> bool {
    committed && (targets || flags & WRITTEN == 0) && rest.is_none()
}

fn idle_after() -> u64 {
    if crate::cardmem::pressure_level() > 0 { IDLE_TIGHT_MS } else { IDLE_MS }
}

static RAISE: Mutex<VecDeque<Weak<HostTexture>>> = Mutex::new(VecDeque::new());
static RAISE_PENDING: AtomicBool = AtomicBool::new(false);
static LOWERED: AtomicU64 = AtomicU64::new(0);
static RAISED: AtomicU64 = AtomicU64::new(0);
static MAX_US: AtomicU64 = AtomicU64::new(0);

pub(crate) fn priority_counts() -> [u64; 3] {
    [
        LOWERED.load(Relaxed),
        RAISED.load(Relaxed),
        MAX_US.load(Relaxed),
    ]
}

// Use the host's coarse clock on recording threads, without the frame bits.
fn now_ms() -> u64 {
    (crate::host::moment() & 0xffff_ffff) * 100
}

impl HostTexture {
    #[inline]
    pub(crate) fn note_drawn(self: &Arc<Self>) {
        if !self.idle_ok || !(idle_low() || crate::tide::on()) {
            return;
        }
        let now = now_ms();
        if self.drawn.load(Relaxed) < now {
            self.drawn.fetch_max(now, SeqCst);
        }
        if !self.noted.load(Relaxed) {
            self.noted.store(true, Release);
        }
        if idle_low() && self.low.load(SeqCst) && self.low.swap(false, SeqCst) {
            // Never keep an unused texture alive just to restore priority.
            let mut queue = RAISE.lock().unwrap_or_else(|e| e.into_inner());
            queue.push_back(Arc::downgrade(self));
            RAISE_PENDING.store(true, Release);
            crate::unified::returned(self.bytes);
            if self.written() {
                crate::unified::target_returned(self.bytes);
            }
        }
    }

    /// Its bytes, where it has memory of its own; 0 for one in a heap others share.
    pub(crate) fn own_bytes(&self) -> u64 {
        if self.idle_ok { self.bytes } else { 0 }
    }

    /// The card draws into it or writes it.
    pub(super) fn written(&self) -> bool {
        self.flags & WRITTEN != 0
    }

    /// Whether no list has named it in the last `ms` (`crate::tide`): a
    /// draw through a view kept from an earlier one asks for no copy.
    pub(super) fn undrawn(&self, ms: u64) -> bool {
        now_ms().saturating_sub(self.drawn.load(SeqCst)) >= ms
    }

    /// Its bytes no longer count as able to go, at its end.
    pub(super) fn end_drift(&self) {
        if self.low.swap(false, SeqCst) {
            crate::unified::returned(self.bytes);
            if self.written() {
                crate::unified::target_gone(self.bytes);
            }
        }
    }

    fn mark_idle(&self, now: u64, after: u64) -> bool {
        if !self.idle_ok || !self.noted.load(Acquire) || self.low.load(Relaxed) {
            return false;
        }
        let last = self.drawn.load(SeqCst);
        if now.saturating_sub(last) < after {
            return false;
        }
        // Close the race with note_drawn: either its stamp is visible on
        // recheck or it observes low and schedules a raise for the next tick.
        self.low.store(true, SeqCst);
        if self.drawn.load(SeqCst) != last && self.low.swap(false, SeqCst) {
            return false;
        }
        crate::unified::drifted(self.bytes);
        if self.written() {
            crate::unified::target_drifted(self.bytes);
        }
        true
    }
}

fn set_priority(batch: &[Arc<HostTexture>], priority: D3D12_RESIDENCY_PRIORITY) -> bool {
    let Some(host) = crate::host::host() else {
        return false;
    };
    let Ok(device) = host.device.cast::<ID3D12Device1>() else {
        return false;
    };
    let objects: Result<Vec<_>, _> = batch
        .iter()
        .map(|copy| {
            debug_assert!(copy.idle_ok);
            copy.texture.cast::<ID3D12Pageable>().map(Some)
        })
        .collect();
    let Ok(objects) = objects else { return false };
    let priorities = vec![priority; objects.len()];
    let start = Instant::now();
    // SAFETY: each entry owns a committed allocation, held for the call.
    // The two arrays have matching lengths and contain no null objects.
    let result = unsafe {
        device.SetResidencyPriority(objects.len() as u32, objects.as_ptr(), priorities.as_ptr())
    };
    MAX_US.fetch_max(start.elapsed().as_micros() as u64, Relaxed);
    if let Err(error) = result {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(%error, "idle texture priority update failed"));
        return false;
    }
    true
}

fn raise_pending() {
    let pending: Vec<_> = {
        let mut queue = RAISE.lock().unwrap_or_else(|e| e.into_inner());
        let count = queue.len().min(BATCH);
        let pending = queue.drain(..count).collect();
        RAISE_PENDING.store(!queue.is_empty(), Release);
        pending
    };
    let raised: Vec<_> = pending.iter().filter_map(Weak::upgrade).collect();
    if raised.is_empty() {
        return;
    }
    if set_priority(&raised, D3D12_RESIDENCY_PRIORITY_NORMAL) {
        RAISED.fetch_add(raised.len() as u64, Relaxed);
    } else {
        let mut queue = RAISE.lock().unwrap_or_else(|e| e.into_inner());
        queue.extend(pending);
        RAISE_PENDING.store(true, Release);
    }
}

fn lower_idle(now: u64) {
    lower_idle_after(now, idle_after());
}

fn lower_idle_after(now: u64, after: u64) {
    let batch: Vec<_> = {
        // Every object leaves this table before its host copy is taken.
        // Clone only Arcs under the lock. Even QueryInterface runs outside.
        let all = super::textures();
        all.objects
            .iter()
            .filter_map(|&at| {
                let host = &super::resource(at as crate::object::This).host;
                let (copy, _) = host.made.get()?;
                let after = if copy.written() {
                    // Asked for in any way counts as a use of these, not only by a list.
                    if copy.bytes < TARGET_LEAST || !crate::host::long_ago(host.used.load(Relaxed), TARGET_IDLE_MS, 60) {
                        return None;
                    }
                    after.max(TARGET_IDLE_MS)
                } else {
                    after
                };
                copy.mark_idle(now, after).then(|| copy.clone())
            })
            .take(BATCH)
            .collect()
    };
    if batch.is_empty() {
        return;
    }
    if set_priority(&batch, D3D12_RESIDENCY_PRIORITY_MINIMUM) {
        LOWERED.fetch_add(batch.len() as u64, Relaxed);
    } else {
        for copy in batch {
            copy.end_drift();
        }
    }
}

/// Called only when opted in. Serialize overlapping frame starts without
/// holding a mutex across a driver call or making a second thread wait.
pub(crate) fn residency_tick() {
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = now_ms();
    if !RAISE_PENDING.load(Acquire) && now.saturating_sub(LAST.load(Relaxed)) < SWEEP_MS {
        return;
    }
    if ACTIVE.swap(true, Acquire) {
        return;
    }
    if RAISE_PENDING.load(Acquire) {
        raise_pending();
    } else if now.saturating_sub(LAST.load(Relaxed)) >= SWEEP_MS {
        LAST.store(now, Relaxed);
        lower_idle(now);
    }
    ACTIVE.store(false, Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_committed_read_only_title_copies_are_eligible() {
        assert!(eligible(true, 0, None, false));
        assert!(!eligible(false, 0, None, true));
        for flags in 1..=7 {
            assert!(!eligible(true, flags, None, false));
            assert!(eligible(true, flags, None, true));
        }
        assert!(!eligible(true, 0, Some(0), true));
    }

    #[test]
    fn turned_off_skips_stamps() {
        if crate::descriptor::stage::run_isolated_with(
            "resource::idle::tests::turned_off_skips_stamps",
            |cmd| {
                cmd.env("LARP_RESIDENCY_IDLE_LOW", "0").env("LARP_TIDE", "0");
            },
        ) {
            return;
        }
        assert!(!idle_low());
        let memory = Box::new([0u8; 256]);
        let owner = super::super::placed_unmap_tests::anchor(memory.as_ptr() as u64);
        let copy = super::super::host_copy(owner.get()).unwrap();
        assert!(copy.idle_ok);
        copy.note_drawn();
        assert!(!copy.noted.load(Relaxed));
        assert_eq!(copy.drawn.load(Relaxed), 0);
        assert_eq!(priority_counts(), [0; 3]);
    }

    #[test]
    fn only_noted_idle_copies_lower_and_next_use_raises_once() {
        if crate::descriptor::stage::run_isolated_with(
            "resource::idle::tests::only_noted_idle_copies_lower_and_next_use_raises_once",
            |cmd| {
                cmd.env("LARP_RESIDENCY_IDLE_LOW", "1");
            },
        ) {
            return;
        }
        let memory = Box::new([0u8; 256]);
        let at = memory.as_ptr() as u64;
        let owner = super::super::placed_unmap_tests::anchor(at);
        let copy = super::super::host_copy(owner.get()).unwrap();
        assert!(copy.idle_ok);
        let placed =
            super::super::texture_at_table(at, &super::super::placed_unmap_tests::DESC).unwrap();
        let synthetic = super::super::host_copy(placed.get().unwrap()).unwrap();
        assert!(!synthetic.idle_ok);
        synthetic.note_drawn();
        assert!(!synthetic.noted.load(Relaxed));
        lower_idle_after(IDLE_MS, IDLE_MS);
        assert!(!copy.low.load(Relaxed));
        copy.note_drawn();
        let last = copy.drawn.load(Relaxed);
        lower_idle_after(last + IDLE_MS - 1, IDLE_MS);
        assert!(!copy.low.load(Relaxed));
        lower_idle_after(last + IDLE_MS, IDLE_MS);
        assert!(copy.low.load(Relaxed));
        lower_idle_after(last + IDLE_MS, IDLE_MS);
        assert_eq!(LOWERED.load(Relaxed), 1);
        copy.note_drawn();
        copy.note_drawn();
        assert!(RAISE_PENDING.load(Acquire));
        assert!(!copy.low.load(Relaxed));
        residency_tick();
        assert!(!RAISE_PENDING.load(Acquire));
        assert_eq!(RAISED.load(Relaxed), 1);
    }
}
