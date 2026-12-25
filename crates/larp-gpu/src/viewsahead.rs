//! Moonshine: the heap buffer views pass, looked ahead of (`LARP_VIEWS_AHEAD`, on unless `0`).
//!
//! Once a frame, inside the first recording that draws with a shader picking buffers by index, a pass goes over every
//! buffer view something named since the last one (`crate::draw`, `run_heap_pass`). In the runs of 4.27 and 4.28 it took
//! 4 to 5 microseconds a slot, 2 to 5 ms where frames were long, and the other recordings wait for it.
//!
//! bandaid and DropItLikeItsHot (`LARP_VIEW_PASS_AHEAD`) make the whole pass ahead into a list of its own, which moves
//! what it asks of memory to another place in the frame. Here only its first half goes ahead: the look at the slots,
//! which touches no list. The pass stays where it was, looks at what came since, and asks for all of it as before.
//!
//! A pass that comes during a look has it stop within 32 slots and takes over the rest.
//!
//! The thread here is woken at the present, and looks a few times over the frame while enough slots wait.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::object::This;

/// Looks after one present at most, how far apart, and the slots that are worth one.
const ROUNDS: u32 = 6;
const APART: Duration = Duration::from_micros(1500);
const WORTH: u32 = 24;

/// The title's view heap the last pass was for, with a reference of ours (0: none).
static HEAP: Mutex<usize> = Mutex::new(0);
static SHOWN: AtomicUsize = AtomicUsize::new(0);
static WOKEN: Mutex<bool> = Mutex::new(false);
static WAKE: Condvar = Condvar::new();

/// Since the last line: looks ahead, their slots and microseconds; passes, the slots left for them, the microseconds
/// of their looks and in all, the longest.
static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::enabled_by_default("LARP_VIEWS_AHEAD") && start();
        tracing::info!(on, "views ahead: the frame's buffer views are looked at before its pass needs them (LARP_VIEWS_AHEAD)");
        on
    })
}

fn start() -> bool {
    std::thread::Builder::new()
        .name("moonshine-views".into())
        .spawn(|| {
            crate::host::frame_thread();
            // A pass that comes meanwhile waits for this look: it must not be put aside.
            // SAFETY: a plain call on our own thread.
            unsafe {
                use windows::Win32::System::Threading::*;
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
            }
            loop {
                {
                    let mut woken = WOKEN.lock().unwrap_or_else(|e| e.into_inner());
                    while !*woken {
                        woken = WAKE.wait(woken).unwrap_or_else(|e| e.into_inner());
                    }
                    *woken = false;
                }
                let heap = {
                    let heap = HEAP.lock().unwrap_or_else(|e| e.into_inner());
                    if *heap != 0 {
                        crate::object::add_ref(*heap as This);
                    }
                    *heap
                };
                if heap == 0 {
                    continue;
                }
                for round in 0..ROUNDS {
                    if round > 0 {
                        std::thread::sleep(APART);
                    }
                    look(heap);
                }
                let_go(heap);
            }
        })
        .is_ok()
}

fn look(heap: usize) {
    // (Alive: the caller holds a reference.)
    let heap = crate::descriptor::heap(heap as This);
    let Some(host) = heap.host() else { return };
    if host.buffer_changes_waiting() < WORTH {
        return;
    }
    let began = Instant::now();
    if let Some(slots) = crate::draw::State::look_ahead(heap, host) {
        COUNTS[0].fetch_add(1, Relaxed);
        COUNTS[1].fetch_add(slots as u64, Relaxed);
        COUNTS[2].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    }
}

/// Lets go of a reference to a title heap.
fn let_go(heap: usize) {
    if heap == 0 {
        return;
    }
    // SAFETY: an object of the layer's a reference was taken on: its function table begins as IUnknown's, Release
    // third (the heap's own, which frees it at the last reference).
    unsafe {
        let table = *(heap as *const *const [usize; 3]);
        let release: extern "system" fn(This) -> u32 = std::mem::transmute((*table)[2]);
        release(heap as This);
    }
}

/// The frame's pass for `heap` is done: `slots` were left for it, their look took `look_us` of its `all_us`.
pub(crate) fn passed(heap: &crate::descriptor::Heap, slots: usize, look_us: u64, all_us: u64) {
    COUNTS[3].fetch_add(1, Relaxed);
    COUNTS[4].fetch_add(slots as u64, Relaxed);
    COUNTS[5].fetch_add(look_us, Relaxed);
    COUNTS[6].fetch_add(all_us, Relaxed);
    COUNTS[7].fetch_max(all_us, Relaxed);
    let at = std::ptr::from_ref(heap) as usize;
    if SHOWN.load(Relaxed) != at && on() {
        // The recording that made the pass has it bound, so it is alive here.
        crate::object::add_ref(at as This);
        let before = std::mem::replace(&mut *HEAP.lock().unwrap_or_else(|e| e.into_inner()), at);
        SHOWN.store(at, Relaxed);
        let_go(before);
    }
}

/// The title presents: the looks for the frame that begins.
pub(crate) fn kick() {
    if SHOWN.load(Relaxed) == 0 || !on() {
        return;
    }
    *WOKEN.lock().unwrap_or_else(|e| e.into_inner()) = true;
    WAKE.notify_one();
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if said.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(10) {
        return;
    }
    *said = Some(Instant::now());
    let c = COUNTS.each_ref().map(|n| n.swap(0, Relaxed) as f64);
    let passes = c[3].max(1.0);
    tracing::info!(
        "views ahead: a pass had {:.0} slots left and took {:.2} ms ({:.2} looking), the longest {:.1}; ahead of it {:.0} slots in {:.1} looks, {:.2} ms",
        c[4] / passes, c[6] / passes / 1e3, c[5] / passes / 1e3, c[7] / 1e3, c[1] / passes, c[0] / passes, c[2] / passes / 1e3,
    );
}
