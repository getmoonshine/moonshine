//! Where every thread is: `LARP_STACKS=<seconds>[,<seconds>...]` prints
//! each thread's unwound stack as `module+rva` that many seconds after
//! [`dump_stacks_on_schedule`], to find what a title waits on.

use std::ffi::c_void;
use std::io::Write;

use windows_sys::Wdk::System::Threading::{
    NtQueryInformationThread, ThreadBasicInformation, ThreadQuerySetWin32StartAddress,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_FULL_AMD64, GetThreadContext,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, GetThreadDescription, OpenThread, ResumeThread,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

use crate::crash::{MAX_FRAMES, diagnostic_bytes, locate, unwind_into};

/// Reads `LARP_STACKS` and, if set, starts a thread that prints every
/// thread's stack at each listed time (seconds from now).
pub fn dump_stacks_on_schedule() {
    let Ok(list) = std::env::var("LARP_STACKS") else {
        return;
    };
    let mut times: Vec<f64> = list
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .collect();
    times.sort_by(f64::total_cmp);
    let start = std::time::Instant::now();
    std::thread::spawn(move || {
        for t in times {
            let at = std::time::Duration::from_secs_f64(t.max(0.0));
            std::thread::sleep(at.saturating_sub(start.elapsed()));
            dump_stacks();
        }
    });
}

/// `THREAD_BASIC_INFORMATION` (ntddk).
#[repr(C)]
struct BasicInfo {
    exit_status: i32,
    teb: *const usize,
    client_id: [usize; 2],
    affinity: usize,
    priority: i32,
    base_priority: i32,
}

/// `GetThreadContext` wants a 16-byte aligned context.
#[repr(C, align(16))]
struct Aligned(CONTEXT);

/// Prints every other thread's stack to stderr. Each thread is suspended
/// only while its context is read and unwound into a buffer allocated
/// beforehand (it may hold the heap lock).
pub fn dump_stacks() {
    // SAFETY: plain queries and a snapshot of this process's threads.
    let (me, process, snapshot) = unsafe {
        (
            GetCurrentThreadId(),
            GetCurrentProcessId(),
            CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0),
        )
    };
    if snapshot == INVALID_HANDLE_VALUE {
        return;
    }
    let mut ids = Vec::new();
    // SAFETY: zeroed is a valid THREADENTRY32; its size is set before use.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    // SAFETY: `snapshot` is open; `entry` is sized.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == process && entry.th32ThreadID != me {
            ids.push(entry.th32ThreadID);
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }
    // SAFETY: we opened it.
    unsafe { CloseHandle(snapshot) };
    let mut stderr = std::io::stderr();
    let _ = writeln!(stderr, "larp: stacks of {} threads", ids.len());
    let title = crate::threads::title_bounds();
    for id in ids {
        // SAFETY: opens a thread of our own process.
        let thread = unsafe {
            OpenThread(
                THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                0,
                id,
            )
        };
        if thread.is_null() {
            continue;
        }
        // SAFETY: zeroed is a valid CONTEXT.
        let mut context = Aligned(unsafe { std::mem::zeroed() });
        let (frames, (priority, base)) = frames_of(thread, &mut context);
        let _ = writeln!(
            stderr,
            "  thread {id} \"{}\" start {} priority {priority} (base {base})",
            name_of(thread),
            locate(start_of(thread))
        );
        if let Some((image, size)) = title
            && let Some(&pc) = frames.first()
            && let Some(rva) = title_frame(pc as usize, image, size)
        {
            let _ = report_title(&mut stderr, &context.0, image, rva);
        }
        if let Some((image, _)) = title
            && let Some(at) = lock_waited_for(&frames, context.0.Rsp as usize, image)
        {
            let _ = report_lock(&mut stderr, at);
        }
        for (i, pc) in frames.into_iter().enumerate() {
            let _ = writeln!(stderr, "    #{i:<2} {}", locate(pc as usize));
        }
        // SAFETY: we opened it.
        unsafe { CloseHandle(thread) };
    }
}

