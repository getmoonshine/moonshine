//! F9 performance sampling. Hidden, a present only counts the frame for
//! the advisor and reads the toggle. While visible, the present records
//! frame times and stages a snapshot every 250 ms. The worker queries the
//! system and passes the view to the overlay worker for drawing.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

/// The counter, off or on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Off = 0,
    Simple = 1,
}

impl Size {
    pub fn of(n: u32) -> Size {
        match n % 2 {
            1 => Size::Simple,
            _ => Size::Off,
        }
    }
}

/// Presses of F9 so far (`Size::of(TOGGLES)` switches between the two);
/// [`UNREAD`] until the environment was read.
static TOGGLES: AtomicU32 = AtomicU32::new(UNREAD);
const UNREAD: u32 = u32::MAX;

/// [`TOGGLES`], read from the environment the first time.
fn toggles() -> u32 {
    let t = TOGGLES.load(Ordering::Acquire);
    if t != UNREAD {
        return t;
    }
    let start = if shown_at_start() { Size::Simple } else { Size::Off };
    let _ = TOGGLES.compare_exchange(UNREAD, start as u32, Ordering::AcqRel, Ordering::Acquire);
    TOGGLES.load(Ordering::Acquire)
}

/// What `LARP_PERF_OVERLAY` says of a start for which nothing is chosen.
pub fn shown_at_start() -> bool {
    let says = std::env::var("LARP_PERF_OVERLAY").unwrap_or_default();
    !matches!(says.trim().to_ascii_lowercase().as_str(), "" | "0" | "off")
}

pub fn shown() -> bool {
    panel_open()
}

/// Shows or hides the counter, whichever it is not yet.
pub fn show(on: bool) {
    if on != panel_open() {
        toggle();
    }
}

/// Whether the panel shows .
pub(super) fn panel_open() -> bool {
    Size::of(toggles()) != Size::Off
}

/// Shows or hides the counter.
pub fn toggle() {
    toggles();
    // Under the sampler's lock, so that a panel being made as it is hidden
    // is not shown after.
    let mut held = sampler::lock();
    let next = TOGGLES.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    match Size::of(next) {
        Size::Off => {
            *held = None;
            sampler::clear();
            super::hide_corner();
        }
        // The next frame starts it anew.
        Size::Simple => {}
    }
}

/// Swap chain presents so far, on either path (the title's frames, and
/// frame generation's own with them).
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// A swap chain present was made.
pub(crate) fn presented() {
    PRESENTS.fetch_add(1, Ordering::Relaxed);
}

/// Frames shown by a present beyond the one it was given: those Streamline's
/// frame generation adds to it.
pub(crate) fn presented_more(n: u64) {
    PRESENTS.fetch_add(n, Ordering::Relaxed);
}

/// The card's busy share of the frame line's last second in percent, as f32
/// bits (NaN before the first).
static BUSY: AtomicU32 = AtomicU32::new(u32::MAX);

/// The frame line's figures of the second just counted (`host`'s meter).
/// Starts the advisor's worker the first time.
pub(crate) fn second(busy_percent: f64) {
    BUSY.store((busy_percent as f32).to_bits(), Ordering::Relaxed);
    super::advisor::start();
}

/// The card's busy share of the last second, percent; `None` before the
/// first.
pub(super) fn gpu_busy() -> Option<f32> {
    Some(f32::from_bits(BUSY.load(Ordering::Relaxed))).filter(|b| !b.is_nan())
}

/// F10 samples on demand, even with F9 off. Count the game's frame starts,
/// so frames added by the swap chain never inflate this rate.
pub fn settings_stats() -> (Option<f32>, Option<larp_overlay::Vram>) {
    use std::sync::Mutex;

    static LAST: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let fps = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        settings_fps(&mut last, Instant::now(), crate::frame::current())
    };
    let groups = crate::host::host().and_then(|h| h.video_memory_groups());
    (fps, groups.map(|[local, _]| vram(local)))
}

fn settings_fps(last: &mut Option<(Instant, u64)>, now: Instant, frames: u64) -> Option<f32> {
    let (at, count) = last.replace((now, frames))?;
    let seconds = now.duration_since(at).as_secs_f32();
    // Discard a stale sample after the menu was closed.
    (seconds > 0.0 && seconds <= 2.0).then(|| frames.saturating_sub(count) as f32 / seconds)
}

