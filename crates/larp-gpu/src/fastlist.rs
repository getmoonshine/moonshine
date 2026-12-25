//! Moonshine: which program of the title's fast path is which of its fallback.
//!
//! The title has its shaders compiled twice: as pipelines it hands to device methods 0x1c8 and 0x218, and as the
//! containers it falls back to when those fail, as they do here (`crate::device`). PengVIn takes the first, and its
//! handwritten programs are named by their code ([`TWINS`]), so none is found among the containers.
//!
//! Once ([`FILE`] is not there yet; `LARP_FAST_LIST=0`: never, `1`: again) each refused pipeline's programs are noted, in order,
//! with the pipelines made after them, and written half a minute into the world. The picture and the pipelines are as ever.
//!
//! `F <order> <thread> <stage> <bytes of code> <the metadata's hash, 32 digits> [PengVIn's name]`, and
//! `C <order> <thread> <stage> <our hash> <the container's HASH part>`.

use std::cell::Cell;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use crate::pipeline::Shader;

const FILE: &str = "fast-shaders.txt";
/// So long in the world first.
const AFTER_US: u64 = 30_000_000;
const WORLD: u64 = 2000;
/// The most lines kept.
const MOST: usize = 600_000;
/// No program is larger.
const LARGEST: usize = 16 << 20;

/// PengVIn's own programs (Unstable 628b3745, `crates/pengvin-gpu/src/d3d12x/native`): name, bytes of the title's
/// code, SHA-256 of it.
const TWINS: &[(&str, usize, &str)] = &[
    ("animated_foliage", 8664, "ee3ceba3e035a95080c3883a40ae537c34fef89a7238d79ff528cc82d64bdd58"),
    ("cascade", 3096, "b739dc7bb7d17d22c0c9604727864edb41e3d74716e98186293b4a0cd212996e"),
    ("clouds", 2688, "8b99f4e7305f15704a1feb32d7f45fc2441d3e6bfe8e1957c3d83cd52738fe0f"),
    ("deferred_textured_alpha_clip_mesh", 4376, "6a99a115c9ecf8ab05c9ecc51dfbc1baefdcfabcd6be3792982faa81bae077fd"),
    ("deferred_textured_alpha_clip_pixel", 4760, "f52ef51af058e881055f7760296868e49b49b41ef8b0640409c94bb95775e4e3"),
    ("deferred_textured_terrain_normal_tint_mesh", 21912, "681fdee164ae9a160b046b5dedd51b9bd21000fec0731789ec99f7c5fd3cbc46"),
    ("fluid_projection", 768, "5a04ec5116f57d828550b6416fceafdb2c9faae1f8c4c351fc0a89a3a74a71ca"),
    ("foliage", 8664, "b22323bfef654cafd82f80dcdf8b5886b9a8919569d6498e95ddb4cccc95e091"),
    ("gather", 14848, "c8a4ba19399c205d5c9da67edcbfac8fc39f3b13f8ef4d7a27ed1d18104c97fc"),
    ("primary_shade", 110848, "6164e16456eabb8ea830045c45d0918c1be30e4eb72cab0eac8e54da69b0ad78"),
    ("probe_gather_cache", 37824, "30a0798062d52d3bd582b5534c87e2fc8096983f388c9f530df960c1db88e7da"),
    ("probe_gather_primary", 39936, "d122c5e0df6cc0cbf61dad0223742aa7b6b5d28d2ef6f76f0f06083419fbac4e"),
    ("probe_shadow", 5248, "50347180dacb7d5e44d3e8480a1b753a502ffdb1e77dc4ba37c61c0e38d70f00"),
    ("prop_foliage_deferred_mesh_gfx103", 38616, "4c8a9ffec0d3cf097e3251cddeb6c0d5264c8142779edd135ed4455a0551f3a9"),
    ("radix_scatter", 896, "00c87ba4a127131f5888aecac9224d5c58b0bfe09ad32fd7ec41d7009421e08c"),
    ("ray_bin_offsets", 768, "dbc451140fb305625ba3d8442f77a169372229e05ed42df4cb050cb036bb8a0d"),
    ("ray_binning", 53184, "b03241d4e967b890ad759cde213e043a79563fe66b4be2b4c51a8b4b8095120f"),
    ("rigid", 10624, "928612241496f69f2919d98d42abd6e3dfbc8b1bc3f8c63b06b21b973b43b1e9"),
    ("s13", 13056, "189fcef54597506f7e19cb3ae76a4e6a60528ef15d5e48e68004025977245ff9"),
    ("screen_probes", 21056, "23f814e72fad88d447a2addb29625197f92c123274b19f8637584df961d1e2f9"),
    ("shade", 86720, "988bb5cd25e08fd795b8e9257853b1c826d157ef8f8ba01939197a7b1d910632"),
    ("shade_verify", 85568, "5d4ef63c858de7af173af1b196974491592d0ed290cd6012bb97395321a4ccdf"),
    ("skinning", 21376, "31d4b86d8689c7830aeb8f623c8c1b80088c81fec9075fcd728fde329f33c063"),
    ("temporal", 7552, "7a784d90aa8cfd01545f1dc8a0af083208bd5f5070fc6b5348bcfa295c6c3776"),
    ("terrain_material", 2072, "1cfeeff26f660132fed7bf9548424d4483ace2af7c86074d477fafbf16d39a00"),
    ("transmission", 18240, "def348b3b52b37542342643e637d3b29325a2053097cd3965ea92bf014e9b195"),
    ("vehicle", 5656, "626ebf0a39cbf6a00f6a86610367c0afc1b17d6aa8790acc95f14b51b9111fe4"),
    ("vehicle_nodeform_gfx103", 5912, "f10ab307120dde8a9df54ca6f229ec6fc59327ed320f5c7bae6cf24842050ea9"),
    ("vehicle_nodeform_pixel", 31512, "78180a3082a6adbb993444da6894481a92c8057fd4782b758211e81eebeca698"),
    ("vehicle_pixel", 28760, "2160f3bed432de294cd6d5ee57517c2da391cf45de759f84ef9e1fbb6aacca5b"),
    ("vehicle_skin4_gfx103", 6872, "b14b56b4e84f0f73523dbdbedafd5c8170893feb442a25bae7b2eee4bffd8e6b"),
];

