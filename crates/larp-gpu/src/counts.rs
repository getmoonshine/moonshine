//! Moonshine: what the card's drawing stages do in a frame (`LARP_COUNTS=1`, off
//! by default): triangles made and kept, and pixels shaded.
//!
//! Every [`REST`], for one frame, each draw of the title's stands between a pair of
//! pipeline statistics queries, read [`LAND`] later. That frame is slow; the others
//! run as always. `counts:` lines give each kind of draw's sums, and the programs
//! that make the most triangles and shade the most pixels.
//!
//! Why: materials cost some 11 ms a frame at 11% of the shader slots, 9 of them gone
//! with a scissor of one pixel, while painting the whole screen into six targets
//! costs 0.1 ms. Tiny triangles, painting over, or slow pixel programs?

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

use crate::host::HostList;
use crate::lab::{Aim, SORTS, sort_of};
use crate::pipeline::host::HostPipeline;

const REST: Duration = Duration::from_secs(4);
/// By then the frame's lists have run.
const LAND: Duration = Duration::from_secs(2);
/// Draws counted of a frame.
const MOST: u32 = 16384;
/// Fewer draws than any place in the world has: a menu.
const WORLD: u64 = 2000;
/// Values a query writes, and the places of those read here.
const VALUES: usize = 14;
const IA_TRIANGLES: usize = 1;
const KEPT: usize = 6;
const PIXELS: usize = 7;
const MESH_TRIANGLES: usize = 13;
/// A value not written.
const EMPTY: u64 = u64::MAX;

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_COUNTS").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("counts: triangles and pixels of one frame every few seconds (LARP_COUNTS=1)");
        }
        on
    })
}

static COUNTING: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU32 = AtomicU32::new(0);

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
        let mut o9 = D3D12_FEATURE_DATA_D3D12_OPTIONS9::default();
        let mut heap: Option<ID3D12QueryHeap> = None;
        // SAFETY: a plain query and creation; the buffer stays mapped with its resource.
        let made = unsafe {
            let asked = host.device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS9, (&raw mut o9).cast(), size_of_val(&o9) as u32);
            if asked.is_err() || !o9.MeshShaderPipelineStatsSupported.as_bool() {
                tracing::info!("counts: this card does not count mesh programs' triangles");
                return None;
            }
            host.device.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS1, Count: MOST, NodeMask: 0 }, &mut heap,
            )
        };
        made.ok()?;
        let back = crate::trial::buffer(D3D12_HEAP_TYPE_READBACK, u64::from(MOST) * (VALUES * 8) as u64)?;
        let mut at = std::ptr::null_mut();
        // SAFETY: a readback buffer of ours.
        unsafe { back.Map(0, None, Some(&mut at)) }.ok()?;
        Some(Card { heap: heap?, back, at: at as usize })
    })
    .as_ref()
}

/// The pixels of the biggest picture materials were drawn to.
static SCREEN: AtomicU32 = AtomicU32::new(1);

/// A draw counted: its kind and its pixel program.
struct Drawn {
    sort: usize,
    writes: bool,
    program: String,
    /// The pixel program, and the pipeline's depth test in short.
    pixel: Option<std::sync::Arc<crate::pipeline::Shader>>,
    depth: String,
}

/// When the card may test depth: a program that throws pixels away, or exports
/// depth, holds the test back where the pipeline writes depth too.
fn testing(control: u32) -> String {
    let order = ["late", "early, then late", "again", "early, then again"][(control >> 4 & 3) as usize];
    format!(
        "discards {}, exports depth {}, test {order}, forced first {}",
        control & 1 << 6 != 0, control & 1 != 0, control & 1 << 12 != 0,
    )
}

static DRAWN: Mutex<Vec<(u32, Drawn)>> = Mutex::new(Vec::new());

