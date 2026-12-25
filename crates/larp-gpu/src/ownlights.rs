//! Moonshine: the programs that light points of bounced light and reflections, each lane with its own lights, raced on
//! the card (`LARP_OWN_LIGHTS_TURNS=1`; `LARP_OWN_LIGHTS=1` has them so for good). See `larp_shader`'s `opt::own`.
//!
//! Each program gets a twin with the pipeline's own root signature. For [`TURN`] frames the title's run, for as many the
//! twins, and time stamps stand round each run: neighbouring turns see nearly the same scene, so the difference
//! of a pair says what the twins save, and how the pairs differ among themselves says how sure that is. `own lights:`
//! lines have both. The picture should not change.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use larp_shader::emit::tricks;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use crate::host::HostList;
use crate::pipeline::host::HostPipeline;

const TURN: u64 = 24;
const SLOTS: u32 = 8192;
const LATER: u64 = 30;
const EVERY: u64 = 1200;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked("LARP_OWN_LIGHTS_TURNS") || apart())
}

fn asked(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.trim() == "1")
}

/// The other race this runs (`LARP_APART_TURNS=1`, before the lights'): the two programs of the bounced light cache whose
/// waves' halves wait for each other, against themselves with the halves apart ([`tricks::HALVES`]).
fn apart() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked("LARP_APART_TURNS"))
}

fn programs() -> &'static [u64] {
    if apart() { tricks::HALVES_PROGRAMS } else { tricks::OWN_PROGRAMS }
}

enum Twin {
    Coming,
    Ready(ID3D12PipelineState),
    Refused,
}

// SAFETY: a pipeline state may be used from any thread.
unsafe impl Send for Twin {}

struct Card {
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    at: usize,
    /// Milliseconds a tick.
    ms: f64,
}

fn card() -> Option<&'static Card> {
    static CARD: OnceLock<Option<Card>> = OnceLock::new();
    CARD.get_or_init(|| {
        let host = crate::host::host()?;
        let mut heap: Option<ID3D12QueryHeap> = None;
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: SLOTS * 2, NodeMask: 0 };
        // SAFETY: a plain creation.
        unsafe { host.device.CreateQueryHeap(&desc, &mut heap) }.ok()?;
        let back = crate::trial::buffer(D3D12_HEAP_TYPE_READBACK, u64::from(SLOTS) * 16)?;
        let mut at = std::ptr::null_mut();
        // SAFETY: a readback buffer of ours, mapped as long as it lives.
        unsafe {
            back.Map(0, None, Some(&mut at)).ok()?;
            std::slice::from_raw_parts_mut(at.cast::<u64>(), SLOTS as usize * 2).fill(u64::MAX);
        }
        let ms = 1000.0 / host.graphics_timestamp_frequency()? as f64;
        tracing::info!(programs = programs().len(), apart = apart(), "own lights: raced in turns of {TURN} frames (LARP_OWN_LIGHTS_TURNS=1, LARP_APART_TURNS=1)");
        Some(Card { heap: heap?, back, at: at as usize, ms })
    })
    .as_ref()
}

type Key = (usize, usize);
static TWINS: Mutex<Option<HashMap<Key, Twin>>> = Mutex::new(None);
static NEXT: AtomicU32 = AtomicU32::new(0);
static FRAME: AtomicU64 = AtomicU64::new(0);
static READY: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

/// A run not read yet: its frame, slot, program, and whether the twin ran.
static OUT: Mutex<Vec<(u64, u32, usize, bool)>> = Mutex::new(Vec::new());

/// Which program of the list `hash` is.
fn listed(hash: &str) -> Option<usize> {
    let hash = u64::from_str_radix(hash, 16).ok()?;
    programs().binary_search(&hash).ok()
}

/// Twins still to make: the dearest programs first, then as they were met.
static QUEUE: Mutex<Vec<(Key, Option<crate::judge::Met>)>> = Mutex::new(Vec::new());
static MAKERS: AtomicU32 = AtomicU32::new(0);
/// A twin takes some ten seconds beside a running title.
const MOST_MAKERS: u32 = 3;

/// The dearest, by the card's times at night on Series S. Four minutes of play once ended with two of them still to make.
const FIRST: [u64; 7] = [
    0xa53a_7977_fe76_2268, 0x2fe0_7814_6e70_45ff, 0xa47d_0bb7_c7e1_e8ca, 0x9dc1_b864_9775_4e73,
    0x5a51_983c_7d66_607b, 0xba8d_7e91_86d1_3c60, 0xb80c_d30e_37e3_fa05,
];

fn place(program: usize) -> usize {
    FIRST.iter().position(|&h| h == programs()[program]).unwrap_or(FIRST.len())
}

/// Takes the next to make of `queue`.
fn next<T>(queue: &mut Vec<(Key, T)>) -> Option<(Key, T)> {
    let at = (0..queue.len()).min_by_key(|&i| (place(queue[i].0.0), i))?;
    Some(queue.remove(at))
}

