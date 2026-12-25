//! From PengVIn 0.3.2 (`crates/pengvin-game/src/entity_lookup.rs`, GPL-3.0-or-later): its sites and its code, put in place by
//! `super`.
//!
//! Swiss-table probe termination fix for the draw-list entity lookup at `+0x50E_B750`
//! (retail build `1.0.2.1`).
//!
//! **What goes wrong.** Frame `N-1`'s tail job (`+0xC6_3090`) dispatches low-priority async body
//! work (`+0x25D_8000 -> +0x3_17F0 -> +0x3_1890 -> +0x50E_B750`) that runs across the frame
//! boundary while `title main` advances Frame `N` (including streaming/teleports that delete or
//! recycle entities). Frame `N`'s clear jobs (`+0x55B_FA00` and `+0x55A_F8E0`) block on counters
//! decremented only after `+0x3_1890` finishes.
//!
//! `+0x50E_B750` computes the entity's handle live from `fwPool::marks[index]` (so a deleted or
//! recycled entity yields a newer generation than the one inserted into the frame's Swiss table
//! at `+0x876_FC50`) and probes the table without checking for either an empty table (`+0x876_FC48`
//! == 0 / null pointer) or an empty control byte (`0x80`). Every other lookup of `+0x876_FC50`
//! (`+0x56C_6340`, `+0x4F1_3AE1`, `+0x554_F7E0`) checks both and returns cleanly on miss;
//! `+0x50E_B750` loops `inc eax; jmp +0x50E_B80F` forever, wedging Frame `N` until the 30 s hang
//! watchdog fires.
//!
//! **What this does.** Verifies the retail bytes of `+0x50E_B750` and places two near stubs:
//! 1. At `+0x50E_B9D1` (the probe miss path, zero hot-path overhead): reloads the current group's
//!    16 control bytes, runs the same `vpsignb` + `vpmovmskb` empty-slot (`0x80`) test as
//!    `+0x56C_63E1`, and jumps to `+0x50E_B750`'s clean `void` epilogue (`+0x50E_B910`) if an
//!    empty slot is present; otherwise continues probing the next group.
//! 2. At `+0x50E_B805` (before the probe loop): exits to `+0x50E_B910` if the table pointer
//!    (`rdx`) is null or `group_count == 0` (`r10d == 0xFFFF_FFFF`).

use super::{absolute_jump, detour};

/// `mov r10d, [rip + 0x3684490]` (`TABLE_CAP_RVA`).
const CAP_LOAD_AT: usize = 0x50E_B7B1;
const CAP_LOAD: [u8; 7] = [0x44, 0x8B, 0x15, 0x90, 0x44, 0x68, 0x03];

/// `dec r10d` (`group_mask = group_count - 1`).
const DEC_CAP_AT: usize = 0x50E_B7DD;
const DEC_CAP: [u8; 3] = [0x41, 0xFF, 0xCA];

/// `mov rdx, [rip + 0x3684455]` (`TABLE_PTR_RVA`).
const PTR_LOAD_AT: usize = 0x50E_B7F4;
const PTR_LOAD: [u8; 7] = [0x48, 0x8B, 0x15, 0x55, 0x44, 0x68, 0x03];

/// `vmovd xmm0, r11d; vpbroadcastb xmm0, xmm0` immediately before the probe loop.
const SETUP_XMM0_AT: usize = 0x50E_B805;
const SETUP_XMM0: [u8; 10] = [0xC4, 0xC1, 0x79, 0x6E, 0xC3, 0xC4, 0xE2, 0x79, 0x78, 0xC0];

/// Probe loop head through `je +0x50E_B9D1`:
/// `and eax, r10d; lea rbx, [rax+rax*8]; shl rbx, 4; vpcmpeqb xmm1, xmm0, [rdx+rbx];`
/// `vpmovmskb r11d, xmm1; test r11d, r11d; je +0x50E_B9D1`.
const LOOP_HEAD_AT: usize = 0x50E_B80F;
const LOOP_HEAD: [u8; 29] = [
    0x44, 0x21, 0xD0, 0x48, 0x8D, 0x1C, 0xC0, 0x48, 0xC1, 0xE3, 0x04, 0xC5, 0xF9, 0x74, 0x0C,
    0x1A, 0xC5, 0x79, 0xD7, 0xD9, 0x45, 0x85, 0xDB, 0x0F, 0x84, 0xA5, 0x01, 0x00, 0x00,
];

/// Clean `void` epilogue: `add rsp, 0x28; pop rbx..r15; ret`.
const EPILOGUE_AT: usize = 0x50E_B910;
const EPILOGUE: [u8; 17] = [
    0x48, 0x83, 0xC4, 0x28, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41,
    0x5F, 0xC3,
];

/// `blsr r14d, r14d; jne +0x50E_B833; inc eax; jmp +0x50E_B80F`.
const MISS_TAIL_AT: usize = 0x50E_B9C6;
const MISS_TAIL: [u8; 18] = [
    0xC4, 0xC2, 0x08, 0xF3, 0xCE, 0x0F, 0x85, 0x62, 0xFE, 0xFF, 0xFF, 0xFF, 0xC0, 0xE9, 0x37,
    0xFE, 0xFF, 0xFF,
];

/// `inc eax; jmp +0x50E_B80F` — the unguarded miss continuation at the tail of [`MISS_TAIL`].
const MISS_NEXT_AT: usize = 0x50E_B9D1;
const MISS_NEXT: [u8; 7] = [0xFF, 0xC0, 0xE9, 0x37, 0xFE, 0xFF, 0xFF];

