//! From PengVIn 0.3.2 (`crates/pengvin-game/src/leg_ik_bound.rs`, GPL-3.0-or-later): its sites and its code, put in place by
//! `super`.
//!
//! Null-bound guards for the Leg/Foot IK solvers (retail build `1.0.2.1`).
//!
//! **What goes wrong.** The Ped Leg/Foot IK solver (`CLegIkSolver`) caches a pointer to the Ped's
//! physics/mover component (`0x32`, looked up via `+0x4E6_3D10`) in `[state + 0x8]` (including in
//! the persistent `0x530`-byte state at `[solver + 0x308]` reused by the async MoVE job callback
//! `+0x340_7B40`). That component's `+0x928` field holds a nullable physics bound pointer whose
//! `+0x28` float is the vertical offset; reset/teardown paths such as `+0x4B4_0780` (`+0x4B4_0948`)
//! and `+0x0AA_F0F0` (`+0x0AA_F6AE`) clear `[comp + 0x928] = 0` while the Ped component remains
//! alive, and other callers of `+0x4E6_3D10` (`+0x05B_9B05`, `+0x07B_760D`, `+0x081_5B52`,
//! `+0x38C_05D2`) explicitly null-check `[comp + 0x928]` before reading `[bound + 0x28]`.
//!
//! Six Leg/Foot IK solver functions check `[state + 0x8] != 0` (with a built-in fallback branch)
//! or look up component `0x32`, then dereference `[[comp + 0x928] + 0x28]` without testing
//! `[comp + 0x928]` for null:
//! - `+0x202_1010`: async pelvis IK (`+0x202_1665`, `vaddss xmm0, xmm1, [rax+0x28]`)
//! - `+0x340_A190`: async foot IK (`+0x340_A489`, `vmovss xmm11, [rax+0x28]`)
//! - `+0x00D_5BE0`: sync pelvis IK (`+0x00D_6458`, `vaddss xmm0, xmm1, [rax+0x28]`)
//! - `+0x00D_1530`: sync foot IK (`+0x00D_1823`, `vmovss xmm10, [rax+0x28]`)
//! - `+0x00C_A9A0`: Leg IK root-height helper (`+0x00C_AA81`, `vbroadcastss xmm1, [rax+0x28]`)
//! - `+0x202_6F30`: Leg IK contact Z-offset helper (`+0x202_6FDE`, `vaddss xmm0, xmm0, [rax+0x28]`)
//!
//! **What this does.** Verifies the retail bytes of all six functions and places near stubs:
//! 1. At each entry check (the first five functions), routes to the title's own fallback branch
//!    whenever `[comp + 0x928]` is already null.
//! 2. At every `[comp + 0x928] -> +0x28` dereference site (all six functions), also checks the
//!    loaded pointer locally so a concurrent `[comp + 0x928] = 0` write between the entry check
//!    and the dereference cannot fault (treating the missing bound offset as `0.0`, or skipping
//!    the Z adjustment in `+0x202_6F30`).

use super::{absolute_jump, detour};

// --- 1. Async pelvis IK (+0x202_1010) ----------------------------------------------------------

/// `cmp qword ptr [rsi+0x8], 0; je +0x202_16DD`.
const ASYNC_PELVIS_CHECK_AT: usize = 0x202_15C5;
const ASYNC_PELVIS_CHECK: [u8; 11] = [
    0x48, 0x83, 0x7E, 0x08, 0x00, 0x0F, 0x84, 0x0D, 0x01, 0x00, 0x00,
];
const ASYNC_PELVIS_CONT: usize = ASYNC_PELVIS_CHECK_AT + ASYNC_PELVIS_CHECK.len();
const ASYNC_PELVIS_FALLBACK: usize = 0x202_16DD;

/// `mov rax, [rax+0x928]; vfmsub213ss xmm1, xmm6, xmm0; vaddss xmm0, xmm1, [rax+0x28]`.
const ASYNC_PELVIS_DEREF_AT: usize = 0x202_1659;
const ASYNC_PELVIS_DEREF: [u8; 17] = [
    0x48, 0x8B, 0x80, 0x28, 0x09, 0x00, 0x00, 0xC4, 0xE2, 0x49, 0xAB, 0xC8, 0xC5, 0xF2, 0x58,
    0x40, 0x28,
];
const ASYNC_PELVIS_DEREF_CONT: usize = ASYNC_PELVIS_DEREF_AT + ASYNC_PELVIS_DEREF.len();

