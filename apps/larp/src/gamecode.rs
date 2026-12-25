//! Moonshine: small fixes in the game's own code for retail 1.0.2.1, from PengVIn 0.3.1
//! (`crates/pengvin-game`, GPL-3.0-or-later; `spin_fixes`, `tupdate`, `cull_area`,
//! `job_workers`, `x3d_fixes`, `constant_heap`; the spin fixes are from larp-more-better,
//! the load guards from mythical-larp and VIne-xmem), written again for Windows.
//!
//! Every site's bytes are compared before anything is written: where they differ the game
//! keeps its own code and the log says so. Each group has a switch, on unless `0`:
//!
//! - `LARP_GAME_SPIN`: a waiting thread reads the game's lock before it tries to take it, and
//!   pauses; so does the job queue's pop; the frame heap's allocator works without divisions.
//! - `LARP_GAME_MARKS`: a texture's in-use mark is written only where it is not set yet, and
//!   the update loop fetches the next record ahead.
//! - `LARP_WORKER_ORDER`: a worker says it is idle before it looks at both job queues for the
//!   last time, not between them: a job put in the first one meanwhile woke nobody.
//! - `LARP_STEADY_CULL`: the far corners of the area drawn in full detail are worked out in
//!   double precision. In single they jump by some 200 units a frame with the camera still.
//! - `LARP_CAR_MODELS=1` (off unless asked for): cars take their simpler models sooner ([`cars`]).
//! - `LARP_CAR_PAINT=1` (off unless asked for): cars far off get the game's own light paint ([`paint`]).
//! - `LARP_LOAD_GUARDS`: three guards against crashes while the world loads.
//! - `LARP_GUARDS` (off): seven more against its crashes and hangs in play ([`crash`]), or one with `LARP_GUARD_*`.
//!
//! `constant heap:` lines say how near the game's heap for shader constants comes to its end
//! (PengVIn grows it; read only here).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock};

mod crash;

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

fn on(switch: &str) -> bool {
    std::env::var(switch).map_or(true, |v| v.trim() != "0")
}

/// # Safety
/// `at` has `expected.len()` mapped bytes.
unsafe fn holds(at: usize, expected: &[u8]) -> bool {
    // SAFETY: the caller's.
    (unsafe { std::slice::from_raw_parts(at as *const u8, expected.len()) }) == expected
}

type Placed = Result<(), String>;

fn differs(rva: usize) -> String {
    format!("other bytes at +{rva:#x}")
}

/// Puts the fixes into the image at `base`, if it is the build they are for.
///
/// # Safety
/// The image for `hash` is mapped at `base` for the process, and no thread runs its code yet.
pub unsafe fn install(hash: &str, base: usize) {
    if hash != BUILD {
        return;
    }
    type Fix = unsafe fn(usize) -> Placed;
    let fixes: [(&str, &str, Fix); 20] = [
        ("LARP_GAME_LANE_HOOK", "the jobs beside the draws", lane::install),
        ("LARP_CAR_PAINT_HOOK", "cars' paint by distance", paint::install),
        ("LARP_GAME_SPIN", "the lock's wait", lock_spin),
        ("LARP_GAME_SPIN", "the job queue's pop", job_pop),
        ("LARP_GAME_SPIN", "the frame heap's allocator", frame_heap::install),
        ("LARP_GAME_MARKS", "a texture's in-use mark", marks),
        ("LARP_GAME_MARKS", "the update loop's fetch", update_fetch),
        ("LARP_WORKER_ORDER", "the workers' way to sleep", worker_order),
        ("LARP_STEADY_CULL", "the full-detail area", cull::install),
        ("LARP_BIG_SHARP", "the detail of big things", big::install),
        ("LARP_LOAD_GUARDS", "one loader of object pools at a time", guards::pools),
        ("LARP_LOAD_GUARDS", "interiors without bounds", guards::interiors),
        ("LARP_LOAD_GUARDS", "shader constants before their ring", guards::constants),
        ("LARP_GUARD_HITS", "guard: fast collisions", |base| unsafe { crash::hits::install(base, crash::size(base)) }),
        ("LARP_GUARD_LOOKUP", "guard: the search for a thing to draw", |base| unsafe { crash::lookup::install(base, crash::size(base)) }),
        ("LARP_GUARD_LEGS", "guard: characters' legs", |base| unsafe { crash::legs::install(base, crash::size(base)) }),
        ("LARP_GUARD_CLOTH", "guard: hair and cloth", |base| unsafe { crash::cloth::install(base, crash::size(base)) }),
        ("LARP_GUARD_TASKS", "guard: the end of tasks", |base| unsafe { crash::tasks::install(base, crash::size(base)) }),
        ("LARP_GUARD_WORLD_CLEAR", "guard: the world cleared", |base| unsafe { crash::world_clear::install(base, crash::size(base)) }),
        ("LARP_GUARD_CAR_DETAIL", "guard: cars' detail distances", |base| unsafe { crash::car_detail::install(base, crash::size(base)) }),
    ];
    for (switch, what, fix) in fixes {
        // (4.65: with these the game froze more often on Series X, by a run or two each way: they wait to be asked for.)
        let one = |name: &str| std::env::var(name).is_ok_and(|v| v.trim() == "1");
        let asked = !switch.starts_with("LARP_GUARD_") || one("LARP_GUARDS") || one(switch);
        if !asked || !on(switch) {
            tracing::info!(what, switch, "game code: left as it is, switched off");
            continue;
        }
        // SAFETY: the caller's promise; every fix compares the bytes it is for.
        match unsafe { fix(base) } {
            Ok(()) => tracing::info!(what, "game code: fixed"),
            Err(why) => tracing::warn!(what, why, "game code: left as it is"),
        }
    }
    watch_constants(base);
}

/// Code of our own, for the process.
fn code_page(code: &[u8]) -> Option<usize> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualAlloc(at: *const u8, bytes: usize, how: u32, protect: u32) -> *mut u8;
        fn VirtualProtect(at: *mut u8, bytes: usize, protect: u32, was: *mut u32) -> i32;
    }
    // SAFETY: a page of ours: committed writable, filled, then made executable.
    unsafe {
        let page = VirtualAlloc(std::ptr::null(), code.len(), 0x3000, 0x04);
        if page.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len());
        let mut was = 0;
        (VirtualProtect(page, code.len(), 0x20, &mut was) != 0).then_some(page as usize)
    }
}

fn jump_to(to: usize) -> [u8; 14] {
    let mut code = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    code[6..].copy_from_slice(&(to as u64).to_le_bytes());
    code
}

// The lock. `sysCriticalSectionToken::Lock` (+0x4B40) tries a locked exchange each time round,
// which takes the line from the thread that holds it.

/// The most times round before the game's own slow wait.
const SPIN_CAP: u32 = 1024;
/// The owner word of a free lock.
const FREE: u64 = 0xFFFF_FFFF_0000_0000;
const SPIN_AT: usize = 0x4B8A;
/// `test ebp, ebp; je slow; movabs r14, FREE; spin: mov rax, r14; lock cmpxchg [rsi], r15;
/// je acquired; call pause; dec ebp; jne spin`.
const SPIN: [u8; 33] = [
    0x85, 0xED, 0x74, 0x1D, 0x49, 0xBE, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x4C, 0x89, 0xF0, 0xF0, 0x4C,
    0x0F, 0xB1, 0x3E, 0x74, 0x3D, 0xE8, 0x79, 0x6A, 0xF4, 0x04, 0xFF, 0xCD, 0x75, 0xED,
];
/// Its first three instructions: the jump goes over them, the rest is not reached.
const SPIN_HEAD: usize = 14;
const SLOW: usize = 0x4BAB;
const ACQUIRED: usize = 0x4BDF;
const SLOW_HEAD: [u8; 13] = [0x49, 0xBE, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x4C, 0x39, 0xF3];
const ACQUIRED_CODE: [u8; 7] = [0xC7, 0x46, 0x10, 0x01, 0x00, 0x00, 0x00];

/// RSI the lock, R15 the owner word wanted, EBP the times round; R14 and RAX are free.
fn spin_code(slow: usize, acquired: usize) -> Vec<u8> {
    let mut code = vec![0x85, 0xED, 0x74, 0x00]; // test ebp, ebp; jz exhausted
    let to_exhausted = code.len() - 1;
    code.push(0xB8); // mov eax, cap
    code.extend(SPIN_CAP.to_le_bytes());
    code.extend([0x39, 0xC5, 0x0F, 0x47, 0xE8, 0x49, 0xBE]); // cmp ebp, eax; cmova ebp, eax; movabs r14, FREE
    code.extend(FREE.to_le_bytes());
    let spin = code.len();
    code.extend([0x48, 0x8B, 0x06, 0x4C, 0x39, 0xF0, 0x75, 0x07]); // mov rax, [rsi]; cmp rax, r14; jne pause
    code.extend([0xF0, 0x4C, 0x0F, 0xB1, 0x3E, 0x74, 0x00]); // lock cmpxchg [rsi], r15; je acquired
    let to_acquired = code.len() - 1;
    code.extend([0xF3, 0x90, 0xFF, 0xCD, 0x75]); // pause; dec ebp; jnz spin
    code.push((spin as isize - (code.len() + 1) as isize) as i8 as u8);
    code[to_exhausted] = (code.len() - (to_exhausted + 1)) as u8;
    code.extend(jump_to(slow));
    code[to_acquired] = (code.len() - (to_acquired + 1)) as u8;
    code.extend(jump_to(acquired));
    code
}

