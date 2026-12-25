//! Dispatches beside the drawing, with more recording threads than the engine was built with. From Hustler's `engine/beside.rs` and `engine/order.rs`
//! (CoinTosser, GPL-3.0-or-later), fitted to this layer's own order of the jobs (`crate::subrender`).
//!
//! The engine can record some of a frame's dispatches into lists for queues of their own, and the card does them while it draws. Each of its recording
//! threads has a second context for such lists. It numbers its contexts by the bits of one word, twelve of them: with the render thread's and one for
//! each of eight threads three are left.
//!
//! So those are lent. A job that records such lists is only taken by a thread that gets one with it ([`settle`]), and before the thread takes its
//! next job it gives that back ([`Beside::lend`], [`Beside::take_back`]). Which jobs need one goes by the function that records them and by the kinds of work
//! that may go there ([`Beside::needs`]): of most it is known what they use it for, and any other is taken for one that cannot do without. That matters: with
//! only such jobs left and all contexts lent a thread has nothing to do, and the lighting alone is a sixth of a frame's recording.
//!
//! **In whose turn the lists are sent.** The engine sends them in the order of the frame's jobs, whichever is recorded first. Its sender has a place for
//! each of 64 jobs, with what the job left there before its turn came, and whether it is done. A job has the place of the one 64 before it, and a thread
//! that needs it waits until that one is done. With the longest job first that would be the rule: it stands among the last of a frame, and a frame in the
//! city has 78. So the three functions that find a place by a job's number are replaced by the same over [`COUNT`] places of ours. What is in a place, what
//! the engine's other code does with it and the order of the lists are as they were.
//!
//! The turn waits for every job, also for those that record none of these lists: a thread says so for its second context when the job is done. Without
//! one nobody would, so the thread says it itself then ([`Beside::nothing`]). Not before: a job that only draws may leave a mark the dispatches wait for,
//! or be the last that waits for one of theirs, and either is kept in its place.
//!
//! **Which work.** The engine tells sixteen kinds apart, and asks wherever it has some of one whether that may go beside the drawing. All that ask about one
//! frame have to get the same answer, or somebody waits for a mark nobody leaves; so what may changes between two frames only, where the engine takes it over
//! itself ([`handed_over`]). Only those go that made frames shorter in Hustler's measurements, and none of a job the layer splits (the water's, phase 11).
//!
//! Work without a kind of its own is recorded by functions the engine has in tables, so that nobody can say which jobs come there. In a job without a second
//! context it stays with the drawing ([`general_beside`]).
use std::arch::x86_64::cmpxchg16b;
use std::cell::{Cell, UnsafeCell};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock, PoisonError};

use larp_game::mips::CallSite;
use larp_game::subrender::{self, Site};

/// How many places: more than a frame has jobs.
const COUNT: usize = 256;

/// No queue chosen, in a place or in a mark.
const NONE: u8 = 0xFF;

/// A place's state (the byte at bit 32): the job has the turn; it is done and its last lists are to be sent; it is done and there are none.
const TURN: u8 = 1;
const DONE: u8 = 2;
const DONE_EMPTY: u8 = DONE | TURN;

/// A job's place, as the engine lays it out.
#[repr(C, align(32))]
struct Place {
    /// From the lowest bit: the number of the job that has it (32 bits), its state (8), the queue its lists go to (8), and who waits for the place (8, nobody
    /// here). The upper half: what the job left to send, the last first.
    word: UnsafeCell<u128>,
    /// The marks (fences in memory) whose first work the job has, and those whose last it has: the works between them go to one queue.
    first: UnsafeCell<usize>,
    last: UnsafeCell<usize>,
}

// SAFETY: the words are only read and written whole, by one instruction; the marks only by the thread that records the job or passes the turn on.
unsafe impl Sync for Place {}

static PLACES: [Place; COUNT] = [const { Place { word: UnsafeCell::new(0), first: UnsafeCell::new(0), last: UnsafeCell::new(0) } }; COUNT];

/// The sender's functions that stay the engine's.
struct Sender {
    /// `(sender) -> queue`: the one used longest ago.
    pick: extern "system" fn(usize) -> u8,
    /// `(sender, queue, all, list, until)`: sends what was left, the oldest first, up to and without `until`; `all`: the last of them too.
    send: extern "system" fn(usize, u8, u8, usize, usize),
    /// `(sender, queue)`: no mark is on the queue any more.
    unused: extern "system" fn(usize, u8),
}

/// What the engine has for it, once it is set up.
pub(crate) struct Beside {
    table: &'static subrender::Beside,
    base: usize,
    /// Where its switch for all of it is, its two words of the kinds of work that may (for the frame that is prepared, then for the one that is recorded),
    /// and its pointer to the sender.
    switch: usize,
    kinds_at: usize,
    sender_at: usize,
    sender: Sender,
    places: &'static [Place],
    /// How many contexts there are to lend, how many the engine was asked for so far, and those nobody has.
    contexts: u32,
    asked: AtomicU32,
    free: Mutex<Vec<usize>>,
    /// The kinds of work that go while the lane is on (`larp_gpu::beside_now`).
    may: u32,
    /// How many threads are in a job that passed another that needs a context.
    passed: AtomicU32,
    /// And in one that is ahead of an earlier one of the frame.
    ahead: AtomicU32,
    threads: u32,
}

static BESIDE: OnceLock<Beside> = OnceLock::new();

/// How often general work would have gone beside the drawing in a job without a second context ([`general_beside`]).
static STAYED: AtomicU32 = AtomicU32::new(0);

/// `None`: every recording thread has a second context of its own, or none does.
pub(crate) fn get() -> Option<&'static Beside> {
    BESIDE.get()
}

/// How many second contexts there can be beside the render thread's and one for each of `threads` recording threads.
fn left(contexts: usize, threads: usize) -> u32 {
    contexts.saturating_sub(1 + threads).min(threads) as u32
}

