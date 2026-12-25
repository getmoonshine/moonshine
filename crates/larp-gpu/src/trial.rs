//! Moonshine: runs a compute program twice on the same data and compares what
//! the two wrote, on the card, in the game (`LARP_TRIALS=1`, off by default).
//!
//! A rewrite of a title program (`<hash>.compute.dxil` in `shader-trial` beside
//! the executable) is raced against the translation it would replace. A program
//! without one is raced against itself: that shows whether the comparison can be
//! trusted for it, and what it costs.
//!
//! Around one dispatch in the title's list: what it may write is copied away, the
//! rewrite runs and what it wrote is copied out, the first copy is put back, and
//! the title's own program runs last. So the picture is always the title's, and a
//! rewrite is never what the game goes on with. Each run stands alone between full
//! waits with a timestamp on both sides.
//!
//! Only programs whose writes are all known are tried (`State::trial_writes` in
//! `crate::draw`): running another twice would count, append or lose something.
//! Not seen: a view the program picks from the whole heap by a computed number.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

use crate::host::HostList;
use crate::pipeline::host::HostPipeline;
use crate::resource::HostTexture;

/// Between two trials.
const REST: Duration = Duration::from_millis(300);
/// The most bytes one trial copies out.
const MOST: u64 = 64 << 20;
/// Nothing to try for this long: the next round.
const NEXT: Duration = Duration::from_secs(3);
/// Trials a program gets.
const ROUNDS: u32 = 5;
/// Frames in the world before the first.
const SETTLE: u32 = 600;
const WORLD: u64 = 2000;
/// A stamp not written yet.
const EMPTY: u64 = u64::MAX;
/// A list that never runs: the trials end.
const LOST: Duration = Duration::from_secs(10);

pub(crate) fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if !std::env::var("LARP_TRIALS").is_ok_and(|v| v.trim() == "1") && !crate::judge::on() {
            return false;
        }
        if crate::lab::running() {
            tracing::info!("trial: off while the lab runs (LARP_LAB=1)");
            return false;
        }
        tracing::info!(folder = ?folder(), "trial: compute programs are run twice and compared (LARP_TRIALS=1)");
        true
    })
}

fn folder() -> Option<std::path::PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name("shader-trial")).filter(|d| d.is_dir())
}

/// What a dispatch may write.
pub(crate) enum Output {
    /// A texture's subresource, in the UNORDERED_ACCESS layout.
    Texture(Arc<HostTexture>, u32),
    /// Bytes of a buffer's copy: where, and how many.
    Buffer(Arc<crate::shadow::Shadow>, u64, u64),
}

/// An output's place in the trial's buffers.
struct Place {
    output: Output,
    at: u64,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    rows: u32,
    row_bytes: u64,
    len: u64,
}

struct Buffers {
    size: u64,
    before: ID3D12Resource,
    ran: [ID3D12Resource; 2],
    stamps: ID3D12Resource,
    heap: ID3D12QueryHeap,
}

struct Job {
    program: usize,
    rewrite: bool,
    /// Of `crate::judge`'s ways the one that ran first.
    way: Option<usize>,
    places: Vec<Place>,
    buffers: Buffers,
    recorded: Instant,
    /// Frames since the last stamp was seen.
    done: u32,
}

#[derive(Default)]
struct Program {
    hash: String,
    dispatches: u64,
    trials: u32,
    /// Microseconds of the first and the second run, all trials together.
    us: [f64; 2],
    differed: u32,
    rewrite: Option<ID3D12PipelineState>,
    looked: bool,
    /// Trials begun.
    tried: u32,
    met: Option<crate::judge::Met>,
    refused: Option<&'static str>,
}

#[derive(Default)]
struct Trials {
    programs: HashMap<usize, Program>,
    last: Option<Instant>,
    /// Every program has had this many trials, or was not seen lately.
    round: u32,
    jobs: Vec<Job>,
    buffers: Vec<Buffers>,
    frames: u32,
    /// Frames since the last summary.
    since: u32,
    over: bool,
    judge: crate::judge::Judge,
}

/// The judge's books.
pub(crate) fn judging<R>(f: impl FnOnce(&mut crate::judge::Judge) -> R) -> R {
    with(|t| f(&mut t.judge))
}