unsafe fn lock_spin(base: usize) -> Placed {
    // SAFETY: inside the image of this build.
    if !unsafe { holds(base + SPIN_AT, &SPIN) && holds(base + SLOW, &SLOW_HEAD) && holds(base + ACQUIRED, &ACQUIRED_CODE) } {
        return Err(differs(SPIN_AT));
    }
    let stub = code_page(&spin_code(base + SLOW, base + ACQUIRED)).ok_or("no page")?;
    // SAFETY: whole instructions, entered from outside at the first alone (the loop's own branch
    // comes after the jump); the stub leaves by jumps to where they went, every register either
    // way reads kept.
    unsafe { larp_loader::replace(base + SPIN_AT, &SPIN[..SPIN_HEAD], stub) }.map_err(|e| e.to_string())
}

// The pop of the 2,048-place job queue: the same with a pause before each new try.

const POP_AT: usize = 0x4D9_DA60;
const POP: [u8; 80] = [
    0x8B, 0x41, 0x04, 0x41, 0x89, 0xC0, 0x89, 0xC2, 0x41, 0x81, 0xE0, 0xFF, 0x07, 0x00, 0x00, 0x8D, 0x42, 0x01, 0x46,
    0x8B, 0x4C, 0x81, 0x08, 0x41, 0x39, 0xC1, 0x75, 0x20, 0x89, 0xD0, 0xF0, 0x44, 0x0F, 0xB1, 0x49, 0x04, 0x39, 0xC2,
    0x75, 0xDB, 0x4A, 0x8B, 0x84, 0xC1, 0x08, 0x20, 0x00, 0x00, 0x81, 0xC2, 0x00, 0x08, 0x00, 0x00, 0x42, 0x89, 0x54,
    0x81, 0x08, 0xC3, 0x79, 0xC2, 0x31, 0xC0, 0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
    0xCC, 0xCC, 0xCC, 0xCC,
];

fn pop_paused() -> [u8; 80] {
    let mut code = POP;
    code[0x27] = 0x1A; // jne lost
    // unready: js empty; pause; jmp reload. lost: pause; jmp retry. empty: xor eax, eax; ret.
    code[0x3C..0x49].copy_from_slice(&[0x78, 0x08, 0xF3, 0x90, 0xEB, 0xBE, 0xF3, 0x90, 0xEB, 0xBD, 0x31, 0xC0, 0xC3]);
    code
}

unsafe fn job_pop(base: usize) -> Placed {
    // SAFETY: a whole leaf and its padding, compared before the write, entered at its start alone.
    unsafe { larp_loader::patch(base + POP_AT, &POP, &pop_paused()) }.map_err(|e| e.to_string())
}

/// `g_frameheap`'s bump allocator (+0x31E30): two loops of 64-bit divisions a call.
mod frame_heap {
    use super::*;