#[test]
fn settings_samples_only_the_intervals_while_open() {
    let mut last = None;
    let start = Instant::now();
    let mut sample = |ms, count| settings_fps(&mut last, start + std::time::Duration::from_millis(ms), count);
    assert_eq!(sample(0, 200), None);
    assert_eq!(sample(500, 230), Some(60.0));
    assert_eq!(sample(8000, 560), None);
    assert_eq!(sample(8500, 580), Some(40.0));
}

fn vram([budget, used, ..]: [u64; 4]) -> larp_overlay::Vram {
    larp_overlay::Vram {
        used,
        target: crate::cardmem::figures().map(|f| f.target()),
        budget,
        pools: pools(&crate::hostmem::now(), used),
    }
}

/// Keep up to six entries, including all omitted bytes in one share.
/// DXGI and the allocator are sampled separately, so either total can lead.
fn pools(account: &crate::hostmem::Account, used: u64) -> Vec<larp_overlay::Pool> {
    use crate::hostmem::{Place, Pool};

    const LIMIT: usize = 6;
    const MIN_BYTES: u64 = (1u64 << 30).div_ceil(10);
    let mut other = used.max(account.total(Place::Card));
    let mut entries = Vec::with_capacity(LIMIT);
    for (pool, bytes) in account.largest(Place::Card) {
        if bytes < MIN_BYTES || entries.len() == LIMIT {
            break;
        }
        let name = match pool {
            Pool::Streamed => "Streamed",
            Pool::Textures => "Textures",
            Pool::Geometry => "Geometry",
            Pool::RayTracing => "Ray tracing",
            Pool::Copies => "Copies",
            Pool::Bind => "Bindings",
            Pool::FrameGen => "Frame generation",
            Pool::Sharpen => "Sharpening",
            Pool::RayReconstruction => "Ray Reconstruction",
            Pool::Upload => "Upload",
            Pool::ReadBack => "Readback",
            Pool::FedHeap | Pool::Diagnostics | Pool::AliasPool => continue,
        };
        entries.push(larp_overlay::Pool { name: name.into(), bytes });
        other -= bytes;
    }
    if other > 0 {
        if entries.len() == LIMIT {
            other += entries.pop().unwrap().bytes;
        }
        let at = entries.partition_point(|p| p.bytes >= other);
        entries.insert(at, larp_overlay::Pool { name: "Other".into(), bytes: other });
    }
    entries
}

pub(crate) use sampler::{frame, landed};

/// The mean frame time (ms) of the slowest hundredth.
fn frame_low(times: impl ExactSizeIterator<Item = f32>) -> Option<f32> {
    let count = times.len();
    if count < 100 {
        return None;
    }
    let mut samples: Vec<_> = times.collect();
    let one = count.div_ceil(100);
    samples.select_nth_unstable_by(one - 1, |a, b| b.total_cmp(a));
    Some(samples[..one].iter().sum::<f32>() / one as f32)
}

#[cfg(test)]
#[test]
fn frame_low_matches_the_sorted_tail() {
    for n in [0usize, 99, 100, 101, 1000, 3600] {
        let mut times: Vec<_> = (0..n).map(|i| (i * 37 % 53 + 5) as f32).collect();
        let got = frame_low(times.iter().copied());
        times.sort_by(|a, b| b.total_cmp(a));
        let k = n.div_ceil(100);
        assert_eq!(got.is_some(), n >= 100);
        assert!(got.is_none_or(|ms| (ms - times[..k].iter().sum::<f32>() / k as f32).abs() < 1e-3));
    }
}

mod sampler {
    use std::collections::VecDeque;
    use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
    use std::time::{Duration, Instant};

    use larp_overlay::PerfView;

    use crate::overlay::{self, advisor};
    use super::{Ordering, PRESENTS, Size, TOGGLES, toggles};

    /// How often the panel is made anew.
    const REFRESH: Duration = Duration::from_millis(250);
    /// The frames the rate and the time are of: the last second's.
    const RATE_OVER_MS: f32 = 1000.0;
    /// The frames the lows and the longest frame are of: the last minute's.
    const LOWS_OVER_MS: f64 = 60_000.0;
    /// A frame this long is a world's first (1.6 s, then one of 0.3 s, in
    /// two runs): with it the 1% low read 3 fps for the minute after. The
    /// log's hitch lines keep it.
    /// (Moonshine: half a second and five after it. Six loads had a frame of 0.66 to 2.6 s, not always over one, and
    /// some twenty late ones in the five seconds behind it.)
    const LOADING_MS: f32 = 500.0;
    const SETTLING_MS: f32 = 5000.0;
    /// The samples of the presents' count the presented rate is over (the
    /// last second's, at [`REFRESH`]).
    const PRESENT_SAMPLES: usize = 5;

