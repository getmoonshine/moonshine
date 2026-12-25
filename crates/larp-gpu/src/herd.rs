//! Moonshine: the graphics driver's shader rebuilds kept in a corner of the processor.
//!
//! In a minute at the player's corner (3.3, `crate::hot`, RTX 5060, driver 621.47) the
//! runtime's twelve `D3D Background Thread`s used 4.4 processors' worth of cycles, in the
//! driver's shader compiler (nvgpucomp64.dll), beside a game and layer that used 14 of 24.
//! D3D12 can stop that work, in Windows' Developer Mode alone
//! (`crate::host::apply_background_mode`). They are threads of this process, though:
//! `LARP_HERD` (on unless `0` since 3.13) lets them run on one or two cores only, after everything else. What they
//! make comes later, nothing is left out.
//!
//! `LARP_HERD_TEST=1` does it in turns (`crate::lab`), off by default. `herd:` lines say
//! how many processors' worth the threads used, held and free.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessAffinityMask, GetThreadPriority, OpenThread, SetThreadAffinityMask,
    SetThreadPriority, THREAD_PRIORITY_IDLE, THREAD_QUERY_INFORMATION, THREAD_SET_INFORMATION,
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
    fn GetThreadDescription(thread: HANDLE, name: *mut *mut u16) -> i32;
    fn LocalFree(at: *mut u16) -> *mut u16;
}

const NAME: &str = "D3D Background Thread";
const LOOK: Duration = Duration::from_millis(100);
const LIST: Duration = Duration::from_secs(5);
const SAY: Duration = Duration::from_secs(15);

fn asked(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.trim() == "1")
}

pub(crate) fn testing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked("LARP_HERD_TEST"))
}

/// The processors the threads may use of `all`: the last eighth, two to four of them.
fn corner(all: usize) -> usize {
    let many = (all.count_ones() / 8 & !1).clamp(2, 4);
    let mut left = all;
    while left.count_ones() > many {
        left &= left - 1;
    }
    left
}

struct Thread {
    handle: HANDLE,
    cycles: u64,
    /// Its own processors and priority, while it is held.
    was: Option<(usize, i32)>,
}

pub(crate) fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if (testing() || std::env::var("LARP_HERD").map_or(true, |v| v.trim() != "0"))
            && let Err(error) = std::thread::Builder::new().name("moonshine-herd".into()).spawn(watch)
        {
            tracing::warn!(%error, "herd: no thread");
        }
    });
}

/// The runtime's background threads not known yet.
fn find(known: &mut HashMap<u32, Thread>) {
    // SAFETY: a snapshot of our own making, closed here; a sized entry; handles kept or closed.
    unsafe {
        let me = GetCurrentProcessId();
        let shot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut more = Thread32First(shot, &mut entry);
        while more != 0 {
            let id = entry.th32ThreadID;
            if entry.th32OwnerProcessID == me && !known.contains_key(&id) {
                let handle = OpenThread(THREAD_SET_INFORMATION | THREAD_QUERY_INFORMATION, 0, id);
                let mut at = std::ptr::null_mut();
                let mut ours = false;
                if !handle.is_null() && GetThreadDescription(handle, &mut at) >= 0 && !at.is_null() {
                    let len = (0..200).take_while(|&i| *at.add(i) != 0).count();
                    ours = String::from_utf16_lossy(std::slice::from_raw_parts(at, len)).starts_with(NAME);
                    LocalFree(at);
                }
                if ours {
                    let mut cycles = 0;
                    QueryThreadCycleTime(handle, &mut cycles);
                    known.insert(id, Thread { handle, cycles, was: None });
                } else if !handle.is_null() {
                    CloseHandle(handle);
                }
            }
            more = Thread32Next(shot, &mut entry);
        }
        CloseHandle(shot);
    }
}

fn watch() {
    let (mut all, mut system) = (0, 0);
    // SAFETY: this process's own masks.
    unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut all, &mut system) };
    // (More than one group of processors, or too few to spare any.)
    if all.count_ones() < 8 {
        tracing::info!(processors = all.count_ones(), "herd: left alone on this processor");
        return;
    }
    let corner = corner(all);
    tracing::info!(processors = all.count_ones(), corner = format_args!("{corner:#x}"), turns = testing(),
        "herd: the driver's background threads are kept to a corner (LARP_HERD, LARP_HERD_TEST)");
    let mut known: HashMap<u32, Thread> = HashMap::new();
    let (mut listed, mut said, mut last) = (None::<Instant>, Instant::now(), Instant::now());
    // Free, held: cycles, and seconds.
    let mut used = [(0u64, 0.0f64); 2];
    loop {
        std::thread::sleep(LOOK);
        if listed.is_none_or(|t| t.elapsed() > LIST) {
            find(&mut known);
            listed = Some(Instant::now());
        }
        let hold = !testing() || crate::lab::on(crate::lab::Idea::Herd);
        let (mut held, mut refused) = (false, 0);
        let mut sum = 0;
        for t in known.values_mut() {
            held |= t.was.is_some();
            let mut now = 0;
            // SAFETY: a live handle of ours to a thread of this process.
            unsafe {
                if QueryThreadCycleTime(t.handle, &mut now) != 0 {
                    sum += now.saturating_sub(t.cycles);
                    t.cycles = now;
                }
                match (hold, t.was) {
                    (true, None) => {
                        let priority = GetThreadPriority(t.handle);
                        let mask = SetThreadAffinityMask(t.handle, corner);
                        if mask != 0 {
                            t.was = Some((mask, priority));
                            SetThreadPriority(t.handle, THREAD_PRIORITY_IDLE);
                        } else {
                            refused += 1;
                        }
                    }
                    (false, Some((mask, priority))) => {
                        SetThreadAffinityMask(t.handle, mask);
                        SetThreadPriority(t.handle, priority);
                        t.was = None;
                    }
                    _ => {}
                }
            }
        }
        let side = &mut used[usize::from(held)];
        side.0 += sum;
        side.1 += last.elapsed().as_secs_f64();
        last = Instant::now();
        if said.elapsed() > SAY {
            said = Instant::now();
            let rate = |(cycles, seconds): (u64, f64)| {
                if seconds > 0.5 { format!("{:.2}", cycles as f64 / seconds / 1e9) } else { "-".to_owned() }
            };
            tracing::info!(threads = known.len(), refused, free_gcycles = rate(used[0]), held_gcycles = rate(used[1]),
                "herd: billions of cycles a second the driver's background threads used, free and held");
            used = [(0, 0.0); 2];
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_corner_is_the_last_processors() {
        for (all, corner) in [(0xff_ffff, 0xc0_0000), (0xffff, 0xc000), (0xff, 0xc0), (0xffff_ffff, 0xf000_0000), (0x5555, 0x5000)] {
            assert_eq!(super::corner(all), corner, "{all:#x}");
        }
        assert_eq!(super::corner(usize::MAX).count_ones(), 4);
    }
}
