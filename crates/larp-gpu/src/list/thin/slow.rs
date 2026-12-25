//! Moonshine: what a recording that holds the frame up is made of (on with `LARP_STALLS`).
//!
//! In 4.27 most waits of 25 ms and more were for one recording: 6,000 to 6,900 words that took 25 to 40 ms with a
//! processor nearly all the time, where others put through three times the words in a third of it. Its sizes lie 44
//! words apart, so a loop of some 150 like steps. `stall:` lines cannot say what they are. Here a run that is
//! [`LATE_US`] old already has the rest of its calls timed, by kind and by the pipeline set, and is told of when it
//! took [`TOLD_US`]. A run that is over sooner pays one look at the clock a chunk.

use std::cell::RefCell;
use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use super::*;

const LATE_US: u128 = 5_000;
const TOLD_US: u128 = 15_000;
/// Between two lines at least, and as many a run at most.
const EVERY_MS: u64 = 400;
const MOST: u64 = 300;

#[derive(Default)]
struct Run {
    since: Option<Instant>,
    /// The call under way: its kind, and when it began.
    now: Option<(u64, Instant)>,
    pipeline: usize,
    /// By kind: how many, and nanoseconds.
    kinds: crate::host::FastMap<u64, (u32, u64)>,
    /// By pipeline: its programs, how many calls, nanoseconds.
    pipelines: crate::host::FastMap<usize, (String, u32, u64)>,
}

thread_local! {
    static RUN: RefCell<Run> = RefCell::new(Run::default());
    /// While an indirect draw of a slow recording is timed: when its last part ended.
    static PART: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    static PARTS: std::cell::Cell<[u64; 4]> = const { std::cell::Cell::new([0; 4]) };
}

/// The parts of an indirect draw, in the order they end.
#[derive(Clone, Copy)]
pub(crate) enum Part {
    /// Its record found and brought up to date.
    Arguments,
    /// Heaps, root signature and pipeline set.
    Pipeline,
    /// The tables and views of its stages, and its targets.
    Tables,
    /// `ExecuteIndirect` itself: the driver.
    Driver,
}

/// A part of the draw being timed ends here (nothing where none is).
#[inline]
pub(crate) fn part(part: Part) {
    if let Some(since) = PART.get() {
        let now = Instant::now();
        let mut parts = PARTS.get();
        parts[part as usize] += (now - since).as_nanos() as u64;
        PARTS.set(parts);
        PART.set(Some(now));
    }
}

fn name(op: u64) -> &'static str {
    match op {
        RESET => "reset", CLOSE => "close", UPLOAD => "upload", BARRIER | BARRIER_GROUPS => "barrier",
        HEAPS => "heaps", TARGETS => "targets", CLEAR_RTV | CLEAR_DSV => "clear", COPY_TEXTURE | COPY_TEXTURE_SNAPSHOT => "copy texture",
        TABLE => "table", ROOT_VIEW | plain_op::GRAPHICS_VIEW | plain_op::COMPUTE_VIEW => "root view",
        COMPUTE_CONSTANTS | GRAPHICS_CONSTANTS | plain_op::COMPUTE_CONSTANT | plain_op::GRAPHICS_CONSTANT => "constants",
        plain_op::SET_PIPELINE => "pipeline", plain_op::DRAW | plain_op::DRAW_INDEXED => "draw",
        plain_op::DISPATCH | plain_op::DISPATCH_X => "dispatch", plain_op::DISPATCH_MESH | plain_op::DISPATCH_MESH_X => "mesh",
        plain_op::EXECUTE_INDIRECT => "indirect", plain_op::COPY_BUFFER => "copy buffer",
        plain_op::COPY_RESOURCE | plain_op::COPY_RESOURCE_X => "copy resource", plain_op::COPY_MEMORY => "copy memory",
        plain_op::RESOLVE => "resolve", plain_op::BEGIN_QUERY | plain_op::END_QUERY | plain_op::RESOLVE_QUERIES => "query",
        plain_op::WRITE32 | plain_op::WRITE64 => "write value", plain_op::WAIT_VALUE | plain_op::WAIT_VALUE64 => "wait value",
        plain_op::SYNC_CACHE => "sync cache", plain_op::SYNC_WAIT => "sync wait",
        _ => "state",
    }
}

/// A recording's stay with this thread; what it was made of is told as it goes.
pub(super) struct Watch(());

pub(super) fn watch() -> Option<Watch> {
    super::stall::on().then(|| {
        RUN.with_borrow_mut(|r| *r = Run { since: Some(Instant::now()), ..Run::default() });
        PARTS.set([0; 4]);
        Watch(())
    })
}

/// Whether the calls of the chunk about to run are timed.
pub(super) fn late() -> bool {
    RUN.with_borrow(|r| r.since.is_some_and(|s| s.elapsed().as_micros() >= LATE_US))
}