    /// What the panel is made from, kept while it shows.
    pub(super) struct Sampler {
        /// The [`TOGGLES`] it was started at: shown again, it starts anew.
        toggles: u32,
        last: Instant,
        /// The times of the last [`LOWS_OVER_MS`] of frames, oldest first,
        /// and their sum.
        minute: VecDeque<f32>,
        minute_ms: f64,
        /// How many of its oldest frames are a loading screen's end, which
        /// the lows leave out, and for how long frames still count as that.
        loading: usize,
        settling_ms: f32,
        /// Frames since the card last told of one ([`counted`]).
        silent: u32,
        refreshed: Option<Instant>,
        /// The presents' count at the last refreshes, oldest first.
        presents: VecDeque<(Instant, u64)>,
    }

    impl Sampler {
        fn new(toggles: u32, now: Instant) -> Self {
            Self {
                toggles,
                last: now,
                minute: VecDeque::new(),
                minute_ms: 0.0,
                loading: 0,
                settling_ms: 0.0,
                silent: 0,
                refreshed: None,
                presents: VecDeque::with_capacity(PRESENT_SAMPLES + 1),
            }
        }

        fn record(&mut self, ms: f32) {
            // Keep the frame straddling the start of the window.
            self.minute.push_back(ms);
            self.minute_ms += f64::from(ms);
            if ms >= LOADING_MS {
                self.settling_ms = SETTLING_MS;
                self.loading = self.minute.len();
            } else if self.settling_ms > 0.0 {
                self.settling_ms -= ms;
                self.loading = self.minute.len();
            }
            while self.minute.len() > 1 && self.minute_ms - f64::from(self.minute[0]) >= LOWS_OVER_MS {
                self.minute_ms -= f64::from(self.minute.pop_front().unwrap_or(0.0));
                self.loading = self.loading.saturating_sub(1);
            }
        }

        /// Copies into previously used buffers when the worker has returned them.
        fn copy_from(&mut self, from: &Self) {
            self.toggles = from.toggles;
            self.last = from.last;
            self.minute_ms = from.minute_ms;
            self.loading = from.loading;
            self.settling_ms = from.settling_ms;
            self.silent = from.silent;
            self.refreshed = from.refreshed;
            self.minute.clone_from(&from.minute);
            self.presents.clone_from(&from.presents);
        }
    }

    static SAMPLER: Mutex<Option<Sampler>> = Mutex::new(None);

    pub(super) fn lock() -> MutexGuard<'static, Option<Sampler>> {
        SAMPLER.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Coalesce pending snapshots and reuse the previous one's buffers.
    #[derive(Default)]
    struct Work {
        pending: Option<Sampler>,
        spare: Option<Sampler>,
    }

    static WORK: Mutex<Work> = Mutex::new(Work { pending: None, spare: None });
    static WAKE: Condvar = Condvar::new();

    fn start_worker() -> bool {
        static WORKER: OnceLock<bool> = OnceLock::new();
        *WORKER.get_or_init(|| {
            match std::thread::Builder::new().name("larp-perf-overlay".into()).spawn(sample_panels) {
                Ok(_) => true,
                Err(error) => {
                    tracing::warn!(%error, "performance overlay: falling back to sampling on present");
                    false
                }
            }
        })
    }

    pub(super) fn clear() {
        *WORK.lock().unwrap_or_else(|e| e.into_inner()) = Work::default();
    }

    fn stage(sampler: &Sampler) {
        let mut work = WORK.lock().unwrap_or_else(|e| e.into_inner());
        let mut figures = work.pending.take().or_else(|| work.spare.take())
            .unwrap_or_else(|| Sampler::new(sampler.toggles, sampler.last));
        figures.copy_from(sampler);
        work.pending = Some(figures);
        WAKE.notify_one();
    }

    fn sample_panels() {
        loop {
            let figures = {
                let work = WORK.lock().unwrap_or_else(|e| e.into_inner());
                let mut work = WAKE.wait_while(work, |w| w.pending.is_none()).unwrap_or_else(|e| e.into_inner());
                work.pending.take().expect("waited for a snapshot")
            };
            let result = std::panic::catch_unwind(|| figures.view());
            // Serialize publication with clear() so a slow query cannot
            // reopen the panel after F9 hid it or switched sessions.
            let mut work = WORK.lock().unwrap_or_else(|e| e.into_inner());
            if figures.toggles == TOGGLES.load(Ordering::Acquire) {
                match result {
                    Ok(view) => overlay::show_perf(view),
                    Err(_) => tracing::warn!("performance overlay: sampling panicked"),
                }
                work.spare = Some(figures);
            }
        }
    }