fn make_all() {
    crate::host::background_thread(false);
    loop {
        let Some((key, met)) = next(&mut QUEUE.lock().unwrap_or_else(|e| e.into_inner())) else { return };
        let began = std::time::Instant::now();
        let pso = met.ok_or_else(|| "a replacement runs in its place".to_owned()).and_then(|m| m.twin(if apart() { tricks::HALVES } else { tricks::OWN_LIGHTS }));
        let program = programs()[key.0];
        let twin = match pso {
            Ok(pso) => {
                READY.fetch_add(1, Relaxed);
                if place(key.0) < FIRST.len() {
                    tracing::info!(program = format_args!("{program:016x}"), seconds = format_args!("{:.1}", began.elapsed().as_secs_f64()), "own lights: a dear one's twin is made");
                }
                Twin::Ready(pso)
            }
            Err(error) => {
                REFUSED.fetch_add(1, Relaxed);
                tracing::info!(program = format_args!("{program:016x}"), %error, "own lights: left as it is");
                Twin::Refused
            }
        };
        TWINS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(key, twin);
    }
}

/// The twin of `p`, asked for when it is met first.
fn twin(program: usize, p: &HostPipeline) -> Option<ID3D12PipelineState> {
    let key = (program, p.root.as_raw() as usize);
    let mut all = TWINS.lock().unwrap_or_else(|e| e.into_inner());
    match all.get_or_insert_default().get(&key) {
        Some(Twin::Ready(pso)) => return Some(pso.clone()),
        Some(_) => return None,
        None => {}
    }
    all.as_mut()?.insert(key, Twin::Coming);
    drop(all);
    let met = crate::judge::met(p);
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push((key, met));
    // One that ends as this is queued leaves it to the next program met, or to the others.
    if MAKERS.fetch_add(1, Relaxed) < MOST_MAKERS {
        let made = std::thread::Builder::new().name("own-lights".into()).stack_size(64 << 20).spawn(|| {
            make_all();
            MAKERS.fetch_sub(1, Relaxed);
        });
        if made.is_ok() {
            return None;
        }
    }
    MAKERS.fetch_sub(1, Relaxed);
    None
}

pub(crate) struct Run {
    slot: u32,
    twin: bool,
}

/// Before a dispatch of `p`, with everything bound.
#[inline]
pub(crate) fn begin(list: &HostList, p: &HostPipeline) -> Option<Run> {
    if !on() || list.compute {
        return None;
    }
    let program = listed(&p.stages.first()?.shader.hash)?;
    let pso = twin(program, p)?;
    let card = card()?;
    let frame = FRAME.load(Relaxed);
    let twin = frame / TURN % 2 == 1;
    let slot = NEXT.fetch_add(1, Relaxed) % SLOTS;
    {
        let mut out = OUT.lock().unwrap_or_else(|e| e.into_inner());
        if out.len() >= SLOTS as usize / 2 {
            return None;
        }
        out.push((frame, slot, program, twin));
    }
    // SAFETY: an open graphics list; the twin was made with the bound root signature and is kept for good; the slot is
    // read before it comes round again.
    unsafe {
        if twin {
            list.list.SetPipelineState(&pso);
        }
        list.list.EndQuery(&card.heap, D3D12_QUERY_TYPE_TIMESTAMP, slot * 2);
    }
    Some(Run { slot, twin })
}

/// Behind the dispatch.
#[inline]
pub(crate) fn end(list: &HostList, p: &HostPipeline, run: Option<Run>) {
    let (Some(run), Some(card)) = (run.as_ref(), run.as_ref().and_then(|_| card())) else { return };
    // SAFETY: as in [`begin`]; `p` is what was bound.
    unsafe {
        list.list.EndQuery(&card.heap, D3D12_QUERY_TYPE_TIMESTAMP, run.slot * 2 + 1);
        if run.twin {
            list.list.SetPipelineState(&p.pso);
        }
        list.list.ResolveQueryData(&card.heap, D3D12_QUERY_TYPE_TIMESTAMP, run.slot * 2, 2, &card.back, u64::from(run.slot) * 16);
    }
}

/// What was read: by turn, the milliseconds of each program; and the frames of a turn that gave any.
#[derive(Default)]
struct Turns {
    ms: HashMap<u64, HashMap<usize, f64>>,
    frames: HashMap<u64, std::collections::HashSet<u64>>,
}

impl Turns {
    fn add(&mut self, frame: u64, program: usize, ms: f64) {
        let turn = frame / TURN;
        *self.ms.entry(turn).or_default().entry(program).or_default() += ms;
        self.frames.entry(turn).or_default().insert(frame);
    }

