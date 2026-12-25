//! Moonshine: `LARP_HOT=1`, off by default: which code keeps the processor busy.
//!
//! After a minute in the world, for [`FOR_S`] seconds: about every [`EVERY_MS`] each thread
//! that has used its processor since the last look is stopped for the microseconds it takes
//! to read where it is, and the cycles it used are put down to that place. The sums go to
//! `%APPDATA%\app.moonshine.launcher\hot-spots.txt`: threads by name, then places as
//! `module+rva` (`moonshine_core.pdb` and the game's own function table name them).
//! Nothing is allocated, locked or logged while a thread stands still.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Once, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
};
use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, OpenThread, ResumeThread, SetThreadPriority, SuspendThread,
    THREAD_GET_CONTEXT, THREAD_PRIORITY_HIGHEST, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

const AFTER_US: u64 = 60_000_000;
const FOR_S: u64 = 60;
const EVERY_MS: u64 = 2;
const WORLD: u64 = 2000;
/// A thread that used fewer cycles than this since the last look stood still.
const RAN: u64 = 40_000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
    fn GetThreadDescription(thread: HANDLE, name: *mut *mut u16) -> i32;
    fn LocalFree(at: *mut u16) -> *mut u16;
}

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_HOT").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("hot: the busiest code is looked for after a minute in the world (LARP_HOT=1)");
        }
        on
    })
}

static LOOKING: AtomicBool = AtomicBool::new(false);
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// A frame was presented `us` after the last, with `draws`.
pub(crate) fn frame(us: u32, draws: u64) {
    static WORLD_US: AtomicU64 = AtomicU64::new(0);
    static BEGUN: Once = Once::new();
    if !asked() {
        return;
    }
    if LOOKING.load(Relaxed) {
        FRAMES.fetch_add(1, Relaxed);
    }
    if draws < WORLD || WORLD_US.fetch_add(u64::from(us.min(500_000)), Relaxed) < AFTER_US {
        return;
    }
    BEGUN.call_once(|| {
        if let Err(error) = std::thread::Builder::new().name("moonshine-hot".into()).spawn(look) {
            tracing::warn!(%error, "hot: no thread");
        }
    });
}

/// `CONTEXT` wants sixteen.
#[repr(C, align(16))]
struct Context(CONTEXT);

struct Thread {
    handle: HANDLE,
    name: String,
    cycles: u64,
    used: u64,
}

impl Drop for Thread {
    fn drop(&mut self) {
        // SAFETY: a handle of ours.
        unsafe { CloseHandle(self.handle) };
    }
}

fn cycles(thread: HANDLE) -> Option<u64> {
    let mut n = 0;
    // SAFETY: a live handle.
    (unsafe { QueryThreadCycleTime(thread, &mut n) } != 0).then_some(n)
}

/// The process's threads now, but this one: those known are kept, new ones opened.
fn threads(known: &mut HashMap<u32, Thread>) {
    // SAFETY: a snapshot of our own making, closed here; a sized entry; handles kept or closed.
    unsafe {
        let (process, me) = (GetCurrentProcessId(), GetCurrentThreadId());
        let shot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut more = Thread32First(shot, &mut entry);
        while more != 0 {
            let id = entry.th32ThreadID;
            if entry.th32OwnerProcessID == process && id != me && !known.contains_key(&id) {
                let handle = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, id);
                if !handle.is_null() {
                    let mut at = std::ptr::null_mut();
                    let mut name = String::new();
                    if GetThreadDescription(handle, &mut at) >= 0 && !at.is_null() {
                        let len = (0..200).take_while(|&i| *at.add(i) != 0).count();
                        name = String::from_utf16_lossy(std::slice::from_raw_parts(at, len));
                        LocalFree(at);
                    }
                    known.insert(id, Thread { handle, name, cycles: cycles(handle).unwrap_or(0), used: 0 });
                }
            }
            more = Thread32Next(shot, &mut entry);
        }
        CloseHandle(shot);
    }
}

