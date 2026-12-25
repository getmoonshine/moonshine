//! Moonshine: Boost's side in Windows: the high-performance power plan while the game runs. The plan that was in use
//! is written down before it is changed, put back when the game ends, and by the next start of the launcher if
//! neither got to it.

use std::path::{Path, PathBuf};

pub(crate) const SWITCH: &str = "LARP_BOOST";

/// The rate a console is held to. (Series S is where 45 is tried; the player's own profile keeps its own rate.)
pub(crate) fn rate(profile: &str) -> Option<u32> {
    match profile {
        // The public version holds every console to 30.
        "Series S" if !crate::edition::PUBLIC => Some(45),
        "Series S" | "Series X" | "PS5" | "PS5 Pro" => Some(30),
        // Without a cap of the player's own there is none to be late for: real frames, before those generated.
        "PC Low" | "PC Medium" | "PC High" | "PC Ultra" => Some(60),
        _ => None,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn note(base: &Path) -> PathBuf {
    base.join("power-plan-before-boost.txt")
}

/// The plan until this goes.
pub(crate) struct FullPower(#[cfg_attr(not(windows), allow(dead_code))] PathBuf);

#[cfg(not(windows))]
impl FullPower {
    pub(crate) fn start(_: &Path) -> Option<Self> {
        None
    }
}

#[cfg(not(windows))]
pub(crate) fn put_back(_: &Path) {}

#[cfg(windows)]
pub(crate) use plan::put_back;

#[cfg(windows)]
mod plan {
    use std::path::Path;

    use super::{FullPower, note};
    use windows::core::GUID;

    /// Windows' own "High performance".
    const HIGH: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

    #[link(name = "powrprof")]
    unsafe extern "system" {
        fn PowerGetActiveScheme(root: *const core::ffi::c_void, plan: *mut *mut GUID) -> u32;
        fn PowerSetActiveScheme(root: *const core::ffi::c_void, plan: *const GUID) -> u32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    fn active() -> Option<GUID> {
        let mut plan = std::ptr::null_mut();
        // SAFETY: gives a plan's id in memory of its own, which is freed here.
        unsafe {
            if PowerGetActiveScheme(std::ptr::null(), &mut plan) != 0 || plan.is_null() {
                return None;
            }
            let id = *plan;
            LocalFree(plan.cast());
            Some(id)
        }
    }

    fn set(plan: GUID) -> bool {
        // SAFETY: reads the id.
        unsafe { PowerSetActiveScheme(std::ptr::null(), &plan) == 0 }
    }

    impl FullPower {
        /// None where it is on already, or Windows has no such plan.
        pub(crate) fn start(base: &Path) -> Option<Self> {
            let before = active().filter(|&plan| plan != HIGH)?;
            let note = note(base);
            std::fs::write(&note, format!("{:x}", before.to_u128())).ok()?;
            if !set(HIGH) {
                let _ = std::fs::remove_file(&note);
                return None;
            }
            Some(Self(base.to_owned()))
        }
    }

    impl Drop for FullPower {
        fn drop(&mut self) {
            put_back(&self.0);
        }
    }

    /// Puts the plan written down back, unless another was picked since.
    pub(crate) fn put_back(base: &Path) {
        let note = note(base);
        let Ok(text) = std::fs::read_to_string(&note) else { return };
        let before = u128::from_str_radix(text.trim(), 16).ok().map(GUID::from_u128);
        if let Some(before) = before
            && active() == Some(HIGH)
            && !set(before)
        {
            return;
        }
        let _ = std::fs::remove_file(note);
    }
}

#[test]
fn consoles_have_a_rate_and_a_pc_its_own() {
    assert_eq!(["Series S", "Series X", "PS5", "PS5 Pro", "PC High", "Mine"].map(rate), [Some(45), Some(30), Some(30), Some(30), Some(60), None]);
}