struct Line {
    fast: bool,
    thread: u64,
    stage: &'static str,
    bytes: u32,
    /// Of a fast one the metadata's hash, of a container its `HASH` part; and ours.
    id: [u8; 16],
    ours: u64,
    name: Option<&'static str>,
}

static ON: AtomicBool = AtomicBool::new(true);
/// Whether the title has tried its fast path: before that nothing is noted.
static TRIED: AtomicBool = AtomicBool::new(false);
static LINES: Mutex<Vec<Line>> = Mutex::new(Vec::new());

fn file() -> Option<std::path::PathBuf> {
    Some(std::path::Path::new(&std::env::var_os("APPDATA")?).join("app.moonshine.launcher").join(FILE))
}

fn on() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| match std::env::var("LARP_FAST_LIST").as_deref().map(str::trim) {
        Ok("0") => false,
        Ok("1") => true,
        _ => file().is_some_and(|f| !f.exists()),
    }) && ON.load(Relaxed)
}

fn thread() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    thread_local!(static ME: Cell<u64> = const { Cell::new(0) });
    ME.with(|me| {
        if me.get() == 0 {
            me.set(NEXT.fetch_add(1, Relaxed));
        }
        me.get()
    })
}

fn push(line: Line) {
    let mut lines = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if lines.len() < MOST {
        lines.push(line);
    }
}

