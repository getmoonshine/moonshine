//! Moonshine: the title's lens flares left out on request (`lens_flare`, live).
//!
//! What the title does (`game_scarlett_master.exe` 1.0.2.1, offsets in the image): +0x494db0 puts the frame's modifiers on
//! the picture's effects, and at +0x494dcb calls +0x494eb0, which does those of one of its modes. That one call goes
//! through [`frames_modifiers`] here: it makes the title's own call, and where the flares are left out it then has the
//! title apply one more modifier of its own for this frame, `PhotoMode_LensFlaresMin` (`postfx_lens_flares_intensity` 0),
//! at full strength. Nothing of it stays: with the next frame that is not asked for, the flares are back.
//!
//! From Darner v2026.12.24.04 (`crates/darner-loader/src/title_patch.rs`, GPL-3.0-or-later), after a contributor's patch
//! for the PS5's build; there a stub of machine code does it from the start to the end of a run.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// `mov rcx, [rip+...] ; call +0x494eb0`.
const SITE: (usize, [u8; 12]) = (0x49_4dc4, [0x48, 0x8b, 0x0d, 0xc5, 0xab, 0x6e, 0x0a, 0xe8, 0xe0, 0x00, 0x00, 0x00]);
/// The call in it.
const CALL: usize = SITE.0 + 7;
/// The function it calls: the modifiers of one of the title's modes, given its state.
const MODE: (usize, &[u8]) = (0x49_4eb0, &[0x56, 0x48, 0x83, 0xec, 0x30]);
/// Finds a modifier by its name's hash in a set: null if it is not there.
const FIND: (usize, &[u8]) = (0x49_4d20, &[0x56, 0x85, 0xd2, 0x0f, 0x84]);
/// Applies a modifier to this frame: the modifier, its strength, its priority (-1 its own).
const APPLY: (usize, &[u8]) = (0x52a_9890, &[0x56, 0x57, 0x48, 0x83, 0xec, 0x38]);
/// The set of all modifiers.
const SET: usize = 0xab4_68c0;
/// `photomode_lensflaresmin`, as the title hashes names.
const LENS_FLARES_MIN: u32 = 0x17e9_ad94;

/// Where the image is, once the call goes through here.
static BASE: AtomicUsize = AtomicUsize::new(0);

type Mode = unsafe extern "system" fn(*mut u8);
type Find = unsafe extern "system" fn(*const u8, u32) -> *mut u8;
type Apply = unsafe extern "system" fn(*mut u8, f32, i32);

/// In place of the title's call.
unsafe extern "system" fn frames_modifiers(state: *mut u8) {
    let base = BASE.load(Relaxed);
    // SAFETY: the title's functions of the image checked at the install, given what the title gives them, on its own thread
    // at its own place in the frame.
    unsafe {
        std::mem::transmute::<usize, Mode>(base + MODE.0)(state);
        if larp_hle::settings::no_lens_flare() {
            let modifier = std::mem::transmute::<usize, Find>(base + FIND.0)((base + SET) as *const u8, LENS_FLARES_MIN);
            if !modifier.is_null() {
                std::mem::transmute::<usize, Apply>(base + APPLY.0)(modifier, 1.0, -1);
            }
        }
    }
}

