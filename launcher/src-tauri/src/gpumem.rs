//! What each program holds of the card's memory, as Task Manager counts it
//! (`GPU Process Memory`), so the player can see what to close.
use serde::Serialize;

use crate::Reply;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Holder {
    name: String,
    mb: u64,
}

#[tauri::command]
pub async fn gpu_memory() -> Reply<Vec<Holder>> {
    tauri::async_runtime::spawn_blocking(|| crate::reply(read()))
        .await
        .map_err(|error| error.to_string())?
}

/// What Windows' desktop held before and after, in MB.
#[derive(Serialize)]
pub struct Freed {
    before: u64,
    after: u64,
}

/// Starts Windows' desktop (dwm.exe) anew, which lets go of the VRAM it lost track of. Windows itself brings it back. One
/// Windows prompt; the screen is black for a moment. Not while the game runs. The card itself is never touched.
#[tauri::command]
pub async fn free_desktop_vram() -> Reply<Freed> {
    tauri::async_runtime::spawn_blocking(|| crate::reply(free()))
        .await
        .map_err(|error| error.to_string())?
}

/// The desktop of this sign-in only. Ends without fault only if another one took its place.
#[cfg_attr(not(windows), allow(dead_code))]
const NEW_DESKTOP: &str = "$mine = (Get-Process -Id $PID).SessionId; \
    function now { Get-Process -Name dwm -ErrorAction SilentlyContinue | Where-Object SessionId -eq $mine }; \
    $old = (now).Id; if (-not $old) { exit 2 }; \
    Stop-Process -Id $old -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 500; \
    if ((now).Id -eq $old) { taskkill.exe /F /PID $old | Out-Null }; \
    foreach ($i in 1..40) { $new = (now).Id; if ($new -and $new -ne $old) { exit 0 }; Start-Sleep -Milliseconds 250 }; exit 3";

#[cfg(not(windows))]
fn free() -> anyhow::Result<Freed> {
    anyhow::bail!("Only on Windows")
}

#[cfg(windows)]
fn free() -> anyhow::Result<Freed> {
    use std::{sync::Mutex, time::{Duration, Instant}};
    // Windows signs one out if its desktop goes again and again.
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    anyhow::ensure!(last.is_none_or(|at| at.elapsed() > Duration::from_secs(120)), "This was just done. Wait two minutes before you do it again.");
    let game = |name: &String| matches!(name.to_ascii_lowercase().as_str(), "moonshine-core.exe" | "vodka.exe" | "larp.exe");
    anyhow::ensure!(!names()?.values().any(game), "Close the game first.");
    let held = || Ok::<_, anyhow::Error>(read()?.iter().find(|h| h.name.eq_ignore_ascii_case("dwm.exe")).map_or(0, |h| h.mb));
    let before = held()?;
    crate::platform::checks::elevated_powershell(NEW_DESKTOP)?;
    *last = Some(Instant::now());
    // It takes back what it needs for the windows that are open.
    std::thread::sleep(Duration::from_secs(3));
    Ok(Freed { before, after: held()? })
}

/// The programs that hold the most, for the log.
#[cfg(windows)]
pub(crate) fn largest(most: usize) -> String {
    let list = read().unwrap_or_default();
    list.iter().take(most).map(|holder| format!("{} {} MB", holder.name, holder.mb)).collect::<Vec<_>>().join(", ")
}

/// What is in use of the card that has the most in use, as Windows counts the card itself.
#[cfg(windows)]
pub(crate) fn on_card_mb() -> Option<u64> {
    let list = counter(windows::core::w!("\\GPU Adapter Memory(*)\\Dedicated Usage")).ok()?;
    list.into_iter().map(|(_, bytes)| bytes >> 20).max()
}

/// The process of a counter instance such as `pid_1234_luid_0x0_0xBEEF_phys_0`.
#[cfg_attr(not(windows), allow(dead_code))]
fn pid(instance: &str) -> Option<u32> {
    instance.strip_prefix("pid_")?.split('_').next()?.parse().ok()
}