static TRIALS: Mutex<Option<Trials>> = Mutex::new(None);
/// Trials being recorded, waited for or compared.
static BUSY: AtomicU32 = AtomicU32::new(0);
/// How many may be at once: each is alone between full waits.
fn at_once() -> u32 {
    if crate::judge::on() { 4 } else { 1 }
}
fn full() -> bool {
    BUSY.load(Relaxed) >= at_once()
}
fn enter() -> bool {
    BUSY.fetch_update(Relaxed, Relaxed, |n| (n < at_once()).then_some(n + 1)).is_ok()
}
fn leave() {
    BUSY.fetch_sub(1, Relaxed);
}
static WARM: AtomicBool = AtomicBool::new(false);

fn with<R>(f: impl FnOnce(&mut Trials) -> R) -> R {
    f(TRIALS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// A trial of the next dispatch.
pub(crate) struct Trial {
    program: usize,
    way: Option<usize>,
    rewrite: Option<ID3D12PipelineState>,
    places: Vec<Place>,
    buffers: Buffers,
}

/// A dispatch of `p` is about to be recorded: a trial of it, if it is its turn
/// and all it writes is known (`writes`).
pub(crate) fn turn(p: &HostPipeline, writes: impl FnOnce() -> Result<Vec<Output>, &'static str>) -> Option<Trial> {
    let program = std::ptr::from_ref(p) as usize;
    let (way, rewrite) = with(|t| {
        if t.over || !WARM.load(Relaxed) {
            return None;
        }
        let entry = t.programs.entry(program).or_default();
        entry.dispatches += 1;
        // Each program once before any twice: the next round begins when no
        // dispatch was this round's for a while.
        let since = t.last.get_or_insert_with(Instant::now).elapsed();
        if crate::judge::on() {
            // Each program twice against itself, then the judge's races.
            const REST: Duration = Duration::from_millis(30);
            let looking = t.judge.looking();
            if since < REST || entry.refused.is_some() || (looking && entry.tried >= 2) || full() {
                return None;
            }
            if !std::mem::replace(&mut entry.looked, true) {
                entry.hash = p.stages.first().map(|s| s.shader.hash.clone()).unwrap_or_default();
                entry.met = crate::judge::met(p);
            }
            let picked = if looking { (None, None) } else { t.judge.pick(program).map(|(way, pso)| (Some(way), Some(pso)))? };
            if !enter() {
                return None;
            }
            entry.tried += 1;
            t.last = Some(Instant::now());
            return Some(picked);
        }
        if since >= NEXT && t.round + 1 < ROUNDS && BUSY.load(Relaxed) == 0 {
            t.round += 1;
            t.last = Some(Instant::now());
        }
        if since < REST || entry.refused.is_some() || entry.trials > t.round || !enter() {
            return None;
        }
        if !std::mem::replace(&mut entry.looked, true) {
            entry.hash = p.stages.first().map(|s| s.shader.hash.clone()).unwrap_or_default();
            entry.rewrite = rewrite_of(p, &entry.hash);
        }
        Some((None, entry.rewrite.clone()))
    })?;
    let ready = writes().and_then(|outputs| places(outputs)).and_then(|(places, size)| {
        let kept = with(|t| t.buffers.iter().position(|b| b.size >= size).map(|i| t.buffers.swap_remove(i)));
        let buffers = kept.or_else(|| buffers(size.next_multiple_of(4 << 20))).ok_or("no memory for the copies")?;
        Ok((places, buffers))
    });
    match ready {
        Ok((places, buffers)) => Some(Trial { program, way, rewrite, places, buffers }),
        Err(why) => {
            with(|t| {
                if let Some(entry) = t.programs.get_mut(&program) {
                    entry.refused = Some(why);
                }
            });
            leave();
            None
        }
    }
}

fn rewrite_of(p: &HostPipeline, hash: &str) -> Option<ID3D12PipelineState> {
    let path = folder()?.join(format!("{hash}.compute.dxil"));
    if !path.is_file() {
        return None;
    }
    let made = crate::shader_replace::trial(&path, &p.stages.first()?.translated().host).and_then(|code| {
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(p.root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let host = crate::host::host().ok_or("no device")?;
        // SAFETY: the signature and the code live through the call.
        let made = unsafe { host.device.CreateComputePipelineState::<ID3D12PipelineState>(&desc) };
        drop(std::mem::ManuallyDrop::into_inner(desc.pRootSignature));
        made.map_err(|e| format!("D3D12 refuses it: {e}"))
    });
    match made {
        Ok(pso) => {
            tracing::info!(hash, "trial: a rewrite is raced against the translation");
            Some(pso)
        }
        Err(why) => {
            tracing::warn!(hash, why, "trial: a rewrite cannot be used");
            None
        }
    }
}

/// Each output's place, and the bytes of all.
fn places(outputs: Vec<Output>) -> Result<(Vec<Place>, u64), &'static str> {
    let host = crate::host::host().ok_or("no device")?;
    if outputs.is_empty() {
        return Err("writes nothing it is known to");
    }
    let (mut places, mut at) = (Vec::with_capacity(outputs.len()), 0u64);
    for output in outputs {
        let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let (mut rows, mut row_bytes, mut len) = (0u32, 0u64, 0u64);
        match &output {
            Output::Texture(texture, sub) => {
                // SAFETY: a live texture, one subresource of it.
                unsafe {
                    let desc = texture.texture.GetDesc();
                    host.device.GetCopyableFootprints(
                        &desc, *sub, 1, at, Some(&mut footprint), Some(&mut rows), Some(&mut row_bytes), Some(&mut len),
                    );
                }
                if len == 0 || len == u64::MAX {
                    return Err("a texture that cannot be copied");
                }
            }
            Output::Buffer(_, _, bytes) => len = *bytes,
        }
        places.push(Place { output, at, footprint, rows, row_bytes, len });
        at = (at + len).next_multiple_of(512);
        if at > MOST {
            return Err("writes too much to copy");
        }
    }
    Ok((places, at))
}

pub(crate) fn buffer(kind: D3D12_HEAP_TYPE, size: u64) -> Option<ID3D12Resource> {
    let host = crate::host::host()?;
    let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let state = if kind == D3D12_HEAP_TYPE_READBACK { D3D12_RESOURCE_STATE_COPY_DEST } else { D3D12_RESOURCE_STATE_COMMON };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation.
    unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.ok()?;
    made.inspect(|b| crate::hostmem::committed(crate::hostmem::Pool::Diagnostics, &heap, b))
}

fn buffers(size: u64) -> Option<Buffers> {
    let host = crate::host::host()?;
    let mut heap: Option<ID3D12QueryHeap> = None;
    // SAFETY: plain creation.
    unsafe {
        host.device
            .CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 4, NodeMask: 0 }, &mut heap)
            .ok()?;
    }
    Some(Buffers {
        size,
        before: buffer(D3D12_HEAP_TYPE_DEFAULT, size)?,
        ran: [buffer(D3D12_HEAP_TYPE_READBACK, size)?, buffer(D3D12_HEAP_TYPE_READBACK, size)?],
        stamps: buffer(D3D12_HEAP_TYPE_READBACK, 32)?,
        heap: heap?,
    })
}

