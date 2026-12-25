//! Moonshine: where every thread of the process is while a submission waits
//! long for the translators (with [`super::stall`]; `LARP_SIGHT=1`; off by default since 1.8, as
//! stopping the threads to look can itself make a frame late).
//!
//! [`super::stall`] showed all translators at work and none of them running.
//! Which call they stand in, and which thread keeps them there, only their
//! stacks tell. A thread of its own looks every other millisecond whether a
//! submission has waited [`LONG_MS`]; then it stops each thread for the
//! microseconds a copy of its stack takes, lets it go, and walks the copy.
//! Nothing is allocated, locked or logged while a thread stands still: it may
//! hold the lock that would need. At most [`MOST`] looks in a run.
//!
//! The layer's own places are logged as `core+rva`, for `moonshine_core.pdb`.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Diagnostics::Debug::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
    GetModuleHandleW,
};
use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, OpenThread, ResumeThread, SetThreadPriority, SuspendThread,
    THREAD_GET_CONTEXT, THREAD_PRIORITY_TIME_CRITICAL, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

const LONG_MS: u64 = 15;
const EVERY_MS: u64 = 1_500;
const MOST: u32 = 60;
/// Five looks in a row that took this long are the last.
const TOO_LONG_US: u64 = 40_000;
/// The threads that are no translators get this long together; each look
/// begins where the one before it ended.
const OTHERS_US: u64 = 10_000;
const LOADING_S: u64 = 60;
const FRAMES: usize = 40;
/// Of a stack at most this is copied; zeroes behind it, for a walk that
/// steps past the end.
const COPY: usize = 96 << 10;
const BEHIND: usize = 1 << 20;
/// What [`stack_of`] needs to copy into.
pub(super) const COPY_WORDS: usize = (COPY + BEHIND) / 16;

/// When the submission that waits now began to, in ms; 0: none does.
static SINCE: AtomicU64 = AtomicU64::new(0);
/// The thread it waits on: the one that submits.
static WAITER: AtomicU64 = AtomicU64::new(0);

/// A submission waits while this lives.
pub(super) struct Waiting(());

impl Waiting {
    pub(super) fn begin() -> Self {
        // SAFETY: no arguments.
        WAITER.store(u64::from(unsafe { GetCurrentThreadId() }), Relaxed);
        SINCE.store(crate::host::now_ms().max(1), Relaxed);
        Self(())
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        SINCE.store(0, Relaxed);
    }
}

/// The translators' ids, by slot.
pub(super) static TRANSLATORS: [AtomicU64; super::MOST_THREADS] = [const { AtomicU64::new(0) }; super::MOST_THREADS];

pub(super) fn translator(slot: usize) {
    // SAFETY: no arguments.
    TRANSLATORS[slot].store(u64::from(unsafe { GetCurrentThreadId() }), Relaxed);
}

pub(super) fn start() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        if super::stall::on() && std::env::var("LARP_SIGHT").is_ok_and(|v| v.trim() == "1") {
            let _ = std::thread::Builder::new().name("moonshine-sight".into()).spawn(watch);
        }
    });
}

fn watch() {
    let mut looks = 0;
    let mut slow = 0;
    // The first world's load has long waits of its own, and is not what
    // this looks for.
    std::thread::sleep(Duration::from_secs(LOADING_S));
    // A thread is only read once it has been made to stop: this one must not
    // wait for a processor in between.
    // SAFETY: this thread's own priority.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
    let mut stack = vec![0u128; (COPY + BEHIND) / 16].into_boxed_slice();
    let mut next = 0;
    while looks < MOST {
        std::thread::sleep(Duration::from_millis(2));
        let (since, now) = (SINCE.load(Relaxed), crate::host::now_ms());
        if since == 0 || now < since + LONG_MS || now < next {
            continue;
        }
        next = now + EVERY_MS;
        looks += 1;
        slow = if look(looks, now - since, since, &mut stack) > TOO_LONG_US { slow + 1 } else { 0 };
        if slow == 5 {
            tracing::info!("sight: looks take too long on this PC; no more of them");
            return;
        }
    }
    tracing::info!(looks, "sight: enough looks for this run");
}

/// `CONTEXT` wants sixteen.
#[repr(C, align(16))]
struct Context(CONTEXT);