/// Before a draw of `p`: its query, if it is counted.
#[inline]
pub(crate) fn begin(list: &HostList, p: Option<&HostPipeline>, aim: impl FnOnce() -> Aim) -> Option<u32> {
    if !COUNTING.load(Relaxed) || list.compute {
        return None;
    }
    let card = card()?;
    let slot = NEXT.fetch_add(1, Relaxed);
    if slot >= MOST {
        return None;
    }
    let last = p.and_then(|p| p.stages.last());
    let aim = aim();
    if aim.colours > 4 {
        SCREEN.fetch_max(aim.pixels as u32, Relaxed);
    }
    let drawn = Drawn {
        sort: sort_of(aim),
        // (Then the card cannot leave out hidden pixels before the program runs.)
        writes: last.is_some_and(|s| s.shader.stage == "pixel" && (s.translated().stores || s.translated().stores_images)),
        program: p.map_or_else(String::new, |p| p.name.to_string()),
        pixel: last.filter(|s| s.shader.stage == "pixel").map(|s| s.shader.clone()),
        depth: p.map_or_else(String::new, |p| p.state.split(';').next().unwrap_or_default().to_owned()),
    };
    DRAWN.lock().unwrap_or_else(|e| e.into_inner()).push((slot, drawn));
    // SAFETY: an open list and a slot of the heap no other draw has.
    unsafe { list.list.BeginQuery(&card.heap, D3D12_QUERY_TYPE_PIPELINE_STATISTICS1, slot) };
    Some(slot)
}

/// Behind the draw.
#[inline]
pub(crate) fn end(list: &HostList, slot: Option<u32>) {
    let (Some(slot), Some(card)) = (slot, slot.and_then(|_| card())) else { return };
    // SAFETY: the query [`begin`] began on this list, and its place in the buffer.
    unsafe {
        list.list.EndQuery(&card.heap, D3D12_QUERY_TYPE_PIPELINE_STATISTICS1, slot);
        list.list.ResolveQueryData(
            &card.heap, D3D12_QUERY_TYPE_PIPELINE_STATISTICS1, slot, 1, &card.back, u64::from(slot) * (VALUES * 8) as u64,
        );
    }
}

/// Sums of draws.
#[derive(Clone, Default)]
struct Sum {
    draws: u64,
    /// Draws that shaded no pixel, and those whose pixel program writes memory.
    unseen: u64,
    writes: u64,
    triangles: u64,
    unseen_triangles: u64,
    kept: u64,
    pixels: u64,
    /// Triangles kept by draws of under one pixel a triangle, and under four.
    under_one: u64,
    under_four: u64,
}

impl Sum {
    fn add(&mut self, values: &[u64; VALUES], writes: bool) {
        let triangles = values[MESH_TRIANGLES] + values[IA_TRIANGLES];
        let (kept, pixels) = (values[KEPT], values[PIXELS]);
        self.draws += 1;
        self.writes += u64::from(writes);
        self.triangles += triangles;
        self.kept += kept;
        self.pixels += pixels;
        if pixels == 0 {
            self.unseen += 1;
            self.unseen_triangles += triangles;
        } else if pixels < kept {
            self.under_one += kept;
        } else if pixels < kept * 4 {
            self.under_four += kept;
        }
    }

    fn text(&self, screen: f64) -> String {
        let k = |n: u64| format!("{:.0}k", n as f64 / 1e3);
        format!(
            "draws {} (no pixel {}, pixel program writes {}); triangles {} (of draws with no pixel {}), kept {} (under 1 pixel each {}, under 4 {}); \
             pixels {} = {:.2} screens, {:.1} a kept triangle",
            self.draws, self.unseen, self.writes, k(self.triangles), k(self.unseen_triangles), k(self.kept), k(self.under_one), k(self.under_four),
            k(self.pixels), self.pixels as f64 / screen, self.pixels as f64 / self.kept.max(1) as f64,
        )
    }
}

/// A frame was presented, of `draws` draws.
pub(crate) fn frame(draws: u64) {
    enum Now {
        Resting(Instant),
        Counting,
        Landing(Instant),
    }
    static NOW: Mutex<Option<Now>> = Mutex::new(None);
    if !asked() {
        return;
    }
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    match now.get_or_insert_with(|| Now::Resting(Instant::now())) {
        Now::Resting(since) if since.elapsed() >= REST && draws >= WORLD => {
            let Some(card) = card() else { return };
            // SAFETY: the mapped buffer, of this size; the last round's lists have run.
            unsafe { std::slice::from_raw_parts_mut(card.at as *mut u64, MOST as usize * VALUES) }.fill(EMPTY);
            DRAWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
            NEXT.store(0, Relaxed);
            COUNTING.store(true, Relaxed);
            *now = Some(Now::Counting);
        }
        Now::Counting => {
            COUNTING.store(false, Relaxed);
            *now = Some(Now::Landing(Instant::now()));
        }
        Now::Landing(since) if since.elapsed() >= LAND => {
            report();
            *now = Some(Now::Resting(Instant::now()));
        }
        _ => {}
    }
}