/// `n` bytes the title says are at `at`.
///
/// # Safety
/// They are, if `at` is not 0 and `n` is a size a program can have.
unsafe fn read(at: u64, n: u64) -> Option<Vec<u8>> {
    // SAFETY: the caller's.
    (at != 0 && n != 0 && n <= LARGEST as u64).then(|| unsafe { std::slice::from_raw_parts(at as *const u8, n as usize) }.to_vec())
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The hash in a program's metadata: the record with tag 0x43, 32 bytes each from `from`.
fn hash_of(meta: &[u8], from: usize) -> [u8; 16] {
    let found = meta.get(from..).unwrap_or(&[]).chunks_exact(32).find(|r| r[..4] == 0x43u32.to_le_bytes());
    found.map_or([0; 16], |r| r[4..20].try_into().expect("16 bytes"))
}

fn twin(code: &[u8]) -> Option<&'static str> {
    let mut digest = None;
    TWINS.iter().filter(|t| t.1 == code.len()).find(|t| *digest.get_or_insert_with(|| crate::joins::sha256(code)) == t.2).map(|t| t.0)
}

fn note(stage: &'static str, code: (u64, u64), meta: (u64, u64), from: usize) {
    // SAFETY: the title's description of a program, valid for the call.
    let Some(meta) = (unsafe { read(meta.0, meta.1) }) else { return };
    // The code is as long as its metadata says; the title may give more.
    let bytes = word(&meta, 8).map_or(code.1, |n| u64::from(n) * 4);
    let bytes = if bytes == 0 || bytes > code.1 { code.1 } else { bytes };
    let known = TWINS.iter().any(|t| t.1 as u64 == bytes);
    // SAFETY: as above, and no more than the title gives. (Read only where the length fits: this memory is slow.)
    let name = known.then(|| unsafe { read(code.0, bytes) }).flatten().and_then(|c| twin(&c));
    push(Line { fast: true, thread: thread(), stage, bytes: bytes as u32, id: hash_of(&meta, from), ours: 0, name });
}

/// The title tried its fast path: device method `slot` with `desc`.
///
/// # Safety
/// `desc` is what the title passed to it, or null.
pub(crate) unsafe fn refused(slot: usize, desc: *const u8) {
    if desc.is_null() || !on() {
        return;
    }
    TRIED.store(true, Relaxed);
    // SAFETY: 0x88 bytes with method 0x1c8 and 0x48 with 0x218, as PengVIn reads them.
    let w = |i: usize| unsafe { desc.cast::<u64>().add(i).read_unaligned() };
    if slot == 0x218 {
        note("compute", (w(5), w(6)), (w(7), w(8)), 0x18);
        return;
    }
    if w(13) != 0 {
        note("mesh", (w(13), w(14)), (w(15), w(16)), 0x10);
    } else if w(9) != 0 {
        note("vertex", (w(9), w(10)), (w(11), w(12)), 0x10);
    }
    if w(5) != 0 {
        note("pixel", (w(5), w(6)), (w(7), w(8)), 0x10);
    }
}

/// The title made a pipeline of containers.
pub(crate) fn made(shaders: &[Arc<Shader>]) {
    if !TRIED.load(Relaxed) || !on() {
        return;
    }
    for s in shaders {
        push(Line {
            fast: false, thread: thread(), stage: s.stage, bytes: 0, id: s.own_hash(),
            ours: u64::from_str_radix(&s.hash, 16).unwrap_or(0), name: None,
        });
    }
}

fn text(order: usize, l: &Line) -> String {
    let id: String = l.id.iter().map(|b| format!("{b:02x}")).collect();
    if l.fast {
        format!("F {order} {} {} {} {id} {}", l.thread, l.stage, l.bytes, l.name.unwrap_or("-"))
    } else {
        format!("C {order} {} {} {:016x} {id}", l.thread, l.stage, l.ours)
    }
}