fn look(number: u32, waited: u64, since: u64, stack: &mut [u128]) -> u64 {
    let began = std::time::Instant::now();
    let ours: Vec<u32> = TRANSLATORS.iter().map(|t| t.load(Relaxed) as u32).filter(|&t| t != 0).collect();
    let mut others = threads();
    // SAFETY: no arguments.
    let me = unsafe { GetCurrentThreadId() };
    others.retain(|t| *t != me && !ours.contains(t));
    static FROM: AtomicU64 = AtomicU64::new(0);
    let from = FROM.load(Relaxed) as usize % others.len().max(1);
    others.rotate_left(from);
    // Who waits is known to; it comes first all the same, as a check.
    let waiter = WAITER.load(Relaxed) as u32;
    if let Some(i) = others.iter().position(|&t| t == waiter) {
        others.swap(0, i);
    }
    let mut found: Vec<(bool, u32, Vec<usize>)> = Vec::with_capacity(ours.len() + others.len());
    let mut translators_took = 0;
    for (translator, tid) in ours.iter().map(|&t| (true, t)).chain(others.iter().map(|&t| (false, t))) {
        if !translator {
            if began.elapsed().as_micros() as u64 > translators_took + OTHERS_US {
                break;
            }
            FROM.fetch_add(1, Relaxed);
        }
        if let Some(at) = stack_of(tid, stack) {
            found.push((translator, tid, at));
        }
        if translator {
            translators_took = began.elapsed().as_micros() as u64;
        }
    }
    let took_us = began.elapsed().as_micros() as u64;
    // Over meanwhile: what was seen last is not of the wait.
    let still = SINCE.load(Relaxed) == since;
    let mut names = Names::new();
    let mut groups: BTreeMap<(bool, Vec<usize>), Vec<u32>> = BTreeMap::new();
    let mut idle = 0;
    for (translator, tid, at) in found {
        if translator || at.iter().any(|&a| names.is_core(a)) {
            groups.entry((!translator, at)).or_default().push(tid);
        } else {
            idle += 1;
        }
    }
    tracing::info!(number, waited_ms = waited, still, took_us, translators_took, groups = groups.len(), no_core_frames = idle, "sight: a look at a long wait");
    for ((other, at), tids) in groups {
        let mut line = String::new();
        for &a in at.iter().take(26) {
            let _ = write!(line, "{} ", names.of(a));
        }
        let who = if other { "other" } else { "translator" };
        tracing::info!(number, who, threads = tids.len(), tid = tids[0], "sight: {line}");
    }
    took_us
}

fn threads() -> Vec<u32> {
    let mut all = Vec::with_capacity(512);
    // SAFETY: a snapshot of our own making, closed here; a sized entry.
    unsafe {
        let me = GetCurrentProcessId();
        let shot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut more = Thread32First(shot, &mut entry);
        while more != 0 {
            if entry.th32OwnerProcessID == me {
                all.push(entry.th32ThreadID);
            }
            more = Thread32Next(shot, &mut entry);
        }
        CloseHandle(shot);
    }
    all
}

/// The return addresses on a thread's stack, innermost first.
pub(super) fn stack_of(tid: u32, copy: &mut [u128]) -> Option<Vec<usize>> {
    // SAFETY: the thread stands still while its context and stack are read,
    // from its stack pointer to the end of the committed pages it lies in;
    // it always runs again. Nothing here allocates until it does.
    let (mut context, len, from) = unsafe {
        let thread = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, tid);
        if thread.is_null() {
            return None;
        }
        if SuspendThread(thread) == u32::MAX {
            CloseHandle(thread);
            return None;
        }
        let mut context: Context = std::mem::zeroed();
        context.0.ContextFlags = CONTEXT_FULL_AMD64;
        let mut read = None;
        if GetThreadContext(thread, &mut context.0) != 0 {
            let from = context.0.Rsp as usize & !15;
            let mut pages: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            if VirtualQuery(from as *const _, &mut pages, size_of::<MEMORY_BASIC_INFORMATION>()) != 0 && pages.Protect & 0x104 == 4 {
                let end = pages.BaseAddress as usize + pages.RegionSize;
                let len = (end - from).min(COPY);
                std::ptr::copy_nonoverlapping(from as *const u8, copy.as_mut_ptr().cast::<u8>(), len);
                read = Some((len, from));
            }
        }
        ResumeThread(thread);
        CloseHandle(thread);
        let (len, from) = read?;
        (context, len, from)
    };
    let words = len / 8;
    let to = copy.as_mut_ptr() as usize;
    // SAFETY: the words copied, in a buffer of ours.
    let all = unsafe { std::slice::from_raw_parts_mut(copy.as_mut_ptr().cast::<u64>(), copy.len() * 2) };
    all[words..].iter_mut().take(4096).for_each(|w| *w = 0);
    // Pointers into the stack become pointers into the copy.
    let moved = |w: u64| if (from..from + len).contains(&(w as usize)) { w - from as u64 + to as u64 } else { w };
    all[..words].iter_mut().for_each(|w| *w = moved(*w));
    let c = &mut context.0;
    for r in [&mut c.Rsp, &mut c.Rbp, &mut c.Rbx, &mut c.Rsi, &mut c.Rdi, &mut c.R12, &mut c.R13, &mut c.R14, &mut c.R15] {
        *r = moved(*r);
    }
    let inside = |at: u64| (to..to + len.saturating_sub(64)).contains(&(at as usize));
    let mut at = Vec::with_capacity(FRAMES);
    while at.len() < FRAMES && c.Rip != 0 && inside(c.Rsp) {
        at.push(c.Rip as usize);
        let mut base = 0u64;
        // SAFETY: a lookup by value; the walk reads the copy alone, as its
        // stack and frame registers were just seen to lie in it, and there is
        // [`BEHIND`] behind it for one more frame.
        unsafe {
            let entry = RtlLookupFunctionEntry(c.Rip, &mut base, std::ptr::null_mut());
            if entry.is_null() {
                // A leaf, or code no table tells of.
                c.Rip = *(c.Rsp as *const u64);
                c.Rsp += 8;
                continue;
            }
            // (The third word of an entry: its unwind data; there the fourth
            // byte's low half: the frame register, 0 for none.)
            let data = *entry.cast::<u32>().add(2);
            if data & 1 == 0 {
                let frame = *((base + u64::from(data) + 3) as *const u8) & 15;
                if frame != 0 && !inside(*(&raw const c.Rax).add(usize::from(frame))) {
                    break;
                }
            }
            let (mut handler, mut established) = (std::ptr::null_mut(), 0u64);
            RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, c.Rip, entry, c, &mut handler, &mut established, std::ptr::null_mut());
        }
    }
    Some(at)
}