// --- 2. Async foot IK (+0x340_A190) ------------------------------------------------------------

/// `cmp qword ptr [rdi+0x8], 0; je +0x340_A386`.
const ASYNC_FOOT_CHECK_AT: usize = 0x340_A363;
const ASYNC_FOOT_CHECK: [u8; 7] = [0x48, 0x83, 0x7F, 0x08, 0x00, 0x74, 0x1C];
const ASYNC_FOOT_CONT: usize = ASYNC_FOOT_CHECK_AT + ASYNC_FOOT_CHECK.len();
const ASYNC_FOOT_FALLBACK: usize = 0x340_A386;

/// `mov rax, [rax+0x928]; vmovss xmm11, [rax+0x28]`.
const ASYNC_FOOT_DEREF_AT: usize = 0x340_A482;
const ASYNC_FOOT_DEREF: [u8; 12] = [
    0x48, 0x8B, 0x80, 0x28, 0x09, 0x00, 0x00, 0xC5, 0x7A, 0x10, 0x58, 0x28,
];
const ASYNC_FOOT_DEREF_CONT: usize = ASYNC_FOOT_DEREF_AT + ASYNC_FOOT_DEREF.len();

// --- 3. Sync pelvis IK (+0x00D_5BE0) -----------------------------------------------------------

/// `cmp qword ptr [rsi+0x8], 0; je +0x00D_6262`.
const SYNC_PELVIS_CHECK_AT: usize = 0x00D_6243;
const SYNC_PELVIS_CHECK: [u8; 7] = [0x48, 0x83, 0x7E, 0x08, 0x00, 0x74, 0x18];
const SYNC_PELVIS_CONT: usize = SYNC_PELVIS_CHECK_AT + SYNC_PELVIS_CHECK.len();
const SYNC_PELVIS_FALLBACK: usize = 0x00D_6262;

/// `mov rax, [rax+0x928]; vfmsub213ss xmm1, xmm7, xmm0; vaddss xmm0, xmm1, [rax+0x28]`.
const SYNC_PELVIS_DEREF_AT: usize = 0x00D_644C;
const SYNC_PELVIS_DEREF: [u8; 17] = [
    0x48, 0x8B, 0x80, 0x28, 0x09, 0x00, 0x00, 0xC4, 0xE2, 0x41, 0xAB, 0xC8, 0xC5, 0xF2, 0x58,
    0x40, 0x28,
];
const SYNC_PELVIS_DEREF_CONT: usize = SYNC_PELVIS_DEREF_AT + SYNC_PELVIS_DEREF.len();

// --- 4. Sync foot IK (+0x00D_1530) -------------------------------------------------------------

/// `cmp qword ptr [rdi+0x8], 0; je +0x00D_171F`.
const SYNC_FOOT_CHECK_AT: usize = 0x00D_16FF;
const SYNC_FOOT_CHECK: [u8; 7] = [0x48, 0x83, 0x7F, 0x08, 0x00, 0x74, 0x19];
const SYNC_FOOT_CONT: usize = SYNC_FOOT_CHECK_AT + SYNC_FOOT_CHECK.len();
const SYNC_FOOT_FALLBACK: usize = 0x00D_171F;

/// `mov rax, [rax+0x928]; vmovss xmm10, [rax+0x28]`.
const SYNC_FOOT_DEREF_AT: usize = 0x00D_181C;
const SYNC_FOOT_DEREF: [u8; 12] = [
    0x48, 0x8B, 0x80, 0x28, 0x09, 0x00, 0x00, 0xC5, 0x7A, 0x10, 0x50, 0x28,
];
const SYNC_FOOT_DEREF_CONT: usize = SYNC_FOOT_DEREF_AT + SYNC_FOOT_DEREF.len();

// --- 5. Leg IK root-height helper (+0x00C_A9A0) ------------------------------------------------

/// `test r14, r14; sete cl; or cl, al; jne +0x00C_AA93`.
const ROOT_HELPER_CHECK_AT: usize = 0x00C_AA2A;
const ROOT_HELPER_CHECK: [u8; 10] = [0x4D, 0x85, 0xF6, 0x0F, 0x94, 0xC1, 0x08, 0xC1, 0x75, 0x5F];
const ROOT_HELPER_CONT: usize = ROOT_HELPER_CHECK_AT + ROOT_HELPER_CHECK.len();
const ROOT_HELPER_FALLBACK: usize = 0x00C_AA93;