/// Copies every output out to `buffer`, or back from it. A full wait stands
/// before and after.
fn copy(list: &HostList, places: &[Place], buffer: &ID3D12Resource, back: bool) {
    use crate::barriers::{ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, LAYOUT_UNORDERED_ACCESS, around, record_textures};
    let access = if back { ACCESS_COPY_DEST } else { ACCESS_COPY_SOURCE };
    let moves: Vec<_> = places
        .iter()
        .filter_map(|p| match &p.output {
            Output::Texture(t, sub) => Some(around(&t.texture, [*sub, 0, 0, 0, 0, 0], LAYOUT_UNORDERED_ACCESS, access)),
            Output::Buffer(..) => None,
        })
        .collect();
    let l = &list.list;
    record_textures(l, &moves.iter().map(|m| m[0]).collect::<Vec<_>>());
    for p in places {
        // SAFETY: an open list; the outputs and the buffer live until the card is
        // done (`Job`), and each place is inside both.
        unsafe {
            match &p.output {
                Output::Buffer(shadow, at, len) => {
                    if back {
                        l.CopyBufferRegion(&shadow.buffer, *at, buffer, p.at, *len);
                    } else {
                        l.CopyBufferRegion(buffer, p.at, &shadow.buffer, *at, *len);
                    }
                }
                Output::Texture(t, sub) => {
                    let placed = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(buffer),
                        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: p.footprint },
                    };
                    let texture = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&t.texture),
                        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: *sub },
                    };
                    let (to, from) = if back { (&texture, &placed) } else { (&placed, &texture) };
                    l.CopyTextureRegion(to, 0, 0, 0, from, None);
                }
            }
        }
    }
    record_textures(l, &moves.iter().map(|m| m[1]).collect::<Vec<_>>());
}