/// The function a call of the engine's goes to.
fn goes_to(base: usize, call: &CallSite) -> usize {
    let to = i32::from_le_bytes(call.bytes[1..].try_into().expect("four bytes"));
    (base + call.rva + 5).wrapping_add_signed(to as isize)
}

unsafe fn get_at<T: Copy>(at: usize) -> T {
    // SAFETY: the caller's.
    unsafe { (at as *const T).read_volatile() }
}

unsafe fn put_at<T>(at: usize, value: T) {
    // SAFETY: the caller's.
    unsafe { (at as *mut T).write_volatile(value) }
}

impl Beside {
    pub(crate) fn free(&self) -> u32 {
        self.free.lock().unwrap_or_else(PoisonError::into_inner).len() as u32
    }

    /// The engine's own switch for all of it: off if a context could not be made ([`make`]). Then no job needs one.
    pub(crate) fn on(&self) -> bool {
        // SAFETY: the engine's byte.
        unsafe { get_at::<u8>(self.switch) & 1 != 0 }
    }

    /// The kinds of work that may go beside the drawing now.
    fn may(&self) -> u32 {
        if larp_gpu::beside_now() { self.may } else { 0 }
    }

    /// How often work stayed with the drawing that could have gone beside it, for want of a context, since somebody asked.
    pub(crate) fn stayed(&self) -> u32 {
        STAYED.swap(0, Relaxed)
    }

    /// The function that records a job, from the program's beginning. `record`: what the engine queues it with.
    ///
    /// # Safety
    /// A record of the engine's.
    pub(crate) unsafe fn function(&self, record: usize) -> usize {
        // SAFETY: the caller's.
        unsafe { get_at::<usize>(record + self.table.record) }.wrapping_sub(self.base)
    }

    /// The kinds of work that may go beside the drawing in the frame that is recorded or in the one that is prepared: what the engine asks once a frame, while it
    /// prepares it, it answered for one of these.
    fn in_use(&self) -> u32 {
        // SAFETY: the engine's words, which are written where a frame is handed over only.
        unsafe { get_at::<u32>(self.kinds_at) | get_at::<u32>(self.kinds_at + 4) }
    }

    /// Whether a job needs a second context. `record`: what the engine queues it with.
    ///
    /// # Safety
    /// A record of the engine's.
    pub(crate) unsafe fn needs(&self, record: usize) -> bool {
        // SAFETY: the caller's.
        let job = unsafe { self.function(record) };
        let in_use = self.in_use();
        // (The parts the layer splits jobs into, `crate::subrender`: nothing of theirs is among the kinds.)
        if in_use == 0 || crate::subrender::is_part(record) {
            return false;
        }
        let uses = self.table.uses;
        match uses.binary_search_by_key(&job, |u| u.0) {
            Ok(k) => uses[k].1 & in_use != 0,
            Err(_) => self.table.drawing.binary_search(&job).is_err(),
        }
    }

    /// Lends the thread at `seat` a second context for the job it is about to take. `false`: there is none.
    ///
    /// # Safety
    /// `seat` is the calling thread's element of the engine's table of recording threads, which has none now.
    pub(crate) unsafe fn lend(&self, seat: usize) -> bool {
        let Some(second) = self.free.lock().unwrap_or_else(PoisonError::into_inner).pop() else { return false };
        let t = self.table;
        // SAFETY: the caller's, and contexts of the engine's: nobody else has the second one now, and the thread is in no job.
        unsafe {
            let first = get_at::<usize>(seat + t.drawn_with);
            put_at(first + t.pair, second);
            put_at(second + t.pair, first);
            put_at(second + t.mark, get_at::<u32>(first + t.mark));
            put_at(seat + t.at, second);
        }
        true
    }

    /// Takes back what the thread at `seat` was lent, if it was.
    ///
    /// # Safety
    /// See [`Self::lend`]; its job is done.
    pub(crate) unsafe fn take_back(&self, seat: usize) {
        let t = self.table;
        // SAFETY: as there.
        unsafe {
            let second = get_at::<usize>(seat + t.at);
            if second == 0 {
                return;
            }
            put_at(seat + t.at, 0usize);
            put_at(get_at::<usize>(seat + t.drawn_with) + t.pair, 0usize);
            put_at(second + t.pair, 0usize);
            self.free.lock().unwrap_or_else(PoisonError::into_inner).push(second);
        }
    }

    /// Job `number` of the frame was recorded without a second context: there are no lists of it.
    ///
    /// # Safety
    /// The calling thread recorded it just now, and nobody else speaks for it.
    pub(crate) unsafe fn nothing(&self, number: u32) {
        // SAFETY: the engine's switch and its pointer to the sender; its own functions use the instruction.
        unsafe {
            let sender = get_at::<usize>(self.sender_at);
            if self.on() && sender != 0 && has_turn(find(self.places, number)) {
                pass_on(&self.sender, self.places, sender, number, NONE);
            }
        }
    }
}

/// A place's word, read whole (the instruction writes back what it found).
#[target_feature(enable = "cmpxchg16b")]
unsafe fn load(word: *mut u128) -> u128 {
    // SAFETY: a place's word, by the caller's word.
    unsafe { cmpxchg16b(word, 0, 0, SeqCst, SeqCst) }
}

fn free_word(number: u32, state: u8) -> u128 {
    u128::from(number) | u128::from(state) << 32 | u128::from(NONE) << 40
}

/// All places free for the next frame, the first with the turn.
fn free_all(places: &[Place]) {
    for (number, place) in (0u32..).zip(places) {
        // SAFETY: no job of the frame is there yet.
        unsafe {
            place.word.get().write(free_word(number, if number == 0 { TURN } else { 0 }));
            place.first.get().write(0);
            place.last.get().write(0);
        }
    }
}

/// The place of job `number`, once it is free for it.
///
/// # Safety
/// The processor has `cmpxchg16b`.
#[target_feature(enable = "cmpxchg16b")]
unsafe fn find(places: &[Place], number: u32) -> &Place {
    let place = &places[number as usize % places.len()];
    // SAFETY: a place's word.
    while unsafe { load(place.word.get()) } as u32 != number {
        // (A frame of more jobs than places: until the one that has it is done. The engine's event for this is not used.)
        std::thread::yield_now();
    }
    place
}