/// `mov rax, [r14+0x928]; vmulps xmm0, xmm0, xmm6; vbroadcastss xmm1, [rax+0x28];`
/// `vsubps xmm1, xmm0, xmm1; vblendps xmm7, xmm0, xmm1, 0x4`.
const ROOT_HELPER_DEREF_AT: usize = 0x00C_AA76;
const ROOT_HELPER_DEREF: [u8; 27] = [
    0x49, 0x8B, 0x86, 0x28, 0x09, 0x00, 0x00, 0xC5, 0xF8, 0x59, 0xC6, 0xC4, 0xE2, 0x79, 0x18,
    0x48, 0x28, 0xC5, 0xF8, 0x5C, 0xC9, 0xC4, 0xE3, 0x79, 0x0C, 0xF9, 0x04,
];
const ROOT_HELPER_DEREF_CONT: usize = ROOT_HELPER_DEREF_AT + ROOT_HELPER_DEREF.len();

// --- 6. Leg IK contact Z-offset helper (+0x202_6F30) -------------------------------------------

/// `mov rax, [rax+0x928]; vshufpd xmm0, xmm7, xmm7, 0x1; vaddss xmm0, xmm0, [rax+0x28]`.
/// Stops before `+0x202_6FE3` (`vinsertps xmm7, xmm7, xmm0, 0x20`), which is also targeted by
/// `jmp +0x202_6FE3` at `+0x202_70F7`.
const CONTACT_Z_DEREF_AT: usize = 0x202_6FD2;
const CONTACT_Z_DEREF: [u8; 17] = [
    0x48, 0x8B, 0x80, 0x28, 0x09, 0x00, 0x00, 0xC5, 0xC1, 0xC6, 0xC7, 0x01, 0xC5, 0xFA, 0x58,
    0x40, 0x28,
];
const CONTACT_Z_INSERT_AT: usize = 0x202_6FE3;
const CONTACT_Z_INSERT: [u8; 6] = [0xC4, 0xE3, 0x41, 0x21, 0xF8, 0x20];
const CONTACT_Z_SKIP: usize = 0x202_6FE9;

const ANCHORS: [(usize, &[u8]); 12] = [
    (ASYNC_PELVIS_CHECK_AT, &ASYNC_PELVIS_CHECK),
    (ASYNC_PELVIS_DEREF_AT, &ASYNC_PELVIS_DEREF),
    (ASYNC_FOOT_CHECK_AT, &ASYNC_FOOT_CHECK),
    (ASYNC_FOOT_DEREF_AT, &ASYNC_FOOT_DEREF),
    (SYNC_PELVIS_CHECK_AT, &SYNC_PELVIS_CHECK),
    (SYNC_PELVIS_DEREF_AT, &SYNC_PELVIS_DEREF),
    (SYNC_FOOT_CHECK_AT, &SYNC_FOOT_CHECK),
    (SYNC_FOOT_DEREF_AT, &SYNC_FOOT_DEREF),
    (ROOT_HELPER_CHECK_AT, &ROOT_HELPER_CHECK),
    (ROOT_HELPER_DEREF_AT, &ROOT_HELPER_DEREF),
    (CONTACT_Z_DEREF_AT, &CONTACT_Z_DEREF),
    (CONTACT_Z_INSERT_AT, &CONTACT_Z_INSERT),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::gamecode) enum Outcome {
    Placed,
    Differs,
    Failed(&'static str),
}

/// Loads `[state + 0x8]` (`state` encoded via `load_modrm`: `0x46` for `rsi`, `0x47` for `rdi`),
/// jumps to `fallback` if `comp == 0 || [comp + 0x928] == 0`, otherwise continues to `cont`.
/// Clobbers `rax` and flags (both dead at all four solver entry checks).
fn state_bound_check_stub(base: usize, load_modrm: u8, cont: usize, fallback: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    code.extend_from_slice(&[
        0x48, 0x8B, load_modrm, 0x08, // mov rax, [rsi|rdi + 0x8]
        0x48, 0x85, 0xC0, // test rax, rax
        0x74, 0x00, // je fallback
    ]);
    let je_null_comp = code.len() - 1;
    code.extend_from_slice(&[
        0x48, 0x83, 0xB8, 0x28, 0x09, 0x00, 0x00, 0x00, // cmp qword ptr [rax + 0x928], 0
        0x74, 0x00, // je fallback
    ]);
    let je_null_bound = code.len() - 1;
    code.extend_from_slice(&absolute_jump(base.wrapping_add(cont)));
    let fb = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(fallback)));
    code[je_null_comp] = (fb - (je_null_comp + 1)) as u8;
    code[je_null_bound] = (fb - (je_null_bound + 1)) as u8;
    code
}