    const AT: usize = 0x3_1E30;
    const ENTRY: [u8; 16] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38];
    /// The tables it reads, by the `lea` of each: alignments by class; by heap, bias (u32), base
    /// (u64), buffers (0x18 each) and state words (u64).
    const TABLES: [(usize, [u8; 7], usize); 5] = [
        (0x3_1E45, [0x48, 0x8D, 0x15, 0x74, 0x67, 0x1D, 0x06], 0x620_85C0),
        (0x3_1EB2, [0x48, 0x8D, 0x0D, 0xE7, 0xC3, 0x77, 0x07], 0x77A_E2A0),
        (0x3_1EB9, [0x48, 0x8D, 0x35, 0x50, 0xC4, 0x77, 0x07], 0x77A_E310),
        (0x3_1ECE, [0x48, 0x8D, 0x0D, 0xFB, 0xC2, 0x77, 0x07], 0x77A_E1D0),
        (0x3_1EE0, [0x48, 0x8D, 0x05, 0x59, 0xC4, 0x77, 0x07], 0x77A_E340),
    ];
    const MOST: u32 = i32::MAX as u32;

    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    static BASE: AtomicUsize = AtomicUsize::new(0);

    type Alloc = extern "system" fn(u64, u64, u64, u64, u64) -> u64;

    fn gcd(mut a: u64, mut b: u64) -> u64 {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    }

    /// The alignment that keeps both: `None` where the game's own would divide by zero.
    pub(super) fn lcm(table: u64, caller: u64) -> Option<u64> {
        if table == 0 || caller == 0 {
            return None;
        }
        if table.is_power_of_two() && caller.is_power_of_two() {
            return Some(table.max(caller));
        }
        if table == 0x30 && caller.is_power_of_two() && caller <= 1 << 57 {
            return Some(if caller <= 16 { 0x30 } else { caller * 3 });
        }
        let lcm = table.wrapping_mul(caller) / gcd(table, caller);
        (lcm != 0).then_some(lcm)
    }

    fn rem(x: u64, align: u64) -> u64 {
        if align.is_power_of_two() { x & (align - 1) } else { x % align }
    }

    /// Bumps a heap's state word (low half: the top of what is given from below, high half: the
    /// bottom of what is given from above). `None`: it does not fit.
    pub(super) fn bump(state: &AtomicU64, size: u32, from_above: bool, delta: u64, align: u64) -> Option<u32> {
        if size > MOST || align == 0 || align > u64::from(MOST) {
            return None;
        }
        let mut seen = state.load(Relaxed);
        loop {
            let (low, high) = (seen as u32, (seen >> 32) as u32);
            if high > MOST || low > high {
                return None;
            }
            let (at, next) = if from_above {
                let top = u64::from(high.checked_sub(size)? & 0xFFFF_FF80);
                let at = u32::try_from(top.checked_sub(rem(delta.wrapping_add(top), align))?).ok()?;
                if at < low {
                    return None;
                }
                (at, u64::from(low) | u64::from(at) << 32)
            } else {
                let over = rem(delta.wrapping_add(u64::from(low)), align);
                let at = u32::try_from(u64::from(low) + if over == 0 { 0 } else { align - over }).ok()?;
                let end = at.checked_add(size)?;
                if end > high {
                    return None;
                }
                (at, u64::from(end) | u64::from(high) << 32)
            };
            match state.compare_exchange_weak(seen, next, AcqRel, Relaxed) {
                Ok(_) => return Some(at),
                Err(now) => {
                    std::hint::spin_loop();
                    seen = now;
                }
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn original(size: u64, above: u64, class: u64, align: u64, heap: u64) -> u64 {
        // SAFETY: the game's own, kept by `detour` before the hook could be reached.
        let f = unsafe { std::mem::transmute::<usize, Alloc>(ORIGINAL.load(Acquire)) };
        f(size, above, class, align, heap)
    }

    extern "system" fn alloc(size: u64, above: u64, class: u64, align: u64, heap: u64) -> u64 {
        let base = BASE.load(Relaxed);
        let at = |table: usize, index: u64, stride: usize| base + TABLES[table].2 + index as u32 as usize * stride;
        // SAFETY: the game's tables, by the class and heap it passes, as its own code reads them.
        let (table, bias, heap_base, buffer, state) = unsafe {
            (
                *(at(0, class, 8) as *const u64),
                *(at(1, heap, 4) as *const u32),
                *(at(2, heap, 8) as *const u64),
                *(at(3, heap, 0x18) as *const u64),
                AtomicU64::from_ptr(at(4, heap, 8) as *mut u64),
            )
        };
        let delta = u64::from(bias).wrapping_add(heap_base).wrapping_sub(buffer);
        match lcm(table, align).and_then(|align| bump(state, u32::try_from(size).ok()?, above as u8 != 0, delta, align)) {
            Some(at) => heap_base.wrapping_add(at.into()),
            None => original(size, above, class, align, heap),
        }
    }

    pub(super) unsafe fn install(base: usize) -> Placed {
        for (at, lea, to) in TABLES {
            let aim = (at + 7).wrapping_add_signed(i32::from_le_bytes([lea[3], lea[4], lea[5], lea[6]]) as isize);
            // SAFETY: inside the image of this build.
            if aim != to || !unsafe { holds(base + at, &lea) } {
                return Err(differs(at));
            }
        }
        BASE.store(base, Relaxed);
        // SAFETY: whole instructions without relative operands; `alloc` has the signature.
        unsafe { larp_loader::detour(base + AT, &ENTRY, &[], alloc as *const () as usize, &ORIGINAL) }.map_err(|e| e.to_string())
    }
}

// The mark (+0x4D9EDF0): `lock or` of a bit that nearly always is set.

const MARK_AT: usize = 0x4D9_EDF0;
const MARK: [u8; 96] = [
    0x81, 0xe2, 0xff, 0xff, 0xff, 0x0f, 0x81, 0xfa, 0xff, 0xff, 0xff, 0x0f, 0x74, 0x3c, 0x89, 0xd0, 0x48, 0x69, 0xc0,
    0xcd, 0x49, 0x49, 0x10, 0x49, 0x89, 0xc0, 0x48, 0xc1, 0xe8, 0x2a, 0x49, 0xc1, 0xe8, 0x25, 0x45, 0x69, 0xc8, 0xf7,
    0x01, 0x00, 0x00, 0x44, 0x29, 0xca, 0x41, 0xb9, 0x01, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x14, 0x92, 0xc4, 0x42, 0x39,
    0xf7, 0xc1, 0x48, 0xc1, 0xe2, 0x05, 0x48, 0x8b, 0x4c, 0x11, 0x58, 0xf0, 0x44, 0x09, 0x04, 0x81, 0xc3, 0x48, 0x8b,
    0x81, 0x78, 0x76, 0x00, 0x00, 0xf0, 0x81, 0x88, 0x48, 0x49, 0x10, 0x00, 0x00, 0x40, 0x00, 0x00, 0xc3, 0xcc, 0xcc,
    0xcc,
];
/// The same, the bit made with `bts`, and `test [rcx+rax*4], r9d; jne ret` before the `lock or`.
const MARK_TESTED: [u8; 96] = [
    0x81, 0xe2, 0xff, 0xff, 0xff, 0x0f, 0x81, 0xfa, 0xff, 0xff, 0xff, 0x0f, 0x74, 0x3e, 0x89, 0xd0, 0x48, 0x69, 0xc0,
    0xcd, 0x49, 0x49, 0x10, 0x49, 0x89, 0xc0, 0x48, 0xc1, 0xe8, 0x2a, 0x49, 0xc1, 0xe8, 0x25, 0x45, 0x69, 0xc8, 0xf7,
    0x01, 0x00, 0x00, 0x44, 0x29, 0xca, 0x45, 0x31, 0xc9, 0x45, 0x0f, 0xab, 0xc1, 0x48, 0x8d, 0x14, 0x92, 0x48, 0xc1,
    0xe2, 0x05, 0x48, 0x8b, 0x4c, 0x11, 0x58, 0x44, 0x85, 0x0c, 0x81, 0x75, 0x05, 0xf0, 0x44, 0x09, 0x0c, 0x81, 0xc3,
    0x48, 0x8b, 0x81, 0x78, 0x76, 0x00, 0x00, 0xf0, 0x81, 0x88, 0x48, 0x49, 0x10, 0x00, 0x00, 0x40, 0x00, 0x00, 0xc3,
    0xcc,
];

unsafe fn marks(base: usize) -> Placed {
    // SAFETY: a whole leaf, compared before the write, entered at its start alone.
    unsafe { larp_loader::patch(base + MARK_AT, &MARK, &MARK_TESTED) }.map_err(|e| e.to_string())
}

// The pre-render bucket's claim loop (+0x4EEA9A0): `prefetcht0 [rax+0x40]`, the next record.

const FETCH_AT: usize = 0x4EE_AA03;
const FETCH: [u8; 24] = [
    0x89, 0xc0, 0x48, 0xc1, 0xe0, 0x05, 0xf6, 0x44, 0x03, 0x0c, 0x01, 0x74, 0x59, 0x48, 0x8b, 0x14, 0x03, 0x48, 0x8b,
    0x4a, 0x28, 0x48, 0x01, 0xd8,
];
const FETCH_AHEAD: [u8; 24] = [
    0x48, 0xc1, 0xe0, 0x05, 0x48, 0x01, 0xd8, 0x0f, 0x18, 0x48, 0x40, 0xf6, 0x40, 0x0c, 0x01, 0x74, 0x55, 0x48, 0x8b,
    0x10, 0x48, 0x8b, 0x4a, 0x28,
];
const ABSENT_AT: usize = 0x4EE_AA69;
const ABSENT: [u8; 4] = [0x31, 0xd2, 0xeb, 0xa7];
const ABSENT_AHEAD: [u8; 4] = [0x31, 0xd2, 0xeb, 0xaa];

unsafe fn update_fetch(base: usize) -> Placed {
    // SAFETY: inside the image of this build; whole instructions, both spots of one function
    // written before it runs, the second compared before the first is written.
    unsafe {
        if !holds(base + ABSENT_AT, &ABSENT) {
            return Err(differs(ABSENT_AT));
        }
        larp_loader::patch(base + FETCH_AT, &FETCH, &FETCH_AHEAD).map_err(|e| e.to_string())?;
        larp_loader::patch(base + ABSENT_AT, &ABSENT, &ABSENT_AHEAD).map_err(|e| e.to_string())
    }
}

const WORKER_AT: usize = 0x221_C381;
/// Looks at the linked queue, says it is idle, looks at its own.
const WORKER: [u8; 51] = [
    0x48, 0x8b, 0x4f, 0x30, 0x48, 0x85, 0xc9, 0x74, 0x0e, 0xe8, 0x61, 0x16, 0xb8, 0x02, 0x48, 0x85, 0xc0, 0x0f, 0x85,
    0xd2, 0xfe, 0xff, 0xff, 0x31, 0xc0, 0x87, 0x46, 0x10, 0x48, 0x89, 0xf9, 0xe8, 0x4b, 0x16, 0xb8, 0x02, 0x48, 0x85,
    0xc0, 0x74, 0x0f, 0x48, 0x89, 0xc3, 0xc7, 0x46, 0x10, 1, 0, 0, 0,
];
/// Says it is idle, looks at the linked queue; what it finds goes the way of its own queue's.
const IDLE_FIRST: [u8; 28] = [
    0x31, 0xc0, 0x87, 0x46, 0x10, 0x48, 0x8b, 0x4f, 0x30, 0x48, 0x85, 0xc9, 0x74, 0x0e, 0xe8, 0x5c, 0x16, 0xb8, 0x02,
    0x48, 0x85, 0xc0, 0x0f, 0x85, 0x0d, 0, 0, 0,
];

unsafe fn worker_order(base: usize) -> Placed {
    let mut new = WORKER;
    new[..IDLE_FIRST.len()].copy_from_slice(&IDLE_FIRST);
    // SAFETY: whole instructions, compared before the write.
    unsafe { larp_loader::patch(base + WORKER_AT, &WORKER, &new) }.map_err(|e| e.to_string())
}

/// The game finds the corners of its cull view by inverting camera x projection x viewport in
/// single precision. The far plane is 10,000 units out with the near one at 0.05, so the far
/// corners swing with the camera still, and near things at the area's edge change their detail
/// or drop out for single frames.
mod cull {
    use super::*;

    const CORNER: usize = 0x55C_A220;
    const CORNER_CODE: [u8; 100] = [
        0x48, 0x81, 0xec, 0x88, 0x00, 0x00, 0x00, 0xc5, 0x78, 0x29, 0x6c, 0x24, 0x70, 0xc5, 0x78, 0x29, 0x64, 0x24,
        0x60, 0xc5, 0x78, 0x29, 0x5c, 0x24, 0x50, 0xc5, 0x78, 0x29, 0x54, 0x24, 0x40, 0xc5, 0x78, 0x29, 0x4c, 0x24,
        0x30, 0xc5, 0x78, 0x29, 0x44, 0x24, 0x20, 0xc5, 0xf8, 0x29, 0x7c, 0x24, 0x10, 0xc5, 0xf8, 0x29, 0x34, 0x24,
        0xc5, 0xf8, 0x28, 0xa9, 0x90, 0x00, 0x00, 0x00, 0xc4, 0xe2, 0x79, 0x18, 0x41, 0x44, 0xc5, 0x78, 0x28, 0x81,
        0xb0, 0x00, 0x00, 0x00, 0xc4, 0x62, 0x79, 0x18, 0x49, 0x4c, 0xc5, 0xf8, 0x28, 0xb1, 0x80, 0x00, 0x00, 0x00,
        0xc4, 0xe2, 0x79, 0x18, 0x59, 0x40, 0xc5, 0xf8, 0x28, 0xb9,
    ];
    const CALLS: [usize; 8] = [0xA1_C6C9, 0xA1_C6E6, 0xA1_C703, 0xA1_C720, 0xA1_C8AB, 0xA1_C8CD, 0xA1_C8EF, 0xA1_C914];
    /// Where the view keeps its camera, projection and viewport.
    const MATRICES: [usize; 3] = [0x40, 0x80, 0x200];

    type Matrix = [[f64; 4]; 4];
    /// (The view, the corner's x and y, the point at depth 0, the point at depth 1.)
    type Corner = unsafe extern "system" fn(*const u8, f32, f32, *mut [f32; 4], *mut [f32; 4]);

    static GAME: OnceLock<Corner> = OnceLock::new();

    fn product(a: &Matrix, b: &Matrix) -> Matrix {
        std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
    }

    /// `h * m = at`, by elimination with pivots; `None` where there is no one answer.
    fn solve(m: &Matrix, at: [f64; 4]) -> Option<[f64; 4]> {
        // Rows of m's transpose, each with its right side.
        let mut a: [[f64; 5]; 4] = std::array::from_fn(|r| std::array::from_fn(|c| if c < 4 { m[c][r] } else { at[r] }));
        for col in 0..4 {
            let pivot = (col..4).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
            a.swap(pivot, col);
            let d = a[col][col];
            if d == 0.0 || !d.is_finite() {
                return None;
            }
            for r in (0..4).filter(|&r| r != col) {
                let k = a[r][col] / d;
                for c in col..5 {
                    a[r][c] -= k * a[col][c];
                }
            }
        }
        Some(std::array::from_fn(|r| a[r][4] / a[r][r]))
    }

    /// The point the matrices put at (x, y) and depth 1.
    pub(super) fn far_point(matrices: [[f32; 16]; 3], x: f32, y: f32) -> Option<[f32; 4]> {
        let [camera, projection, viewport] =
            matrices.map(|m| -> Matrix { std::array::from_fn(|r| std::array::from_fn(|c| f64::from(m[r * 4 + c]))) });
        let to_viewport = product(&product(&camera, &projection), &viewport);
        let h = solve(&to_viewport, [x.into(), y.into(), 1.0, 1.0])?;
        let p = [h[0] / h[3], h[1] / h[3], h[2] / h[3]].map(|v| v as f32);
        p.iter().all(|v| v.is_finite()).then_some([p[0], p[1], p[2], 1.0])
    }

    unsafe extern "system" fn corner(view: *const u8, x: f32, y: f32, near: *mut [f32; 4], far: *mut [f32; 4]) {
        let Some(game) = GAME.get() else { return };
        // SAFETY: the game's function with its caller's arguments, then the matrices it read and
        // the point it wrote.
        unsafe {
            game(view, x, y, near, far);
            if let Some(point) = far_point(MATRICES.map(|at| view.add(at).cast::<[f32; 16]>().read_unaligned()), x, y) {
                far.write_unaligned(point);
            }
        }
    }

    fn call(at: usize) -> [u8; 5] {
        let mut code = [0xE8, 0, 0, 0, 0];
        code[1..].copy_from_slice(&((CORNER as i64 - at as i64 - 5) as i32).to_le_bytes());
        code
    }

    pub(super) unsafe fn install(base: usize) -> Placed {
        // SAFETY: inside the image of this build.
        if let Some(&at) = CALLS.iter().find(|&&at| !unsafe { holds(base + at, &call(at)) }) {
            return Err(differs(at));
        }
        // SAFETY: as above.
        if !unsafe { holds(base + CORNER, &CORNER_CODE) } {
            return Err(differs(CORNER));
        }
        // SAFETY: the function compared above.
        GAME.get_or_init(|| unsafe { std::mem::transmute::<usize, Corner>(base + CORNER) });
        for at in CALLS {
            // SAFETY: a direct call compared above; `corner` takes the same arguments. A call left
            // to the game after an error is the game's own.
            unsafe { larp_loader::call_site(base + at, &call(at), corner as *const () as usize) }.map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

mod guards {
    use super::*;

    const POOLS: usize = 0x524_7960;
    const POOLS_ENTRY: [u8; 16] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x48];
    static POOLS_ORIGINAL: AtomicUsize = AtomicUsize::new(0);

    /// Eight workers fill the object pools at once while the world loads, and race.
    extern "system" fn one_at_a_time(slot: u32) {
        static LOCK: Mutex<()> = Mutex::new(());
        thread_local! {
            static INSIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        // SAFETY: the game's own, kept by `detour` before the hook could be reached.
        let game = unsafe { std::mem::transmute::<usize, extern "system" fn(u32)>(POOLS_ORIGINAL.load(Acquire)) };
        // (It may call itself.)
        if INSIDE.get() {
            return game(slot);
        }
        let _held = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        INSIDE.set(true);
        game(slot);
        INSIDE.set(false);
    }

    pub(super) unsafe fn pools(base: usize) -> Placed {
        // SAFETY: whole instructions without relative operands; the hook has the signature.
        unsafe { larp_loader::detour(base + POOLS, &POOLS_ENTRY, &[], one_at_a_time as *const () as usize, &POOLS_ORIGINAL) }
            .map_err(|e| e.to_string())
    }

    const INTERIOR: usize = 0x50E_7321;
    /// `mov rcx, [rbx+r13+188h]; call bounds; vmovaps xmm1, [rax]; vmovaps xmm2, [rax+10h];
    /// vcmpleps; vmovmskps; not al; test al, 7; jne next`.
    const INTERIOR_CODE: [u8; 41] = [
        0x4A, 0x8B, 0x8C, 0x2B, 0x88, 0x01, 0x00, 0x00, 0xE8, 0xE2, 0x02, 0x00, 0x00, 0xC5, 0xF8, 0x28, 0x08, 0xC5, 0xF8,
        0x28, 0x50, 0x10, 0xC5, 0xF0, 0xC2, 0xC2, 0x02, 0xC5, 0xF8, 0x50, 0xC0, 0xF6, 0xD0, 0xA8, 0x07, 0x0F, 0x85, 0x9C,
        0x00, 0x00, 0x00,
    ];
    const BOUNDS: usize = 0x50E_7610;
    /// `lea rax, [rcx+70h]; ret`.
    const BOUNDS_CODE: [u8; 5] = [0x48, 0x8D, 0x41, 0x70, 0xC3];

    #[repr(align(16))]
    pub(super) struct Box3([[f32; 4]; 2]);
    /// Its least corner is past its most: the game's test after the call skips it.
    static NOTHING: Box3 = Box3([[1.0, 1.0, 1.0, 0.0], [-1.0, -1.0, -1.0, 0.0]]);

    pub(super) extern "system" fn bounds(interior: usize) -> usize {
        if interior == 0 { NOTHING.0.as_ptr() as usize } else { interior + 0x70 }
    }

    pub(super) unsafe fn interiors(base: usize) -> Placed {
        // SAFETY: inside the image of this build.
        if !unsafe { holds(base + INTERIOR, &INTERIOR_CODE) && holds(base + BOUNDS, &BOUNDS_CODE) } {
            return Err(differs(INTERIOR));
        }
        let call: [u8; 5] = INTERIOR_CODE[8..13].try_into().expect("five bytes");
        // SAFETY: the direct call compared above; `bounds` takes and gives the same.
        unsafe { larp_loader::call_site(base + INTERIOR + 8, &call, bounds as *const () as usize) }.map_err(|e| e.to_string())
    }

    const UPLOAD: usize = 0x4E3_10F0;
    const UPLOAD_ENTRY: [u8; 10] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x70];
    /// The second ring's memory and its state word, written before it.
    const RING: [usize; 2] = [0x77A_E318, 0x77A_E348];
    static UPLOAD_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    /// Where [`RING`] lies; 0 once the ring is there.
    static RING_AT: AtomicUsize = AtomicUsize::new(0);

    /// The loading screen may upload constants before the ring they go to is made.
    extern "system" fn upload(context: u64, table: u64, buffer: u64) -> u64 {
        let base = RING_AT.load(Acquire);
        if base != 0 && table != 0 && buffer == 0 {
            // SAFETY: two words of the image, which stays mapped.
            let missing = RING.iter().any(|at| unsafe { ((base + at) as *const u64).read_volatile() } == 0);
            if missing {
                return 0;
            }
            RING_AT.store(0, Release);
        }
        // SAFETY: the game's own, kept by `detour` before the hook could be reached.
        let game = unsafe { std::mem::transmute::<usize, extern "system" fn(u64, u64, u64) -> u64>(UPLOAD_ORIGINAL.load(Acquire)) };
        game(context, table, buffer)
    }

    pub(super) unsafe fn constants(base: usize) -> Placed {
        RING_AT.store(base, Release);
        // SAFETY: whole instructions without relative operands; the hook has the signature.
        unsafe { larp_loader::detour(base + UPLOAD, &UPLOAD_ENTRY, &[], upload as *const () as usize, &UPLOAD_ORIGINAL) }
            .map_err(|e| e.to_string())
    }
}

/// Object distance under 1 without big things changing in front of the player.
///
/// The setting (`lod_scale`) is a factor of one number the game works out a frame (+0x3E571F0), and that of two
/// things: the distance at which a model gives way to a simpler one (+0xB0760, by the model's own four distances),
/// and those at which an object gives way to its far stand-in, one for each kind of stand-in. Here the setting is
/// taken back out of the first for models of [`SIZE`] metres and up, by the radius the model carries, and of the
/// second for all kinds but objects that have no stand-in: those are what small things are.
mod lane {
    //! The title's second lane (`larp_gpu`'s `lane`). A word has a bit for each job it can send to its compute queue,
    //! read by the thread that plans a frame; once a frame, where both stand still, the title copies it (or 0 with async
    //! compute off) for the threads that record that frame. Written right behind that copy, a change holds from the next
    //! frame on for all of them alike.

    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

    use super::{Placed, differs, holds};
    use larp_gpu::LaneJobs;

    /// The word, what it starts as, and the bits a set-up function adds.
    const WORD: usize = 0x76B_8FE0;
    const FIRST: u32 = 0xDE4F;
    /// Jobs with a way to the queue that the title leaves off: 0x20, 0x80, 0x100 and 0x2000.
    const LEFT_OFF: u32 = 0x21A0;
    /// The copy, and its one call.
    const COPY: usize = 0x262_9530;
    const COPY_CODE: [u8; 9] = [0x31, 0xC0, 0x80, 0x3D, 0x20, 0xA4, 0x31, 0x08, 0x00];
    const CALL: usize = 0x3D9_5E49;

    static BASE: AtomicU64 = AtomicU64::new(0);
    static ITS: AtomicU32 = AtomicU32::new(0);

    pub(super) fn word(its: u32, jobs: LaneJobs) -> u32 {
        match jobs {
            LaneJobs::None => 0,
            LaneJobs::Its => its,
            LaneJobs::All => its | LEFT_OFF,
        }
    }

    unsafe extern "system" fn copied() {
        let base = BASE.load(Relaxed) as usize;
        // SAFETY: the title's function, where it called it, and its aligned word.
        unsafe {
            std::mem::transmute::<usize, unsafe extern "system" fn()>(base + COPY)();
            let at = AtomicU32::from_ptr((base + WORD) as *mut u32);
            if ITS.load(Relaxed) == 0 {
                let its = at.load(Relaxed);
                tracing::info!(jobs = format_args!("{its:#x}"), "second lane: the jobs the game sends beside the draws");
                ITS.store(its | FIRST, Relaxed);
            }
            let want = word(ITS.load(Relaxed), larp_gpu::game_lane_jobs());
            if at.load(Relaxed) != want {
                at.store(want, Relaxed);
            }
        }
    }

    fn call() -> [u8; 5] {
        let mut code = [0xE8, 0, 0, 0, 0];
        code[1..].copy_from_slice(&((COPY as i64 - CALL as i64 - 5) as i32).to_le_bytes());
        code
    }

    pub(super) unsafe fn install(base: usize) -> Placed {
        if !larp_gpu::game_lane_asked() {
            return Ok(());
        }
        // SAFETY: inside the image of this build.
        unsafe {
            if !holds(base + COPY, &COPY_CODE) {
                return Err(differs(COPY));
            }
            if !holds(base + CALL, &call()) {
                return Err(differs(CALL));
            }
            BASE.store(base as u64, Relaxed);
            larp_loader::call_site(base + CALL, &call(), copied as *const () as usize).map_err(|e| e.to_string())
        }
    }

    #[cfg(test)]
    #[test]
    fn the_word_for_each_turn() {
        assert_eq!([LaneJobs::None, LaneJobs::Its, LaneJobs::All].map(|j| word(0xDE4F, j)), [0, 0xDE4F, 0xFFEF]);
        assert_eq!(FIRST & LEFT_OFF, 0);
    }
}

mod cars {
    //! Cars are full of triangles smaller than a pixel, and each costs the card at least four runs of the paint's
    //! program. With `LARP_CAR_MODELS=1` (`LARP_CAR_MODELS_TURNS=1`: in turns with plain frames) a car goes to each
    //! simpler model of its own at a share of the game's distance (`LARP_CAR_MODELS_NEAR`, 0.6 at first).
    //!
    //! The game picks every model's level in one place (`super::big`), which cannot tell a car. As a car's model is
    //! loaded its distances are worked out by a function no other model has (`0x142_6FE0`): what that gives for the
    //! first two levels is marked in the last eight bits, less than a thousandth of a metre in a hundred, and a model
    //! with both marks is a car's. Nothing has to be kept or forgotten as models come and go.

    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use super::{Placed, differs, holds};

    /// (A car's data, a level.) The distance, in metres, that level ends at.
    type Distance = unsafe extern "system" fn(*const u8, u32) -> f32;
    const DISTANCE: usize = 0x551_8790;
    const DISTANCE_CODE: [u8; 10] = [0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x20];
    /// Its calls for the first and the second level of a model.
    const CALLS: [usize; 2] = [0x142_712F, 0x142_7141];
    /// In a model: the distances of its levels.
    const LEVELS: usize = 0x70;
    const MARKS: [u32; 2] = [0xA5, 0x5A];

    static BASE: AtomicU64 = AtomicU64::new(0);
    static LOADED: AtomicU64 = AtomicU64::new(0);
    static PICKED: AtomicU64 = AtomicU64::new(0);

    fn asked(name: &str) -> bool {
        std::env::var(name).is_ok_and(|v| v.trim() == "1")
    }

    #[inline]
    pub(super) fn wanted() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| explicit() || larp_gpu::boost_on())
    }

    /// Asked for by itself, not by Boost.
    fn explicit() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| asked("LARP_CAR_MODELS") || asked("LARP_CAR_MODELS_TURNS"))
    }

    fn near() -> f32 {
        static NEAR: OnceLock<f32> = OnceLock::new();
        *NEAR.get_or_init(|| {
            let near = std::env::var("LARP_CAR_MODELS_NEAR").ok().and_then(|v| v.trim().parse::<f32>().ok());
            near.filter(|n| (0.2..=1.0).contains(n)).unwrap_or(0.6)
        })
    }

    /// What a car's distances are multiplied by now.
    pub(super) fn sooner() -> f32 {
        static TURNS: OnceLock<bool> = OnceLock::new();
        if PICKED.fetch_add(1, Relaxed) % 500_000 == 499_999 {
            tracing::info!(models = LOADED.load(Relaxed), "car models: half a million times a car's level was picked; car models loaded so far");
        }
        if !explicit() {
            return larp_gpu::boost_cars();
        }
        if *TURNS.get_or_init(|| asked("LARP_CAR_MODELS_TURNS")) && !larp_gpu::car_models_turn() { 1.0 } else { near() }
    }

    pub(super) fn marked(distance: f32, mark: u32) -> f32 {
        if distance.is_finite() && distance > 1.0 { f32::from_bits(distance.to_bits() & !0xFF | mark) } else { distance }
    }

    pub(super) fn both_marks(levels: [u32; 2]) -> bool {
        levels.iter().zip(MARKS).all(|(l, mark)| l & 0xFF == mark)
    }

    /// # Safety
    /// `model` is a model the game picks a level of.
    #[inline]
    pub(super) unsafe fn is_car(model: *const u8) -> bool {
        // SAFETY: the caller's: the game reads the same two distances.
        both_marks(unsafe { model.add(LEVELS).cast::<[u32; 2]>().read_unaligned() })
    }

    unsafe extern "system" fn distance(car: *const u8, level: u32) -> f32 {
        // SAFETY: the game's function with its caller's arguments.
        let gave = unsafe { std::mem::transmute::<usize, Distance>(BASE.load(Relaxed) as usize + DISTANCE)(car, level) };
        if level == 1 && LOADED.fetch_add(1, Relaxed) < 6 {
            tracing::info!(first = gave, near = near(), "car models: a car's full model goes out at, in metres");
        }
        // (The first call is for level 1, the second for level 2.)
        marked(gave, MARKS[usize::from(level != 1)])
    }

    fn call(at: usize) -> [u8; 5] {
        let mut code = [0xE8, 0, 0, 0, 0];
        code[1..].copy_from_slice(&((DISTANCE as i64 - at as i64 - 5) as i32).to_le_bytes());
        code
    }

    pub(super) unsafe fn install(base: usize) -> Placed {
        // SAFETY: inside the image of this build.
        unsafe {
            if !holds(base + DISTANCE, &DISTANCE_CODE) {
                return Err(differs(DISTANCE));
            }
            if let Some(&at) = CALLS.iter().find(|&&at| !holds(base + at, &call(at))) {
                return Err(differs(at));
            }
            BASE.store(base as u64, Relaxed);
            for at in CALLS {
                larp_loader::call_site(base + at, &call(at), distance as *const () as usize).map_err(|e| e.to_string())?;
            }
        }
        tracing::info!(turns = asked("LARP_CAR_MODELS_TURNS"), near = near(), "car models: far cars take their simpler models sooner");
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn marks_are_found_and_change_nothing_to_see() {
            for d in [1.5f32, 25.0, 60.0, 180.0, 999.0] {
                let [a, b] = [marked(d, MARKS[0]), marked(d * 2.0, MARKS[1])];
                assert!((a - d).abs() / d < 4e-5 && (b - d * 2.0).abs() / d < 8e-5);
                assert!(both_marks([a.to_bits(), b.to_bits()]) && !both_marks([b.to_bits(), a.to_bits()]));
            }
            assert!(!both_marks([25.0f32.to_bits(), 50.0f32.to_bits()]));
            assert_eq!(marked(0.0, 0xA5), 0.0);
        }
    }
}