/// Job `number` has the turn and is done; `queue` is the one its lists went to ([`NONE`]: as its place says). Its place becomes free, and so do those of
/// the jobs behind it that are done, once what they left is sent. The first that is not done gets the turn.
///
/// # Safety
/// The calling thread speaks for job `number`, which has the turn, `sender` is the engine's object, and the processor has `cmpxchg16b`.
#[target_feature(enable = "cmpxchg16b")]
unsafe fn pass_on(engine: &Sender, places: &[Place], sender: usize, mut number: u32, mut queue: u8) {
    // SAFETY (the whole body): the sender's fields and the marks' as the engine's function reads and writes them, on the thread it would; a place's word is
    // changed whole.
    unsafe {
        let first_queue = ((sender + 0x8) as *const u8).read();
        let queues = ((sender + 0xC) as *const u32).read();
        // How many marks are on each queue.
        let marks = ((sender + 0x10) as *const *mut u32).read();
        loop {
            let place = &places[number as usize % places.len()];
            let word = place.word.get();
            let mut seen = load(word);
            // What of the job's list was sent.
            let mut sent = 0usize;
            loop {
                let state = (seen >> 32) as u8;
                let list = (seen >> 64) as usize;
                if state != 0 {
                    break;
                }
                if list != sent {
                    if queue == NONE {
                        queue = (engine.pick)(sender);
                    }
                    (engine.send)(sender, queue, 1, list, sent);
                    sent = list;
                }
                // The turn, with the queue; the list is taken.
                let turn = (seen & 0x00FF_0000_FFFF_FFFF) | u128::from(queue) << 40 | u128::from(TURN) << 32;
                let found = cmpxchg16b(word, seen, turn, SeqCst, SeqCst);
                if found == seen {
                    return;
                }
                seen = found;
            }
            let (state, list) = ((seen >> 32) as u8, (seen >> 64) as usize);
            let mut to = if queue == NONE { (seen >> 40) as u8 } else { queue };
            if list != sent {
                if to == NONE {
                    to = (engine.pick)(sender);
                }
                (engine.send)(sender, to, u8::from(state == DONE), list, sent);
            }
            if to != NONE {
                let on_it = marks.add(usize::from(to.wrapping_sub(first_queue)));
                let mut mark = place.first.get().read();
                while mark != 0 {
                    let queue_of = (mark + 0x30) as *mut u8;
                    if queue_of.read() == NONE {
                        queue_of.write(to);
                        on_it.write(on_it.read().wrapping_add(1));
                    }
                    mark = ((mark + 0x38) as *const usize).read();
                }
                if on_it.read() == 0 {
                    (engine.unused)(sender, to);
                }
            }
            place.first.get().write(0);
            let mut mark = place.last.get().read();
            while mark != 0 {
                let queue_of = (mark + 0x30) as *mut u8;
                let was = queue_of.read();
                let k = u32::from(was).wrapping_sub(u32::from(first_queue));
                if k < queues {
                    let on_it = marks.add(k as usize);
                    on_it.write(on_it.read().wrapping_sub(1));
                    if on_it.read() == 0 {
                        (engine.unused)(sender, was);
                    }
                }
                let next = ((mark + 0x40) as *const usize).read();
                queue_of.write(NONE);
                ((mark + 0x38) as *mut [usize; 2]).write([0; 2]);
                mark = next;
            }
            place.last.get().write(0);
            let free = free_word(number.wrapping_add(places.len() as u32), 0);
            loop {
                let found = cmpxchg16b(word, seen, free, SeqCst, SeqCst);
                if found == seen {
                    break;
                }
                seen = found;
            }
            number = number.wrapping_add(1);
            queue = NONE;
        }
    }
}

/// Whether the job at `place`, which leaves nothing to send, has the turn; else its place says from now on that it is done, and the turn passes it.
///
/// # Safety
/// The processor has `cmpxchg16b`.
#[target_feature(enable = "cmpxchg16b")]
unsafe fn has_turn(place: &Place) -> bool {
    let word = place.word.get();
    // SAFETY (both): a place's word, changed whole.
    let mut seen = unsafe { load(word) };
    loop {
        if (seen >> 32) as u8 != 0 {
            return true;
        }
        let found = unsafe { cmpxchg16b(word, seen, seen | u128::from(DONE_EMPTY) << 32, SeqCst, SeqCst) };
        if found == seen {
            return false;
        }
        seen = found;
    }
}

/// In place of the engine's `(sender, number) -> place`.
extern "system" fn place_of(_sender: usize, number: u32) -> usize {
    // SAFETY: the engine's own function uses the instruction.
    unsafe { find(&PLACES, number) }.word.get() as usize
}

/// In place of the engine's `(sender, number, queue)`.
extern "system" fn turn_passed(sender: usize, number: u32, queue: u8) {
    let b = BESIDE.get().expect("set before the call comes here");
    // SAFETY: the engine calls it on the thread that has the turn.
    unsafe { pass_on(&b.sender, &PLACES, sender, number, queue) };
}

/// In place of the engine's `(sender)`.
extern "system" fn frame_begins(_sender: usize) {
    free_all(&PLACES);
}

/// Behind the engine's call that takes over for the threads that record a frame what those that prepared it were told: what the next one's are.
fn handed_over(_: usize, _: usize) {
    if let Some(b) = BESIDE.get() {
        // SAFETY: the engine's word, which others only read.
        unsafe { put_at(b.kinds_at, b.may()) };
        b.line();
    }
}

/// In place of the engine's question whether the ray structures are built beside the drawing, where the pass that shoots the lighting's rays asks it. With a yes
/// that has its second context wait for them, even if its rays go with the first: a wait for nothing, and the job may have no second one then.
extern "system" fn structures_beside() -> u8 {
    let b = BESIDE.get().expect("set before the call comes here");
    // SAFETY: two questions of the engine's, which take nothing: the one the call was to, and whether this pass's rays go there.
    let [structures, rays] =
        [goes_to(b.base, &b.table.structures), b.base + b.table.rays].map(|at| unsafe { std::mem::transmute::<usize, extern "system" fn() -> u8>(at) }());
    structures & rays
}

