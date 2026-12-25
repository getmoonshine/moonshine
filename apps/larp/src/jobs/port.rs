//! What PengVIn's jobs ask of its loader (`pengvin-loader`'s `replace`, `near` and `detour`), over ours.

pub(super) mod near {
    pub fn jump(at: usize, to: usize) -> Option<[u8; 5]> {
        let [a, b, c, d] = i32::try_from(to as i64 - (at as i64 + 5)).ok()?.to_le_bytes();
        Some([0xE9, a, b, c, d])
    }
}

pub(super) mod detour {
    use std::sync::atomic::AtomicUsize;

    #[derive(Debug)]
    pub enum DetourError {
        /// The function may be half written.
        Write(String),
        Kept(String),
    }

    impl std::fmt::Display for DetourError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let (Self::Write(why) | Self::Kept(why)) = self;
            f.write_str(why)
        }
    }

    /// # Safety
    /// As `larp_loader::detour`.
    pub unsafe fn detour(
        target: usize,
        displaced: &[u8],
        relative: &[usize],
        hook: usize,
        original: &AtomicUsize,
    ) -> Result<(), DetourError> {
        if let Some(other) = super::replace::taken(target, displaced.len()) {
            return Err(DetourError::Kept(format!("{target:#x} is replaced already by {other}")));
        }
        // SAFETY: the caller's.
        unsafe { super::os::detour(target, displaced, relative, hook, original) }.map_err(DetourError::Kept)?;
        super::replace::took(target, displaced.len(), "a detour");
        Ok(())
    }

    /// # Safety
    /// As `larp_loader::call_stub`.
    pub unsafe fn call_stub(target: usize, old: &[u8], stub: &[u8]) -> Result<(), DetourError> {
        if let Some(other) = super::replace::taken(target, old.len()) {
            return Err(DetourError::Kept(format!("{target:#x} is replaced already by {other}")));
        }
        // SAFETY: the caller's.
        unsafe { super::os::call_stub(target, old, stub) }.map_err(DetourError::Kept)?;
        super::replace::took(target, old.len(), "a stub");
        Ok(())
    }
}

pub(super) mod replace {
    use std::ops::Range;
    use std::sync::{Mutex, PoisonError};

    #[derive(Debug, Clone, Copy)]
    pub struct Entry<'a> {
        pub name: &'a str,
        pub at: usize,
        pub expected: &'a [u8],
        pub with: usize,
    }

    #[derive(Debug, Clone, Copy)]
    pub struct Call<'a> {
        pub name: &'a str,
        pub at: usize,
        pub expected: [u8; 5],
        pub with: usize,
    }

    #[derive(Debug)]
    pub enum ReplaceError {
        /// Nothing of the group is in.
        Kept(String),
        /// Some of the group stays in: the game must not run like that.
        NotPutBack { why: String },
    }

    impl std::fmt::Display for ReplaceError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let (Self::Kept(why) | Self::NotPutBack { why }) = self;
            f.write_str(why)
        }
    }

    static PLACED: Mutex<Vec<(Range<usize>, String)>> = Mutex::new(Vec::new());

    /// What of ours is at `at` already.
    pub(super) fn taken(at: usize, len: usize) -> Option<String> {
        let placed = PLACED.lock().unwrap_or_else(PoisonError::into_inner);
        placed.iter().find(|(r, _)| r.start < at + len && at < r.end).map(|(_, name)| name.clone())
    }

    pub(super) fn took(at: usize, len: usize, name: &str) {
        PLACED.lock().unwrap_or_else(PoisonError::into_inner).push((at..at + len, name.to_owned()));
    }

    /// How many places of the game's code are ours.
    pub fn count() -> usize {
        PLACED.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    #[cfg(test)]
    pub fn places() -> Vec<(Range<usize>, String)> {
        PLACED.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    unsafe fn bytes<'a>(at: usize, len: usize) -> &'a [u8] {
        // SAFETY: the caller's: mapped code.
        unsafe { std::slice::from_raw_parts(at as *const u8, len) }
    }

    /// # Safety
    /// Every `at` is mapped code.
    pub unsafe fn check_all(entries: &[Entry], calls: &[Call]) -> Result<(), ReplaceError> {
        let entries = entries.iter().map(|e| (e.name, e.at, e.expected));
        let mut seen: Vec<Range<usize>> = Vec::new();
        for (name, at, expected) in entries.chain(calls.iter().map(|c| (c.name, c.at, &c.expected[..]))) {
            if expected.len() < 5 {
                return Err(ReplaceError::Kept(format!("{name}: {} bytes are no room for a jump", expected.len())));
            }
            if let Some(other) = taken(at, expected.len()) {
                return Err(ReplaceError::Kept(format!("{name} at {at:#x} is replaced already by {other}")));
            }
            if seen.iter().any(|r| r.start < at + expected.len() && at < r.end) {
                return Err(ReplaceError::Kept(format!("{name} at {at:#x} overlaps another of its group")));
            }
            seen.push(at..at + expected.len());
            // SAFETY: the caller's.
            if unsafe { bytes(at, expected.len()) } != expected {
                return Err(ReplaceError::Kept(format!("{name}: other bytes at {at:#x}")));
            }
        }
        if let Some(c) = calls.iter().find(|c| c.expected[0] != 0xE8) {
            return Err(ReplaceError::Kept(format!("{} at {:#x} is no call", c.name, c.at)));
        }
        Ok(())
    }

    /// All of `writes` (where, the old bytes, the new ones) or none.
    unsafe fn write_all(name: &str, writes: &[(usize, Vec<u8>, Vec<u8>)]) -> Result<(), ReplaceError> {
        for (i, (at, old, new)) in writes.iter().enumerate() {
            // SAFETY: the caller's.
            let Err(why) = (unsafe { super::os::write(*at, old, new) }) else { continue };
            for (at, old, new) in writes[..i].iter().rev() {
                // SAFETY: as it was written a moment ago.
                if let Err(back) = unsafe { super::os::write(*at, new, old) } {
                    return Err(ReplaceError::NotPutBack { why: format!("{name}: {why}; {at:#x} could not be put back: {back}") });
                }
            }
            return Err(ReplaceError::Kept(format!("{name}: {why}")));
        }
        Ok(())
    }

    /// Entries become jumps to what stands in for them, calls call it: all of them or none.
    ///
    /// # Safety
    /// As `larp_loader::replace` and `larp_loader::call_site`, for each.
    pub unsafe fn replace_all(entries: &[Entry], calls: &[Call]) -> Result<(), ReplaceError> {
        // SAFETY: the caller's.
        unsafe { check_all(entries, calls) }?;
        let plan = entries.iter().map(|e| (e.name, e.at, e.expected, e.with, 0xE9));
        let mut writes = Vec::new();
        let mut names = Vec::new();
        for (name, at, expected, with, op) in plan.chain(calls.iter().map(|c| (c.name, c.at, &c.expected[..], c.with, 0xE8))) {
            let to = match super::near::jump(at, with) {
                Some(_) => with,
                None => super::os::relay(at, with).map_err(ReplaceError::Kept)?,
            };
            let jump = super::near::jump(at, to).ok_or_else(|| ReplaceError::Kept(format!("{name}: out of reach")))?;
            let mut new = vec![0xCC; expected.len()];
            new[..5].copy_from_slice(&jump);
            new[0] = op;
            writes.push((at, expected.to_vec(), new));
            names.push(name);
        }
        // SAFETY: compared above; the caller's promise that nothing runs it yet.
        unsafe { write_all(names.first().unwrap_or(&""), &writes) }?;
        for ((at, old, _), name) in writes.iter().zip(names) {
            took(*at, old.len(), name);
        }
        Ok(())
    }

    /// # Safety
    /// Each range is mapped code that the caller compared, and the new bytes may stand there.
    pub unsafe fn patch_group<'a>(name: &str, changes: impl IntoIterator<Item = (usize, &'a [u8])>) -> Result<(), ReplaceError> {
        let mut writes = Vec::new();
        for (at, new) in changes {
            if let Some(other) = taken(at, new.len()) {
                return Err(ReplaceError::Kept(format!("{name} at {at:#x} is replaced already by {other}")));
            }
            // SAFETY: the caller's.
            let old = unsafe { bytes(at, new.len()) };
            if old != new {
                writes.push((at, old.to_vec(), new.to_vec()));
            }
        }
        // SAFETY: the caller's.
        unsafe { write_all(name, &writes) }?;
        for (at, old, _) in &writes {
            took(*at, old.len(), name);
        }
        Ok(())
    }
}