/// The thread's frames and its current and base scheduling priority (0-31).
fn frames_of(thread: HANDLE, context: &mut Aligned) -> (Vec<u64>, (i32, i32)) {
    let mut frames = Vec::with_capacity(MAX_FRAMES);
    let mut info: BasicInfo = BasicInfo {
        exit_status: 0,
        teb: std::ptr::null(),
        client_id: [0; 2],
        affinity: 0,
        priority: 0,
        base_priority: 0,
    };
    // SAFETY: writes `info`, whose layout and size are the system's.
    let status = unsafe {
        NtQueryInformationThread(
            thread,
            ThreadBasicInformation,
            (&raw mut info).cast(),
            size_of::<BasicInfo>() as u32,
            std::ptr::null_mut(),
        )
    };
    if status != 0 || info.teb.is_null() {
        return (frames, (0, 0));
    }
    // SAFETY: the TEB of a live thread of this process: its NT_TIB holds
    // the stack base at +8 and the stack limit at +0x10.
    let (high, low) = unsafe { (info.teb.add(1).read(), info.teb.add(2).read()) };
    context.0.ContextFlags = CONTEXT_FULL_AMD64;
    // SAFETY: suspends, reads and resumes a thread that is not this one;
    // nothing between suspend and resume allocates or takes a lock the
    // thread could hold besides the unwinder's own.
    unsafe {
        if SuspendThread(thread) == u32::MAX {
            return (frames, (info.priority, info.base_priority));
        }
        if GetThreadContext(thread, &mut context.0) != 0 {
            unwind_into(context.0, low, high, &mut frames);
        }
        ResumeThread(thread);
    }
    (frames, (info.priority, info.base_priority))
}

/// Moonshine: where the title's own locks (build 1.0.2.1) call the system's wait, and what goes through it on the way:
/// `title+0x6180` waits on the counting lock in its `rbx`, by `+0x4e7f340` and `+0x569f0`, which saves `rbx`.
const LOCK_WAIT: [usize; 3] = [0x5_6a0d, 0x4e7_f358, 0x6259];
/// From the return address of the wait to the `rbx` that `+0x569f0` saved: its 0x20 bytes, after the address itself.
const SAVED_RBX: usize = 0x28;
/// The return address lies in the system's frames' reach of the stack's top.
const REACH: usize = 0x400;

/// The lock a thread of the title waits for, if it waits for one.
fn lock_waited_for(frames: &[u64], rsp: usize, image: usize) -> Option<usize> {
    let wanted = LOCK_WAIT.map(|rva| (image + rva) as u64);
    if !frames.windows(3).any(|f| f == wanted) {
        return None;
    }
    (0..REACH / 8).map(|i| rsp + i * 8).find_map(|at| {
        let word = u64::from_ne_bytes(diagnostic_bytes::<8>(at)?);
        (word == wanted[0]).then(|| diagnostic_bytes::<8>(at + SAVED_RBX)).flatten().map(|b| u64::from_ne_bytes(b) as usize)
    })
}

/// The words about a lock: two threads that name the same one wait for the same thing.
fn report_lock(out: &mut impl Write, at: usize) -> std::io::Result<()> {
    write!(out, "    waits for the title's lock at {at:#x}:")?;
    for i in 0..10 {
        match diagnostic_bytes::<8>(at.wrapping_sub(16).wrapping_add(i * 8)) {
            Some(b) => write!(out, " {:#x}", u64::from_ne_bytes(b))?,
            None => write!(out, " ?")?,
        }
    }
    writeln!(out)
}

fn start_of(thread: HANDLE) -> usize {
    let mut start = 0usize;
    // SAFETY: writes one pointer-sized start address.
    unsafe {
        NtQueryInformationThread(
            thread,
            ThreadQuerySetWin32StartAddress,
            (&raw mut start).cast(),
            size_of::<usize>() as u32,
            std::ptr::null_mut(),
        )
    };
    start
}