/// A frame was presented `us` after the last, with `draws`.
pub(crate) fn frame(us: u32, draws: u64) {
    static WORLD_US: AtomicU64 = AtomicU64::new(0);
    if draws < WORLD || !on() || WORLD_US.fetch_add(u64::from(us.min(500_000)), Relaxed) < AFTER_US {
        return;
    }
    ON.store(false, Relaxed);
    let lines = std::mem::take(&mut *LINES.lock().unwrap_or_else(|e| e.into_inner()));
    let _ = std::thread::Builder::new().name("moonshine-fast".into()).spawn(move || {
        let fast = lines.iter().filter(|l| l.fast).count();
        let mut names: Vec<&str> = lines.iter().filter_map(|l| l.name).collect();
        names.sort_unstable();
        names.dedup();
        tracing::info!(
            fast, made = lines.len() - fast, found = names.len(), known = TWINS.len(), names = names.join(", "),
            "fast shaders: programs of the title's fast path, and those PengVIn has its own version of"
        );
        // (With none the next run looks again.)
        let saved = if fast == 0 { Ok(None) } else { save(&lines).map(Some) };
        match saved {
            Ok(Some(file)) => tracing::info!(file = %file.display(), "fast shaders: list saved"),
            Ok(None) => tracing::warn!("fast shaders: the title did not try its fast path"),
            Err(error) => tracing::warn!(%error, "fast shaders: not saved"),
        }
    });
}

fn save(lines: &[Line]) -> std::io::Result<std::path::PathBuf> {
    let file = file().ok_or_else(|| std::io::Error::other("no APPDATA"))?;
    let part = file.with_extension("part");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&part)?);
    for (i, l) in lines.iter().enumerate() {
        writeln!(out, "{}", text(i, l))?;
    }
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    std::fs::rename(&part, &file)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A description of method 0x1c8 or 0x218 around `code`, its metadata 32 bytes a record behind `from`.
    fn meta(from: usize, dwords: u32) -> Vec<u8> {
        let mut m = vec![0u8; from + 64];
        m[8..12].copy_from_slice(&dwords.to_le_bytes());
        m[from] = 0x41;
        m[from + 32] = 0x43;
        m[from + 36..from + 52].copy_from_slice(&[7; 16]);
        m
    }

    #[test]
    fn a_refused_pipeline_is_noted_by_its_metadata() {
        // SAFETY: no other test of this module reads it.
        unsafe { std::env::set_var("LARP_FAST_LIST", "1") };
        let (code, cs, gfx) = (vec![0u8; 100], meta(0x18, 20), meta(0x10, 10));
        let mut d = [0u64; 17];
        (d[5], d[6], d[7], d[8]) = (code.as_ptr() as u64, 100, cs.as_ptr() as u64, cs.len() as u64);
        // SAFETY: a description as the title's.
        unsafe { refused(0x218, d.as_ptr().cast()) };
        (d[7], d[8]) = (gfx.as_ptr() as u64, gfx.len() as u64);
        (d[13], d[14], d[15], d[16]) = (d[5], d[6], d[7], d[8]);
        // SAFETY: as above.
        unsafe { refused(0x1c8, d.as_ptr().cast()) };
        // SAFETY: null is let go.
        unsafe { refused(0x1c8, std::ptr::null()) };
        let lines = LINES.lock().unwrap();
        let got: Vec<_> = lines.iter().map(|l| (l.stage, l.bytes, l.id)).collect();
        assert_eq!(got, [("compute", 80, [7; 16]), ("mesh", 40, [7; 16]), ("pixel", 40, [7; 16])]);
        assert!(text(3, &lines[0]).starts_with("F 3 ") && text(3, &lines[0]).ends_with(" compute 80 07070707070707070707070707070707 -"));
    }

    #[test]
    fn every_twin_is_known_once() {
        assert!(TWINS.iter().all(|t| t.2.len() == 64 && t.1 % 4 == 0));
        assert!((1..TWINS.len()).all(|i| TWINS[..i].iter().all(|t| t.2 != TWINS[i].2)));
    }
}
