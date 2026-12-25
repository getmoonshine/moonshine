//! Moonshine: how much light the title works out again each frame (`LARP_BOUNCE_COUNT=1`, off by default).
//!
//! Its bounced light keeps what it lit before. Each frame a *verify* program lights some of the old points again, and
//! where the light changed the *shade* program must do more. Were a verify program wrong on this card, too much would be
//! thrown away: slower, and noisier light. (Vodka's `local_lane_masks` tells of that on RDNA 2.)
//!
//! Each run of [`STEPS`] stands between pipeline statistics queries, which count the lanes the card started. They
//! are read [`LATER`] frames on. A `bounce:` line every [`EVERY`] frames has each step's lanes a frame.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;

use crate::host::HostList;
use crate::pipeline::host::HostPipeline;

const STEPS: [(&str, &str); 10] = [
    ("b58eb3ca6ee46427", "cache trace"),
    ("5a51983c7d66607b", "cache verify"),
    ("a53a7977fe762268", "cache shade"),
    ("3592426e3e9142d8", "gather primary"),
    ("ba8d7e9186d13c60", "primary verify"),
    ("2fe078146e7045ff", "primary shade"),
    ("6d7fe7745ab9c6d8", "ray trace"),
    ("f22a76fcb967ee59", "probe rays"),
    ("39f0e9aeb156a61c", "probe activate"),
    ("2dc364df5d3278b8", "final gather"),
];
const SLOTS: u32 = 8192;
const VALUES: usize = 11;
/// Of [`VALUES`], the lanes of compute programs.
const LANES: usize = 10;
const LATER: u64 = 30;
const EVERY: u64 = 300;
const EMPTY: u64 = u64::MAX;

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_BOUNCE_COUNT").is_ok_and(|v| v.trim() == "1"))
}

struct Card {
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    /// `back`, mapped.
    at: usize,
}

fn card() -> Option<&'static Card> {
    static CARD: OnceLock<Option<Card>> = OnceLock::new();
    CARD.get_or_init(|| {
        let host = crate::host::host()?;
        let mut heap: Option<ID3D12QueryHeap> = None;
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS, Count: SLOTS, NodeMask: 0 };
        // SAFETY: a plain creation.
        unsafe { host.device.CreateQueryHeap(&desc, &mut heap) }.ok()?;
        let back = crate::trial::buffer(D3D12_HEAP_TYPE_READBACK, u64::from(SLOTS) * (VALUES * 8) as u64)?;
        let mut at = std::ptr::null_mut();
        // SAFETY: a readback buffer of ours, mapped as long as it lives.
        unsafe {
            back.Map(0, None, Some(&mut at)).ok()?;
            std::slice::from_raw_parts_mut(at.cast::<u64>(), SLOTS as usize * VALUES).fill(EMPTY);
        }
        tracing::info!("bounce: the lanes of the bounced light's steps are counted (LARP_BOUNCE_COUNT=1)");
        Some(Card { heap: heap?, back, at: at as usize })
    })
    .as_ref()
}

static NEXT: AtomicU32 = AtomicU32::new(0);
static FRAME: AtomicU64 = AtomicU64::new(0);

/// Queries not read yet: the frame they were recorded in, their slot and step.
static OUT: Mutex<Vec<(u64, u32, usize)>> = Mutex::new(Vec::new());

/// Before a dispatch of `p`: its query, if it is one of the steps.
#[inline]
pub(crate) fn begin(list: &HostList, p: &HostPipeline) -> Option<u32> {
    if !asked() || list.compute {
        return None;
    }
    let hash = &p.stages.first()?.shader.hash;
    let step = STEPS.iter().position(|s| s.0 == hash)?;
    let card = card()?;
    let slot = NEXT.fetch_add(1, Relaxed) % SLOTS;
    let mut out = OUT.lock().unwrap_or_else(|e| e.into_inner());
    if out.len() >= SLOTS as usize / 2 {
        return None;
    }
    out.push((FRAME.load(Relaxed), slot, step));
    // SAFETY: an open graphics list, and a slot read before it comes round again.
    unsafe { list.list.BeginQuery(&card.heap, D3D12_QUERY_TYPE_PIPELINE_STATISTICS, slot) };
    Some(slot)
}