/// Guards `mov rax, [rax+0x928]; vfmsub213ss xmm1, xmm6|xmm7, xmm0; vaddss xmm0, xmm1, [rax+0x28]`.
/// When `[rax + 0x928]` is null, copies `xmm1` into `xmm0` (adding `0.0`) and continues to `cont`.
fn pelvis_deref_stub(base: usize, vfmsub_bytes: &[u8; 5], cont: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    code.extend_from_slice(&[0x48, 0x8B, 0x80, 0x28, 0x09, 0x00, 0x00]); // mov rax, [rax+0x928]
    code.extend_from_slice(vfmsub_bytes); // vfmsub213ss xmm1, xmm6|xmm7, xmm0
    code.extend_from_slice(&[
        0x48, 0x85, 0xC0, // test rax, rax
        0x74, 0x00, // je null_bound
    ]);
    let je_null = code.len() - 1;
    code.extend_from_slice(&[0xC5, 0xF2, 0x58, 0x40, 0x28]); // vaddss xmm0, xmm1, [rax+0x28]
    code.extend_from_slice(&absolute_jump(base.wrapping_add(cont)));
    let null_bound = code.len();
    code.extend_from_slice(&[0xC5, 0xF8, 0x28, 0xC1]); // vmovaps xmm0, xmm1
    code.extend_from_slice(&absolute_jump(base.wrapping_add(cont)));
    code[je_null] = (null_bound - (je_null + 1)) as u8;
    code
}

/// Guards `mov rax, [rax+0x928]; vmovss xmm10|xmm11, [rax+0x28]`.
/// When `[rax + 0x928]` is null, zeroes the destination XMM register and continues to `cont`.
fn foot_deref_stub(
    base: usize,
    vmovss_bytes: &[u8; 5],
    vxorps_bytes: &[u8; 5],
    cont: usize,
) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    code.extend_from_slice(&[
        0x48, 0x8B, 0x80, 0x28, 0x09, 0x00, 0x00, // mov rax, [rax+0x928]
        0x48, 0x85, 0xC0, // test rax, rax
        0x74, 0x00, // je null_bound
    ]);
    let je_null = code.len() - 1;
    code.extend_from_slice(vmovss_bytes); // vmovss xmm10|xmm11, [rax+0x28]
    code.extend_from_slice(&absolute_jump(base.wrapping_add(cont)));
    let null_bound = code.len();
    code.extend_from_slice(vxorps_bytes); // vxorps xmm10|xmm11, xmm10|xmm11, xmm10|xmm11
    code.extend_from_slice(&absolute_jump(base.wrapping_add(cont)));
    code[je_null] = (null_bound - (je_null + 1)) as u8;
    code
}

/// Entry guard for `+0x00C_AA2A`: routes to `+0x00C_AA93` if `al != 0 || r14 == 0 || [r14+0x928] == 0`.
fn root_helper_check_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    code.extend_from_slice(&[
        0x84, 0xC0, // test al, al
        0x75, 0x00, // jne fallback
    ]);
    let jne_al = code.len() - 1;
    code.extend_from_slice(&[
        0x4D, 0x85, 0xF6, // test r14, r14
        0x74, 0x00, // je fallback
    ]);
    let je_r14 = code.len() - 1;
    code.extend_from_slice(&[
        0x49, 0x83, 0xBE, 0x28, 0x09, 0x00, 0x00, 0x00, // cmp qword ptr [r14+0x928], 0
        0x74, 0x00, // je fallback
    ]);
    let je_bound = code.len() - 1;
    code.extend_from_slice(&absolute_jump(base.wrapping_add(ROOT_HELPER_CONT)));
    let fb = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(ROOT_HELPER_FALLBACK)));
    code[jne_al] = (fb - (jne_al + 1)) as u8;
    code[je_r14] = (fb - (je_r14 + 1)) as u8;
    code[je_bound] = (fb - (je_bound + 1)) as u8;
    code
}

