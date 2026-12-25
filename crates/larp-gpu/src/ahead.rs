//! `LARP_MEMORY_AHEAD` (on in Moonshine, `=0` turns it off; vodka#5192 by
//! libang18, opt-in there): the card's memory is made ahead of
//! its use, on a thread of its own.
//!
//! Every allocation of the card's memory goes through one paging queue of the
//! system, in order. When that queue is held up (90 ms were seen in a drive),
//! every thread making something waits, and the title's eight recording
//! threads were making buffers all the time: with `LARP_OBJECT_DIRECT=1` each
//! buffer object's copy was an allocation of its own (6,154 creations of over
//! 1 ms in a drive of 390 s, 13.8 s together). With this:
//!
//! - those copies are placed in heaps the CPU maps (`crate::ownedslab`
//!   `mapped_buffer`);
//! - a heap that is getting full has the next one made here, and so have the
//!   pools of the placed textures (`crate::texheap::reserve`), which keep an
//!   empty heap instead of giving it back at the next texture let go;
//! - more of the lists' scratch chunks are kept.
//!
//! Only while the card is under its target: from there on all is given back
//! as without it, so no texture detail is paid for the reserve.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::SyncSender;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::enabled_by_default("LARP_MEMORY_AHEAD");
        if on {
            tracing::info!("the card's memory is made ahead of its use, on a thread of its own (LARP_MEMORY_AHEAD)");
        }
        on
    })
}

/// Whether the card has room for a reserve: under its target.
pub(crate) fn room() -> bool {
    crate::cardmem::figures().is_none_or(|f| f.budget == 0 || f.used < f.target())
}

/// Heaps made ahead: textures', buffers'.
static MADE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn made(kind: usize) {
    MADE[kind].fetch_add(1, Relaxed);
}

/// Something was placed: the worker looks whether a heap is running out. At
/// most once in a few milliseconds, and never waits.
pub(crate) fn nudge() {
    const EVERY_MS: u64 = 4;
    static LAST: AtomicU64 = AtomicU64::new(0);
    if !on() {
        return;
    }
    let now = crate::host::now_ms();
    let last = LAST.load(Relaxed);
    if now.saturating_sub(last) < EVERY_MS || LAST.compare_exchange(last, now, Relaxed, Relaxed).is_err() {
        return;
    }
    static WORKER: OnceLock<Option<SyncSender<()>>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("larp-memory-ahead".into())
            .spawn(move || {
                let mut said = std::time::Instant::now();
                while rx.recv().is_ok() {
                    crate::texheap::reserve();
                    crate::ownedslab::reserve();
                    if said.elapsed().as_secs() >= 20 {
                        said = std::time::Instant::now();
                        let [textures, buffers] = [0, 1].map(|i| MADE[i].load(Relaxed));
                        let [live, kept] = crate::ownedslab::mapped_stats().map(|b| b >> 20);
                        tracing::info!(
                            textures, buffers, mapped_live_mb = live, mapped_kept_mb = kept,
                            "memory made ahead: heaps since the start"
                        );
                    }
                }
            })
            .inspect_err(|error| tracing::warn!(%error, "no thread to make the card's memory ahead"))
            .ok()
            .map(|_| tx)
    });
    if let Some(tx) = worker {
        let _ = tx.try_send(());
    }
}