/// Behind the dispatch.
#[inline]
pub(crate) fn end(list: &HostList, slot: Option<u32>) {
    let (Some(slot), Some(card)) = (slot, slot.and_then(|_| card())) else { return };
    // SAFETY: the query [`begin`] began on this list, and its place in the buffer.
    unsafe {
        list.list.EndQuery(&card.heap, D3D12_QUERY_TYPE_PIPELINE_STATISTICS, slot);
        list.list.ResolveQueryData(
            &card.heap, D3D12_QUERY_TYPE_PIPELINE_STATISTICS, slot, 1, &card.back, u64::from(slot) * (VALUES * 8) as u64,
        );
    }
}

/// Of a step: runs, lanes, and the most lanes of one frame.
#[derive(Clone, Copy, Default)]
struct Sum {
    runs: u64,
    lanes: u64,
    most: u64,
}

/// `read`: frame, step and lanes of each query; the sums by step and the frames there were.
fn sums(read: &[(u64, usize, u64)]) -> ([Sum; STEPS.len()], u64) {
    let mut all = [Sum::default(); STEPS.len()];
    let mut frames = std::collections::BTreeMap::<u64, [u64; STEPS.len()]>::new();
    for &(frame, step, lanes) in read {
        all[step].runs += 1;
        all[step].lanes += lanes;
        frames.entry(frame).or_default()[step] += lanes;
    }
    for of in frames.values() {
        for (sum, lanes) in all.iter_mut().zip(of) {
            sum.most = sum.most.max(*lanes);
        }
    }
    (all, frames.len() as u64)
}

/// A frame was presented.
pub(crate) fn frame() {
    static READ: Mutex<Vec<(u64, usize, u64)>> = Mutex::new(Vec::new());
    if !asked() {
        return;
    }
    let now = FRAME.fetch_add(1, Relaxed) + 1;
    let Some(card) = card() else { return };
    // SAFETY: the mapped buffer, of this size; the card is done with what is read ([`LATER`]).
    let values = unsafe { std::slice::from_raw_parts_mut(card.at as *mut [u64; VALUES], SLOTS as usize) };
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    OUT.lock().unwrap_or_else(|e| e.into_inner()).retain(|&(frame, slot, step)| {
        if frame + LATER > now {
            return true;
        }
        let v = std::mem::replace(&mut values[slot as usize], [EMPTY; VALUES]);
        if v[LANES] != EMPTY {
            read.push((frame, step, v[LANES]));
        }
        false
    });
    if now % EVERY != 0 || read.is_empty() {
        return;
    }
    let (all, frames) = sums(&std::mem::take(&mut *read));
    let n = frames.max(1) as f64;
    let steps: Vec<String> = all.iter().zip(STEPS).filter(|(s, _)| s.runs != 0).map(|(s, (hash, name))| {
        format!("{name} {hash} {:.0} ({:.1} runs, most {})", s.lanes as f64 / n, s.runs as f64 / n, s.most)
    }).collect();
    tracing::info!(frames, "bounce: lanes a frame of the bounced light's steps: {}", steps.join("; "));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_run_twice_in_a_frame_counts_once_for_the_most() {
        let (all, frames) = sums(&[(1, 2, 100), (1, 2, 50), (2, 2, 40), (2, 1, 8)]);
        assert_eq!(frames, 2);
        assert_eq!((all[2].runs, all[2].lanes, all[2].most), (3, 190, 150));
        assert_eq!((all[1].runs, all[1].lanes, all[1].most), (1, 8, 8));
    }

    #[test]
    fn the_lanes_are_where_the_card_puts_them() {
        type S = D3D12_QUERY_DATA_PIPELINE_STATISTICS;
        assert_eq!((size_of::<S>(), std::mem::offset_of!(S, CSInvocations)), (VALUES * 8, LANES * 8));
    }
}