const ANCHORS: [(usize, &[u8]); 7] = [
    (CAP_LOAD_AT, &CAP_LOAD),
    (DEC_CAP_AT, &DEC_CAP),
    (PTR_LOAD_AT, &PTR_LOAD),
    (SETUP_XMM0_AT, &SETUP_XMM0),
    (LOOP_HEAD_AT, &LOOP_HEAD),
    (EPILOGUE_AT, &EPILOGUE),
    (MISS_TAIL_AT, &MISS_TAIL),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::gamecode) enum Outcome {
    Placed,
    Differs,
    Failed(&'static str),
}

/// Checks `rdx != 0 && r10d != 0xFFFF_FFFF` (non-empty table) before running `SETUP_XMM0` and
/// entering the probe loop; exits via the clean epilogue otherwise.
fn entry_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    // test rdx, rdx; je epilogue
    code.extend_from_slice(&[0x48, 0x85, 0xD2, 0x74, 0x00]);
    let je_null = code.len() - 1;
    // cmp r10d, -1; je epilogue
    code.extend_from_slice(&[0x41, 0x83, 0xFA, 0xFF, 0x74, 0x00]);
    let je_empty = code.len() - 1;
    // Original displaced instructions: vmovd xmm0, r11d; vpbroadcastb xmm0, xmm0
    code.extend_from_slice(&SETUP_XMM0);
    code.extend_from_slice(&absolute_jump(base.wrapping_add(LOOP_HEAD_AT)));
    let epilogue = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(EPILOGUE_AT)));
    code[je_null] = (epilogue - (je_null + 1)) as u8;
    code[je_empty] = (epilogue - (je_empty + 1)) as u8;
    code
}

/// Checks the current group's 16 control bytes for an empty slot (`0x80`) on a probe miss.
///
/// Recomputes `rbx = rax * 0x90` because `rbx` holds `group * 0x90` when entered from the `je`
/// miss at `+0x50E_B826` and `rdx + group * 0x90` when falling through from `blsr` at
/// `+0x50E_B9CB`. `rax` was zero-extended and masked by `and eax, r10d` at `+0x50E_B80F` and is
/// untouched across both paths. `rbx`, `r11d`, and `xmm1` are scratch on both the loop-back and
/// epilogue exits.
fn miss_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    code.extend_from_slice(&[
        0x48, 0x8D, 0x1C, 0xC0, // lea rbx, [rax + rax*8]
        0x48, 0xC1, 0xE3, 0x04, // shl rbx, 4
        0xC5, 0xF9, 0x6F, 0x0C, 0x1A, // vmovdqa xmm1, xmmword ptr [rdx + rbx]
        0xC4, 0xE2, 0x71, 0x08, 0xC9, // vpsignb xmm1, xmm1, xmm1
        0xC5, 0x79, 0xD7, 0xD9, // vpmovmskb r11d, xmm1
        0x45, 0x85, 0xDB, // test r11d, r11d
        0x75, 0x00, // jne epilogue
    ]);
    let jne_epilogue = code.len() - 1;
    code.extend_from_slice(&[0xFF, 0xC0]); // inc eax
    code.extend_from_slice(&absolute_jump(base.wrapping_add(LOOP_HEAD_AT)));
    let epilogue = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(EPILOGUE_AT)));
    code[jne_epilogue] = (epilogue - (jne_epilogue + 1)) as u8;
    code
}

/// # Safety
/// Every anchor in `ANCHORS` lies inside mapped, idle code at `base.wrapping_add(rva)`.
unsafe fn verify_and_patch(base: usize) -> Outcome {
    for &(rva, expected) in &ANCHORS {
        // SAFETY: caller verified bounds into the mapped image.
        let found = unsafe { std::slice::from_raw_parts(base.wrapping_add(rva) as *const u8, expected.len()) };
        if found != expected {
            return Outcome::Differs;
        }
    }
    let miss = miss_guard_stub(base);
    let entry = entry_guard_stub(base);
    // SAFETY: exact retail sequences verified above; no outside branch lands mid-sequence;
    // stubs preserve every live register and jump only to LOOP_HEAD_AT or EPILOGUE_AT.
    if let Err(error) = unsafe { detour::jump_stub(base.wrapping_add(MISS_NEXT_AT), &MISS_NEXT, &miss) } {
        tracing::warn!(%error, "entity lookup: could not place empty-slot probe guard");
        return Outcome::Failed("the empty-slot stub could not be placed");
    }
    // SAFETY: as above.
    if let Err(error) = unsafe { detour::jump_stub(base.wrapping_add(SETUP_XMM0_AT), &SETUP_XMM0, &entry) } {
        tracing::warn!(%error, "entity lookup: could not place empty-table guard, restoring probe");
        // SAFETY: reverting the idle site we just patched.
        let _ = unsafe { detour::restore_bytes(base.wrapping_add(MISS_NEXT_AT), &MISS_NEXT) };
        return Outcome::Failed("the empty-table stub could not be placed");
    }
    Outcome::Placed
}

/// Guards `+0x50E_B750`'s Swiss-table probe against missing handles and empty tables.
///
/// # Safety
/// `base..base + size` must be the mapped title image, stay mapped for the rest of the process,
/// and no title thread may be executing yet.
pub(in crate::gamecode) unsafe fn install(base: usize, size: usize) -> Result<(), String> {
    let fits = ANCHORS
        .iter()
        .all(|&(rva, bytes)| rva.checked_add(bytes.len()).is_some_and(|end| end <= size));
    if !fits {
        tracing::warn!(
            image_size = format_args!("{size:#x}"),
            "entity lookup: probe guard not placed, RVA outside image"
        );
        return Err("outside the image".into());
    }
    // SAFETY: all anchor RVAs verified within `0..size` above.
    match unsafe { verify_and_patch(base) } {
        Outcome::Placed => Ok(()),
        Outcome::Differs => Err("other bytes".into()),
        Outcome::Failed(what) => Err(what.into()),
    }
}