/// Deref guard for `+0x00C_AA76`: when `[r14 + 0x928]` is null, sets `xmm7 = xmm0 * xmm6`
/// (skipping subtraction of `[bound + 0x28]`) and continues to `+0x00C_AA91`.
fn root_helper_deref_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    code.extend_from_slice(&[
        0x49, 0x8B, 0x86, 0x28, 0x09, 0x00, 0x00, // mov rax, [r14+0x928]
        0xC5, 0xF8, 0x59, 0xC6, // vmulps xmm0, xmm0, xmm6
        0x48, 0x85, 0xC0, // test rax, rax
        0x74, 0x00, // je null_bound
    ]);
    let je_null = code.len() - 1;
    code.extend_from_slice(&[
        0xC4, 0xE2, 0x79, 0x18, 0x48, 0x28, // vbroadcastss xmm1, dword ptr [rax+0x28]
        0xC5, 0xF8, 0x5C, 0xC9, // vsubps xmm1, xmm0, xmm1
        0xC4, 0xE3, 0x79, 0x0C, 0xF9, 0x04, // vblendps xmm7, xmm0, xmm1, 0x4
    ]);
    code.extend_from_slice(&absolute_jump(base.wrapping_add(ROOT_HELPER_DEREF_CONT)));
    let null_bound = code.len();
    code.extend_from_slice(&[0xC5, 0xF8, 0x28, 0xF8]); // vmovaps xmm7, xmm0
    code.extend_from_slice(&absolute_jump(base.wrapping_add(ROOT_HELPER_DEREF_CONT)));
    code[je_null] = (null_bound - (je_null + 1)) as u8;
    code
}

/// Deref guard for `+0x202_6FD2`: checks both `rax` (component `0x32`) and `[rax + 0x928]`
/// (physics bound); skips to `+0x202_6FE9` leaving `xmm7` unchanged if either is null.
fn contact_z_deref_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    code.extend_from_slice(&[
        0x48, 0x85, 0xC0, // test rax, rax
        0x74, 0x00, // je skip
    ]);
    let je_comp = code.len() - 1;
    code.extend_from_slice(&[
        0x48, 0x8B, 0x80, 0x28, 0x09, 0x00, 0x00, // mov rax, [rax+0x928]
        0x48, 0x85, 0xC0, // test rax, rax
        0x74, 0x00, // je skip
    ]);
    let je_bound = code.len() - 1;
    code.extend_from_slice(&[
        0xC5, 0xC1, 0xC6, 0xC7, 0x01, // vshufpd xmm0, xmm7, xmm7, 0x1
        0xC5, 0xFA, 0x58, 0x40, 0x28, // vaddss xmm0, xmm0, dword ptr [rax+0x28]
    ]);
    code.extend_from_slice(&absolute_jump(base.wrapping_add(CONTACT_Z_INSERT_AT)));
    let skip = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(CONTACT_Z_SKIP)));
    code[je_comp] = (skip - (je_comp + 1)) as u8;
    code[je_bound] = (skip - (je_bound + 1)) as u8;
    code
}

struct Patch {
    name: &'static str,
    rva: usize,
    old: &'static [u8],
    stub: Vec<u8>,
}