/// Per program, the largest first, without those that hold next to nothing.
#[cfg_attr(not(windows), allow(dead_code))]
fn merge(items: impl IntoIterator<Item = (String, u64)>) -> Vec<Holder> {
    let mut by_name = std::collections::BTreeMap::<String, u64>::new();
    for (name, bytes) in items {
        *by_name.entry(name).or_default() += bytes;
    }
    let mut list: Vec<_> = by_name
        .into_iter()
        .map(|(name, bytes)| Holder { name, mb: bytes >> 20 })
        .filter(|holder| holder.mb >= 8)
        .collect();
    list.sort_by(|a, b| b.mb.cmp(&a.mb));
    list
}

#[cfg(not(windows))]
fn read() -> anyhow::Result<Vec<Holder>> {
    Ok(Vec::new())
}

#[cfg(windows)]
fn read() -> anyhow::Result<Vec<Holder>> {
    let names = names()?;
    let found = counter(windows::core::w!("\\GPU Process Memory(*)\\Dedicated Usage"))?;
    Ok(merge(found.into_iter().filter_map(|(instance, bytes)| {
        Some((names.get(&pid(&instance)?).cloned().unwrap_or_else(|| "Windows".into()), bytes))
    })))
}

/// Every instance of a counter of Windows' with its bytes, without those that have none.
#[cfg(windows)]
fn counter(path: windows::core::PCWSTR) -> anyhow::Result<Vec<(String, u64)>> {
    use anyhow::ensure;
    use windows::Win32::System::Performance::*;

    struct Query(PDH_HQUERY);
    impl Drop for Query {
        fn drop(&mut self) {
            // SAFETY: opened by PdhOpenQueryW and closed once.
            unsafe { PdhCloseQuery(self.0) };
        }
    }

    const MORE: u32 = 0x8000_07D2; // PDH_MORE_DATA
    let mut handle = PDH_HQUERY::default();
    // SAFETY: the query and the buffers outlive the calls, and each result is
    // checked before its output is read. Item names point into the buffer.
    unsafe {
        ensure!(PdhOpenQueryW(None, 0, &mut handle) == 0, "Windows' performance counters are not available");
        let query = Query(handle);
        let mut counter = PDH_HCOUNTER::default();
        ensure!(PdhAddEnglishCounterW(query.0, path, 0, &mut counter) == 0, "Windows has no GPU memory counter");
        ensure!(PdhCollectQueryData(query.0) == 0, "The GPU memory counter gave nothing");
        let (mut bytes, mut count) = (0, 0);
        let status = PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut bytes, &mut count, None);
        ensure!(status == MORE && bytes != 0, "The GPU memory counter gave nothing");
        // Eight-byte units keep the items aligned.
        let mut buffer = vec![0u64; bytes.div_ceil(8) as usize];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let status = PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut bytes, &mut count, Some(items));
        ensure!(status == 0, "The GPU memory counter changed while it was read");
        let mut found = Vec::new();
        for item in std::slice::from_raw_parts(items, count as usize) {
            let Ok(name) = item.szName.to_string() else { continue };
            let held = item.FmtValue.Anonymous.largeValue;
            if item.FmtValue.CStatus <= 1 && held > 0 {
                found.push((name, held as u64));
            }
        }
        Ok(found)
    }
}

#[cfg(windows)]
fn names() -> anyhow::Result<std::collections::HashMap<u32, String>> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut names = std::collections::HashMap::new();
    // SAFETY: the entry carries its size, and the snapshot is closed after use.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            names.insert(entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..end]));
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    Ok(names)
}

#[test]
fn only_the_desktop_is_started_anew() {
    for never in ["Disable-PnpDevice", "Enable-PnpDevice", "\"", "-Name dwm -Force"] {
        assert!(!NEW_DESKTOP.contains(never), "{never}");
    }
    assert!(NEW_DESKTOP.contains("SessionId -eq $mine") && !NEW_DESKTOP.contains('\n'));
}

#[test]
fn holders_are_merged_per_program() {
    assert_eq!(pid("pid_1234_luid_0x00000000_0x0000D1F6_phys_0"), Some(1234));
    assert_eq!(pid("luid_0x0"), None);
    let list = merge([("chrome.exe".into(), 300 << 20), ("dwm.exe".into(), 400 << 20), ("chrome.exe".into(), 200 << 20), ("x".into(), 1)]);
    let list: Vec<_> = list.iter().map(|h| (h.name.as_str(), h.mb)).collect();
    assert_eq!(list, [("chrome.exe", 500), ("dwm.exe", 400)]);
}