/// Whether the thread with this static block records a job without a second context.
///
/// # Safety
/// A block of the engine's.
unsafe fn has_none(table: &subrender::Beside, block: usize) -> bool {
    // SAFETY: the caller's.
    unsafe { get_at::<u8>(block + table.thread_flags) & table.records != 0 && get_at::<usize>(block + table.second) == 0 }
}

/// In place of the engine's question whether work without a kind of its own goes beside the drawing, where whoever asks records it into the thread's second
/// context with a yes: a job that nobody knows to do so has none ([`Beside::needs`]). (Not where the same is asked for the marks between such work and the
/// drawing. Those who draw leave one for it, or wait for its, by the same answer, and need no second context for that.)
extern "system" fn general_beside() -> u8 {
    let b = BESIDE.get().expect("set before the call comes here");
    // SAFETY: the engine's function that the calls were to, which takes nothing.
    let goes = unsafe { std::mem::transmute::<usize, extern "system" fn() -> u8>(goes_to(b.base, &b.table.general[0])) }();
    let block = crate::subrender::title_block();
    // SAFETY: the calling thread's own.
    if goes != 0 && block != 0 && unsafe { has_none(b.table, block) } {
        STAYED.fetch_add(1, Relaxed);
        return 0;
    }
    goes
}

/// In place of the engine's call that makes a recording thread's second context, once for each before any of them runs. None gets one for good: as many as
/// there can be are made and kept to be lent.
extern "system" fn make(descriptor: usize) -> usize {
    let Some(b) = BESIDE.get() else { return 0 };
    if b.asked.fetch_add(1, Relaxed) >= b.contexts {
        return 0;
    }
    // SAFETY: the function the call was to, with its argument; then what it made, which nobody has yet.
    unsafe {
        let engines: extern "system" fn(usize) -> usize = std::mem::transmute(goes_to(b.base, &b.table.make));
        let second = engines(descriptor);
        if second == 0 {
            // (Then nothing is recorded into such lists; the threads do not run yet.)
            tracing::warn!("the engine: no context for dispatches beside the drawing: there are none");
            put_at(b.switch, 0u8);
            return 0;
        }
        let first = get_at::<usize>(second + b.table.pair);
        if first != 0 {
            put_at(first + b.table.pair, 0usize);
        }
        put_at(second + b.table.pair, 0usize);
        b.free.lock().unwrap_or_else(PoisonError::into_inner).push(second);
    }
    0
}

/// Sets it up for `threads` recording threads and the kinds of work that `may` go there: how many contexts there are to lend. An error may leave the engine's code for it half changed, and its switch
/// has to be turned off then, which is all there is to it.
///
/// # Safety
/// The engine's program is mapped at `base` and does not run yet.
pub(crate) unsafe fn install(table: &'static subrender::Beside, base: usize, threads: usize, may: u32) -> Result<u32, String> {
    let contexts = left(table.contexts, threads);
    if contexts == 0 {
        return Err("no contexts are left for it".into());
    }
    if !std::is_x86_feature_detected!("cmpxchg16b") {
        return Err("the processor cannot change sixteen bytes at once".into());
    }
    // SAFETY: the functions at these places of this program (the table's).
    let sender = unsafe {
        Sender {
            pick: std::mem::transmute::<usize, extern "system" fn(usize) -> u8>(base + table.pick),
            send: std::mem::transmute::<usize, extern "system" fn(usize, u8, u8, usize, usize)>(base + table.send),
            unused: std::mem::transmute::<usize, extern "system" fn(usize, u8)>(base + table.unused),
        }
    };
    let patch = |site: &Site, new: &[u8]| {
        // SAFETY: the bytes are compared, and the program does not run yet.
        unsafe { larp_loader::patch(base + site.rva, site.old, new) }.map_err(|e| format!("at +{:#x}: {e}", site.rva))
    };
    let replace = |site: &Site, ours: usize| {
        // `jmp [rip]` and the address, over the function's first 14 bytes: nothing of it runs any more.
        let mut jump = vec![0xFF, 0x25, 0, 0, 0, 0];
        jump.extend((ours as u64).to_le_bytes());
        patch(site, &jump)
    };
    replace(&table.place, place_of as *const () as usize)?;
    replace(&table.pass_on, turn_passed as *const () as usize)?;
    replace(&table.frame_begins, frame_begins as *const () as usize)?;
    let general = table.general.iter().map(|site| (site, general_beside as *const () as usize));
    for (site, ours) in [(&table.make, make as *const () as usize), (&table.structures, structures_beside as *const () as usize)].into_iter().chain(general) {
        // SAFETY: as above.
        unsafe { larp_loader::call_site(base + site.rva, &site.bytes, ours) }.map_err(|e| format!("at +{:#x}: {e}", site.rva))?;
    }
    // SAFETY: as above.
    unsafe { larp_loader::call_after(base + table.handed.rva, &table.handed.bytes, handed_over, 0) }.map_err(|e| format!("at +{:#x}: {e}", table.handed.rva))?;
    // `nop word [rax + rax]`: a thread without one is as good as any.
    patch(&table.without, &[0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00])?;
    let _ = BESIDE.set(Beside {
        table,
        base,
        switch: base + table.switch,
        kinds_at: base + table.kinds,
        sender_at: base + table.sender,
        sender,
        places: &PLACES,
        contexts,
        asked: AtomicU32::new(0),
        free: Mutex::default(),
        may,
        passed: AtomicU32::new(0),
        ahead: AtomicU32::new(0),
        threads: threads as u32,
    });
    Ok(contexts)
}

thread_local! {
    /// The job this thread took: its number, if the thread has no second context that says the job left no lists for another queue; and whether it passes
    /// another that needs a context, or is ahead ([`Choice`]).
    static TOOK: Cell<(Option<u32>, bool, bool)> = const { Cell::new((None, false, false)) };
}

