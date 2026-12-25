//! The drive bench's place and frame record (`LARP_DRIVE_BENCH=1`, `larp_hle::benchfly`).
//!
//! The fly (on the title's main thread) stores its lap and the metres along the lap here every frame; the frame meter
//! notes every present while a lap is set (one relaxed load otherwise). At the fly's end the bench writes the record to
//! `frames.csv` in its folder, so a run is scored from its own frames without an outside capture tool.
//!
//! `larp-hle` depends on `larp-gpu`, not the other way round, so the place lives here and the fly writes it.

use std::io::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The fly's lap (0: not flying; frames are not recorded).
pub static LAP: AtomicU32 = AtomicU32::new(0);
/// Metres along the lap (`f64` bits).
pub static ALONG: AtomicU64 = AtomicU64::new(0);

/// Frames kept at most (about 8 hours at 60 fps); past it, frames are counted as dropped.
const KEPT: usize = 2_000_000;

/// One present during the fly.
#[derive(Clone, Copy)]
struct Row {
    unix_us: u64,
    gap_us: u32,
    lap: u32,
    along: f32,
    draws: u32,
}

static ROWS: Mutex<Vec<Row>> = Mutex::new(Vec::new());
static DROPPED: AtomicU64 = AtomicU64::new(0);

/// The fly's place now: `lap` from 1, `along` in metres. Called by the fly every frame.
pub fn set_place(lap: u32, along: f64) {
    ALONG.store(along.to_bits(), Ordering::Relaxed);
    LAP.store(lap, Ordering::Relaxed);
}

/// Moonshine: when the player was killed on the way (unix microseconds). What the game does then (another place, a load) is
/// no part of the drive: the frames about it stay in the file and out of the scores. So do all after it, as the camera looks
/// elsewhere from then on.
static SPOILT: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// (The game shows the death for some seconds before it moves the player, which is what is seen here.)
const SPOILT_BEFORE_US: u64 = 12_000_000;

/// The game took the player elsewhere just now.
pub fn spoil_place() {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX));
    let mut at = SPOILT.lock().unwrap_or_else(|e| e.into_inner());
    // One death is seen at every frame until the game is done with it: its first and its last count.
    if at.len() < 4096 {
        at.push(now);
    }
}

fn is_spoilt(unix_us: u64, deaths: &[u64]) -> bool {
    deaths.iter().min().is_some_and(|&t| unix_us + SPOILT_BEFORE_US >= t)
}

/// The lap under way (0: none).
pub(crate) fn lap() -> u32 {
    LAP.load(Ordering::Relaxed)
}

/// The fly ended: frames from now on are not recorded.
pub fn clear_place() {
    LAP.store(0, Ordering::Relaxed);
}

/// A present at `now`, `gap` after the one before, of a frame of `draws` draws. Called by the frame meter.
pub(crate) fn presented(now: Instant, gap: Duration, draws: u32) {
    let lap = LAP.load(Ordering::Relaxed);
    if lap == 0 {
        return;
    }
    let along = f64::from_bits(ALONG.load(Ordering::Relaxed)) as f32;
    let unix_us = SystemTime::now()
        .checked_sub(now.elapsed())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX));
    let gap_us = u32::try_from(gap.as_micros()).unwrap_or(u32::MAX);
    let mut rows = ROWS.lock().unwrap_or_else(|e| e.into_inner());
    if rows.capacity() == 0 {
        rows.reserve(64 * 1024);
    }
    if rows.len() >= KEPT {
        DROPPED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    rows.push(Row { unix_us, gap_us, lap, along, draws });
}

/// Moonshine: traffic is never the same twice, and a lap's draws were 5,500 to 7,200 a frame from run to run. Over 16 laps
/// of eight runs a frame took this much longer for each draw more (ms), so laps are told as on streets of [`EVEN`] too.
const MS_A_DRAW: f64 = 0.85e-3;
const EVEN: f64 = 6500.0;

fn even_streets<'a>(rows: impl Iterator<Item = &'a Row>) -> Option<String> {
    let (n, us, draws) = rows.fold((0u64, 0u64, 0u64), |a, r| (a.0 + 1, a.1 + u64::from(r.gap_us), a.2 + u64::from(r.draws)));
    if n == 0 || draws == 0 {
        return None;
    }
    let (ms, draws) = (us as f64 / 1e3 / n as f64, draws as f64 / n as f64);
    Some(format!("{draws:.0} draws a frame; on streets of {EVEN:.0} it is {:.1} fps", 1e3 / (ms - (draws - EVEN) * MS_A_DRAW)))
}