/// Where a thread is.
fn place(thread: HANDLE) -> Option<u64> {
    // SAFETY: the thread stands still while its context is read, and always runs again.
    unsafe {
        if SuspendThread(thread) == u32::MAX {
            return None;
        }
        let mut context: Context = std::mem::zeroed();
        context.0.ContextFlags = CONTEXT_CONTROL_AMD64;
        let got = GetThreadContext(thread, &mut context.0) != 0;
        ResumeThread(thread);
        got.then_some(context.0.Rip)
    }
}

/// The module or mapped image an address lies in, and where that begins.
fn module(at: u64, seen: &mut HashMap<u64, (String, u64)>) -> (String, u64) {
    seen.entry(at >> 12).or_insert_with(|| {
        // SAFETY: plain queries by address; the buffer's length is given.
        unsafe {
            let mut handle = std::ptr::null_mut();
            let how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
            if GetModuleHandleExW(how, at as *const u16, &mut handle) != 0 {
                let mut name = [0u16; 512];
                let len = GetModuleFileNameW(handle, name.as_mut_ptr(), 512) as usize;
                let path = String::from_utf16_lossy(&name[..len]);
                return (path.rsplit('\\').next().unwrap_or("?").to_owned(), handle as u64);
            }
            // The game's image is mapped by the layer: known by where its memory begins.
            let mut about: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            VirtualQuery(at as *const _, &mut about, size_of_val(&about));
            ("mapped".to_owned(), about.AllocationBase as u64)
        }
    }).clone()
}

fn look() {
    // SAFETY: this thread's own priority.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut known = HashMap::new();
    let mut places: HashMap<u64, [u64; 2]> = HashMap::with_capacity(1 << 17);
    let (began, mut listed) = (Instant::now(), None::<Instant>);
    let mut looks = 0u64;
    LOOKING.store(true, Relaxed);
    while began.elapsed() < Duration::from_secs(FOR_S) {
        if listed.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            threads(&mut known);
            listed = Some(Instant::now());
        }
        looks += 1;
        known.retain(|_, t| {
            let Some(now) = cycles(t.handle) else { return true };
            let used = now.saturating_sub(t.cycles);
            t.cycles = now;
            t.used += used;
            if used >= RAN && let Some(at) = place(t.handle) {
                let sum = places.entry(at).or_default();
                sum[0] += used;
                sum[1] += 1;
            }
            true
        });
        std::thread::sleep(Duration::from_millis(EVERY_MS));
    }
    LOOKING.store(false, Relaxed);
    let (seconds, frames) = (began.elapsed().as_secs_f64(), FRAMES.load(Relaxed));
    match save(&known, &places, seconds, frames, looks) {
        Ok(file) => tracing::info!(file = %file.display(), frames, looks, places = places.len(), "hot: done, the game can be closed"),
        Err(error) => tracing::warn!(%error, "hot: not saved"),
    }
}

fn save(
    threads: &HashMap<u32, Thread>, places: &HashMap<u64, [u64; 2]>, seconds: f64, frames: u64, looks: u64,
) -> std::io::Result<std::path::PathBuf> {
    let home = std::env::var_os("APPDATA").ok_or_else(|| std::io::Error::other("no APPDATA"))?;
    let folder = std::path::Path::new(&home).join("app.moonshine.launcher");
    std::fs::create_dir_all(&folder)?;
    let mut out = format!("seconds {seconds:.1} frames {frames} looks {looks}\nTHREADS (cycles, id, name)\n");
    let mut by_use: Vec<_> = threads.iter().filter(|(_, t)| t.used > 0).collect();
    by_use.sort_unstable_by_key(|(_, t)| std::cmp::Reverse(t.used));
    for (id, t) in by_use {
        let _ = writeln!(out, "{}\t{id}\t{}", t.used, t.name);
    }
    out.push_str("PLACES (cycles, times seen, module, base, rva)\n");
    let mut seen = HashMap::new();
    let mut places: Vec<_> = places.iter().collect();
    places.sort_unstable_by_key(|(_, n)| std::cmp::Reverse(n[0]));
    for (&at, [used, times]) in places {
        let (name, base) = module(at, &mut seen);
        let _ = writeln!(out, "{used}\t{times}\t{name}\t{base:x}\t{:x}", at - base);
    }
    let file = folder.join("hot-spots.txt");
    std::fs::write(&file, out)?;
    Ok(file)
}