impl Trial {
    /// Records the dispatch `run` twice on `list`, where everything of it is
    /// bound: first the rewrite's program (or the title's), then the title's.
    pub(crate) fn record(self, list: &HostList, p: &HostPipeline, run: impl Fn()) {
        let Trial { program, way, rewrite, places, buffers } = self;
        // SAFETY: a mapped read-back buffer of four stamps the card does not use now.
        unsafe {
            let mut data = std::ptr::null_mut();
            if buffers.stamps.Map(0, None, Some(&mut data)).is_ok() {
                std::slice::from_raw_parts_mut(data.cast::<u64>(), 4).fill(EMPTY);
                buffers.stamps.Unmap(0, None);
            }
        }
        let wait = || crate::barriers::sync_on(&list.list7);
        // SAFETY: an open list; the heap lives until the card is done (`Job`).
        let stamp = |i: u32| unsafe { list.list.EndQuery(&buffers.heap, D3D12_QUERY_TYPE_TIMESTAMP, i) };
        wait();
        copy(list, &places, &buffers.before, false);
        wait();
        for i in 0..2u32 {
            if i == 1 {
                copy(list, &places, &buffers.before, true);
                wait();
            }
            if let Some(rewrite) = &rewrite {
                // SAFETY: an open list; both were made with the bound root signature.
                unsafe { list.list.SetPipelineState(if i == 0 { rewrite } else { &p.pso }) };
            }
            stamp(2 * i);
            run();
            wait();
            stamp(2 * i + 1);
            copy(list, &places, &buffers.ran[i as usize], false);
            wait();
        }
        // SAFETY: as above.
        unsafe { list.list.ResolveQueryData(&buffers.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 4, &buffers.stamps, 0) };
        with(|t| {
            t.jobs.push(Job { program, way, rewrite: rewrite.is_some(), places, buffers, recorded: Instant::now(), done: 0 });
        });
    }
}

fn stamps(b: &Buffers) -> [u64; 4] {
    let mut out = [EMPTY; 4];
    let mut data = std::ptr::null_mut();
    // SAFETY: a mapped read-back buffer of four stamps.
    unsafe {
        if b.stamps.Map(0, None, Some(&mut data)).is_ok() {
            for (i, o) in out.iter_mut().enumerate() {
                *o = data.cast::<u64>().add(i).read_volatile();
            }
            b.stamps.Unmap(0, None);
        }
    }
    out
}

/// A frame was presented, with `draws`.
pub(crate) fn frame(draws: u64) {
    if !asked() {
        return;
    }
    let ready = with(|t| {
        if draws >= WORLD {
            t.frames += 1;
            WARM.store(t.frames >= SETTLE, Relaxed);
            t.since += u32::from(t.frames >= SETTLE);
        }
        if crate::judge::on() {
            if WARM.load(Relaxed) && !t.judge.looking() && t.jobs.is_empty() {
                let frames = f64::from(t.since.max(1));
                let programs = t.programs.iter().filter(|(_, p)| p.trials > 0 && p.differed == 0);
                let dear = programs.filter_map(|(&key, p)| {
                    let ms = p.us[1] / f64::from(p.trials) * p.dispatches as f64 / frames / 1e3;
                    Some((key, p.hash.clone(), ms, p.met.clone()?))
                });
                let dear = dear.collect();
                t.judge.build(dear);
            }
            t.judge.frame();
        } else if t.since >= 1200 {
            summary(t);
        }
        for job in &mut t.jobs {
            if !stamps(&job.buffers).contains(&EMPTY) {
                job.done += 1;
            }
        }
        if t.jobs.iter().any(|j| j.done == 0 && j.recorded.elapsed() > LOST) {
            tracing::warn!("trial: a list with a trial never ran, no more are made");
            t.over = true;
            // (The card may still take the list: nothing of it is freed.)
            std::mem::forget(std::mem::take(&mut t.jobs));
            return None;
        }
        // The stamps are the list's last bytes; a few frames more and its fence has passed.
        t.jobs.iter().position(|j| j.done >= 6).map(|i| t.jobs.swap_remove(i))
    });
    let Some(job) = ready else { return };
    let made = std::thread::Builder::new().name("moonshine-trial".into()).spawn(move || judge(job));
    if made.is_err() {
        with(|t| t.over = true);
    }
}

