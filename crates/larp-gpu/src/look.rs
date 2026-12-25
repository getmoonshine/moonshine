//! Moonshine: `LARP_LOOK=1` (off by default) only looks and changes nothing: what sharing, shrinking and joining could
//! save. `look:` lines, twice a minute.
//!
//! - **Pictures** (the title's texture objects with memory of their own): those nothing has used for ten seconds, and of
//!   these the ones nothing holds either, which could leave the card for certain (a shader can read what a descriptor
//!   shows without the layer hearing of it, so one still shown is no candidate). And for one frame at a time, those the
//!   title starts anew each frame: what they take, and what they would if two that are never needed at once shared
//!   memory. The last use of one is the last a list named, so that is the most it could save, not a promise.
//! - **Pipelines** bound so far, and how many differ from another only in their fixed state.
//! - **Geometry**: bytes that more than one buffer holds (in [`crate::shelf::report`]'s line).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use crate::resource::HostTexture;

const MB: u64 = 1 << 20;
const EVERY_MS: u64 = 30_000;
/// Smaller pictures are left out of the sharing.
const LEAST: u64 = 1 << 20;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_LOOK").is_ok_and(|v| v.trim() == "1"))
}

/// A picture in the frame looked at: the first and last list that named it, whether it began anew, its bytes.
#[derive(Clone, Copy, Debug)]
struct Seen {
    first: u32,
    last: u32,
    anew: bool,
    bytes: u64,
}

/// Lists sent in the frame looked at; 0: none is.
static AT: AtomicU32 = AtomicU32::new(0);
static FRAME: Mutex<Option<HashMap<usize, Seen>>> = Mutex::new(None);
/// Pictures the title discarded at a barrier in the frames just before the one looked at (lists are recorded ahead) and in
/// it, by address; noted while [`NEAR`].
static ANEW: Mutex<Option<HashSet<usize>>> = Mutex::new(None);
static NEAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NAMES: Mutex<Option<HashMap<usize, String>>> = Mutex::new(None);

/// The title names an object.
pub(crate) fn named(object: usize, name: &str) {
    if on() && !name.is_empty() {
        let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        names.get_or_insert_with(HashMap::new).insert(object, name.chars().take(48).collect());
    }
}

/// A barrier of the title's drops what `copy` held.
pub(crate) fn anew(copy: &Arc<HostTexture>) {
    if NEAR.load(Relaxed) && copy.own_bytes() >= LEAST {
        ANEW.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(Arc::as_ptr(copy) as usize);
    }
}

/// A list is sent, in the title's order, with the pictures it names.
pub(crate) fn sent<'a>(copies: impl Iterator<Item = &'a Arc<HostTexture>>) {
    if AT.load(Relaxed) == 0 {
        return;
    }
    let at = AT.fetch_add(1, Relaxed);
    let mut frame = FRAME.lock().unwrap_or_else(|e| e.into_inner());
    let Some(frame) = frame.as_mut() else { return };
    for copy in copies.filter(|c| c.own_bytes() >= LEAST) {
        frame
            .entry(Arc::as_ptr(copy) as usize)
            .and_modify(|s| s.last = at)
            .or_insert(Seen { first: at, last: at, anew: false, bytes: copy.own_bytes() });
    }
}

/// What `seen` take, and the most of it needed at once.
fn together(seen: &[Seen]) -> (u64, u64) {
    let mut ends: Vec<(u32, bool, u64)> =
        seen.iter().flat_map(|s| [(s.first, true, s.bytes), (s.last + 1, false, s.bytes)]).collect();
    // (One that ends before the list another begins at makes room for it.)
    ends.sort_unstable();
    let (mut now, mut most) = (0, 0);
    for (_, begins, bytes) in ends {
        if begins { now += bytes } else { now -= bytes }
        most = most.max(now);
    }
    (seen.iter().map(|s| s.bytes).sum(), most)
}

/// The pipelines bound for the first time, by their programs.
static BOUND: Mutex<Option<HashMap<u64, u32>>> = Mutex::new(None);

pub(crate) fn bound(programs: &str) {
    use std::hash::{Hash, Hasher};
    if !on() {
        return;
    }
    let mut h = std::hash::DefaultHasher::new();
    programs.hash(&mut h);
    *BOUND.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).entry(h.finish()).or_default() += 1;
}

/// A picture nothing has used for a while ([`crate::resource::look_idle`]).
pub(crate) struct Idle {
    pub(crate) object: usize,
    pub(crate) copy: usize,
    pub(crate) what: String,
    pub(crate) bytes: u64,
    pub(crate) idle: bool,
    pub(crate) held: bool,
    pub(crate) drawn_to: bool,
}