mod paint {
    //! Car paint is the heaviest material of a street: some 6 of 27 ms, most of it in the two largest of the title's
    //! paint programs. For each car the game takes the full one up to the car's own detail distance, and behind it one
    //! without detail maps that costs nearly as much (8,204 steps against 8,855). It also has `vehicleFarAway`, 4,791
    //! steps and 14 textures of 35, without flakes, stickers and thick dirt, made and registered like the others, that
    //! nothing in its code asks for.
    //!
    //! With `LARP_CAR_PAINT=1` (`LARP_CAR_PAINT_TURNS=1`: in turns with plain frames, `larp-gpu`'s lab) a car's distance
    //! counts double for its paint alone, and behind its detail distance it gets that light one. Cars with a livery keep
    //! the game's choice, which shows the livery. `LARP_CAR_PAINT_NEAR`: the share of the detail distance the full paint
    //! keeps, 0.5 at first.

    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use super::{Placed, differs, holds};

    /// (The car's model data, its distance in metres, out: its paint's flags, whether it is dented, whether the full
    /// paint is asked for whatever the distance.) The paint's name, hashed.
    type Paint = unsafe extern "system" fn(*const u8, f32, *mut u32, u8, u8) -> u32;
    const PAINT: usize = 0x509_94C0;
    const PAINT_CODE: [u8; 9] = [0x48, 0x83, 0xC1, 0x50, 0xE9, 0xF7, 0x20, 0x14, 0xFB];
    /// A car's own two calls, every frame: by distance, and the full paint.
    const CALLS: [usize; 2] = [0x374_C8AA, 0x374_C8C7];
    /// In the model data: flags (bit 1: a livery), and the distance its detail maps go out at.
    const FLAGS: usize = 0x50 + 0x130;
    const DETAIL: usize = 0x50 + 0x144;
    const LIVERY: u32 = 2;
    /// `vehicleFarAway_draw` and `vehicleFarAwayNoDeformation_draw`, hashed as the game hashes the others.
    const FAR: [u32; 2] = [0x0B7E_5D78, 0xBEA4_ADD2];