fn build_patches(base: usize) -> [Patch; 11] {
    [
        Patch {
            name: "async pelvis check",
            rva: ASYNC_PELVIS_CHECK_AT,
            old: &ASYNC_PELVIS_CHECK,
            stub: state_bound_check_stub(base, 0x46, ASYNC_PELVIS_CONT, ASYNC_PELVIS_FALLBACK),
        },
        Patch {
            name: "async pelvis deref",
            rva: ASYNC_PELVIS_DEREF_AT,
            old: &ASYNC_PELVIS_DEREF,
            stub: pelvis_deref_stub(base, &[0xC4, 0xE2, 0x49, 0xAB, 0xC8], ASYNC_PELVIS_DEREF_CONT),
        },
        Patch {
            name: "async foot check",
            rva: ASYNC_FOOT_CHECK_AT,
            old: &ASYNC_FOOT_CHECK,
            stub: state_bound_check_stub(base, 0x47, ASYNC_FOOT_CONT, ASYNC_FOOT_FALLBACK),
        },
        Patch {
            name: "async foot deref",
            rva: ASYNC_FOOT_DEREF_AT,
            old: &ASYNC_FOOT_DEREF,
            stub: foot_deref_stub(
                base,
                &[0xC5, 0x7A, 0x10, 0x58, 0x28], // vmovss xmm11, [rax+0x28]
                &[0xC4, 0x41, 0x20, 0x57, 0xDB], // vxorps xmm11, xmm11, xmm11
                ASYNC_FOOT_DEREF_CONT,
            ),
        },
        Patch {
            name: "sync pelvis check",
            rva: SYNC_PELVIS_CHECK_AT,
            old: &SYNC_PELVIS_CHECK,
            stub: state_bound_check_stub(base, 0x46, SYNC_PELVIS_CONT, SYNC_PELVIS_FALLBACK),
        },
        Patch {
            name: "sync pelvis deref",
            rva: SYNC_PELVIS_DEREF_AT,
            old: &SYNC_PELVIS_DEREF,
            stub: pelvis_deref_stub(base, &[0xC4, 0xE2, 0x41, 0xAB, 0xC8], SYNC_PELVIS_DEREF_CONT),
        },
        Patch {
            name: "sync foot check",
            rva: SYNC_FOOT_CHECK_AT,
            old: &SYNC_FOOT_CHECK,
            stub: state_bound_check_stub(base, 0x47, SYNC_FOOT_CONT, SYNC_FOOT_FALLBACK),
        },
        Patch {
            name: "sync foot deref",
            rva: SYNC_FOOT_DEREF_AT,
            old: &SYNC_FOOT_DEREF,
            stub: foot_deref_stub(
                base,
                &[0xC5, 0x7A, 0x10, 0x50, 0x28], // vmovss xmm10, [rax+0x28]
                &[0xC4, 0x41, 0x28, 0x57, 0xD2], // vxorps xmm10, xmm10, xmm10
                SYNC_FOOT_DEREF_CONT,
            ),
        },
        Patch {
            name: "root helper check",
            rva: ROOT_HELPER_CHECK_AT,
            old: &ROOT_HELPER_CHECK,
            stub: root_helper_check_stub(base),
        },
        Patch {
            name: "root helper deref",
            rva: ROOT_HELPER_DEREF_AT,
            old: &ROOT_HELPER_DEREF,
            stub: root_helper_deref_stub(base),
        },
        Patch {
            name: "contact Z deref",
            rva: CONTACT_Z_DEREF_AT,
            old: &CONTACT_Z_DEREF,
            stub: contact_z_deref_stub(base),
        },
    ]
}

/// # Safety
/// Every anchor in `ANCHORS` lies inside mapped, idle code at `base.wrapping_add(rva)`.
unsafe fn verify_and_patch(base: usize) -> Outcome {
    for &(rva, expected) in &ANCHORS {
        // SAFETY: caller verified bounds into the mapped image.
        let found = unsafe {
            std::slice::from_raw_parts(base.wrapping_add(rva) as *const u8, expected.len())
        };
        if found != expected {
            return Outcome::Differs;
        }
    }
    let patches = build_patches(base);
    let mut placed: Vec<(usize, &'static [u8])> = Vec::with_capacity(patches.len());
    for patch in &patches {
        let addr = base.wrapping_add(patch.rva);
        // SAFETY: exact retail sequences verified above; no outside branch lands mid-sequence;
        // every stub preserves all live registers and jumps only to verified continuations.
        if let Err(error) = unsafe { detour::jump_stub(addr, patch.old, &patch.stub) } {
            tracing::warn!(
                site = patch.name,
                rva = format_args!("{:#x}", patch.rva),
                %error,
                "leg IK bound guard: could not place stub, restoring prior sites"
            );
            for (prev_addr, prev_old) in placed.into_iter().rev() {
                // SAFETY: reverting idle sites we just patched.
                let _ = unsafe { detour::restore_bytes(prev_addr, prev_old) };
            }
            return Outcome::Failed(patch.name);
        }
        placed.push((addr, patch.old));
    }
    Outcome::Placed
}

/// Guards all six Leg/Foot IK solver sites against null `[comp_32 + 0x928]` physics bounds.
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
            "leg IK bound guard: not placed, RVA outside image"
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
