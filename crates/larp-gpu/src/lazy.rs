//! Moonshine: a buffer wait of the title's stops the card only once something
//! needs it (`LARP_LAZY_WAITS=1`).
//!
//! The title waits for one buffer at a time, some 460 waits a frame between
//! compute jobs. On the card such a wait drains everything, whatever buffer it
//! names, and the layer records it so. Here a wait is looked at first:
//!
//! - it is dropped if nothing in the list touched the buffer since the last
//!   recorded wait in a way that must be ordered: a write before a read, any use
//!   before a write;
//! - else it is owed. It is recorded before the first job that touches the
//!   buffer, or anything but a tracked dispatch runs, or the list ends. One
//!   recorded wait ([`crate::barriers::WIDE`]) pays all that is owed, as it
//!   covers every buffer.
//!
//! What a dispatch touches is read of its program and the title's own tables at
//! the call ([`Uses`]), not from the bind's caches. A program that names memory
//! or views in a way that cannot be read there has [`Uses`] unknown: all that is
//! owed is paid before it, and every wait after it counts as needed until the
//! next recorded one. So does whatever is not a dispatch (draws, copies,
//! clears, the layer's own passes), and all work of earlier lists.
//!
//! Not seen: a buffer a program picks from the whole view heap by a number it
//! computes. The title's jobs with such picks read textures and geometry there;
//! were one to read what a job just wrote, it might read it too early.
//!
//! With `LARP_WAVES=1` (or `LARP_WAVES_TURNS=1`, in turns with plain frames) a job
//! that must wait is held instead, with all it was given, and those behind it that
//! wait for nothing go first. The held run together behind one wait, as soon as
//! something needs what they touch, or anything but a tracked dispatch comes. The
//! title says the order of two jobs with a wait that names what both touch, and it
//! is kept: a wait seen behind a held job that names what it touches is owed to it.
//!
//! Only waits between shaders (and indirect arguments) are taken, on the
//! graphics queue. Texture barriers are recorded as ever, and pay what is owed,
//! as the card stops there anyway.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// More ranges than this between two waits: unknown.
const MOST: usize = 192;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked("LARP_LAZY_WAITS") || asked("LARP_WAVES") || waves_in_turns();
        if on {
            tracing::info!("lazy waits: the card stops for a buffer once something needs it (LARP_LAZY_WAITS=1)");
        }
        on
    })
}

fn asked(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.trim() == "1")
}

pub(crate) fn waves_in_turns() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked("LARP_WAVES_TURNS"))
}

/// Whether jobs that must wait are held for now.
pub(crate) fn waves() -> bool {
    static ALWAYS: OnceLock<bool> = OnceLock::new();
    if waves_in_turns() {
        return crate::lab::on(crate::lab::Idea::Waves);
    }
    *ALWAYS.get_or_init(|| {
        let on = asked("LARP_WAVES");
        if on {
            tracing::info!("waves: jobs that wait are held and run together (LARP_WAVES=1)");
        }
        on
    })
}

/// Jobs held at most.
pub(crate) const HELD_MOST: usize = 64;

/// Title memory `[from, to)`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Range(pub(crate) u64, pub(crate) u64);

impl Range {
    fn meets(self, other: Range) -> bool {
        self.0 < other.1 && other.0 < self.1
    }
}

/// What a job touches: ranges read and written. `None` where it is not known.
#[derive(Default, Debug)]
pub(crate) struct Uses {
    pub(crate) reads: Vec<Range>,
    pub(crate) writes: Vec<Range>,
}

/// A list's state: what ran since its last recorded wide wait.
pub(crate) struct Lazy {
    /// Everything that ran since is in `reads` and `writes`.
    known: bool,
    reads: Vec<Range>,
    writes: Vec<Range>,
    owed: Vec<Range>,
    /// What the held jobs touch, and the waits the title asked for behind them.
    held: Vec<Uses>,
    held_owed: Vec<Range>,
}

impl Uses {
    fn all(&self) -> impl Iterator<Item = &Range> {
        self.reads.iter().chain(&self.writes)
    }
}