    static BASE: AtomicU64 = AtomicU64::new(0);
    /// Cars seen: near, far with a livery, given the light paint.
    static SEEN: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

    fn asked(name: &str) -> bool {
        std::env::var(name).is_ok_and(|v| v.trim() == "1")
    }

    fn wanted() -> bool {
        asked("LARP_CAR_PAINT") || asked("LARP_CAR_PAINT_TURNS")
    }

    fn now() -> bool {
        static TURNS: OnceLock<bool> = OnceLock::new();
        !*TURNS.get_or_init(|| asked("LARP_CAR_PAINT_TURNS")) || larp_gpu::car_paint_turn()
    }

    /// What a car's distance is multiplied by for its paint.
    fn farther() -> f32 {
        static BY: OnceLock<f32> = OnceLock::new();
        *BY.get_or_init(|| {
            let near = std::env::var("LARP_CAR_PAINT_NEAR").ok().and_then(|v| v.trim().parse::<f32>().ok());
            1.0 / near.filter(|n| (0.05..=1.0).contains(n)).unwrap_or(0.5)
        })
    }

    /// The light paint, where a car at `distance` is to have it.
    pub(super) fn light(distance: f32, detail: f32, flags: u32, dented: bool) -> Option<u32> {
        (distance >= detail && flags & LIVERY == 0 && detail > 0.0).then_some(FAR[usize::from(dented)])
    }