    /// One of the title's frames reached the host's present (on either
    /// path). Hidden, this is a counter add and one atomic read.
    /// Times between frames as the card finished them, not yet counted.
    static LANDED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    const LANDED_MOST: usize = 256;

    /// Moonshine: the card finished a frame `us` after the one before. The counter and its lows are of these: when a
    /// frame is handed over says little about when it is there (a late one is followed by an early one, and neither
    /// is seen).
    pub(crate) fn landed(us: u32) {
        let mut landed = LANDED.lock().unwrap_or_else(|e| e.into_inner());
        if landed.len() == LANDED_MOST {
            landed.clear();
        }
        landed.push(us);
    }

    /// What to count at a frame handed over `ms` after the last: what the card finished since, or, where it has told
    /// of nothing for a while (`silent` frames: a path that does not say), that time itself.
    fn counted(landed: Vec<u32>, silent: &mut u32, ms: f32) -> Vec<f32> {
        if !landed.is_empty() {
            *silent = 0;
            return landed.into_iter().map(|us| us as f32 / 1000.0).collect();
        }
        *silent = silent.saturating_add(1);
        if *silent > 30 { vec![ms] } else { Vec::new() }
    }

    #[test]
    fn the_cards_own_times_are_counted_and_the_handing_over_only_without_them() {
        let mut silent = 0;
        assert_eq!(counted(vec![20_000, 25_000], &mut silent, 40.0), [20.0, 25.0]);
        assert!((0..30).all(|_| counted(Vec::new(), &mut silent, 40.0).is_empty()));
        assert_eq!(counted(Vec::new(), &mut silent, 40.0), [40.0]);
        assert_eq!(counted(vec![20_000], &mut silent, 40.0), [20.0]);
        assert_eq!(silent, 0);
    }