impl Default for Lazy {
    fn default() -> Self {
        Lazy { known: false, reads: Vec::new(), writes: Vec::new(), owed: Vec::new(), held: Vec::new(), held_owed: Vec::new() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Wait {
    /// Orders nothing that is not ordered already.
    Needless,
    Owed,
}

impl Lazy {
    /// The title waits for `buffer`; `writes`: what follows may write it.
    pub(crate) fn wait(&mut self, buffer: Range, writes: bool) -> Wait {
        let met = |ranges: &[Range]| ranges.iter().any(|r| r.meets(buffer));
        let for_held = self.held.iter().any(|u| met(&u.writes) || (writes && met(&u.reads)));
        if for_held && !self.held_owed.contains(&buffer) {
            self.held_owed.push(buffer);
        }
        if self.known && !met(&self.writes) && !(writes && met(&self.reads)) {
            return if for_held { Wait::Owed } else { Wait::Needless };
        }
        if !self.owed.contains(&buffer) {
            self.owed.push(buffer);
        }
        Wait::Owed
    }

    pub(crate) fn owes(&self) -> bool {
        !self.owed.is_empty()
    }

    /// Whether a wait must be recorded before a job that touches `uses`.
    pub(crate) fn needs(&self, uses: Option<&Uses>) -> bool {
        match uses {
            None => self.owes(),
            Some(uses) => self.owed.iter().any(|o| uses.all().any(|r| r.meets(*o))),
        }
    }

    /// Whether the held jobs must run before one that touches `uses`.
    pub(crate) fn held_first(&self, uses: Option<&Uses>) -> bool {
        !self.held.is_empty()
            && (self.held.len() >= HELD_MOST
                || uses.is_none_or(|uses| self.held_owed.iter().any(|o| uses.all().any(|r| r.meets(*o)))))
    }

    pub(crate) fn hold(&mut self, uses: Uses) {
        self.held.push(uses);
    }

    /// A wide wait was recorded, and the held jobs behind it.
    pub(crate) fn released(&mut self) {
        self.paid();
        for uses in std::mem::take(&mut self.held) {
            self.ran(Some(&uses));
        }
        self.owed = std::mem::take(&mut self.held_owed);
    }

    /// Something ran since the last wide wait that is not in the books.
    pub(crate) fn lost_count(&mut self) {
        self.known = false;
        self.reads.clear();
        self.writes.clear();
    }

    /// A wide wait was recorded.
    pub(crate) fn paid(&mut self) {
        self.known = true;
        self.reads.clear();
        self.writes.clear();
        self.owed.clear();
    }

    /// The job runs.
    pub(crate) fn ran(&mut self, uses: Option<&Uses>) {
        match uses {
            Some(uses) if self.known && self.reads.len() + self.writes.len() + uses.reads.len() + uses.writes.len() <= MOST => {
                self.reads.extend_from_slice(&uses.reads);
                self.writes.extend_from_slice(&uses.writes);
            }
            Some(_) if !self.known => {}
            _ => {
                self.known = false;
                self.reads.clear();
                self.writes.clear();
            }
        }
    }
}

/// What the `lazy waits:` line counts.
#[derive(Clone, Copy)]
pub(crate) enum Count {
    Seen,
    Needless,
    Owed,
    /// Waits recorded: for a job that touches a buffer, one whose uses are not
    /// known, something that is no tracked job (or the list's end); those that
    /// went with a barrier call recorded anyway.
    ForJob,
    ForUnknown,
    ForOther,
    Along,
    /// Dispatches whose uses are known, and not.
    Known,
    Unknown,
    /// Jobs held, those of them that could not be after all, and the waits
    /// recorded for those held.
    Held,
    NotHeld,
    Waves,
}

static COUNTS: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];

pub(crate) fn count(what: Count) {
    COUNTS[what as usize].fetch_add(1, Relaxed);
}

/// With the frame-rate line, while any was seen.
pub(crate) fn line(frames: f64) {
    let counts = COUNTS.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames);
    if counts[0] == 0.0 || !crate::stages::said() {
        return;
    }
    let [seen, needless, owed, for_job, for_unknown, for_other, along, known, unknown, held, not_held, waves] = counts.map(|c| format!("{c:.0}"));
    tracing::info!(
        seen, needless, owed, for_job, for_unknown, for_other, along, jobs_known = known, jobs_unknown = unknown, held, not_held, waves,
        "lazy waits: the title's a frame, and the stops recorded for them"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Range = Range(0, 100);
    const B: Range = Range(100, 200);
    const C: Range = Range(200, 300);

    fn job(reads: &[Range], writes: &[Range]) -> Uses {
        Uses { reads: reads.to_vec(), writes: writes.to_vec() }
    }

    #[test]
    fn chains_that_do_not_touch_share_a_stop() {
        let mut l = Lazy::default();
        l.paid();
        let mut stops = 0;
        let mut run = |l: &mut Lazy, uses: Uses| {
            if l.needs(Some(&uses)) {
                stops += 1;
                l.paid();
            }
            l.ran(Some(&uses));
        };
        run(&mut l, job(&[], &[A]));
        assert_eq!(l.wait(A, false), Wait::Owed);
        run(&mut l, job(&[], &[B]));
        assert_eq!(l.wait(B, false), Wait::Owed);
        // The first reader pays for both.
        run(&mut l, job(&[A], &[C]));
        run(&mut l, job(&[B], &[]));
        assert_eq!(stops, 1);
        // A is only read since: no wait for a read, one for a write.
        assert_eq!(l.wait(A, false), Wait::Needless);
        assert_eq!(l.wait(A, true), Wait::Owed);
        assert_eq!(l.wait(C, false), Wait::Owed);
    }

    #[test]
    fn what_is_not_known_is_waited_for() {
        let mut l = Lazy::default();
        // Earlier lists' work.
        assert_eq!(l.wait(A, false), Wait::Owed);
        assert!(!l.needs(Some(&job(&[B], &[]))) && l.needs(Some(&job(&[A], &[]))) && l.needs(None));
        l.ran(Some(&job(&[B], &[])));
        // Known only from a recorded wait on.
        assert_eq!(l.wait(C, false), Wait::Owed);
        l.paid();
        assert!(!l.needs(None));
        assert_eq!(l.wait(C, true), Wait::Needless);
        l.ran(None);
        assert_eq!(l.wait(C, false), Wait::Owed);
    }

    /// Jobs and waits as the title gives them, run with waves: the order kept, and the stops.
    fn play(steps: &[Result<(u32, Uses), (Range, bool)>]) -> (Vec<u32>, usize) {
        let (mut l, mut order, mut held, mut stops) = (Lazy::default(), Vec::new(), Vec::new(), 0);
        l.paid();
        for step in steps {
            match step {
                Err((buffer, writes)) => {
                    l.wait(*buffer, *writes);
                }
                Ok((name, uses)) => {
                    if l.held_first(Some(uses)) {
                        stops += 1;
                        order.append(&mut held);
                        l.released();
                    }
                    let uses = job(&uses.reads, &uses.writes);
                    if l.needs(Some(&uses)) {
                        held.push(*name);
                        l.hold(uses);
                    } else {
                        order.push(*name);
                        l.ran(Some(&uses));
                    }
                }
            }
        }
        if !held.is_empty() {
            stops += 1;
            order.append(&mut held);
        }
        (order, stops)
    }

    #[test]
    fn two_chains_share_their_stops() {
        const D: Range = Range(300, 400);
        // A -> B and C -> D, each in three steps, one chain behind the other.
        let chain = |n: u32, x: Range, y: Range| {
            [Ok((n, job(&[], &[x]))), Err((x, false)), Ok((n + 1, job(&[x], &[y]))), Err((y, false)), Ok((n + 2, job(&[y], &[])))]
        };
        let steps: Vec<_> = chain(0, A, B).into_iter().chain(chain(10, C, D)).collect();
        let (order, stops) = play(&steps);
        let at = |n| order.iter().position(|&o| o == n).unwrap();
        assert!(at(0) < at(1) && at(1) < at(2) && at(10) < at(11) && at(11) < at(12), "{order:?}");
        assert!(stops <= 3, "{stops}");
    }

    #[test]
    fn whoever_waits_for_a_held_job_runs_behind_it() {
        // 1 waits for A and writes B; 2 reads B.
        let (order, stops) = play(&[
            Ok((0, job(&[], &[A]))), Err((A, false)), Ok((1, job(&[A], &[B]))), Err((B, false)),
            Ok((3, job(&[C], &[]))), Ok((2, job(&[B], &[]))),
        ]);
        assert_eq!((order, stops), (vec![0, 3, 1, 2], 2));
        // A write behind a held read.
        let (order, _) = play(&[
            Ok((0, job(&[], &[A]))), Err((A, false)), Ok((1, job(&[A, B], &[]))), Err((B, true)), Ok((2, job(&[], &[B]))),
        ]);
        assert_eq!(order, [0, 1, 2]);
    }

    #[test]
    fn random_work_keeps_the_titles_order() {
        let mut seed = 7u64;
        let mut roll = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..3000 {
            let mut steps = Vec::new();
            for n in 0..14u32 {
                let r = |i: u64| Range(i * 10, i * 10 + 10);
                steps.push(Ok((n, job(&[r(roll(6))], &[r(6 + roll(3)), r(roll(6))]))));
                for _ in 0..roll(3) {
                    steps.push(Err((r(roll(9)), roll(2) == 1)));
                }
            }
            let (order, _) = play(&steps);
            assert_eq!(order.len(), 14);
            let at = |n: u32| order.iter().position(|&o| o == n).unwrap();
            for (i, a) in steps.iter().enumerate() {
                let Ok((a_name, a)) = a else { continue };
                for (k, wait) in steps.iter().enumerate().skip(i) {
                    let Err((buffer, writes)) = wait else { continue };
                    let hit = a.writes.iter().any(|r| r.meets(*buffer)) || (*writes && a.reads.iter().any(|r| r.meets(*buffer)));
                    if !hit {
                        continue;
                    }
                    for b in steps.iter().skip(k) {
                        let Ok((b_name, b)) = b else { continue };
                        if b.all().any(|r| r.meets(*buffer)) {
                            assert!(at(*a_name) < at(*b_name), "{a_name} before {b_name}: {order:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn many_ranges_are_unknown() {
        let mut l = Lazy::default();
        l.paid();
        (0..=MOST).for_each(|_| l.ran(Some(&job(&[A], &[]))));
        assert_eq!(l.wait(B, false), Wait::Owed);
    }

    #[test]
    fn ranges_meet_on_a_byte() {
        assert!(!A.meets(B) && A.meets(Range(99, 100)) && Range(50, 60).meets(A));
        assert!(!Range(50, 50).meets(Range(50, 60)));
    }
}