/// Since the last line: jobs that got a context, those put behind one that needs none, and how long threads waited for one (microseconds).
static LENT: AtomicU64 = AtomicU64::new(0);
static SWAPPED: AtomicU64 = AtomicU64::new(0);
static WAITED: AtomicU64 = AtomicU64::new(0);

/// The ring of jobs, as `crate::subrender` has it, and in a job its number in the frame.
#[derive(Clone, Copy)]
pub(crate) struct Ring {
    pub(crate) slots: usize,
    pub(crate) read: usize,
    pub(crate) count: usize,
}
const LEN: usize = 128;
const NUMBER: usize = 0x2C;

/// What a thread does with the jobs that wait.
#[derive(Debug, PartialEq)]
enum Choice {
    /// This one, which passes another that needs a context, or is ahead of an earlier job of the frame.
    Take { at: usize, passes: bool, ahead: bool },
    /// All need a context, and there is none for this thread.
    Wait,
}

/// The threads' contexts, and how many threads are in jobs of either kind of [`Choice::Take`].
#[derive(Clone, Copy)]
struct Room {
    /// Whether any work may go beside the drawing now.
    lane: bool,
    threads: u32,
    contexts: u32,
    free: u32,
    passed: u32,
    ahead: u32,
}

/// Of the jobs that wait (their numbers in the frame and whether each needs a context, as they stand in the ring): the front one, which the layer's order
/// put there, or else the first of the frame's that can go. The engine hands out the memory for commands in the frame's order, so whatever is first of
/// the frame must always get a thread, and a context if it needs one: all threads but two may be ahead of such a job, and all contexts but one.
fn choice(jobs: &[(u32, bool)], room: Room) -> Choice {
    if !room.lane {
        // (The layer's own order.)
        return Choice::Take { at: 0, passes: false, ahead: false };
    }
    let first = jobs.iter().filter(|j| j.1).map(|j| j.0).min();
    let passes = |j: &(u32, bool)| j.1 && first != Some(j.0);
    let can = |j: &(u32, bool)| !j.1 || room.free > 0 && (!passes(j) || room.passed + 1 < room.contexts);
    let Some((at, _)) = jobs.iter().enumerate().filter(|(_, j)| can(j)).min_by_key(|(_, j)| j.0) else { return Choice::Wait };
    // (One that passes a job that cannot go yet counts as ahead too: later that one can.)
    let at = if can(&jobs[0]) && room.ahead + 2 < room.threads { 0 } else { at };
    let ahead = jobs.iter().any(|j| j.0 < jobs[at].0);
    Choice::Take { at, passes: passes(&jobs[at]), ahead }
}

/// The thread at `seat` has the ring locked and its front job is the one the layer's order would have it take: gives back the context of its last job, then
/// lends it one if this job needs one, or puts another job in front. `lock` and `unlock`: the ring's, for a thread that has to wait.
///
/// # Safety
/// The engine's ring, locked by the calling thread, its jobs, and the thread's element of the engine's table of recording threads.
pub(crate) unsafe fn settle(ring: Ring, seat: usize, lock: impl Fn(), unlock: impl Fn()) {
    let Some(b) = get() else { return };
    TOOK.set((None, false, false));
    // SAFETY (all of it): the caller's.
    unsafe { b.take_back(seat) };
    if !b.on() {
        return;
    }
    let mut since = None;
    let mut looks = 0u32;
    loop {
        // SAFETY: as above.
        let (count, read) = unsafe { (get_at::<u32>(ring.count) as usize, get_at::<u32>(ring.read) as usize) };
        let slot = |k: usize| (ring.slots as *mut usize).wrapping_add((read + 1 + k) % LEN);
        let mut jobs = [(0u32, false); LEN];
        let mut n = 0;
        // Up to the first that is none: behind a frame's jobs there is one for each thread, which sends it to sleep.
        while n < count.min(LEN) {
            // SAFETY: as above: a job stays, with its record in front.
            let (job, seen) = unsafe {
                let job = slot(n).read();
                if job == 0 {
                    break;
                }
                let record = get_at::<usize>(job);
                (job, record != 0 && b.needs(record))
            };
            // SAFETY: as above.
            jobs[n] = (unsafe { get_at::<u32>(job + NUMBER) }, seen);
            n += 1;
        }
        if n == 0 {
            break;
        }
        let room = Room { lane: b.in_use() != 0, threads: b.threads, contexts: b.contexts, free: b.free(), passed: b.passed.load(Relaxed), ahead: b.ahead.load(Relaxed) };
        match choice(&jobs[..n], room) {
            Choice::Take { at, passes, ahead } => {
                b.ahead.fetch_add(ahead.into(), Relaxed);
                if at > 0 {
                    // SAFETY: as above; the others keep their order.
                    unsafe {
                        let job = slot(at).read();
                        for k in (0..at).rev() {
                            slot(k + 1).write(slot(k).read());
                        }
                        slot(0).write(job);
                    }
                    SWAPPED.fetch_add(1, Relaxed);
                }
                let (number, needs) = jobs[at];
                // SAFETY: as above. (One was free, and whoever has the ring's lock has them.)
                if needs && unsafe { b.lend(seat) } {
                    LENT.fetch_add(1, Relaxed);
                    b.passed.fetch_add(passes.into(), Relaxed);
                    TOOK.set((None, passes, ahead));
                } else {
                    TOOK.set((Some(number), false, ahead));
                }
                break;
            }
            Choice::Wait => {
                since.get_or_insert_with(std::time::Instant::now);
                unlock();
                looks += 1;
                if looks < 64 { (0..32).for_each(|_| std::hint::spin_loop()) } else { std::thread::yield_now() }
                lock();
            }
        }
    }
    if let Some(since) = since {
        WAITED.fetch_add(since.elapsed().as_micros() as u64, Relaxed);
    }
}