mod os {
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualProtect(at: *mut u8, bytes: usize, protect: u32, was: *mut u32) -> i32;
    }

    pub(super) unsafe fn detour(
        target: usize,
        displaced: &[u8],
        relative: &[usize],
        hook: usize,
        original: &AtomicUsize,
    ) -> Result<(), String> {
        // SAFETY: the caller's.
        unsafe { larp_loader::detour(target, displaced, relative, hook, original) }.map_err(|e| e.to_string())
    }

    pub(super) unsafe fn call_stub(target: usize, old: &[u8], stub: &[u8]) -> Result<(), String> {
        // SAFETY: the caller's.
        unsafe { larp_loader::call_stub(target, old, stub) }.map_err(|e| e.to_string())
    }

    pub(super) unsafe fn write(at: usize, old: &[u8], new: &[u8]) -> Result<(), String> {
        // SAFETY: the caller's.
        unsafe { larp_loader::patch(at, old, new) }.map_err(|e| e.to_string())
    }

    const ROOM: usize = 0x1_0000;
    static RELAYS: Mutex<Option<(usize, usize)>> = Mutex::new(None);

    /// Where a jump near `at` to `to` is, for a 32-bit jump to reach.
    pub(super) fn relay(at: usize, to: usize) -> Result<usize, String> {
        let mut relays = RELAYS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let fits = relays.is_some_and(|(page, used)| used + 16 <= ROOM && page.abs_diff(at) < 0x7000_0000);
        if !fits {
            *relays = Some((larp_loader::near_data(at, ROOM).map_err(|e| e.to_string())?, 0));
        }
        let (page, used) = relays.as_mut().expect("made above");
        let relay = *page + *used;
        let mut was = 0;
        // SAFETY: a block of ours; relays go in before the game's code runs, so none in it is running.
        unsafe {
            if VirtualProtect(*page as *mut u8, ROOM, 0x04, &mut was) == 0 {
                return Err("the relays cannot be written".to_owned());
            }
            std::ptr::copy_nonoverlapping([0xFF, 0x25, 0, 0, 0, 0].as_ptr(), relay as *mut u8, 6);
            ((relay + 6) as *mut usize).write_unaligned(to);
            if VirtualProtect(*page as *mut u8, ROOM, 0x20, &mut was) == 0 {
                return Err("the relays cannot be run".to_owned());
            }
        }
        *used += 16;
        Ok(relay)
    }
}
