//! Moonshine: where the translators' and the submitting thread's time goes (on unless `LARP_PROFILE=0`).
//!
//! The translators take over a hundred milliseconds of processor time a frame in a busy street, some 14 microseconds a
//! draw, and what a submission waits for them hangs on it. In frames of [`BUSY`] draws and more, a thread of its own
//! stops one of them at a time for the microseconds a copy of its stack takes, a millisecond apart, and counts the
//! function it is in, the functions it came through, and the place. After [`LOOKS`] of them it says what it found and
//! ends: a run pays for it once, for under a minute. Places are `core+rva` for `moonshine_core.pdb`.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use windows_sys::Win32::System::Diagnostics::Debug::RtlLookupFunctionEntry;
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};

use super::sight::{COPY_WORDS, Names, TRANSLATORS, stack_of};

const BUSY: u64 = 8_000;
const LOOKS: u32 = 18_000;
/// It also says so on the way, for a run that ends early.
const TOLD_EVERY: u32 = 6_000;
const DEEP: usize = 24;

static DRAWS: AtomicU64 = AtomicU64::new(0);
static SUBMITTER: AtomicU64 = AtomicU64::new(0);

/// Whether the card is timed now: this looks away meanwhile.
static CARD: AtomicBool = AtomicBool::new(false);

/// How long busy frames went on before the card is timed, and until when it is, in microseconds.
const CARD_FROM: u64 = 5_000_000;
const CARD_TO: u64 = 25_000_000;

/// A frame of `draws` was presented `us` after the last. In a busy street the card's steps are timed too, once and
/// for twenty seconds of it (`crate::cardzones`): which of them cost the same at any resolution is what holds it back.
pub(crate) fn frame(us: u32, draws: u64) {
    static BUSY_US: AtomicU64 = AtomicU64::new(0);
    DRAWS.store(draws, Relaxed);
    if draws < BUSY || us > 500_000 || !on() {
        return;
    }
    let before = BUSY_US.fetch_add(u64::from(us), Relaxed);
    let after = before + u64::from(us);
    for (at, turn) in [(CARD_FROM, true), (CARD_TO, false)] {
        if before < at && after >= at && crate::cardzones::turn(turn) {
            CARD.store(turn, Relaxed);
            tracing::info!(on = turn, "profile: the card's steps are timed, which costs some speed meanwhile");
        }
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::enabled_by_default("LARP_PROFILE"))
}

/// The calling thread hands the work to the card.
pub(crate) fn submitter() {
    // SAFETY: no arguments.
    SUBMITTER.store(u64::from(unsafe { GetCurrentThreadId() }), Relaxed);
}

pub(super) fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if on() {
            let _ = std::thread::Builder::new().name("moonshine-profile".into()).spawn(watch);
        }
    });
}

/// What was seen of one kind of thread.
#[derive(Default)]
struct Seen {
    looks: u32,
    /// By function: in it, and in it or below it.
    own: HashMap<usize, u32>,
    whole: HashMap<usize, u32>,
    /// By place, to 16 bytes, and the function that called.
    places: HashMap<(usize, usize), u32>,
}

impl Seen {
    fn add(&mut self, stack: &[usize], function: impl Fn(usize) -> usize) {
        let Some(&at) = stack.first() else { return };
        self.looks += 1;
        *self.own.entry(function(at)).or_default() += 1;
        let from = stack.get(1).map_or(0, |&a| function(a));
        *self.places.entry((at & !15, from)).or_default() += 1;
        let mut through: Vec<_> = stack.iter().take(DEEP).map(|&a| function(a)).collect();
        through.sort_unstable();
        through.dedup();
        for f in through {
            *self.whole.entry(f).or_default() += 1;
        }
    }
}

fn top<K: Copy + Ord>(counts: &HashMap<K, u32>, most: usize) -> Vec<(K, u32)> {
    let mut all: Vec<_> = counts.iter().map(|(&k, &n)| (k, n)).collect();
    all.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    all.truncate(most);
    all
}

/// Where the function `at` lies in begins; `at` where no table tells.
fn function(at: usize) -> usize {
    let mut base = 0u64;
    // SAFETY: a lookup by value; an entry's first word is where it begins.
    unsafe {
        let entry = RtlLookupFunctionEntry(at as u64, &mut base, std::ptr::null_mut());
        if entry.is_null() { at } else { base as usize + *entry.cast::<u32>() as usize }
    }
}

fn watch() {
    // SAFETY: this thread's own priority.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut stack = vec![0u128; COPY_WORDS].into_boxed_slice();
    let mut seen = [Seen::default(), Seen::default()];
    let (mut looks, mut slot) = (0u32, 0usize);
    while looks < LOOKS {
        if DRAWS.load(Relaxed) < BUSY || CARD.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        std::thread::sleep(Duration::from_millis(1));
        // The one that submits, then all the others, over and over.
        slot = (slot + 1) % (TRANSLATORS.len() + 1);
        let submits = slot == TRANSLATORS.len();
        let tid = if submits { SUBMITTER.load(Relaxed) } else { TRANSLATORS[slot].load(Relaxed) } as u32;
        if tid == 0 {
            continue;
        }
        if let Some(at) = stack_of(tid, &mut stack) {
            seen[usize::from(submits)].add(&at, function);
            looks += 1;
            if looks % TOLD_EVERY == 0 {
                tell(&seen);
            }
        }
    }
}

fn tell(seen: &[Seen; 2]) {
    let mut names = Names::new();
    for (who, seen) in ["translators", "submitter"].into_iter().zip(seen) {
        let say = |what: &str, all: Vec<(String, u32)>| {
            for part in all.chunks(12) {
                let mut line = String::new();
                for (name, n) in part {
                    let _ = write!(line, "{name}={n} ");
                }
                tracing::info!(who, looks = seen.looks, "profile: {what}: {line}");
            }
        };
        say("in", top(&seen.own, 60).into_iter().map(|(f, n)| (names.of(f), n)).collect());
        say("in or under", top(&seen.whole, 72).into_iter().map(|(f, n)| (names.of(f), n)).collect());
        say("places", top(&seen.places, 96).into_iter().map(|((at, from), n)| (format!("{}<{}", names.of(at), names.of(from)), n)).collect());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_function_counts_once_a_look_however_often_it_is_on_the_stack() {
        let mut seen = Seen::default();
        let function = |at: usize| at & !0xff;
        seen.add(&[0x105, 0x210, 0x220, 0x310], function);
        seen.add(&[0x10a, 0x310], function);
        seen.add(&[], function);
        assert_eq!(seen.looks, 2);
        assert_eq!(top(&seen.own, 9), [(0x100, 2)]);
        assert_eq!(top(&seen.whole, 9), [(0x100, 2), (0x300, 2), (0x200, 1)]);
        assert_eq!(top(&seen.places, 1), [((0x100, 0x200), 1)]);
    }
}