    unsafe extern "system" fn paint(car: *const u8, distance: f32, out: *mut u32, dented: u8, full: u8) -> u32 {
        // SAFETY: the game's function with its caller's arguments, and two words of what it reads itself.
        unsafe {
            let game = std::mem::transmute::<usize, Paint>(BASE.load(Relaxed) as usize + PAINT);
            // (Below 0: no distance yet.)
            if distance < 0.0 || !now() {
                return game(car, distance, out, dented, full);
            }
            let distance = distance * farther();
            let gave = game(car, distance, out, dented, full);
            if full != 0 {
                return gave;
            }
            let (flags, detail) = (car.add(FLAGS).cast::<u32>().read_unaligned(), car.add(DETAIL).cast::<f32>().read_unaligned());
            said(car, detail);
            let light = light(distance, detail, flags, dented != 0);
            SEEN[if light.is_some() { 2 } else { usize::from(distance >= detail) }].fetch_add(1, Relaxed);
            light.unwrap_or(gave)
        }
    }

    /// The distances of the first few kinds of cars, then a line now and then.
    fn said(car: *const u8, detail: f32) {
        static CARS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
        static CALLED: AtomicU64 = AtomicU64::new(0);
        let me = car as u64;
        for slot in &CARS {
            match slot.compare_exchange(0, me, Relaxed, Relaxed) {
                Ok(_) => {
                    // SAFETY: floats of the car's model data, which the game's own choice reads.
                    let gone: Vec<f32> = [0x14C, 0x150, 0x158, 0x15C, 0x160, 0x164, 0x16C, 0x174]
                        .iter().map(|at| unsafe { car.add(0x50 + at).cast::<f32>().read_unaligned() }).collect();
                    tracing::info!(detail, ?gone, farther = farther(), "car paint: a car's own distances, in metres");
                    break;
                }
                Err(had) if had == me => break,
                Err(_) => {}
            }
        }
        if CALLED.fetch_add(1, Relaxed) % 200_000 == 199_999 {
            let [near, livery, light] = SEEN.each_ref().map(|c| c.swap(0, Relaxed));
            tracing::info!(near, livery, light, "car paint: times a car had the full paint, a far one its livery's, and the light one");
        }
    }

    fn call(at: usize) -> [u8; 5] {
        let mut code = [0xE8, 0, 0, 0, 0];
        code[1..].copy_from_slice(&((PAINT as i64 - at as i64 - 5) as i32).to_le_bytes());
        code
    }

    pub(super) unsafe fn install(base: usize) -> Placed {
        if !wanted() {
            return Ok(());
        }
        // SAFETY: inside the image of this build.
        unsafe {
            if !holds(base + PAINT, &PAINT_CODE) {
                return Err(differs(PAINT));
            }
            if let Some(&at) = CALLS.iter().find(|&&at| !holds(base + at, &call(at))) {
                return Err(differs(at));
            }
            BASE.store(base as u64, Relaxed);
            for at in CALLS {
                larp_loader::call_site(base + at, &call(at), paint as *const () as usize).map_err(|e| e.to_string())?;
            }
        }
        tracing::info!(turns = asked("LARP_CAR_PAINT_TURNS"), farther = farther(), "car paint: far cars get the game's own light paint");
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn far_cars_without_a_livery_get_the_light_paint() {
            assert_eq!(light(10.0, 20.0, 0, false), None);
            assert_eq!(light(20.0, 20.0, 0, false), Some(FAR[0]));
            assert_eq!(light(20.0, 20.0, 0, true), Some(FAR[1]));
            assert_eq!(light(20.0, 20.0, LIVERY, false), None);
            assert_eq!(light(20.0, 0.0, 0, false), None);
        }
    }
}

mod big {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

    use super::{Placed, cars, differs, holds};

    /// (Out: the model's level and how far into the next; the model, its flags, a shift, the levels it has, the
    /// distance, a level and whether it is the only one, the scale.)
    type Pick = unsafe extern "system" fn(*mut u32, *mut u32, *const u8, u32, u8, u32, f32, u32, u8, f32);
    const PICK: usize = 0xB_0760;
    const PICK_CODE: [u8; 48] = [
        0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x50, 0xC5, 0xF8, 0x29, 0x7C,
        0x24, 0x40, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x30, 0xC5, 0xFA, 0x10, 0xB4, 0x24, 0xD8, 0x00, 0x00, 0x00, 0xC5,
        0xFA, 0x10, 0x9C, 0x24, 0xC0, 0x00, 0x00, 0x00, 0x8A, 0x84, 0x24, 0xB0,
    ];
    const PICK_CALLS: [usize; 7] = [0x5_1C8C, 0x8_FF2C, 0xA1_FD90, 0x35A_4CC7, 0x4F3_91E7, 0x4F3_9352, 0x509_3F4A];
    /// Works out the frame's distance factors, and its only call.
    const FACTORS: usize = 0x3E5_71F0;
    const FACTORS_CALL: usize = 0x80_D263;
    const FACTORS_CODE: [u8; 19] = [
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x08, 0x02, 0x00, 0x00,
    ];
    /// Gives the setting as it counts now (some scenes take no less than 1).
    const SETTING: usize = 0x45_F460;
    const SETTING_CODE: [u8; 11] = [0x48, 0x83, 0xEC, 0x28, 0xF6, 0x05, 0xB9, 0x4E, 0x6E, 0x0A, 0x02];
    /// The setting as the title's frame reads it. Starting the world's detail puts 1 here (`0x1DF_5040`), after the
    /// first settings were applied: a setting from the file counted only once it was changed in the menu.
    const HELD: usize = 0xA15_E200;
    /// The factors of the seven kinds: near models, stand-ins, four stages of far ones... and, sixth, objects
    /// without a stand-in.
    const KINDS: usize = 0xA15_E12C;
    const LONE: usize = 5;
    /// In a model: its bounding sphere's radius.
    const RADIUS: usize = 0x2C;

    /// Trees turn into flat stand-ins by a distance of their own, which `PICK` has no part in. This gives their
    /// quality's factor for it, and the size below which a tree has no stand-in and just goes; and its only call.
    const TREES: usize = 0x5EB_7870;
    const TREES_CALL: usize = 0x224_3705;
    const TREES_CODE: [u8; 24] = [
        0x83, 0xF9, 0x03, 0x77, 0x53, 0x89, 0xC8, 0x48, 0x8D, 0x15, 0x2A, 0xBC, 0x34, 0x00, 0x4C, 0x8D,
        0x0D, 0x33, 0xBC, 0x34, 0x00, 0x4C, 0x8D, 0x05,
    ];
    const TREE_FAR: usize = 0x68B_D138;
    const TREE_LEAST: usize = 0x767_6558;
    /// What the game gave the two last, as bits. The image starts with 1; 0 is every tree.
    static TREES_GAVE: [AtomicU32; 2] = [AtomicU32::new(0x3F80_0000), AtomicU32::new(0)];

    /// What the setting is taken back with, as bits of an `f32`.
    static BACK: AtomicU32 = AtomicU32::new(0x3F80_0000);
    static BASE: AtomicU64 = AtomicU64::new(0);
    static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

    /// From this radius on a model is big, in metres.
    fn size() -> f32 {
        static SIZE: OnceLock<f32> = OnceLock::new();
        *SIZE.get_or_init(|| {
            std::env::var("LARP_BIG_SIZE").ok().and_then(|v| v.trim().parse().ok()).filter(|v: &f32| v.is_finite() && *v >= 0.0).unwrap_or(1.5)
        })
    }

    /// What `held` has to be put back to: the setting applied last, where the title's own start took it back to 1.
    pub(super) fn lost(held: f32, applied: f32) -> Option<f32> {
        (held == 1.0 && applied != 1.0 && (0.05..=4.0).contains(&applied)).then_some(applied)
    }