fn name_of(thread: HANDLE) -> String {
    let mut name = std::ptr::null_mut();
    // SAFETY: the system allocates the string; we free it with LocalFree.
    unsafe {
        if GetThreadDescription(thread, &mut name) < 0 || name.is_null() {
            return String::new();
        }
        let len = (0..).take_while(|&i| *name.add(i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(name, len));
        LocalFree(name.cast::<c_void>());
        text
    }
}

fn title_frame(pc: usize, base: usize, size: usize) -> Option<usize> {
    pc.checked_sub(base).filter(|&rva| rva < size)
}

const GROUP_BYTES: usize = 0x510;
const SAMPLE_LIMIT: usize = 256;

#[derive(Default, Debug, PartialEq)]
struct Histogram {
    empty: usize,
    deleted: usize,
    zero: usize,
}

impl Histogram {
    fn add(&mut self, controls: [u8; 16]) {
        for byte in controls {
            match byte {
                0x80 => self.empty += 1,
                0xfe => self.deleted += 1,
                0 => self.zero += 1,
                _ => {}
            }
        }
    }
}

// The group offset register is scratch by the time a stall is observed.
// Recover the stable data register from the loop's load, then recompute
// the offset from the masked index. Never follow an unrecognized operand.
fn data_register(code: &[u8]) -> Option<usize> {
    use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind};
    let mut offset = None;
    for ins in Decoder::new(64, code, DecoderOptions::NONE) {
        if ins.mnemonic() == Mnemonic::Imul
            && ins.op_count() == 3
            && ins.immediate(2) == GROUP_BYTES as u64
        {
            offset = Some(ins.op0_register().full_register());
        }
        if matches!(ins.mnemonic(), Mnemonic::Vmovdqa | Mnemonic::Vmovdqu)
            && ins.op1_kind() == OpKind::Memory
            && ins.memory_index_scale() == 1
            && ins.memory_displacement64() == 0
        {
            let (a, b) = (ins.memory_base(), ins.memory_index());
            let data = if a == offset? {
                b
            } else if b == offset? {
                a
            } else {
                return None;
            };
            return data.is_gpr64().then(|| data.number());
        }
    }
    None
}

fn report_title(out: &mut impl Write, c: &CONTEXT, base: usize, rva: usize) -> std::io::Result<()> {
    // In x86 register encoding order.
    let regs = [
        c.Rax, c.Rcx, c.Rdx, c.Rbx, c.Rsp, c.Rbp, c.Rsi, c.Rdi, c.R8, c.R9, c.R10, c.R11, c.R12,
        c.R13, c.R14, c.R15,
    ];
    let names = [
        "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12",
        "r13", "r14", "r15",
    ];
    write!(out, "    title+{rva:#x}")?;
    for (name, value) in names.into_iter().zip(regs) {
        write!(out, " {name}={value:#x}")?;
    }
    writeln!(out)?;
    let (start, index, mask) = match rva {
        0x1c607..=0x1c658 => (0x1c607, c.Rcx as u32, c.Rdx as u32),
        0x73b1..=0x7400 => (0x73b1, c.R10 as u32, c.R8 as u32),
        _ => return Ok(()),
    };
    let Some(reg) = diagnostic_bytes::<32>(base + start).and_then(|code| data_register(&code))
    else {
        return writeln!(out, "    table probe: unrecognized group load");
    };
    report_table(out, regs[reg] as usize, index & mask, mask)
}