    pub(crate) fn frame() {
        advisor::frame();
        if Size::of(toggles()) == Size::Off {
            return;
        }
        let mut held = lock();
        let t = TOGGLES.load(Ordering::Acquire);
        if Size::of(t) == Size::Off {
            return;
        }
        let now = Instant::now();
        if held.as_ref().is_none_or(|s| s.toggles != t) {
            *held = Some(Sampler::new(t, now));
        }
        let s = held.as_mut().expect("made above");
        if s.refreshed.is_some() {
            let ms = now.duration_since(s.last).as_secs_f32() * 1000.0;
            let landed = std::mem::take(&mut *LANDED.lock().unwrap_or_else(|e| e.into_inner()));
            for ms in counted(landed, &mut s.silent, ms) {
                s.record(ms);
            }
        } else {
            LANDED.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
        s.last = now;
        if s.refreshed.is_some_and(|at| now.duration_since(at) < REFRESH) {
            return;
        }
        s.refreshed = Some(now);
        s.presents.push_back((now, PRESENTS.load(Ordering::Relaxed)));
        if s.presents.len() > PRESENT_SAMPLES {
            s.presents.pop_front();
        }
        if start_worker() {
            stage(s);
        } else {
            overlay::show_perf(s.view());
        }
    }

    /// Frame generation as the panel sees it, from the counters the layer
    /// already keeps (no SDK call): DLSS or FSR's frames generated to each
    /// of the title's, and XeSS's pictures shown for each.
    #[derive(Clone, Copy, Default)]
    struct FrameGen {
        each: u32,
        xess: Option<u32>,
    }

    impl FrameGen {
        fn now() -> Self {
            Self {
                each: crate::dlssfg::generated_each(),
                xess: crate::xefg::status().map(|(_, shown_each)| shown_each),
            }
        }

        fn on(self) -> bool {
            self.each > 0 || self.xess.is_some()
        }
    }

    /// The estimated ratio under which frame generation counts as paused:
    /// DLSS-G can stand aside frame by frame (no inputs, no camera, a plain
    /// frame, no Reflex frame) while its count and generator stay set, and
    /// then the swap chain shows only the title's own frames. Real ratios
    /// are 2 or more; a window paused for part of the time still shows its
    /// share.
    const FG_PAUSED_BELOW: f64 = 1.1;

    /// Adapted from recompdev/tequila v0.3.0 (49973e7, GPL-3.0).
    fn shown_rate(presented: f64, title: f64) -> Option<f64> {
        (title > 0.0 && presented.is_finite() && presented / title >= FG_PAUSED_BELOW).then(|| presented.min(9999.0))
    }

    impl Sampler {
        /// The headline's one-second rate is independent of the graph cap.
        fn rate(&self) -> Option<f64> {
            let (mut n, mut sum) = (0u32, 0.0f32);
            for &ms in self.minute.iter().rev() {
                if sum >= RATE_OVER_MS {
                    break;
                }
                (n, sum) = (n + 1, sum + ms);
            }
            (sum > 0.0).then(|| f64::from(n) * 1000.0 / f64::from(sum))
        }

        fn generated(&self, fg: FrameGen, title: f64) -> Option<f64> {
            let &(t0, c0) = self.presents.front()?;
            let &(t1, c1) = self.presents.back()?;
            if !fg.on() || t1 <= t0 {
                return None;
            }
            // XeSS's proxy presents once per game frame and reports how
            // many pictures it shows. Other backends already count them.
            let rate = (c1 - c0) as f64 / t1.duration_since(t0).as_secs_f64();
            shown_rate(rate * f64::from(fg.xess.unwrap_or(1)), title)
        }

        fn view(&self) -> PerfView {
            self.view_with(FrameGen::now())
        }

        fn view_with(&self, fg: FrameGen) -> PerfView {
            let rate = self.rate();
            PerfView {
                fps: rate.map(|fps| self.generated(fg, fps).unwrap_or(fps) as f32),
                low_ms: super::frame_low(self.minute.iter().skip(self.loading).copied()),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::hostmem::{Account, POOLS, Pool};

        #[test]
        fn the_counter_follows_the_last_second_and_the_minutes_lows() {
            let mut s = Sampler::new(Size::Simple as u32, Instant::now());
            assert_eq!(s.view_with(FrameGen::default()), PerfView::default());
            // A loading screen's end stays out of the lows.
            s.record(1600.0);
            for _ in 0..200 {
                s.record(20.0);
            }
            for i in 0..3000 {
                s.record(if i % 100 == 0 { 40.0 } else { 20.0 });
            }
            let view = s.view_with(FrameGen::default());
            assert!((view.fps.unwrap() - 50.0).abs() < 1.5);
            assert!((view.low_ms.unwrap() - 40.0).abs() < 2.0);
            // Generated frames are on the screen, so they count.
            let now = Instant::now();
            s.presents = [(now, 0), (now + Duration::from_secs(1), 98)].into();
            assert_eq!(s.view_with(FrameGen { each: 1, xess: None }).fps, Some(98.0));
            // Paused, it is the game's own rate again.
            s.presents = [(now, 0), (now + Duration::from_secs(1), 50)].into();
            assert!(s.view_with(FrameGen { each: 1, xess: None }).fps.unwrap() < 52.0);
        }

        #[test]
        fn pools_include_heap_slack_unnamed_and_small_allocations_once() {
            let mb = 1 << 20;
            let mut account = Account { pools: [[0; 2]; POOLS.len()], free: [50 * mb, 0], streamed_free: 20 * mb };
            account.pools[Pool::Textures as usize] = [103 * mb, 0];
            account.pools[Pool::Geometry as usize] = [102 * mb, 0];
            account.pools[Pool::Streamed as usize] = [300 * mb, 0];
            account.pools[Pool::Upload as usize] = [0, 900 * mb];
            let parts = |used| super::super::pools(&account, used).into_iter()
                .map(|p| (p.name, p.bytes / mb)).collect::<Vec<_>>();
            assert_eq!(parts(600 * mb), [("Streamed".into(), 300), ("Other".into(), 197), ("Textures".into(), 103)]);
            // DXGI can lag the live accounts.
            assert_eq!(parts(0), [("Streamed".into(), 300), ("Other".into(), 152), ("Textures".into(), 103)]);
        }

        #[test]
        fn overflow_goes_to_other_and_the_combined_share_is_sorted() {
            let mut account = Account { pools: [[0; 2]; POOLS.len()], free: [0; 2], streamed_free: 0 };
            for pool in [Pool::Streamed, Pool::Textures, Pool::Geometry, Pool::RayTracing, Pool::Copies, Pool::Bind] {
                account.pools[pool as usize][0] = 1 << 30;
            }
            let six = super::super::pools(&account, 6 << 30);
            assert_eq!(six.len(), 6);
            assert!(six.iter().any(|p| p.name == "Bindings"));
            account.pools[Pool::FedHeap as usize][0] = 1 << 30;
            let grouped = super::super::pools(&account, 8 << 30);
            assert_eq!(grouped.len(), 6);
            assert_eq!(grouped[0], larp_overlay::Pool { name: "Other".into(), bytes: 3 << 30 });
            assert_eq!(grouped.iter().map(|p| p.bytes).sum::<u64>(), 8 << 30);
        }
    }
}