impl Run {
    fn ended(&mut self, now: Instant) {
        let Some((op, since)) = self.now.take() else { return };
        let ns = (now - since).as_nanos() as u64;
        let kind = self.kinds.entry(op).or_default();
        *kind = (kind.0 + 1, kind.1 + ns);
        if let Some(p) = self.pipelines.get_mut(&self.pipeline) {
            (p.1, p.2) = (p.1 + 1, p.2 + ns);
        }
    }

    fn told(&self) -> (String, String) {
        let mut kinds: Vec<(&str, u32, u64)> = Vec::new();
        for (&op, &(n, ns)) in &self.kinds {
            match kinds.iter_mut().find(|k| k.0 == name(op)) {
                Some(k) => (k.1, k.2) = (k.1 + n, k.2 + ns),
                None => kinds.push((name(op), n, ns)),
            }
        }
        kinds.sort_by_key(|k| std::cmp::Reverse(k.2));
        let mut pipelines: Vec<_> = self.pipelines.values().collect();
        pipelines.sort_by_key(|p| std::cmp::Reverse(p.2));
        let ms = |ns: u64| ns as f64 / 1e6;
        let (mut a, mut b) = (String::new(), String::new());
        for (what, n, ns) in kinds.iter().take(8) {
            let _ = write!(a, "{}{what} {:.1} ms/{n}", if a.is_empty() { "" } else { ", " }, ms(*ns));
        }
        for (programs, n, ns) in pipelines.iter().take(5) {
            let _ = write!(b, "{}{programs} {:.1} ms/{n}", if b.is_empty() { "" } else { ", " }, ms(*ns));
        }
        (a, b)
    }
}

/// A call of `op` begins.
pub(super) fn begins(op: u64, w: &[u64]) {
    let now = Instant::now();
    RUN.with_borrow_mut(|r| {
        r.ended(now);
        if op == plain_op::SET_PIPELINE {
            r.pipeline = w.first().map_or(0, |&p| p as usize);
            if r.pipeline != 0 {
                let this = r.pipeline;
                // (The recording holds the pipelines it names until it is translated.)
                r.pipelines.entry(this).or_insert_with(|| (crate::pipeline::programs(this as This), 0, 0));
            }
        }
        let now = Instant::now();
        r.now = Some((op, now));
        PART.set((op == plain_op::EXECUTE_INDIRECT).then_some(now));
    });
}

/// The chunk is through.
pub(super) fn ends() {
    PART.set(None);
    RUN.with_borrow_mut(|r| r.ended(Instant::now()));
}

impl Drop for Watch {
    fn drop(&mut self) {
        static LAST: AtomicU64 = AtomicU64::new(0);
        static TOLD: AtomicU64 = AtomicU64::new(0);
        let run = RUN.with_borrow_mut(std::mem::take);
        let us = run.since.map_or(0, |s| s.elapsed().as_micros());
        let now = crate::host::now_ms();
        if us < TOLD_US || run.kinds.is_empty() || now < LAST.load(Relaxed) + EVERY_MS || TOLD.load(Relaxed) >= MOST {
            return;
        }
        LAST.store(now, Relaxed);
        TOLD.fetch_add(1, Relaxed);
        let timed: u64 = run.kinds.values().map(|k| k.1).sum();
        let (calls, pipelines) = run.told();
        let [arguments, pipeline, tables, driver] = PARTS.get().map(|ns| format!("{:.1}", ns as f64 / 1e6));
        tracing::info!(
            ms = format_args!("{:.1}", us as f64 / 1e3), timed_ms = format_args!("{:.1}", timed as f64 / 1e6), calls, pipelines,
            indirect = format_args!("arguments {arguments}, pipeline {pipeline}, tables {tables}, driver {driver}"),
            "slow recording: what it was made of once it was 5 ms old (LARP_STALLS)"
        );
    }
}

#[test]
fn the_dearest_kind_and_pipeline_come_first() {
    let mut run = Run::default();
    let t = Instant::now();
    let ms = std::time::Duration::from_millis;
    run.pipelines.insert(1, ("a".into(), 0, 0));
    run.pipelines.insert(2, ("b".into(), 0, 0));
    for (op, pipeline, from, to) in [(TABLE, 1, 0, 1), (plain_op::DRAW, 1, 1, 3), (plain_op::DRAW_INDEXED, 2, 3, 9)] {
        (run.pipeline, run.now) = (pipeline, Some((op, t + ms(from))));
        run.ended(t + ms(to));
    }
    assert_eq!(run.told(), ("draw 8.0 ms/2, table 1.0 ms/1".to_owned(), "b 6.0 ms/1, a 3.0 ms/2".to_owned()));
}