/// How two runs' bytes differ.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Off {
    values: u64,
    differ: u64,
    /// Numbers over 1% apart.
    far: u64,
    worst: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Half,
    Float,
    Bytes,
}

fn kind_of(format: i32) -> Kind {
    match format {
        9 | 10 | 33 | 34 | 53 | 54 => Kind::Half,
        1 | 2 | 5 | 6 | 15 | 16 | 39..=41 => Kind::Float,
        _ => Kind::Bytes,
    }
}

fn half(h: u16) -> f32 {
    let (sign, exp, frac) = (u32::from(h >> 15) << 31, u32::from(h >> 10) & 31, u32::from(h) & 1023);
    match exp {
        0 => f32::from_bits(sign | (frac as f32 * 2f32.powi(-24)).to_bits()),
        31 => f32::from_bits(sign | 0x7f80_0000 | frac << 13),
        _ => f32::from_bits(sign | (exp + 112) << 23 | frac << 13),
    }
}

impl Off {
    fn add(&mut self, a: &[u8], b: &[u8], kind: Kind) {
        let size = if kind == Kind::Half { 2 } else { 4 };
        self.values += a.len().div_ceil(size) as u64;
        if a == b {
            return;
        }
        for (a, b) in a.chunks(size).zip(b.chunks(size)).filter(|(a, b)| a != b) {
            self.differ += 1;
            let value = |v: &[u8]| match (kind, v) {
                (Kind::Half, &[x, y]) => Some(half(u16::from_le_bytes([x, y]))),
                (Kind::Float, &[x, y, z, w]) => Some(f32::from_le_bytes([x, y, z, w])),
                _ => None,
            };
            let apart = match (value(a), value(b)) {
                (Some(a), Some(b)) if a.is_nan() && b.is_nan() => 0.0,
                (Some(a), Some(b)) if a.is_finite() && b.is_finite() => (a - b).abs() / a.abs().max(b.abs()).max(1e-3),
                _ => 1.0,
            };
            self.far += u64::from(apart > 0.01);
            self.worst = self.worst.max(apart);
        }
    }
}

fn judge(job: Job) {
    let ticks = crate::host::host().and_then(|h| h.queue_clock(crate::queues::GRAPHICS)).map_or(1e9, |c| c.1 as f64);
    let s = stamps(&job.buffers);
    let us = [0, 2].map(|i| s[i + 1].saturating_sub(s[i]) as f64 * 1e6 / ticks);
    let mut off = Off::default();
    let mut mapped = [std::ptr::null_mut(); 2];
    // SAFETY: read-back buffers the card is done with, mapped whole.
    let ok = (0..2).all(|i| unsafe { job.buffers.ran[i].Map(0, None, Some(&mut mapped[i])) }.is_ok());
    if ok {
        // SAFETY: as above.
        let bytes = mapped.map(|m| unsafe { std::slice::from_raw_parts(m.cast::<u8>(), job.buffers.size as usize) });
        for p in &job.places {
            match &p.output {
                Output::Buffer(..) => {
                    let (from, to) = (p.at as usize, (p.at + p.len) as usize);
                    off.add(&bytes[0][from..to], &bytes[1][from..to], Kind::Bytes);
                }
                Output::Texture(..) => {
                    let f = &p.footprint;
                    let kind = kind_of(f.Footprint.Format.0);
                    for row in 0..p.rows as usize * f.Footprint.Depth as usize {
                        let from = f.Offset as usize + row * f.Footprint.RowPitch as usize;
                        let to = from + p.row_bytes as usize;
                        if to <= bytes[0].len() {
                            off.add(&bytes[0][from..to], &bytes[1][from..to], kind);
                        }
                    }
                }
            }
        }
        // SAFETY: mapped above.
        (0..2).for_each(|i| unsafe { job.buffers.ran[i].Unmap(0, None) });
    }
    let mb: u64 = job.places.iter().map(|p| p.len).sum();
    with(|t| {
        if let Some(way) = job.way {
            t.judge.ran(job.program, way, us[0], us[1], ok && off.far == 0);
        } else if let Some(entry) = t.programs.get_mut(&job.program) {
            entry.trials += 1;
            (0..2).for_each(|i| entry.us[i] += us[i]);
            entry.differed += u32::from(off.differ != 0);
            if crate::judge::on() {
                t.last = Some(Instant::now());
                keep(t, job.buffers);
                return;
            }
            tracing::info!(
                hash = entry.hash, against = if job.rewrite { "rewrite" } else { "itself" }, compared = ok,
                first_us = format_args!("{:.1}", us[0]), title_us = format_args!("{:.1}", us[1]),
                values = off.values, differ = off.differ, far = off.far, worst = format_args!("{:.4}", off.worst),
                outputs = job.places.len(), mb = format_args!("{:.1}", mb as f64 / 1048576.0),
                "trial: one dispatch run twice on the same data"
            );
        }
        t.last = Some(Instant::now());
        keep(t, job.buffers);
    });
    leave();
}