/// Has the title's call go through here, in the image at `base`, if it is the build this is for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    // The table of this build has the aim vignette's place too: the same patch's.
    if larp_game::hooks::hooks(blake3_hex).is_none_or(|h| h.aim_vignette.is_none()) {
        return;
    }
    // SAFETY: the table is for this exact image (its hash), mapped at `base`; reads of its code.
    let differs = [(SITE.0, &SITE.1[..]), MODE, FIND, APPLY]
        .into_iter()
        .find(|&(at, bytes)| unsafe { std::slice::from_raw_parts((base + at) as *const u8, bytes.len()) } != bytes);
    if let Some((at, _)) = differs {
        tracing::warn!("lens flare: title+{at:#x} is other code than expected, the lens_flare option does nothing");
        return;
    }
    let call: [u8; 5] = SITE.1[7..].try_into().expect("five bytes");
    BASE.store(base, Relaxed);
    // SAFETY: a direct call of the title's, its bytes compared above; what stands in for it has its signature; no title code
    // runs yet.
    match unsafe { larp_loader::call_site(base + CALL, &call, frames_modifiers as *const () as usize) } {
        Ok(()) => tracing::debug!("lens flare: the frame's modifiers go through title+{CALL:#x}"),
        Err(e) => tracing::warn!("lens flare: not placed ({e}), the lens_flare option does nothing"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The title's own hash of names (Jenkins's, one at a time, of the small letters).
    fn hash(name: &str) -> u32 {
        let mut h = 0u32;
        for b in name.bytes() {
            h = h.wrapping_add(u32::from(b.to_ascii_lowercase()));
            h = h.wrapping_add(h << 10);
            h ^= h >> 6;
        }
        h = h.wrapping_add(h << 3);
        h ^= h >> 11;
        h.wrapping_add(h << 15)
    }

    #[test]
    fn the_modifier_is_the_one_of_that_name() {
        assert_eq!(hash("PhotoMode_LensFlaresMin"), LENS_FLARES_MIN);
    }

    #[test]
    fn the_call_goes_to_the_function_it_is_replaced_with() {
        assert_eq!(SITE.1[7], 0xe8);
        let to = i32::from_le_bytes(SITE.1[8..].try_into().unwrap());
        assert_eq!((CALL + 5).wrapping_add_signed(to as isize), MODE.0);
    }

    static SEEN: std::sync::Mutex<Vec<(&str, usize, u32, i32)>> = std::sync::Mutex::new(Vec::new());
    unsafe extern "system" fn mode(state: *mut u8) {
        SEEN.lock().unwrap().push(("mode", state as usize, 0, 0));
    }
    unsafe extern "system" fn find(set: *const u8, name: u32) -> *mut u8 {
        SEEN.lock().unwrap().push(("find", set as usize, name, 0));
        0x1234 as *mut u8
    }
    unsafe extern "system" fn apply(modifier: *mut u8, strength: f32, priority: i32) {
        SEEN.lock().unwrap().push(("apply", modifier as usize, strength.to_bits(), priority));
    }

    /// The whole way, in an image of the test's own: `jmp` to the test's functions where the title's are.
    #[cfg(windows)]
    #[test]
    fn the_flares_go_only_while_they_are_asked_to() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn VirtualAlloc(at: *const u8, bytes: usize, how: u32, protect: u32) -> *mut u8;
        }
        // SAFETY: address space of the test's own, and pages in it to run code from.
        let base = unsafe {
            let base = VirtualAlloc(std::ptr::null(), APPLY.0 + 0x3000, 0x2000, 0x01) as usize; // reserve, no access
            assert_ne!(base, 0);
            for (at, to) in [(MODE.0, mode as *const () as usize), (FIND.0, find as *const () as usize), (APPLY.0, apply as *const () as usize)] {
                let page = (base + at) & !0xfff;
                assert!(!VirtualAlloc(page as *const u8, 0x2000, 0x1000, 0x40).is_null()); // commit, executable and writable
                // mov rax, to ; jmp rax
                let mut code = vec![0x48, 0xb8];
                code.extend(to.to_le_bytes());
                code.extend([0xff, 0xe0]);
                std::ptr::copy_nonoverlapping(code.as_ptr(), (base + at) as *mut u8, code.len());
            }
            base
        };
        BASE.store(base, Relaxed);
        let runs = || {
            SEEN.lock().unwrap().clear();
            // SAFETY: the test's functions.
            unsafe { frames_modifiers(7 as *mut u8) };
            SEEN.lock().unwrap().clone()
        };
        assert_eq!(runs(), [("mode", 7, 0, 0)], "kept: the title's call and nothing more");
        larp_hle::settings::ask_lens_flare(false);
        assert_eq!(
            runs(),
            [("mode", 7, 0, 0), ("find", base + SET, LENS_FLARES_MIN, 0), ("apply", 0x1234, 1.0f32.to_bits(), -1)]
        );
        larp_hle::settings::ask_lens_flare(true);
        assert_eq!(runs().len(), 1, "back again");
    }
}