    /// The factor that undoes `setting`; 1 where there is nothing to undo.
    pub(super) fn undo(setting: f32) -> f32 {
        if (0.05..1.0).contains(&setting) { 1.0 / setting } else { 1.0 }
    }

    /// What a model's own distance is multiplied by, the frame's having `far` in it already: a big one also gets
    /// `back`, and a small one gives `far` up again, as its detail far off is only work.
    pub(super) fn by(big: bool, back: f32, far: f32) -> f32 {
        if big { back } else { 1.0 / far.max(1.0) }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe extern "system" fn pick(
        level: *mut u32, fade: *mut u32, model: *const u8, flags: u32, shift: u8, levels: u32, distance: f32, only: u32,
        one: u8, scale: f32,
    ) {
        let base = BASE.load(Relaxed) as usize;
        let (back, far) = (f32::from_bits(BACK.load(Relaxed)), larp_hle::settings::big_detail());
        // SAFETY: the game's function with its caller's arguments; it reads the model's distances behind the radius.
        unsafe {
            let big = (back != 1.0 || far != 1.0) && model.add(RADIUS).cast::<f32>().read_unaligned() >= size();
            SEEN[usize::from(big)].fetch_add(1, Relaxed);
            let game = std::mem::transmute::<usize, Pick>(base + PICK);
            let sooner = if cars::wanted() && cars::is_car(model) { cars::sooner() } else { 1.0 };
            game(level, fade, model, flags, shift, levels, distance, only, one, scale * by(big, back, far) * sooner);
        }
    }

    /// The trees' factor and least size with every distance at `far` times the game's: the factor is on top of that
    /// and stays, and every tree has a stand-in.
    /// `back` undoes the setting for them as for the other stand-ins: below 1x a tree kept its model's detail and was
    /// flat long before its last level (until 4.30).
    pub(super) fn trees(gave: [f32; 2], far: f32, back: f32) -> [f32; 2] {
        [gave[0] * back, if far > 1.0 { 0.0 } else { gave[1] }]
    }

    unsafe extern "system" fn tree_quality(level: u32) {
        let base = BASE.load(Relaxed) as usize;
        // SAFETY: the game's function with its caller's argument, then the two floats it writes.
        unsafe {
            std::mem::transmute::<usize, unsafe extern "system" fn(u32)>(base + TREES)(level);
            let gave = [TREE_FAR, TREE_LEAST].map(|at| ((base + at) as *const f32).read_volatile());
            for (slot, value) in TREES_GAVE.iter().zip(gave) {
                slot.store(value.to_bits(), Relaxed);
            }
            tracing::info!(level, far = gave[0], least = gave[1], "big things: the game's tree quality");
        }
        place_trees(base);
    }

    /// Every frame, as the setting is live; the game reads the factor once a frame.
    fn place_trees(base: usize) {
        let gave = TREES_GAVE.each_ref().map(|v| f32::from_bits(v.load(Relaxed)));
        for (at, value) in [TREE_FAR, TREE_LEAST].into_iter().zip(trees(gave, larp_hle::settings::big_detail(), f32::from_bits(BACK.load(Relaxed)))) {
            // SAFETY: an aligned float of the image's data, which the game itself writes at any time.
            unsafe { ((base + at) as *mut f32).write_volatile(value) };
        }
    }

    unsafe extern "system" fn factors() {
        let base = BASE.load(Relaxed) as usize;
        // SAFETY: the game's functions as it calls them, then seven floats it has just written on this thread.
        unsafe {
            let held = (base + HELD) as *mut f32;
            if let Some(applied) = lost(held.read_volatile(), larp_hle::settings::object_distance()) {
                held.write_volatile(applied);
                tracing::info!(applied, "big things: Object distance was back at 1 after the world's start: put in again");
            }
            // Every distance of the frame comes from this one number: when models are left out, when stand-ins and flat
            // trees take over, and how fine a model is. Raised only while they are worked out, all of them go out
            // together; one by one (3.7 to 4.2) a tree could be past its own distance and before its stand-in's.
            let own = held.read_volatile();
            // Boost's share is on top, and taken back for big things like the setting's own.
            let own_now = own * larp_gpu::boost_ease();
            held.write_volatile(own_now * larp_hle::settings::big_detail());
            std::mem::transmute::<usize, unsafe extern "system" fn()>(base + FACTORS)();
            held.write_volatile(own_now);
            let setting = std::mem::transmute::<usize, unsafe extern "system" fn() -> f32>(base + SETTING)();
            held.write_volatile(own);
            let back = undo(setting);
            BACK.store(back.to_bits(), Relaxed);
            // Where stand-ins take over goes out with it, up to what the title's own setting can ask for.
            if back != 1.0 {
                let kinds = (base + KINDS) as *mut f32;
                for kind in (0..7).filter(|&k| k != LONE) {
                    let at = kinds.add(kind);
                    at.write_unaligned(at.read_unaligned() * back);
                }
            }
        }
        place_trees(base);
        said();
    }

    /// A line a minute: how many models were big.
    fn said() {
        static FRAMES: AtomicU64 = AtomicU64::new(0);
        if FRAMES.fetch_add(1, Relaxed) % 1800 == 1799 {
            let [small, large] = SEEN.each_ref().map(|c| c.swap(0, Relaxed) / 1800);
            let back = f32::from_bits(BACK.load(Relaxed));
            // SAFETY: a float of the image.
            let setting = unsafe { ((BASE.load(Relaxed) as usize + HELD) as *const f32).read_volatile() };
            tracing::info!(small, big = large, size = size(), setting, back, far = larp_hle::settings::big_detail(), "big things: models a frame whose detail follows Object distance, and that keep theirs");
        }
    }

    fn call(at: usize, to: usize) -> [u8; 5] {
        let mut code = [0xE8, 0, 0, 0, 0];
        code[1..].copy_from_slice(&((to as i64 - at as i64 - 5) as i32).to_le_bytes());
        code
    }

    pub(super) unsafe fn install(base: usize) -> Placed {
        let code: [(usize, &[u8]); 4] =
            [(PICK, &PICK_CODE), (FACTORS, &FACTORS_CODE), (SETTING, &SETTING_CODE), (TREES, &TREES_CODE)];
        // SAFETY: inside the image of this build.
        if let Some(&(at, _)) = code.iter().find(|&&(at, bytes)| !unsafe { holds(base + at, bytes) }) {
            return Err(differs(at));
        }
        // SAFETY: as above.
        if let Some(&at) = PICK_CALLS.iter().find(|&&at| !unsafe { holds(base + at, &call(at, PICK)) }) {
            return Err(differs(at));
        }
        // SAFETY: as above.
        if !unsafe { holds(base + TREES_CALL, &call(TREES_CALL, TREES)) } {
            return Err(differs(TREES_CALL));
        }
        // SAFETY: as above.
        if !unsafe { holds(base + FACTORS_CALL, &call(FACTORS_CALL, FACTORS)) } {
            return Err(differs(FACTORS_CALL));
        }
        BASE.store(base as u64, Relaxed);
        for at in PICK_CALLS {
            // SAFETY: a direct call compared above; `pick` takes the same arguments.
            unsafe { larp_loader::call_site(base + at, &call(at, PICK), pick as *const () as usize) }.map_err(|e| e.to_string())?;
        }
        // SAFETY: as above; the same one argument.
        unsafe { larp_loader::call_site(base + TREES_CALL, &call(TREES_CALL, TREES), tree_quality as *const () as usize) }
            .map_err(|e| e.to_string())?;
        if cars::wanted() {
            // SAFETY: the caller's promise; the bytes are compared.
            if let Err(why) = unsafe { cars::install(base) } {
                tracing::warn!(why, "car models: left as they are");
            }
        }
        // Last: until it runs nothing is undone.
        // SAFETY: as above; the function takes nothing.
        unsafe { larp_loader::call_site(base + FACTORS_CALL, &call(FACTORS_CALL, FACTORS), factors as *const () as usize) }
            .map_err(|e| e.to_string())
    }
}

/// Logs the constant heap's fewest free units once a minute: when none is left the game writes
/// over what others use, and freezes or loses the card.
fn watch_constants(base: usize) {
    /// The byte set once the heap is made.
    const MADE: usize = 0x760_E1E0;
    /// Its bitmap (a set bit is a free unit of 16 bytes), that one's 32-bit words, and the units.
    const BITMAP: usize = 0x760_E170;
    const WORDS: usize = 0x760_E178;
    const UNITS: usize = 0x760_E17C;
    let watch = move || {
        let (mut least, mut looks) = (u32::MAX, 0u32);
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            // SAFETY: words of the image, written once by the game before the byte is.
            let (made, bitmap, words, units) = unsafe {
                (
                    ((base + MADE) as *const u8).read_volatile(),
                    ((base + BITMAP) as *const usize).read_volatile(),
                    ((base + WORDS) as *const u32).read_volatile(),
                    ((base + UNITS) as *const u32).read_volatile(),
                )
            };
            // (More words than a heap under 2 GiB has: not what this is for.)
            if made == 0 || bitmap == 0 || !(1..=1 << 22).contains(&words) || units == 0 {
                continue;
            }
            // SAFETY: the bitmap is made once and never given back; the game changes it with locked
            // instructions.
            let bits = unsafe { std::slice::from_raw_parts(bitmap as *const std::sync::atomic::AtomicU32, words as usize) };
            least = least.min(bits.iter().map(|w| w.load(Relaxed).count_ones()).sum());
            looks += 1;
            if looks == 60 {
                let free = format!("{:.1}%", 100.0 * f64::from(least) / f64::from(units));
                tracing::info!(free, units, "constant heap: the least that was free in the last minute");
                (least, looks) = (u32::MAX, 0);
            }
        }
    };
    if let Err(error) = std::thread::Builder::new().name("moonshine-constants".into()).spawn(watch) {
        tracing::warn!(%error, "constant heap: not watched");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_is_undone_where_it_cuts() {
        assert_eq!([0.5, 0.25, 1.0, 2.0, 0.0, f32::NAN].map(big::undo), [2.0, 4.0, 1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn trees_keep_the_games_factor_at_1x_and_all_have_a_stand_in_past_it() {
        assert_eq!(big::trees([1.0, 3.0], 1.0, 1.0), [1.0, 3.0]);
        assert_eq!(big::trees([1.0, 3.0], 2.0, 1.0), [1.0, 0.0]);
        assert_eq!(big::trees([1.5, 0.0], 3.0, 1.0), [1.5, 0.0]);
        assert_eq!(big::trees([1.0, 3.0], 1.0, 2.0), [2.0, 3.0]);
        // (The frame's distances have the 2x in them.)
        assert_eq!([big::by(true, 1.0, 2.0), big::by(false, 1.0, 2.0), big::by(true, 2.0, 1.0), big::by(false, 2.0, 1.0)], [1.0, 0.5, 2.0, 1.0]);
    }

    #[test]
    fn a_setting_the_start_took_back_is_put_in_again() {
        assert_eq!(big::lost(1.0, 0.5), Some(0.5));
        for (held, applied) in [(0.5, 0.5), (1.0, 1.0), (0.5, 1.0), (0.75, 0.5), (1.0, 0.0), (1.0, f32::NAN)] {
            assert_eq!(big::lost(held, applied), None, "{held} {applied}");
        }
    }

    #[test]
    fn alignments_and_places_are_the_games() {
        use frame_heap::{bump, lcm};
        assert_eq!([lcm(16, 256), lcm(0x30, 16), lcm(0x30, 64), lcm(12, 8), lcm(0, 8), lcm(8, 0)], [Some(256), Some(0x30), Some(192), Some(24), None, None]);
        let state = AtomicU64::new(1000 << 32 | 10);
        assert_eq!(bump(&state, 100, false, 4, 16), Some(12), "12 + 4 is on 16");
        assert_eq!(state.load(Relaxed), 1000 << 32 | 112);
        assert_eq!(bump(&state, 100, true, 0, 256), Some(768));
        assert_eq!(state.load(Relaxed), 768 << 32 | 112);
        assert_eq!(bump(&state, 700, false, 0, 16), None);
        assert_eq!(bump(&state, 700, true, 0, 16), None);
        assert_eq!(state.load(Relaxed), 768 << 32 | 112);
    }

    #[test]
    fn a_far_corner_lies_on_the_far_plane() {
        let c = [-3805.496_f32, -6096.4756, 2592.5566];
        let camera = [0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, c[1], -c[0], -c[2], 1.0];
        let projection = [1.218_750_1, 0.0, 0.0, 0.0, 0.0, 2.166_667, 0.0, 0.0, 0.0, 0.0, -1.000_005, -1.0, 0.0, 0.0, -0.050_000_25, 0.0];
        let viewport = [208.0, 0.0, 0.0, 0.0, 0.0, -120.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 208.0, 120.0, 0.0, 1.0];
        let p = projection.map(f64::from);
        let z = p[14] / (p[11] - p[10]);
        for (x, y, nx, ny) in [(0.0, 0.0, -1.0, 1.0), (416.0, 0.0, 1.0, 1.0), (416.0, 240.0, 1.0, -1.0)] {
            let seen = [nx * -z / p[0], ny * -z / p[5], z];
            let want = [f64::from(c[0]) + seen[1], f64::from(c[1]) - seen[0], f64::from(c[2]) + seen[2]];
            let got = cull::far_point([camera, projection, viewport], x, y).unwrap();
            assert!((0..3).all(|k| (f64::from(got[k]) - want[k]).abs() < 0.01), "{got:?} {want:?}");
        }
        assert_eq!(cull::far_point([camera, [0.0; 16], viewport], 0.0, 0.0), None);
    }

    /// Runs the stub as the lock does: the way it left (1 slow, 2 acquired) and the times left.
    fn spin(stub: usize, lock: &AtomicU64, want: u64, count: u32) -> (u64, u32) {
        let (way, left): (u64, u64);
        // SAFETY: the stub changes RAX, R14, EBP and the flags, and leaves to code that returns.
        unsafe {
            std::arch::asm!(
                "push rbp", "mov ebp, {count:e}", "call {stub}", "mov {left}, rbp", "pop rbp",
                stub = in(reg) stub, count = in(reg) count, left = out(reg) left,
                in("rsi") lock.as_ptr(), in("r15") want, out("rax") way, out("r14") _,
            );
        }
        (way, left as u32)
    }

    #[test]
    fn the_lock_is_taken_when_free_and_left_alone_when_not() {
        let way = |n: u8| code_page(&[0xB8, n, 0, 0, 0, 0xC3]).unwrap();
        let stub = code_page(&spin_code(way(1), way(2))).unwrap();
        let (held, want) = (9 << 32 | 1, 7 << 32 | 1);
        let lock = AtomicU64::new(FREE);
        assert_eq!((spin(stub, &lock, want, 1000), lock.load(Relaxed)), ((2, 1000), want));
        lock.store(held, Relaxed);
        for count in [0, 1, 1000, 100_000] {
            assert_eq!((spin(stub, &lock, want, count), lock.load(Relaxed)), ((1, 0), held));
        }
    }

    #[test]
    fn the_paused_pop_gives_what_the_games_does() {
        #[repr(C)]
        struct Queue {
            push: u32,
            pop: u32,
            ready: [u32; 2048],
            jobs: [u64; 2048],
        }
        let mut found = [Vec::new(), Vec::new()];
        for (code, found) in [POP, pop_paused()].iter().zip(&mut found) {
            // SAFETY: the leaf takes the queue in RCX.
            let pop: extern "win64" fn(*mut Queue) -> u64 = unsafe { std::mem::transmute(code_page(code).unwrap()) };
            // Three jobs from place 2,046 on, over the end.
            let mut q = Box::new(Queue { push: 2049, pop: 2046, ready: std::array::from_fn(|i| i as u32), jobs: [0; 2048] });
            for n in 2046..2049u32 {
                q.ready[n as usize % 2048] = n + 1;
                q.jobs[n as usize % 2048] = u64::from(n) * 7;
            }
            q.ready[1] = 2049;
            found.extend((0..4).map(|_| pop(&mut *q)));
            found.extend([q.pop, q.ready[2046], q.ready[0]].map(u64::from));
        }
        assert_eq!(found[0][..4], [2046 * 7, 2047 * 7, 2048 * 7, 0]);
        assert_eq!(found[0], found[1]);
    }

    #[test]
    fn the_mark_is_set_once_and_the_same() {
        let mark = |code: &[u8; 96], id: u32, times: u32| {
            // 503 rows of 160 bytes, each with its bits at +0x58: row id % 503, bit id / 503.
            let mut bits = vec![0u32; 600];
            let mut entries = vec![0u64; 20 * 503];
            for e in 0..503 {
                entries[e * 20 + 11] = bits.as_mut_ptr() as u64 + e as u64 * 4;
            }
            // SAFETY: the leaf reads the table in RCX by the id in EDX and writes one of the bits.
            let f: extern "win64" fn(*mut u64, u32) = unsafe { std::mem::transmute(code_page(code).unwrap()) };
            (0..times).for_each(|_| f(entries.as_mut_ptr(), id));
            bits
        };
        for id in [0, 1, 31, 32, 500, 502, 503, 504, 9999] {
            let game = mark(&MARK, id, 1);
            assert_eq!(game.iter().map(|w| w.count_ones()).sum::<u32>(), 1, "{id}");
            assert_eq!(game, mark(&MARK_TESTED, id, 2), "{id}");
        }
    }

    #[test]
    fn moved_code_goes_where_it_went() {
        let call = |code: &[u8], at: usize| at + 5 + i32::from_le_bytes(code[at + 1..at + 5].try_into().unwrap()) as usize;
        assert_eq!(call(&WORKER, 9), call(&IDLE_FIRST, 14), "the linked queue's pop");
        assert_eq!(28 + 13, 41, "to `mov rbx, rax`, as after its own queue's");
        assert_eq!(WORKER[41..44], [0x48, 0x89, 0xc3]);
        // Both ways to the record that is not there, and back to the load after it.
        assert_eq!(FETCH_AT + 13 + 0x59, ABSENT_AT);
        assert_eq!(FETCH_AT + 17 + 0x55, ABSENT_AT);
        assert_eq!(ABSENT_AT + 4 - (0x100 - 0xa7) - FETCH_AT, 17);
        assert_eq!(ABSENT_AT + 4 - (0x100 - 0xaa) - FETCH_AT, 20);
        assert_eq!(guards::bounds(0x1000), 0x1070);
        assert_eq!(guards::bounds(0) % 16, 0);
    }
}
