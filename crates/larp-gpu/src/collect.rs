//! Moonshine: `LARP_COLLECT=1`, off by default: once, a while into the world, the shader
//! programs this run used go into one file on this PC, to write versions of our own from.
//!
//! `%APPDATA%\app.moonshine.launcher\shaders-to-rewrite.bin`: `MOONSHD1`, then for each
//! program its stage (8 bytes, spaces after), hash (16), and twice a length (u32) and as many
//! bytes: the title's container and our translation. Last `BINDS\n` and a line of text for
//! each pipeline: times bound, whether for materials, its programs. It holds parts of the
//! game: not for sharing.

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

/// This long in the world first.
const AFTER_US: u64 = 90_000_000;
const WORLD: u64 = 2000;
/// The file's most bytes.
const MOST: u64 = 380 << 20;

static ON: AtomicBool = AtomicBool::new(false);
static BINDS: Mutex<Option<HashMap<(Arc<str>, bool), u64>>> = Mutex::new(None);

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = std::env::var("LARP_COLLECT").is_ok_and(|v| v.trim() == "1");
        ON.store(on, Relaxed);
        if on {
            tracing::info!("collect: the shaders of this run are saved after 90 seconds in the world (LARP_COLLECT=1)");
        }
        on
    })
}

/// A pipeline was bound, for materials or not.
#[inline]
pub(crate) fn bound(name: &Arc<str>, materials: bool) {
    if ON.load(Relaxed) {
        let mut binds = BINDS.lock().unwrap_or_else(|e| e.into_inner());
        *binds.get_or_insert_default().entry((name.clone(), materials)).or_default() += 1;
    }
}

/// A frame was presented `us` after the last, with `draws`.
pub(crate) fn frame(us: u32, draws: u64) {
    static WORLD_US: AtomicU64 = AtomicU64::new(0);
    if !asked() || !ON.load(Relaxed) || draws < WORLD {
        return;
    }
    if WORLD_US.fetch_add(u64::from(us.min(500_000)), Relaxed) < AFTER_US {
        return;
    }
    ON.store(false, Relaxed);
    let binds = BINDS.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    let saved = std::thread::Builder::new().name("moonshine-collect".into()).spawn(move || match save(&binds) {
        Ok((file, programs, bytes)) => {
            tracing::info!(file = %file.display(), programs, mb = bytes >> 20, "collect: done, the game can be closed");
        }
        Err(error) => tracing::warn!(%error, "collect: not saved"),
    });
    if let Err(error) = saved {
        tracing::warn!(%error, "collect: no thread");
    }
}

fn record(out: &mut impl Write, stage: &str, hash: &str, console: &[u8], ours: &[u8]) -> std::io::Result<u64> {
    write!(out, "{stage:<8.8}{hash:<16.16}")?;
    for part in [console, ours] {
        out.write_all(&(part.len() as u32).to_le_bytes())?;
        out.write_all(part)?;
    }
    Ok((32 + console.len() + ours.len()) as u64)
}

fn save(binds: &HashMap<(Arc<str>, bool), u64>) -> std::io::Result<(std::path::PathBuf, u32, u64)> {
    let home = std::env::var_os("APPDATA").ok_or_else(|| std::io::Error::other("no APPDATA"))?;
    let folder = std::path::Path::new(&home).join("app.moonshine.launcher");
    std::fs::create_dir_all(&folder)?;
    // Whole under its name, or not there.
    let (part, file) = (folder.join("shaders-to-rewrite.part"), folder.join("shaders-to-rewrite.bin"));
    let mut out = std::io::BufWriter::new(std::fs::File::create(&part)?);
    out.write_all(b"MOONSHD1")?;
    let (mut programs, mut bytes, mut failed) = (0u32, 8u64, None);
    crate::pipeline::each_used(&mut |stage, hash, console, ours| {
        if failed.is_some() || bytes + (console.len() + ours.len()) as u64 > MOST {
            return;
        }
        match record(&mut out, stage, hash, console, ours) {
            Ok(n) => {
                bytes += n;
                programs += 1;
            }
            Err(e) => failed = Some(e),
        }
    });
    if let Some(e) = failed {
        return Err(e);
    }
    out.write_all(b"BINDS\n")?;
    let mut binds: Vec<_> = binds.iter().collect();
    binds.sort_unstable_by_key(|(_, n)| std::cmp::Reverse(**n));
    for ((name, materials), n) in binds {
        writeln!(out, "{n}\t{}\t{name}", if *materials { "materials" } else { "other" })?;
    }
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    std::fs::rename(&part, &file)?;
    Ok((file, programs, bytes))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_record_can_be_read_back() {
        let mut out = Vec::new();
        assert_eq!(super::record(&mut out, "mesh", "0123456789abcdef", &[1, 2, 3], &[9]).unwrap(), 36);
        assert_eq!(out[..24], *b"mesh    0123456789abcdef");
        assert_eq!(out[24..], [3, 0, 0, 0, 1, 2, 3, 1, 0, 0, 0, 9]);
    }
}