    /// Of each whole pair of turns: the milliseconds a frame as the title has it, and with the twins. The first frames of
    /// a turn are the other's still on some lists, which only draws the two together.
    fn pairs(&self, of: Option<usize>) -> Vec<(f64, f64)> {
        let a_frame = |turn: u64| -> Option<f64> {
            let frames = self.frames.get(&turn)?.len();
            let ms = self.ms.get(&turn)?;
            let ms = of.map_or_else(|| ms.values().sum::<f64>(), |p| ms.get(&p).copied().unwrap_or(0.0));
            (frames as u64 * 4 >= TURN * 3).then(|| ms / frames as f64)
        };
        let mut turns: Vec<u64> = self.ms.keys().copied().filter(|t| t % 2 == 0).collect();
        turns.sort_unstable();
        turns.into_iter().filter_map(|t| Some((a_frame(t)?, a_frame(t + 1)?))).collect()
    }
}

/// Means of both and of what is saved, and how far that may be off.
fn verdict(pairs: &[(f64, f64)]) -> Option<(f64, f64, f64, f64)> {
    let n = pairs.len() as f64;
    if pairs.len() < 4 {
        return None;
    }
    let (was, is) = (pairs.iter().map(|p| p.0).sum::<f64>() / n, pairs.iter().map(|p| p.1).sum::<f64>() / n);
    let saved = was - is;
    let spread = pairs.iter().map(|p| (p.0 - p.1 - saved).powi(2)).sum::<f64>() / (n - 1.0);
    Some((was, is, saved, (spread / n).sqrt()))
}

/// A frame was presented.
pub(crate) fn frame() {
    static READ: Mutex<Option<Turns>> = Mutex::new(None);
    if !on() {
        return;
    }
    let now = FRAME.fetch_add(1, Relaxed) + 1;
    let Some(card) = card() else { return };
    // SAFETY: the mapped buffer, of this size; the card is done with what is read ([`LATER`]).
    let values = unsafe { std::slice::from_raw_parts_mut(card.at as *mut [u64; 2], SLOTS as usize) };
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    let read = read.get_or_insert_default();
    OUT.lock().unwrap_or_else(|e| e.into_inner()).retain(|&(frame, slot, program, _)| {
        if frame + LATER > now {
            return true;
        }
        let [from, to] = std::mem::replace(&mut values[slot as usize], [u64::MAX; 2]);
        if to != u64::MAX && from <= to {
            read.add(frame, program, (to - from) as f64 * card.ms);
        }
        false
    });
    if now % EVERY != 0 {
        return;
    }
    let pairs = read.pairs(None);
    let Some((was, is, saved, off)) = verdict(&pairs) else { return };
    let mut each: Vec<(usize, (f64, f64, f64, f64))> = (0..programs().len())
        .filter(|p| read.ms.values().any(|m| m.contains_key(p)))
        .filter_map(|p| Some((p, verdict(&read.pairs(Some(p)))?)))
        .collect();
    each.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    let each: Vec<String> = each.iter().take(12)
        .map(|(p, v)| format!("{:016x} {:.3} to {:.3}", programs()[*p], v.0, v.1))
        .collect();
    tracing::info!(
        pairs = pairs.len(), was_ms = format_args!("{was:.3}"), own_ms = format_args!("{is:.3}"),
        saved_ms = format_args!("{saved:.3}"), give_or_take = format_args!("{:.3}", 2.0 * off),
        twins = READY.load(Relaxed), refused = REFUSED.load(Relaxed),
        to_make = QUEUE.lock().map_or(0, |q| q.len()),
        apart = apart(),
        "own lights: ms a frame of the programs that light bounced light and reflections, since the start; the dearest: {}", each.join("; ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dearest_are_made_first_then_as_they_came() {
        let of = |h: u64| tricks::OWN_PROGRAMS.binary_search(&h).unwrap();
        let other: Vec<usize> = (0..tricks::OWN_PROGRAMS.len()).filter(|&p| place(p) == FIRST.len()).take(2).collect();
        let mut queue: Vec<(Key, ())> = [other[1], of(FIRST[1]), other[0], of(FIRST[0])].map(|p| ((p, 0), ())).into();
        let order: Vec<usize> = std::iter::from_fn(|| next(&mut queue)).map(|(k, ())| k.0).collect();
        assert_eq!(order, [of(FIRST[0]), of(FIRST[1]), other[1], other[0]]);
    }

    #[test]
    fn neighbouring_turns_make_a_pair_and_a_scene_that_changes_does_not_count() {
        let mut t = Turns::default();
        for pair in 0..6u64 {
            let scene = 1.0 + pair as f64;
            for frame in 0..TURN {
                t.add(pair * 2 * TURN + frame, 0, scene + 0.5);
                t.add((pair * 2 + 1) * TURN + frame, 0, scene);
            }
        }
        // A turn cut short is left out with its pair.
        t.add(100 * TURN, 0, 9.0);
        t.add(101 * TURN, 0, 1.0);
        let (was, is, saved, off) = verdict(&t.pairs(None)).unwrap();
        assert!((saved - 0.5).abs() < 1e-9 && off < 1e-9, "{was} {is}");
        assert!(verdict(&t.pairs(Some(3))).unwrap().2.abs() < 1e-9);
    }
}