fn report_table(out: &mut impl Write, data: usize, index: u32, mask: u32) -> std::io::Result<()> {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    // SAFETY: zero is valid for this plain data record.
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the output is sized for one record. The address is only queried.
    let queried = unsafe { VirtualQuery(data as *const _, &mut info, size_of_val(&info)) };
    write!(
        out,
        "    table probe data={data:#x} group={index} mask={mask:#x}"
    )?;
    if queried == 0 {
        write!(out, " VirtualQuery failed")?;
    } else {
        write!(
            out,
            " state={:#x} protection={:#x}",
            info.State, info.Protect
        )?;
    }
    let read = |i: usize| {
        data.checked_add(i.checked_mul(GROUP_BYTES)?)
            .and_then(diagnostic_bytes::<16>)
    };
    match read(index as usize) {
        Some(bytes) => write!(out, " controls={bytes:02x?}")?,
        None => write!(out, " controls=unreadable")?,
    }
    // The mask and pointer may both be corrupt. Stop at the first failed
    // read and always identify partial samples. The thread has resumed.
    let groups = mask as usize + 1;
    let mut sampled = 0;
    let mut counts = Histogram::default();
    for i in 0..groups.min(SAMPLE_LIMIT) {
        let Some(bytes) = read(i) else { break };
        counts.add(bytes);
        sampled += 1;
    }
    writeln!(
        out,
        " sampled={sampled}/{groups} 0x80={} 0xfe={} 0x00={}",
        counts.empty, counts.deleted, counts.zero
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_frame_excludes_other_images_and_the_end() {
        assert_eq!(title_frame(99, 100, 10), None);
        assert_eq!(title_frame(100, 100, 10), Some(0));
        assert_eq!(title_frame(109, 100, 10), Some(9));
        assert_eq!(title_frame(110, 100, 10), None);
    }

    #[test]
    fn histogram_counts_only_exact_markers_across_groups() {
        let mut h = Histogram::default();
        h.add([0; 16]);
        h.add([
            0x80, 0xfe, 0xfe, 0xff, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12,
        ]);
        assert_eq!(
            h,
            Histogram {
                empty: 1,
                deleted: 2,
                zero: 16
            }
        );
    }

    #[test]
    fn the_lock_a_thread_waits_for_is_read_from_its_stack() {
        let image = 0x1_4000_0000;
        let frames = [1, 2, 0x5_6a0d, 0x4e7_f358, 0x6259, 0x53e_5c40].map(|rva| (image + rva) as u64);
        let mut stack = [0u64; 160];
        stack[9] = frames[2];
        stack[9 + SAVED_RBX / 8] = 0xabc0;
        let rsp = stack.as_ptr() as usize;
        assert_eq!(lock_waited_for(&frames, rsp, image), Some(0xabc0));
        assert_eq!(lock_waited_for(&frames[..4], rsp, image), None);
    }

    #[test]
    fn unreadable_control_group_stops_the_sample() {
        assert_eq!(diagnostic_bytes::<16>(1), None);
        let mut log = Vec::new();
        report_table(&mut log, 1, 0, u32::MAX).unwrap();
        assert!(
            String::from_utf8(log)
                .unwrap()
                .contains("controls=unreadable sampled=0/")
        );
    }

    #[test]
    fn group_load_and_current_controls_use_the_masked_index() {
        // and ecx,edx / imul r8,rcx,510h / vmovdqa xmm0,[rax+r8]
        let mut code = [0u8; 32];
        code[..15].copy_from_slice(&[
            0x21, 0xd1, 0x4c, 0x69, 0xc1, 0x10, 5, 0, 0, 0xc4, 0xa1, 0x79, 0x6f, 4, 0,
        ]);
        let mut groups = [0u8; GROUP_BYTES * 2];
        groups[GROUP_BYTES] = 0x80;
        // SAFETY: zeroed is a valid CONTEXT.
        let mut c: CONTEXT = unsafe { std::mem::zeroed() };
        c.Rax = groups.as_ptr() as u64;
        c.Rcx = 3;
        c.Rdx = 1;
        let mut log = Vec::new();
        report_title(&mut log, &c, code.as_ptr() as usize - 0x1c607, 0x1c658).unwrap();
        let log = String::from_utf8(log).unwrap();
        assert!(log.contains("controls=[80, 00"), "{log}");
        assert!(log.contains("sampled=2/2 0x80=1 0xfe=0 0x00=31"));

        // Second register layout with a synthetic [rcx+r11] load.
        code[..16].copy_from_slice(&[
            0x45, 0x21, 0xc2, 0x4d, 0x69, 0xda, 0x10, 5, 0, 0, 0xc4, 0xa1, 0x79, 0x6f, 0x0c, 0x19,
        ]);
        c.Rcx = c.Rax;
        c.R10 = 2;
        c.R8 = 1;
        let mut log = Vec::new();
        report_title(&mut log, &c, code.as_ptr() as usize - 0x73b1, 0x73b1).unwrap();
        let log = String::from_utf8(log).unwrap();
        assert!(log.contains("group=0 mask=0x1"), "{log}");
        assert!(log.contains("controls=[00, 00"));
        assert!(log.contains("sampled=2/2 0x80=1 0xfe=0 0x00=31"));
    }
}