fn report() {
    static ALL: Mutex<Option<(u32, Vec<Sum>, HashMap<String, Sum>, HashMap<String, Sum>)>> = Mutex::new(None);
    let Some(card) = card() else { return };
    let drawn = std::mem::take(&mut *DRAWN.lock().unwrap_or_else(|e| e.into_inner()));
    // SAFETY: the mapped buffer, of this size.
    let values = unsafe { std::slice::from_raw_parts(card.at as *const [u64; VALUES], MOST as usize) };
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let (rounds, sorts, programs, depths) =
        all.get_or_insert_with(|| (0, vec![Sum::default(); SORTS.len()], HashMap::new(), HashMap::new()));
    let mut controls: HashMap<usize, String> = HashMap::new();
    let mut this = vec![Sum::default(); SORTS.len()];
    let mut lost = 0;
    let over = NEXT.load(Relaxed).saturating_sub(MOST);
    for (slot, d) in drawn {
        let v = &values[slot as usize];
        if v.contains(&EMPTY) {
            lost += 1;
            continue;
        }
        this[d.sort].add(v, d.writes);
        sorts[d.sort].add(v, d.writes);
        programs.entry(d.program).or_default().add(v, d.writes);
        let how = d.pixel.map_or_else(|| "no pixel program".to_owned(), |s| {
            controls.entry(std::sync::Arc::as_ptr(&s) as usize).or_insert_with(|| testing(s.depth_control())).clone()
        });
        depths.entry(format!("{}: {}; {how}", SORTS[d.sort], d.depth)).or_default().add(v, d.writes);
    }
    *rounds += 1;
    let size = f64::from(SCREEN.load(Relaxed));
    for (sum, sort) in this.iter().zip(SORTS).filter(|(s, _)| s.draws != 0) {
        tracing::info!(round = *rounds, sort, lost, over, "counts: a frame: {}", sum.text(size));
    }
    if *rounds % 10 != 0 {
        return;
    }
    let frames = f64::from(*rounds);
    for (sum, sort) in sorts.iter().zip(SORTS).filter(|(s, _)| s.draws != 0) {
        tracing::info!(rounds = *rounds, sort, "counts: all frames so far together: {}", sum.text(size * frames));
    }
    for (what, by) in [("triangles", (|s| s.triangles) as fn(&Sum) -> u64), ("pixels", |s| s.pixels), ("depth tests", |s| s.pixels)] {
        let mut most: Vec<_> = if what == "depth tests" { depths.iter() } else { programs.iter() }.collect();
        most.sort_unstable_by_key(|(_, s)| std::cmp::Reverse(by(s)));
        for (program, sum) in most.into_iter().take(12) {
            tracing::info!(most = what, program, "counts: all frames so far together: {}", sum.text(size * frames));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(mesh: u64, kept: u64, pixels: u64) -> [u64; VALUES] {
        let mut v = [0; VALUES];
        (v[MESH_TRIANGLES], v[KEPT], v[PIXELS]) = (mesh, kept, pixels);
        v
    }

    #[test]
    fn small_triangles_and_unseen_draws_are_told_apart() {
        let mut s = Sum::default();
        s.add(&values(100, 80, 0), false);
        s.add(&values(100, 80, 40), true);
        s.add(&values(100, 80, 200), false);
        s.add(&values(100, 80, 8000), false);
        assert_eq!((s.draws, s.unseen, s.writes, s.triangles, s.unseen_triangles), (4, 1, 1, 400, 100));
        assert_eq!((s.kept, s.under_one, s.under_four, s.pixels), (320, 80, 80, 8240));
    }

    #[test]
    fn the_console_says_when_depth_is_tested() {
        assert_eq!(testing(0x50), "discards true, exports depth false, test early, then late, forced first false");
        assert!(testing(0x1000).ends_with("forced first true"));
    }

    #[test]
    fn the_values_are_where_the_card_puts_them() {
        use std::mem::offset_of;
        type S = D3D12_QUERY_DATA_PIPELINE_STATISTICS1;
        assert_eq!(size_of::<S>(), VALUES * 8);
        assert_eq!(offset_of!(S, IAPrimitives), IA_TRIANGLES * 8);
        assert_eq!(offset_of!(S, CPrimitives), KEPT * 8);
        assert_eq!(offset_of!(S, PSInvocations), PIXELS * 8);
        assert_eq!(offset_of!(S, MSPrimitives), MESH_TRIANGLES * 8);
    }
}