/// Moonshine: a lap's frames in a line.
fn lap_told(mut gaps: Vec<u32>) -> Option<String> {
    if gaps.is_empty() {
        return None;
    }
    gaps.sort_unstable();
    let n = gaps.len();
    let ms = |us: u32| f64::from(us) / 1e3;
    let mean = |g: &[u32]| g.iter().map(|&us| f64::from(us)).sum::<f64>() / g.len() as f64;
    let worst = &gaps[n - n.div_ceil(100)..];
    Some(format!(
        "{n} frames, {:.1} fps, 1% low {:.1} fps, median {:.1} ms, p99 {:.1} ms, longest {:.1} ms, over 33 ms {}, over 50 ms {}",
        1e6 / mean(&gaps), 1e6 / mean(worst), ms(gaps[n / 2]), ms(gaps[(n * 99 / 100).min(n - 1)]), ms(gaps[n - 1]),
        gaps.iter().filter(|&&us| us > 33_000).count(), gaps.iter().filter(|&&us| us > 50_000).count(),
    ))
}

/// Writes the frames recorded so far to `path` (CSV: `unix_s,frame_ms,lap,along_m,draws`) and forgets them.
/// Returns how many rows were written.
pub fn write_frames(path: &Path) -> std::io::Result<usize> {
    let rows = std::mem::take(&mut *ROWS.lock().unwrap_or_else(|e| e.into_inner()));
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(out, "unix_s,frame_ms,lap,along_m,draws")?;
    for r in &rows {
        writeln!(
            out,
            "{}.{:06},{:.3},{},{:.1},{}",
            r.unix_us / 1_000_000,
            r.unix_us % 1_000_000,
            f64::from(r.gap_us) / 1e3,
            r.lap,
            r.along,
            r.draws
        )?;
    }
    let deaths = std::mem::take(&mut *SPOILT.lock().unwrap_or_else(|e| e.into_inner()));
    let all = rows.len();
    let scored: Vec<Row> = rows.iter().filter(|r| !is_spoilt(r.unix_us, &deaths)).copied().collect();
    if scored.len() < all {
        tracing::info!("drive bench: the player was killed on the way: {} frames, from just before it on, are left out of the scores", all - scored.len());
    }
    for lap in 1..=rows.iter().map(|r| r.lap).max().unwrap_or(0) {
        if let Some(told) = lap_told(scored.iter().filter(|r| r.lap == lap).map(|r| r.gap_us).collect()) {
            tracing::info!("drive bench: lap {lap}{}: {told}", if lap == 1 { " (loading, not for comparing)" } else { "" });
        }
        if let Some(even) = even_streets(scored.iter().filter(|r| r.lap == lap)) {
            tracing::info!("drive bench: even streets, lap {lap}: {even}");
        }
    }
    if let Some(even) = even_streets(scored.iter()) {
        tracing::info!("drive bench: even streets, all laps: {even}");
    }
    let dropped = DROPPED.swap(0, Ordering::Relaxed);
    if dropped > 0 {
        writeln!(out, "# {dropped} frames past the first {KEPT} were not kept")?;
    }
    out.flush()?;
    Ok(rows.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_death_is_left_out_of_the_scores() {
        let s = 1_000_000;
        assert!(!is_spoilt(87 * s, &[100 * s]));
        assert!(is_spoilt(89 * s, &[100 * s]) && is_spoilt(900 * s, &[100 * s, 130 * s]));
        assert!(!is_spoilt(100 * s, &[]));
    }

    #[test]
    fn records_only_while_flying_and_writes_csv() {
        let start = Instant::now();
        presented(start, Duration::from_millis(16), 5);
        assert!(ROWS.lock().unwrap().is_empty(), "nothing is recorded with no lap set");
        set_place(2, 123.0);
        presented(Instant::now(), Duration::from_micros(16_667), 5);
        clear_place();
        presented(Instant::now(), Duration::from_millis(16), 5);
        let path = std::env::temp_dir().join(format!("larp-abplace-{}.csv", std::process::id()));
        assert_eq!(write_frames(&path).unwrap(), 1);
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("unix_s,frame_ms,lap,along_m,draws"));
        let row: Vec<&str> = lines.next().unwrap().split(',').collect();
        assert_eq!(&row[1..], ["16.667", "2", "123.0", "5"]);
        assert!(row[0].parse::<f64>().unwrap() > 1.7e9);
    }
}