/// The buffers for a later trial, the largest first to stay.
fn keep(t: &mut Trials, b: Buffers) {
    t.buffers.push(b);
    t.buffers.sort_by_key(|b| b.size);
    if t.buffers.len() > at_once() as usize {
        t.buffers.remove(0);
    }
}

/// The dearest programs, and why others were not tried.
fn summary(t: &mut Trials) {
    let frames = f64::from(std::mem::take(&mut t.since));
    let mut dear: Vec<(f64, String)> = Vec::new();
    let mut why: HashMap<&'static str, (u32, u64)> = HashMap::new();
    let (mut tried, mut all, mut dispatches) = (0u32, 0u32, 0u64);
    for p in t.programs.values_mut() {
        let ran = std::mem::take(&mut p.dispatches);
        all += 1;
        dispatches += ran;
        if let Some(reason) = p.refused {
            let entry = why.entry(reason).or_default();
            *entry = (entry.0 + 1, entry.1 + ran);
        }
        if p.trials > 0 {
            tried += 1;
            let ms = p.us[1] / f64::from(p.trials) * ran as f64 / frames / 1e3;
            dear.push((ms, format!("{} {ms:.2} ms ({:.0}x, {}/{} same)", p.hash, ran as f64 / frames, p.trials - p.differed, p.trials)));
        }
    }
    dear.sort_by(|a, b| b.0.total_cmp(&a.0));
    let total: f64 = dear.iter().map(|d| d.0).sum();
    let list: Vec<String> = dear.into_iter().take(16).map(|d| d.1).collect();
    let mut why: Vec<_> = why.into_iter().collect();
    why.sort_by_key(|w| std::cmp::Reverse(w.1.1));
    let refused: Vec<String> = why.iter().map(|(r, (n, ran))| format!("{r}: {n} ({:.0} a frame)", *ran as f64 / frames)).collect();
    tracing::info!(
        programs = all, tried, dispatches_a_frame = format_args!("{:.0}", dispatches as f64 / frames),
        tried_ms_a_frame = format_args!("{total:.2}"), dearest = list.join("; "), not_tried = refused.join("; "),
        "trial: what compute programs cost, each run alone"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_are_read_as_numbers() {
        assert_eq!([0x3c00, 0xc000, 0x0001, 0x7bff].map(half), [1.0, -2.0, 2f32.powi(-24), 65504.0]);
        assert!(half(0x7c00).is_infinite() && half(0x7e00).is_nan() && half(0x8000).is_sign_negative());
    }

    #[test]
    fn differences_are_counted_by_value() {
        let floats = |v: &[f32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
        let mut off = Off::default();
        off.add(&floats(&[1.0, 2.0, 0.0, 5.0]), &floats(&[1.0, 2.001, 0.0, 10.0]), Kind::Float);
        assert_eq!((off.values, off.differ, off.far), (4, 2, 1));
        assert!((off.worst - 0.5).abs() < 1e-6);
        let same = off;
        off.add(&[1, 2, 3, 4], &[1, 2, 3, 4], Kind::Bytes);
        assert_eq!(off, Off { values: 5, ..same });
        off.add(&[1, 2, 3, 4], &[1, 2, 3, 5], Kind::Bytes);
        assert_eq!((off.differ, off.far, off.worst), (3, 2, 1.0));
        // Two NaNs of other bits are the same number.
        let mut nan = Off::default();
        nan.add(&0x7fc0_0000u32.to_le_bytes(), &0x7fc0_0001u32.to_le_bytes(), Kind::Float);
        assert_eq!((nan.differ, nan.far), (1, 0));
    }

    #[test]
    fn formats_have_kinds() {
        assert_eq!([10, 2, 28, 26, 41, 54].map(kind_of), [Kind::Half, Kind::Float, Kind::Bytes, Kind::Bytes, Kind::Float, Kind::Half]);
    }
}
