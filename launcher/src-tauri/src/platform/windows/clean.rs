//! Moonshine: RAM made free as Play is pressed, as Hoptimode does it ("Hop now"). Nothing is closed and nothing deleted:
//! other programs' idle memory goes to where Windows keeps it, and comes back when they use it.
//!
//! Until 4.65 the card was filled for a moment too ("Clean VRAM"). It gave back 0 to 40 MB, and each time programs are
//! pushed off the card Windows' desktop (dwm.exe) can keep some for good (a leak others report on RTX 50 cards).

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, SetProcessWorkingSetSize,
};

/// Cleans it, and says what came of it and who holds VRAM.
pub(crate) fn clean_memory() -> String {
    let before = free_ram();
    let programs = trim();
    let ram = free_ram().saturating_sub(before);
    let vram = crate::gpumem::on_card_mb().map_or(String::new(), |mb| format!(" VRAM: {mb} MB in use."));
    let holders = crate::gpumem::largest(6);
    let holders = if holders.is_empty() { String::new() } else { format!(" Holding VRAM: {holders}.") };
    format!("Cleaned up for the game: {ram} MB more RAM free ({programs} programs trimmed).{vram}{holders}")
}

fn free_ram() -> u64 {
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a sized structure.
    if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() { memory.ullAvailPhys >> 20 } else { 0 }
}

/// Whether a program keeps its memory: this launcher's own windows, sound, and what watches over games.
fn spared(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("anticheat")
        || name.contains("moonshine")
        || matches!(name.as_str(), "msedgewebview2.exe" | "audiodg.exe" | "vgc.exe" | "beservice.exe" | "obs64.exe")
}

/// The idle memory of the other programs goes to Windows' own keeping. How many there were.
fn trim() -> u32 {
    let mut trimmed = 0;
    // SAFETY: the entry carries its size, each handle is closed after use, and -1 twice is the call's own word for
    // "all that can go".
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return 0 };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            let id = entry.th32ProcessID;
            if id > 4
                && id != GetCurrentProcessId()
                && !spared(&String::from_utf16_lossy(&entry.szExeFile[..end]))
                && let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, false, id)
            {
                trimmed += u32::from(SetProcessWorkingSetSize(process, usize::MAX, usize::MAX).is_ok());
                let _ = CloseHandle(process);
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    trimmed
}

#[test]
fn what_must_not_wait_for_its_memory_is_spared() {
    assert!(["Moonshine.exe", "msedgewebview2.exe", "EasyAntiCheat_EOS.exe", "audiodg.exe"].into_iter().all(spared));
    assert!(!["chrome.exe", "Discord.exe", "explorer.exe"].into_iter().any(spared));
}
