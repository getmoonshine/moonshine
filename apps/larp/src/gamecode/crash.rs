//! Moonshine: guards against crashes and hangs of the game's own (retail 1.0.2.1), from PengVIn 0.3.2.
//!
//! `LARP_GUARDS=1` turns all on. Each has a switch, off unless `1`, and compares every byte it is about before it writes one:
//!
//! - `LARP_GUARD_HITS`: fast things' collisions are worked out on workers while others take the bodies away.
//! - `LARP_GUARD_LOOKUP`: the search for a thing to draw that is gone never ends.
//! - `LARP_GUARD_LEGS`: a character whose body was taken down has its legs worked out.
//! - `LARP_GUARD_CLOTH`: hair and cloth look up what they touch in lists that have moved.
//! - `LARP_GUARD_TASKS`: four parts of the game switch how a character's tasks are ended, each without the others.
//! - `LARP_GUARD_WORLD_CLEAR`: the world is cleared of things while they are still being made.
//! - `LARP_GUARD_CAR_DETAIL`: a car's list of distances grows without end while the game is paused, past its place.

pub(super) mod car_detail;
pub(super) mod cloth;
pub(super) mod hits;
pub(super) mod legs;
pub(super) mod lookup;
pub(super) mod tasks;
pub(super) mod world_clear;

use super::{code_page, holds, jump_to as absolute_jump};

/// The size of the image, by its own header.
///
/// # Safety
/// An image is mapped at `base`.
pub(super) unsafe fn size(base: usize) -> usize {
    // SAFETY: the headers of a mapped image: `e_lfanew`, then `SizeOfImage`.
    unsafe {
        let header = base + ((base + 0x3C) as *const u32).read_unaligned() as usize;
        ((header + 0x50) as *const u32).read_unaligned() as usize
    }
}

struct Site {
    at: usize,
    what: &'static str,
    bytes: &'static [u8],
}

/// # Safety
/// `base..base + size` is mapped.
unsafe fn matches(base: usize, size: usize, site: &Site) -> bool {
    // SAFETY: inside the image.
    site.at.checked_add(site.bytes.len()).is_some_and(|end| end <= size) && unsafe { holds(base + site.at, site.bytes) }
}

/// The most of a site [`larp_loader::replace`] compares; its jump takes five bytes.
const COMPARED: usize = 19;

mod detour {
    use super::*;

    /// A jump over `old` to `stub`, which leaves by jumps of its own.
    ///
    /// # Safety
    /// `target` holds whole instructions entered at the first alone; `stub` may run in their place; no thread runs them yet.
    pub(super) unsafe fn jump_stub(target: usize, old: &[u8], stub: &[u8]) -> Result<(), String> {
        // SAFETY: mapped code, by contract.
        if !unsafe { holds(target, old) } {
            return Err("other bytes".into());
        }
        let stub = code_page(stub).ok_or("no page")?;
        // SAFETY: as this function's contract. (What is left of `old` past the jump is not reached.)
        unsafe { larp_loader::replace(target, &old[..old.len().min(COMPARED)], stub) }.map_err(|e| e.to_string())
    }

    /// A call over `old` to `stub`, which ends in `ret`: through a jump, since the loader's own places are small.
    ///
    /// # Safety
    /// As [`larp_loader::call_stub`].
    pub(super) unsafe fn call_stub(target: usize, old: &[u8], stub: &[u8]) -> Result<(), String> {
        let stub = code_page(stub).ok_or("no page")?;
        // SAFETY: the caller's.
        unsafe { larp_loader::call_stub(target, old, &absolute_jump(stub)) }.map_err(|e| e.to_string())
    }

    /// # Safety
    /// As [`larp_loader::patch`].
    pub(super) unsafe fn patch(target: usize, old: &[u8], new: &[u8]) -> Result<(), String> {
        // SAFETY: the caller's.
        unsafe { larp_loader::patch(target, old, new) }.map_err(|e| e.to_string())
    }

    /// Puts `original` back.
    ///
    /// # Safety
    /// `target` is mapped code that no thread runs, and held `original`.
    pub(super) unsafe fn restore_bytes(target: usize, original: &[u8]) -> Result<(), String> {
        // SAFETY: mapped code, by contract.
        unsafe {
            let now = std::slice::from_raw_parts(target as *const u8, original.len()).to_vec();
            patch(target, &now, original)
        }
    }
}

mod replace {
    use super::*;

    /// A function (or a jump out of one) and what runs in its place.
    pub(super) struct Entry {
        pub(super) name: &'static str,
        pub(super) at: usize,
        pub(super) expected: &'static [u8],
        pub(super) with: usize,
    }

    /// A direct call and what it calls instead.
    pub(super) struct Call {
        pub(super) name: &'static str,
        pub(super) at: usize,
        pub(super) expected: [u8; 5],
        pub(super) with: usize,
    }

    /// # Safety
    /// Every site is mapped.
    pub(super) unsafe fn check_all(entries: &[Entry], calls: &[Call]) -> Result<(), String> {
        let sites = entries.iter().map(|e| (e.name, e.at, e.expected)).chain(calls.iter().map(|c| (c.name, c.at, &c.expected[..])));
        for (name, at, expected) in sites {
            // SAFETY: the caller's.
            if !unsafe { holds(at, expected) } {
                return Err(format!("other bytes: {name}"));
            }
        }
        Ok(())
    }

    /// The entries, the calls, and `patches` (where, what was there, what comes there): all of them, or none.
    ///
    /// # Safety
    /// Every site is code no thread runs yet; each `with` has the signature of what it stands for.
    pub(super) unsafe fn replace_all(entries: &[Entry], calls: &[Call], patches: &[(usize, &[u8], &[u8])]) -> Result<(), String> {
        let mut done: Vec<(usize, &[u8])> = Vec::new();
        // SAFETY: the caller's.
        let placed = (|| unsafe {
            for e in entries {
                larp_loader::replace(e.at, &e.expected[..e.expected.len().min(COMPARED)], e.with).map_err(|e| e.to_string())?;
                done.push((e.at, e.expected));
            }
            for c in calls {
                larp_loader::call_site(c.at, &c.expected, c.with).map_err(|e| e.to_string())?;
                done.push((c.at, &c.expected));
            }
            for &(at, old, new) in patches {
                detour::patch(at, old, new)?;
                done.push((at, old));
            }
            Ok(())
        })();
        if placed.is_err() {
            for (at, bytes) in done {
                // SAFETY: a site written above.
                let _ = unsafe { detour::restore_bytes(at, bytes) };
            }
        }
        placed
    }
}