/// The job the calling thread took from the ring is recorded.
pub(crate) fn recorded() {
    let Some(b) = get() else { return };
    let (number, passed, ahead) = TOOK.replace((None, false, false));
    if ahead {
        b.ahead.fetch_sub(1, Relaxed);
    }
    if passed {
        b.passed.fetch_sub(1, Relaxed);
    }
    if let Some(number) = number {
        // SAFETY: recorded just now, by this thread and without a second context.
        unsafe { b.nothing(number) };
    }
}

impl Beside {
    /// Once a frame, for the log.
    fn line(&self) {
        static FRAMES: AtomicU64 = AtomicU64::new(0);
        const EVERY: u64 = 1500;
        if FRAMES.fetch_add(1, Relaxed) % EVERY != EVERY - 1 {
            return;
        }
        let a_frame = |c: &AtomicU64| c.swap(0, Relaxed) as f64 / EVERY as f64;
        tracing::info!(
            kinds = format_args!("{:#x}", self.may), contexts = self.contexts, switch = self.on(),
            lent = format_args!("{:.2}", a_frame(&LENT)), put_behind = format_args!("{:.2}", a_frame(&SWAPPED)),
            waited_ms = format_args!("{:.3}", a_frame(&WAITED) / 1000.0), stayed = self.stayed(),
            "beside the draws: jobs a frame that were lent a second context, those another went before, and what threads waited for one"
        );
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    thread_local! {
        static DID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    fn did(what: String) {
        DID.with_borrow_mut(|d| d.push(what));
    }

    extern "system" fn pick(_: usize) -> u8 {
        did("pick".into());
        7
    }

    extern "system" fn send(_: usize, queue: u8, all: u8, list: usize, until: usize) {
        did(format!("send {list:#x}..{until:#x} on {queue}, all {all}"));
    }

    extern "system" fn unused(_: usize, queue: u8) {
        did(format!("unused {queue}"));
    }

    const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    const FAKE: Sender = Sender { pick, send, unused };

    /// `contexts` to lend, for a program that is mapped at `base`.
    fn fake(base: usize, contexts: Vec<usize>) -> &'static Beside {
        let table = &larp_game::hooks::hooks(BUILD).unwrap().subrender.unwrap().beside;
        fn stays<T>(what: T) -> usize {
            std::ptr::from_ref(Box::leak(Box::new(what))) as usize
        }
        let sender = stays(Fields { used: 0, first: 6, queues: 4, marks: Box::leak(Box::new([0u32; 4])).as_mut_ptr() });
        Box::leak(Box::new(Beside {
            table,
            base,
            switch: stays(1u8),
            kinds_at: stays([table.all_kinds; 2]),
            sender_at: stays(sender),
            sender: FAKE,
            places: Box::leak(Box::new(places::<COUNT>())),
            contexts: contexts.len() as u32,
            asked: AtomicU32::new(0),
            free: Mutex::new(contexts),
            may: table.good_kinds,
            passed: AtomicU32::new(0),
            ahead: AtomicU32::new(0),
            threads: 8,
        }))
    }

    #[test]
    fn the_first_of_a_frame_always_gets_a_thread_and_a_context() {
        let room = |free, passed, ahead| Room { lane: true, threads: 8, contexts: 3, free, passed, ahead };
        let take = |at, passes, ahead| Choice::Take { at, passes, ahead };
        // Nothing goes there: the layer's own order, whatever it is.
        assert_eq!(choice(&[(9, false), (2, false)], Room { lane: false, ..room(0, 0, 8) }), take(0, false, false));
        // The front one goes; one that needs a context only with one.
        assert_eq!(choice(&[(2, true), (4, false)], room(1, 0, 0)), take(0, false, false));
        assert_eq!(choice(&[(2, true), (3, true), (4, false)], room(0, 0, 0)), take(2, false, true));
        // One ahead of its turn: two at most of three contexts, and six of eight threads.
        let ahead = [(9, true), (2, true), (4, false)];
        assert_eq!(choice(&ahead, room(2, 1, 5)), take(0, true, true));
        assert_eq!([choice(&ahead, room(1, 2, 0)), choice(&ahead, room(2, 0, 6))], [take(1, false, false), take(1, false, false)]);
        assert_eq!(choice(&[(9, true)], room(0, 2, 0)), Choice::Wait);
    }

    #[test]
    fn a_job_that_cannot_go_lets_the_next_one_in_front() {
        // SAFETY (the whole test): a ring, records and a seat of our own.
        unsafe {
            let base = 0x1_4000_0000usize;
            let b = BESIDE.get_or_init(|| copy_of(fake(base, vec![])));
            put_at(b.kinds_at, [0x40u32; 2]);
            let record = |rva: usize| Box::leak(Box::new([0usize, base + rva, 0, 0])).as_ptr() as usize;
            let job = |record: usize, number: u32| {
                let job = Box::leak(Box::new([0u64; 8])).as_mut_ptr() as usize;
                put_at(job, record);
                put_at(job + NUMBER, number);
                job
            };
            // The ray structures, which need a context, and the trees, which do not.
            let (rays, trees) = (job(record(0x93_CD10), 0), job(record(0x4A_DB60), 1));
            let slots = Box::leak(vec![0usize; LEN].into_boxed_slice()).as_mut_ptr();
            let at = |k: usize| slots.add(k);
            at(1).write(rays);
            at(2).write(trees);
            let words = [2u32, 0];
            let ring = Ring { slots: slots as usize, count: words.as_ptr() as usize, read: words.as_ptr() as usize + 4 };
            let seat = Box::leak(vec![0u64; 8].into_boxed_slice()).as_ptr() as usize;
            settle(ring, seat, || {}, || {});
            assert_eq!((at(1).read(), at(2).read()), (trees, rays));
            assert_eq!(TOOK.get(), (Some(1), false, true));
            recorded_ahead(b);
            // With nothing of the kinds on, the order stays.
            put_at(b.kinds_at, [0u32; 2]);
            settle(ring, seat, || {}, || {});
            assert_eq!((at(1).read(), TOOK.get()), (trees, (Some(1), false, false)));
            at(1).write(0);
            settle(ring, seat, || {}, || {});
            assert_eq!(TOOK.get(), (None, false, false));
        }
    }

    fn recorded_ahead(b: &Beside) {
        assert_eq!(b.ahead.swap(0, Relaxed), 1);
    }

    fn copy_of(b: &'static Beside) -> Beside {
        Beside {
            table: b.table, base: b.base, switch: b.switch, kinds_at: b.kinds_at, sender_at: b.sender_at, sender: FAKE, places: b.places,
            contexts: 3, asked: AtomicU32::new(0), free: Mutex::default(), may: b.may, passed: AtomicU32::new(0), ahead: AtomicU32::new(0), threads: 8,
        }
    }

    #[test]
    fn all_calls_about_general_work_are_to_one_function() {
        let b = fake(0x1000, vec![]);
        assert_eq!(b.table.general.iter().map(|site| goes_to(b.base, site)).collect::<std::collections::BTreeSet<_>>(), [0x1000 + 0x522_DD70].into());
    }

    #[test]
    fn a_thread_without_a_second_context_is_known() {
        let table = fake(0, vec![]).table;
        let mut block = vec![0u64; 0x260];
        let at = block.as_mut_ptr() as usize;
        // SAFETY: the test's own block.
        let with = |flags: u8, second: usize| unsafe {
            put_at(at + table.thread_flags, flags);
            put_at(at + table.second, second);
            has_none(table, at)
        };
        assert_eq!([with(0, 0), with(1, 0), with(4, 0x1000), with(4, 0), with(2, 0), with(7, 0)], [false, false, false, true, true, true]);
    }

    /// Whether job `number` still has its place, as whoever leaves a mark there needs it (and waits for it, in the game).
    fn has_its_place(b: &Beside, number: u32) -> bool {
        word(&b.places[number as usize % COUNT]) as u32 == number
    }

    /// The end of a frame of so many jobs: whether the turn went past all of them and no further. The next can begin.
    fn frame_ends(b: &Beside, jobs: u32) -> bool {
        let turn = |k: u32| (word(&b.places[k as usize]) >> 32) as u8 == TURN;
        let all = (0..jobs).all(|k| word(&b.places[k as usize]) == free_word(k + COUNT as u32, 0)) && has_its_place(b, jobs) && turn(jobs);
        free_all(b.places);
        all
    }

    /// The engine's sender, as far as it is read here: queues 6 to 9.
    #[repr(C)]
    struct Fields {
        used: usize,
        first: u8,
        queues: u32,
        marks: *mut u32,
    }

    #[repr(C, align(16))]
    struct Mark {
        pad: [u8; 0x30],
        queue: u8,
        next_first: usize,
        next_last: usize,
    }

    fn places<const N: usize>() -> [Place; N] {
        let places = [const { Place { word: UnsafeCell::new(0), first: UnsafeCell::new(0), last: UnsafeCell::new(0) } }; N];
        free_all(&places);
        places
    }

    fn word(place: &Place) -> u128 {
        // SAFETY: the test's own.
        unsafe { place.word.get().read() }
    }

    #[test]
    fn the_layout_is_the_engines() {
        assert_eq!(std::mem::size_of::<Place>(), 32);
        assert_eq!((std::mem::offset_of!(Place, first), std::mem::offset_of!(Place, last)), (0x10, 0x18));
        assert_eq!((std::mem::offset_of!(Fields, first), std::mem::offset_of!(Fields, queues), std::mem::offset_of!(Fields, marks)), (8, 12, 16));
        assert_eq!((std::mem::offset_of!(Mark, queue), std::mem::offset_of!(Mark, next_first), std::mem::offset_of!(Mark, next_last)), (0x30, 0x38, 0x40));
        // As the engine makes them free: the first has the turn.
        let p = places::<4>();
        assert_eq!((word(&p[0]), word(&p[3])), (0xFF01_0000_0000, 0xFF00_0000_0003));
    }

    #[test]
    fn jobs_done_in_any_order_are_sent_in_theirs() {
        DID.with_borrow_mut(Vec::clear);
        let p = places::<8>();
        let mut marks = [0u32; 4];
        let sender = Fields { used: 0, first: 6, queues: 4, marks: marks.as_mut_ptr() };
        let at = std::ptr::from_ref(&sender) as usize;
        // SAFETY (the whole test): places, a sender and a list of our own.
        unsafe {
            // Job 2 is done first and left a list; 1 has nothing; 3 is under way and left a list as well; 0 has the turn.
            p[2].word.get().write(word(&p[2]) | u128::from(DONE) << 32 | 0xAAA0 << 64);
            assert!(!has_turn(&p[1]));
            assert_eq!((word(&p[1]) >> 32) as u8, DONE_EMPTY);
            p[3].word.get().write(word(&p[3]) | 0xBBB0 << 64);
            assert!(has_turn(&p[0]) && DID.with_borrow(Vec::is_empty));
            pass_on(&FAKE, &p, at, 0, NONE);
        }
        assert_eq!(
            DID.take(),
            [
                // Nothing of 0 and 1; all of 2, on a queue picked for it, which no mark holds.
                "pick", "send 0xaaa0..0x0 on 7, all 1", "unused 7",
                // What 3 left so far, with the turn.
                "pick", "send 0xbbb0..0x0 on 7, all 1",
            ]
        );
        for (k, number) in [(0, 8), (1, 9), (2, 10)] {
            assert_eq!(word(&p[k]), free_word(number, 0), "free for job {number}");
        }
        assert_eq!(word(&p[3]), free_word(3, 0) & !(0xFF << 40) | 7 << 40 | u128::from(TURN) << 32, "job 3 has the turn and queue 7");
        assert_eq!(word(&p[4]), free_word(4, 0), "not its turn");
        // 3 is done: 4 has the turn, and the next round of numbers fits in.
        unsafe { pass_on(&FAKE, &p, at, 3, 7) };
        assert_eq!(DID.take(), ["unused 7"]);
        assert_eq!((word(&p[3]), (word(&p[4]) >> 32) as u8), (free_word(11, 0), TURN));
    }

    #[test]
    fn works_between_two_marks_stay_on_one_queue() {
        DID.with_borrow_mut(Vec::clear);
        let p = places::<8>();
        let mut marks = [0u32; 4];
        let sender = Fields { used: 0, first: 6, queues: 4, marks: marks.as_mut_ptr() };
        let at = std::ptr::from_ref(&sender) as usize;
        // SAFETY: the test's array.
        let on_queues = || unsafe { sender.marks.cast::<[u32; 4]>().read() };
        let mut second = Mark { pad: [0; 0x30], queue: NONE, next_first: 0, next_last: 0 };
        let mut first = Mark { pad: [0; 0x30], queue: NONE, next_first: std::ptr::from_mut(&mut second) as usize, next_last: 0 };
        let (a, b) = (std::ptr::from_mut(&mut first) as usize, std::ptr::from_mut(&mut second) as usize);
        // SAFETY: as above.
        unsafe {
            // Job 0 begins both on queue 8, job 1 ends them (b, then a).
            p[0].first.get().write(a);
            put_at(b + 0x40, a);
            pass_on(&FAKE, &p, at, 0, 8);
            assert_eq!(on_queues(), [0, 0, 2, 0]);
            assert_eq!([a, b].map(|m| get_at::<u8>(m + 0x30)), [8, 8]);
            assert!(DID.take().is_empty(), "held: not unused");
            p[1].last.get().write(b);
            pass_on(&FAKE, &p, at, 1, NONE);
            assert_eq!(on_queues(), [0; 4]);
            assert_eq!([a, b].map(|m| get_at::<u8>(m + 0x30)), [NONE; 2]);
            assert_eq!([a, b].map(|m| get_at::<[usize; 2]>(m + 0x38)), [[0; 2]; 2]);
            assert_eq!(DID.take(), ["unused 8"]);
            assert_eq!((p[0].first.get().read(), p[1].last.get().read()), (0, 0));
        }
    }

    #[test]
    fn a_job_that_only_draws_leaves_marks_too() {
        let b = fake(0, vec![]);
        let mut theirs = Mark { pad: [0; 0x30], queue: 7, next_first: 0, next_last: 0 };
        let theirs = std::ptr::from_mut(&mut theirs) as usize;
        // SAFETY (the whole test): places, a sender and marks of our own.
        unsafe {
            let sender = get_at::<usize>(b.sender_at) as *const Fields;
            let on_queues = || (*sender).marks.cast::<[u32; 4]>().read();
            (*sender).marks.add(1).write(1);
            // Job 1 is the last that waits for a mark queue 7 wrote; it is recorded before job 0.
            assert!(has_its_place(b, 1));
            b.places[1].last.get().write(theirs);
            b.nothing(1);
            assert_eq!((has_its_place(b, 1), on_queues()), (true, [0, 1, 0, 0]), "0 has the turn");
            b.nothing(0);
            // The turn went past both, and the mark is free for the next frame.
            assert_eq!((has_its_place(b, 0), has_its_place(b, 1), on_queues(), get_at::<u8>(theirs + 0x30)), (false, false, [0; 4], NONE));
        }
        assert!(frame_ends(b, 2));
        assert!(has_its_place(b, 0) && !frame_ends(b, 1));
    }

    #[test]
    fn a_context_is_lent_as_a_pair_and_comes_back() {
        let room = |words: usize| Box::leak(vec![0u64; words].into_boxed_slice()).as_ptr() as usize;
        let (first, second, seat) = (room(0x2500), room(0x2500), room(8));
        let b = fake(0, vec![second]);
        let t = b.table;
        // SAFETY (the whole test): memory of ours, as long as what is read and written there.
        unsafe {
            put_at(seat + t.drawn_with, first);
            put_at(first + t.mark, 0x3Eu32);
            let pair = || (get_at::<usize>(seat + t.at), get_at::<usize>(first + t.pair), get_at::<usize>(second + t.pair));
            b.take_back(seat);
            assert_eq!((b.free(), pair()), (1, (0, 0, 0)), "it had none");
            assert!(b.lend(seat));
            assert_eq!((b.free(), pair(), get_at::<u32>(second + t.mark)), (0, (second, second, first), 0x3E));
            assert!(!b.lend(room(8)), "there is no other");
            b.take_back(seat);
            assert_eq!((b.free(), pair()), (1, (0, 0, 0)));
        }
    }

    #[test]
    fn what_is_left_of_the_engines_contexts() {
        assert_eq!((5..=8).map(|threads| left(12, threads)).collect::<Vec<_>>(), [5, 5, 4, 3]);
        assert_eq!(left(5, 8), 0);
    }

    #[test]
    fn a_job_needs_one_for_what_it_uses_it_for() {
        let b = fake(0x1_4000_0000, vec![]);
        let t = b.table;
        assert!(t.drawing.is_sorted() && t.uses.is_sorted_by_key(|u| u.0));
        assert!(t.uses.iter().all(|u| u.1 != 0 && t.drawing.binary_search(&u.0).is_err()));
        let needs = |[prepared, recorded]: [u32; 2]| {
            // SAFETY: the test's own words, and records of ours.
            unsafe { put_at(b.kinds_at, [prepared, recorded]) };
            // The trees and the pre-pass, which draw; the lighting, the ray structures, the water; one that is not known.
            [0x4A_DB60, 0x135_3D40, 0x15B_4AA0, 0x93_CD10, 0x125_8AD0, 0x1234].map(|job| unsafe { b.needs([0usize, 0x1_4000_0000 + job].as_ptr() as usize) })
        };
        assert_eq!(needs([t.all_kinds; 2]), [false, false, true, true, true, true]);
        assert_eq!(needs([0x5C43; 2]), [false, false, false, true, true, true]);
        assert_eq!(needs([0; 2]), [false; 6]);
        // What may in one of two frames only.
        assert_eq!((needs([0x40, 0x8]), needs([0x8, 0x40])), ([false, false, true, true, false, true], [false, false, true, true, false, true]));
    }
}