pub(super) struct Names {
    core: usize,
    core_end: usize,
    modules: BTreeMap<usize, (String, Vec<(u32, String)>)>,
}

impl Names {
    pub(super) fn new() -> Self {
        // SAFETY: the process's own image, always loaded.
        let core = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
        Self { core, core_end: core + image_size(core), modules: BTreeMap::new() }
    }

    fn is_core(&self, at: usize) -> bool {
        (self.core..self.core_end).contains(&at)
    }

    pub(super) fn of(&mut self, at: usize) -> String {
        if self.is_core(at) {
            return format!("core+{:x}", at - self.core);
        }
        let mut module = std::ptr::null_mut();
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        // SAFETY: an address, not a name, by the flags.
        if unsafe { GetModuleHandleExW(flags, at as *const u16, &mut module) } == 0 || module.is_null() {
            return format!("{at:x}");
        }
        let base = module as usize;
        let (name, exports) = self.modules.entry(base).or_insert_with(|| {
            let mut path = [0u16; 512];
            // SAFETY: a buffer of the length told.
            let n = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), 512) } as usize;
            let path = String::from_utf16_lossy(&path[..n]);
            let name = path.rsplit('\\').next().unwrap_or("").trim_end_matches(".dll").to_owned();
            (name, exports(base))
        });
        let rva = (at - base) as u32;
        match exports.partition_point(|e| e.0 <= rva).checked_sub(1).map(|i| &exports[i]) {
            Some((from, export)) => format!("{name}!{export}+{:x}", rva - from),
            None => format!("{name}+{rva:x}"),
        }
    }
}

/// # Safety
/// `at` lies in a loaded image's headers or data.
unsafe fn dword(at: usize) -> u32 {
    // SAFETY: the caller's.
    unsafe { (at as *const u32).read_unaligned() }
}

fn image_size(base: usize) -> usize {
    // SAFETY: a loaded image's headers.
    unsafe { dword(base + dword(base + 0x3c) as usize + 0x50) as usize }
}

/// The names a module exports, by place.
fn exports(base: usize) -> Vec<(u32, String)> {
    let mut all = Vec::new();
    // SAFETY: the export directory of a loaded 64-bit image and what it names.
    unsafe {
        let directory = dword(base + dword(base + 0x3c) as usize + 0x88) as usize;
        if directory == 0 {
            return all;
        }
        let d = base + directory;
        let count = dword(d + 24) as usize;
        let (places, names, ordinals) = (base + dword(d + 28) as usize, base + dword(d + 32) as usize, base + dword(d + 36) as usize);
        for i in 0..count.min(20_000) {
            let name = std::ffi::CStr::from_ptr((base + dword(names + i * 4) as usize) as *const _);
            let ordinal = ((ordinals + i * 2) as *const u16).read_unaligned();
            all.push((dword(places + usize::from(ordinal) * 4), name.to_string_lossy().into_owned()));
        }
    }
    all.sort_unstable();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_thread_is_seen_where_it_waits_and_goes_on() {
        let (told, tid) = std::sync::mpsc::channel();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            // SAFETY: no arguments.
            told.send(unsafe { GetCurrentThreadId() }).unwrap();
            wait.recv().unwrap();
        });
        let tid = tid.recv().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let mut copy = vec![0u128; (COPY + BEHIND) / 16];
        let mut names = Names::new();
        let at = stack_of(tid, &mut copy).unwrap();
        let line: Vec<String> = at.iter().map(|&a| names.of(a)).collect();
        assert!(line[0].starts_with("ntdll!"), "{line:?}");
        assert!(line.iter().any(|n| n.starts_with("core+")), "{line:?}");
        go.send(()).unwrap();
        thread.join().unwrap();
    }
}