/// Whether a frame has the draws a place in the world has (not a menu's).
fn in_the_world() -> bool {
    static THEN: AtomicU64 = AtomicU64::new(0);
    let draws = crate::draws_so_far();
    draws.saturating_sub(THEN.swap(draws, Relaxed)) > 2000
}

/// At each presented frame, on the frame's thread.
pub(crate) fn tick() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if !on() {
        return;
    }
    if AT.load(Relaxed) != 0 {
        AT.store(0, Relaxed);
        NEAR.store(false, Relaxed);
        let seen = FRAME.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
        // (Not on the thread that presents.)
        let _ = std::thread::Builder::new().name("moonshine-look".into()).spawn(move || say(seen));
        return;
    }
    let world = in_the_world();
    let now = crate::host::now_ms();
    NEAR.store(world && now + 250 >= NEXT.load(Relaxed), Relaxed);
    if now < NEXT.load(Relaxed) + 250 || !world {
        return;
    }
    NEXT.store(now + EVERY_MS, Relaxed);
    *FRAME.lock().unwrap_or_else(|e| e.into_inner()) = Some(HashMap::new());
    AT.store(1, Relaxed);
}

fn say(mut seen: HashMap<usize, Seen>) {
    let started = std::time::Instant::now();
    let anew = ANEW.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    for (copy, s) in &mut seen {
        s.anew = anew.contains(copy);
    }
    let all = crate::resource::look_idle();
    let names = NAMES.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    let called = |p: &Idle| format!("{} {} {} MB", names.get(&p.object).map_or("?", String::as_str), p.what, p.bytes / MB);
    let sum = |keep: &dyn Fn(&Idle) -> bool| all.iter().filter(|p| keep(p)).map(|p| p.bytes).sum::<u64>() / MB;
    let list = |keep: &dyn Fn(&Idle) -> bool| {
        let mut some: Vec<&Idle> = all.iter().filter(|p| keep(p)).collect();
        some.sort_unstable_by_key(|p| std::cmp::Reverse(p.bytes));
        some.iter().take(14).map(|p| called(p)).collect::<Vec<_>>().join("; ")
    };
    tracing::info!(
        pictures = all.len(),
        all_mb = sum(&|_| true),
        idle_mb = sum(&|p| p.idle),
        idle_free_mb = sum(&|p| p.idle && !p.held),
        idle_free_drawn_to_mb = sum(&|p| p.idle && !p.held && p.drawn_to),
        idle_shown_mb = sum(&|p| p.idle && p.held),
        "look: pictures with memory of their own; unused for 10 s; of those held by nothing, and still shown by a descriptor"
    );
    tracing::info!(free = list(&|p| p.idle && !p.held), shown = list(&|p| p.idle && p.held), "look: the largest unused pictures");
    let new: Vec<Seen> = seen.values().filter(|s| s.anew).copied().collect();
    let (takes, needs) = together(&new);
    let kept: u64 = seen.values().filter(|s| !s.anew).map(|s| s.bytes).sum();
    let mut large: Vec<(&usize, &Seen)> = seen.iter().filter(|(_, s)| s.anew).collect();
    large.sort_unstable_by_key(|(_, s)| std::cmp::Reverse(s.bytes));
    let by_copy: HashMap<usize, &Idle> = all.iter().map(|p| (p.copy, p)).collect();
    let large: Vec<String> = large
        .iter()
        .take(24)
        .map(|(copy, s)| format!("{}-{} {}", s.first, s.last, by_copy.get(copy).map_or_else(|| "gone".into(), |p| called(p))))
        .collect();
    tracing::info!(
        pictures = new.len(),
        takes_mb = takes / MB,
        needed_at_once_mb = needs / MB,
        most_saved_mb = (takes - needs) / MB,
        kept_between_frames_mb = kept / MB,
        largest = large.join("; "),
        "look: pictures begun anew each frame, by the lists from first to last use"
    );
    let bound = BOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(bound) = bound.as_ref() {
        let all: u32 = bound.values().sum();
        tracing::info!(
            pipelines = all,
            sets_of_programs = bound.len(),
            twins = all as usize - bound.len(),
            most_of_one_set = bound.values().max(),
            took_ms = started.elapsed().as_millis() as u64,
            "look: pipelines bound so far, and how many differ from another in fixed state only"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_that_never_meet_need_the_room_of_the_larger() {
        let s = |first, last, bytes| Seen { first, last, anew: true, bytes };
        assert_eq!(together(&[]), (0, 0));
        assert_eq!(together(&[s(1, 3, 10), s(4, 9, 30)]), (40, 30));
        // Both are named by list 3.
        assert_eq!(together(&[s(1, 3, 10), s(3, 9, 30)]), (40, 40));
        assert_eq!(together(&[s(1, 2, 10), s(2, 5, 20), s(3, 3, 5), s(6, 7, 25)]), (60, 30));
    }
}
