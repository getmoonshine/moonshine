//! From PengVIn 0.3.2 (`crates/pengvin-game/src/task_delete_sync.rs`, GPL-3.0-or-later): its sites and its code, put in place by
//! `super`.
//!
//! Synchronizes the title's `g_bAllowImmediateTaskDelete` flag (`0x6C6_FA55`, retail `1.0.2.1`).
//!
//! **What goes wrong.** `CTask::Delete` (`0x48_2540`) inspects global byte `0x6C6_FA55`:
//! when `1`, it destroys the task immediately (`vtable[0](task, 1)`, running `~aiTask` ->
//! `~fwRefAwareBase` and overwriting `[task]` with the `fwRefAwareBase` vtable `0x66C_7160`);
//! when `0`, worker threads with a TLS deferred-ops table (`[tls + 0x1400]`) enqueue deferred
//! destruction onto `[0x997_5298]` instead, leaving the task vtable intact until the parallel
//! phase ends.
//!
//! Every write to `0x6C6_FA55` goes through `0x51E_E620` (`SetImmediateDelete(bool)`), which has
//! seven call sites across four independent subsystems — only one of which uses the atomic
//! refcount at `0x712_77D8`:
//!
//! 1. **Refcounted DAGs** (`0x51E_E600` inc / `0x509_8920` dec on `0x712_77D8`): clears the flag
//!    on `0 -> 1` and sets it to `1` on `1 -> 0` (also without serializing the flag store against
//!    concurrent transitions).
//! 2. **Ped AI Phase 0** (`0x9_36B0`): checks the flag on enter (`0x9_383F`) and skips the write
//!    if already `0`, never increments `0x712_77D8`, and unconditionally writes `1` on leave
//!    (`0x9_36DF`).
//! 3. **Simulation DAG `[0xAB7_60A0]`** (`0x20A_6230`): toggles `0x6C6_FA55` directly from bit 1
//!    of `[dag + 0x480]` (bypassing `0x712_77D8`), writing `1` at Stage 0 (`edx = 0`) even while
//!    the parallel World/Entity DAG `[0xA21_0C48]` is active, and passing `edx = 2` (bit 1 still
//!    set) at DAG end (`0x60_EC85`).
//! 4. **Scoped guard** (`0x5BA_6E90`): saves the byte at `0x5BA_6ED7`, clears it if `1`, and
//!    restores `1` at `0x5BA_6F7F` even if another subsystem entered a parallel phase meanwhile.
//!
//! Every frame, `0x7C_E6D0` launches `[0xAB7_60A0]` (Ped AI) and `[0xA21_0C48]` (refcounted DAG)
//! concurrently, and `0x390_DF70` waits for `[0xA21_0C48]` first (`0x390_E035 -> 0xA6_1240 ->
//! 0x509_8920`) before waiting for `[0xAB7_60A0]` (`0x390_E041 -> 0x60_EC60`). Whenever
//! `[0xA21_0C48]` finishes while Ped AI Phase 0 is still executing `aiTaskTree::UpdateTask`,
//! `0x509_8920` drops `0x712_77D8` from `1 -> 0` and flips `0x6C6_FA55` to `1`. A concurrent
//! `CTask::Delete` then destroys a task mid-update, causing `aiTaskTree::UpdateTask`
//! (`0x44_C166`) to dispatch through the overwritten `fwRefAwareBase` vtable into
//! `operator delete` on a `g_TaskPool` pointer and trap with `int3` at `+0x3BF4`.
//!
//! **What this does.** Intercepts all four subsystems (all seven callers of `0x51E_E620`) and
//! linearizes their holds plus the store to `0x6C6_FA55` under one gate mutex. `0x6C6_FA55` is
//! `1` if and only if all four subsystems hold zero disables; `CTask::Delete`'s hot-path read
//! stays lock-free. Every site's exact bytes are verified before anything is patched.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use super::replace::{self, Call, Entry};

/// `g_bAllowImmediateTaskDelete` (initial value `1` in `.data`).
pub(in crate::gamecode) const FLAG_RVA: usize = 0x6C6_FA55;
/// Title's existing atomic DAG disable refcount (initial value `0` in `.bss`).
pub(in crate::gamecode) const REFCOUNT_RVA: usize = 0x712_77D8;
/// Offset of the flags dword inside `[0xAB7_60A0]`.
pub(in crate::gamecode) const SIM_DAG_FLAGS_OFFSET: usize = 0x480;

/// `SetImmediateDelete(bool cl)`: `mov [rip+...], cl; ret`.
pub(in crate::gamecode) const SET_IMMEDIATE_RVA: usize = 0x51E_E620;
pub(in crate::gamecode) const SET_IMMEDIATE_BYTES: [u8; 7] = [0x88, 0x0D, 0x2F, 0x14, 0xA8, 0x01, 0xC3];

/// `0x51E_E600`: atomic refcount increment (`0 -> 1` disables immediate delete).
pub(in crate::gamecode) const DAG_ACQUIRE_RVA: usize = 0x51E_E600;
pub(in crate::gamecode) const DAG_ACQUIRE_BYTES: [u8; 25] = [
    0xB8, 0x01, 0x00, 0x00, 0x00, 0xF0, 0x0F, 0xC1, 0x05, 0xCB, 0x91, 0xF3, 0x01, 0x85, 0xC0, 0x74,
    0x01, 0xC3, 0x31, 0xC9, 0xE9, 0x07, 0x00, 0x00, 0x00,
];

/// `0x509_8920`: atomic refcount decrement (`1 -> 0` re-enables immediate delete).
pub(in crate::gamecode) const DAG_RELEASE_RVA: usize = 0x509_8920;
pub(in crate::gamecode) const DAG_RELEASE_BYTES: [u8; 17] = [
    0xF0, 0xFF, 0x0D, 0xB1, 0xEE, 0x08, 0x02, 0x74, 0x01, 0xC3, 0xB1, 0x01, 0xE9, 0xEF, 0x5C, 0x15,
    0x00,
];

/// `0x20A_6230`: simulation DAG `[0xAB7_60A0]` flags setter (`[dag+0x480] = edx`).
pub(in crate::gamecode) const SIM_DAG_FLAGS_RVA: usize = 0x20A_6230;
pub(in crate::gamecode) const SIM_DAG_FLAGS_BYTES: [u8; 51] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCF, 0x8B, 0x89, 0x80, 0x04, 0x00, 0x00, 0x89,
    0xD6, 0x83, 0xE1, 0x02, 0xD1, 0xE9, 0x40, 0xF6, 0xC6, 0x02, 0x0F, 0x94, 0xC0, 0x30, 0xC8, 0x75,
    0x05, 0xE8, 0xCA, 0x83, 0x14, 0x03, 0x89, 0xB7, 0x80, 0x04, 0x00, 0x00, 0x48, 0x83, 0xC4, 0x28,
    0x5F, 0x5E, 0xC3,
];

/// `0x9_383F..0x9_3854` inside `0x9_36B0` (Ped AI entering Phase 0):
/// `cmp byte [0x6C6_FA55], 1; jne +0xC; xor ecx, ecx; add rsp, 0x30; pop rsi; jmp 0x51E_E620`.
pub(in crate::gamecode) const PED_AI_ENTER_CONTEXT_RVA: usize = 0x9_383F;
pub(in crate::gamecode) const PED_AI_ENTER_CONTEXT_BYTES: [u8; 21] = [
    0x80, 0x3D, 0x0F, 0xC2, 0xBD, 0x06, 0x01, 0x75, 0x0C, 0x31, 0xC9, 0x48, 0x83, 0xC4, 0x30, 0x5E,
    0xE9, 0xCC, 0xAD, 0x15, 0x05,
];
/// The `jne +0xC` patched to two NOPs so entering Phase 0 always records its hold.
pub(in crate::gamecode) const PED_AI_ENTER_JNE_RVA: usize = 0x9_3846;
pub(in crate::gamecode) const PED_AI_ENTER_JNE_PATCH: [u8; 2] = [0x90, 0x90];
/// Tail jump `jmp 0x51E_E620` redirected to `ped_ai_phase0_enter`.
pub(in crate::gamecode) const PED_AI_ENTER_JMP_RVA: usize = 0x9_384F;
pub(in crate::gamecode) const PED_AI_ENTER_JMP_BYTES: [u8; 5] = [0xE9, 0xCC, 0xAD, 0x15, 0x05];

/// `0x9_36DF` inside `0x9_36B0` (Ped AI leaving Phase 0): `call 0x51E_E620`.
pub(in crate::gamecode) const PED_AI_LEAVE_CALL_RVA: usize = 0x9_36DF;
pub(in crate::gamecode) const PED_AI_LEAVE_CALL_BYTES: [u8; 5] = [0xE8, 0x3C, 0xAF, 0x15, 0x05];

/// `0x5BA_6ED7..0x5BA_6EEB` inside `0x5BA_6E90` (scoped guard enter):
/// `mov bpl, [0x6C6_FA55]; cmp bpl, 1; jne +7; xor ecx, ecx; call 0x51E_E620`.
pub(in crate::gamecode) const SCOPED_ENTER_CONTEXT_RVA: usize = 0x5BA_6ED7;
pub(in crate::gamecode) const SCOPED_ENTER_CONTEXT_BYTES: [u8; 20] = [
    0x40, 0x8A, 0x2D, 0x77, 0x8B, 0x0C, 0x01, 0x40, 0x80, 0xFD, 0x01, 0x75, 0x07, 0x31, 0xC9, 0xE8,
    0x35, 0x77, 0x64, 0xFF,
];
/// Replaces `mov bpl, [0x6C6_FA55]` with `mov bpl, 1; nop; nop; nop; nop` so the scoped guard
/// unconditionally acquires on enter and releases on exit.
pub(in crate::gamecode) const SCOPED_ENTER_LOAD_RVA: usize = 0x5BA_6ED7;
pub(in crate::gamecode) const SCOPED_ENTER_LOAD_PATCH: [u8; 7] = [0x40, 0xB5, 0x01, 0x90, 0x90, 0x90, 0x90];
pub(in crate::gamecode) const SCOPED_ENTER_CALL_RVA: usize = 0x5BA_6EE6;
pub(in crate::gamecode) const SCOPED_ENTER_CALL_BYTES: [u8; 5] = [0xE8, 0x35, 0x77, 0x64, 0xFF];

/// `0x5BA_6F78..0x5BA_6F84` inside `0x5BA_6E90` (scoped guard leave):
/// `test bpl, bpl; je +7; mov cl, 1; call 0x51E_E620`.
pub(in crate::gamecode) const SCOPED_LEAVE_CONTEXT_RVA: usize = 0x5BA_6F78;
pub(in crate::gamecode) const SCOPED_LEAVE_CONTEXT_BYTES: [u8; 12] = [
    0x40, 0x84, 0xED, 0x74, 0x07, 0xB1, 0x01, 0xE8, 0x9C, 0x76, 0x64, 0xFF,
];
pub(in crate::gamecode) const SCOPED_LEAVE_CALL_RVA: usize = 0x5BA_6F7F;
pub(in crate::gamecode) const SCOPED_LEAVE_CALL_BYTES: [u8; 5] = [0xE8, 0x9C, 0x76, 0x64, 0xFF];

/// Pure hold state across all four subsystems controlling `g_bAllowImmediateTaskDelete`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct GateState {
    dag_holds: u32,
    ped_ai_phase0: bool,
    sim_dag_disable: bool,
    scoped_holds: u32,
}

impl GateState {
    const fn new() -> Self {
        Self {
            dag_holds: 0,
            ped_ai_phase0: false,
            sim_dag_disable: false,
            scoped_holds: 0,
        }
    }

    #[inline]
    const fn allows_immediate_delete(&self) -> bool {
        self.dag_holds == 0
            && !self.ped_ai_phase0
            && !self.sim_dag_disable
            && self.scoped_holds == 0
    }

    /// `[dag + 0x480]` disables immediate delete only when the simulation DAG is both running
    /// (bit 0) and in a non-immediate-delete stage (bit 1). Passing `0` (Stage 0) or `2` (DAG end
    /// in `0x60_EC85`, bit 0 clear) releases the simulation DAG hold.
    #[inline]
    const fn sim_dag_disables(flags: u32) -> bool {
        (flags & 0x3) == 0x3
    }
}

/// Linearizable gate that owns all updates to the title's `g_bAllowImmediateTaskDelete` byte
/// and `0x712_77D8` DAG refcount dword.
struct Gate {
    state: Mutex<GateState>,
    underflows: AtomicU64,
}

impl Gate {
    const fn new() -> Self {
        Self {
            state: Mutex::new(GateState::new()),
            underflows: AtomicU64::new(0),
        }
    }

    /// Runs `mutate` under the gate mutex and publishes the resulting `allow` flag (and mirrored
    /// `dag_holds` counter) before dropping the lock, preventing stale writes from overtaking
    /// newer transitions.
    fn update(
        &self,
        flag: &AtomicU8,
        refcount: &AtomicU32,
        mutate: impl FnOnce(&mut GateState) -> bool,
    ) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let underflow = mutate(&mut guard);
        refcount.store(guard.dag_holds, Ordering::Release);
        flag.store(u8::from(guard.allows_immediate_delete()), Ordering::Release);
        drop(guard);
        if underflow {
            let count = self.underflows.fetch_add(1, Ordering::Relaxed) + 1;
            if count == 1 || count.is_power_of_two() {
                tracing::warn!(
                    count,
                    "task delete sync: hold count underflow saturated at zero"
                );
            }
        }
    }

    fn dag_acquire(&self, flag: &AtomicU8, refcount: &AtomicU32) {
        self.update(flag, refcount, |s| {
            s.dag_holds = s.dag_holds.saturating_add(1);
            false
        });
    }

    fn dag_release(&self, flag: &AtomicU8, refcount: &AtomicU32) {
        self.update(flag, refcount, |s| {
            if let Some(next) = s.dag_holds.checked_sub(1) {
                s.dag_holds = next;
                false
            } else {
                true
            }
        });
    }

    fn ped_ai_enter(&self, flag: &AtomicU8, refcount: &AtomicU32) {
        self.update(flag, refcount, |s| {
            s.ped_ai_phase0 = true;
            false
        });
    }

    fn ped_ai_leave(&self, flag: &AtomicU8, refcount: &AtomicU32) {
        self.update(flag, refcount, |s| {
            s.ped_ai_phase0 = false;
            false
        });
    }

    fn sim_dag_set_flags(&self, flag: &AtomicU8, refcount: &AtomicU32, new_flags: u32) {
        self.update(flag, refcount, |s| {
            s.sim_dag_disable = GateState::sim_dag_disables(new_flags);
            false
        });
    }

    fn scoped_acquire(&self, flag: &AtomicU8, refcount: &AtomicU32) {
        self.update(flag, refcount, |s| {
            s.scoped_holds = s.scoped_holds.saturating_add(1);
            false
        });
    }

    fn scoped_release(&self, flag: &AtomicU8, refcount: &AtomicU32) {
        self.update(flag, refcount, |s| {
            if let Some(next) = s.scoped_holds.checked_sub(1) {
                s.scoped_holds = next;
                false
            } else {
                true
            }
        });
    }
}

static GATE: Gate = Gate::new();
static FLAG_ADDR: AtomicUsize = AtomicUsize::new(0);
static REFCOUNT_ADDR: AtomicUsize = AtomicUsize::new(0);

#[inline]
fn guest_targets() -> (&'static AtomicU8, &'static AtomicU32) {
    let flag_ptr = FLAG_ADDR.load(Ordering::Acquire) as *mut u8;
    let refcount_ptr = REFCOUNT_ADDR.load(Ordering::Acquire) as *mut u32;
    // SAFETY: `install` verifies both RVAs are within the mapped image (with 4-byte alignment
    // for `REFCOUNT_RVA`) and stores them with `Release` before patching any call site.
    unsafe {
        (
            AtomicU8::from_ptr(flag_ptr),
            AtomicU32::from_ptr(refcount_ptr),
        )
    }
}

extern "system" fn dag_acquire_hook() {
    let (flag, refcount) = guest_targets();
    GATE.dag_acquire(flag, refcount);
}

extern "system" fn dag_release_hook() {
    let (flag, refcount) = guest_targets();
    GATE.dag_release(flag, refcount);
}

extern "system" fn ped_ai_enter_hook(_allow: u8) {
    let (flag, refcount) = guest_targets();
    GATE.ped_ai_enter(flag, refcount);
}

extern "system" fn ped_ai_leave_hook(_allow: u8) {
    let (flag, refcount) = guest_targets();
    GATE.ped_ai_leave(flag, refcount);
}

extern "system" fn sim_dag_set_flags_hook(dag: *mut u8, new_flags: u32) {
    let (flag, refcount) = guest_targets();
    GATE.sim_dag_set_flags(flag, refcount, new_flags);
    if !dag.is_null() {
        // SAFETY: `dag` is the title's `[0xAB7_60A0]` simulation DAG instance; the original
        // `0x20A_6230` writes `mov dword ptr [rdi+0x480], esi` unconditionally.
        unsafe {
            dag.add(SIM_DAG_FLAGS_OFFSET).cast::<u32>().write(new_flags);
        }
    }
}

extern "system" fn scoped_acquire_hook(_allow: u8) {
    let (flag, refcount) = guest_targets();
    GATE.scoped_acquire(flag, refcount);
}

extern "system" fn scoped_release_hook(_allow: u8) {
    let (flag, refcount) = guest_targets();
    GATE.scoped_release(flag, refcount);
}

const VERIFY_CONTEXT: [(usize, &[u8], &str); 4] = [
    (
        SET_IMMEDIATE_RVA,
        &SET_IMMEDIATE_BYTES,
        "SetImmediateDelete",
    ),
    (
        PED_AI_ENTER_CONTEXT_RVA,
        &PED_AI_ENTER_CONTEXT_BYTES,
        "Ped AI Phase 0 enter",
    ),
    (
        SCOPED_ENTER_CONTEXT_RVA,
        &SCOPED_ENTER_CONTEXT_BYTES,
        "scoped guard enter",
    ),
    (
        SCOPED_LEAVE_CONTEXT_RVA,
        &SCOPED_LEAVE_CONTEXT_BYTES,
        "scoped guard leave",
    ),
];

const _: () = {
    assert!(REFCOUNT_RVA.is_multiple_of(4));
    assert!(SIM_DAG_FLAGS_OFFSET.is_multiple_of(4));
};

/// Installs the retail `1.0.2.1` `g_bAllowImmediateTaskDelete` synchronization fix into the
/// mapped title image at `base..base + size`. Verifies every site's exact bytes before patching;
/// if anything differs, leaves the image untouched and logs a warning.
///
/// # Safety
/// `base..base + size` must be the mapped title image, remain mapped for the process lifetime,
/// and no title thread may be executing yet.
pub(in crate::gamecode) unsafe fn install(base: usize, size: usize) -> Result<(), String> {
    let in_image = |rva: usize, len: usize| rva.checked_add(len).is_some_and(|end| end <= size);

    if !in_image(FLAG_RVA, 1) || !in_image(REFCOUNT_RVA, 4) {
        tracing::warn!(
            image_size = format_args!("{size:#x}"),
            "task delete sync: not placed, global RVA outside image"
        );
        return Err("see the line before".into());
    }

    for &(rva, expected, what) in &VERIFY_CONTEXT {
        if !in_image(rva, expected.len()) {
            tracing::warn!(
                what,
                rva = format_args!("{rva:#x}"),
                image_size = format_args!("{size:#x}"),
                "task delete sync: not placed, RVA outside image"
            );
            return Err("see the line before".into());
        }
        // SAFETY: bounds checked above; caller guarantees mapped image.
        let found =
            unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) };
        if found != expected {
            tracing::warn!(
                what,
                rva = format_args!("{rva:#x}"),
                "task delete sync: not placed, bytes differ"
            );
            return Err("see the line before".into());
        }
    }

    let entries = [
        Entry {
            name: "task_delete_sync::dag_acquire",
            at: base + DAG_ACQUIRE_RVA,
            expected: &DAG_ACQUIRE_BYTES,
            with: dag_acquire_hook as *const () as usize,
        },
        Entry {
            name: "task_delete_sync::dag_release",
            at: base + DAG_RELEASE_RVA,
            expected: &DAG_RELEASE_BYTES,
            with: dag_release_hook as *const () as usize,
        },
        Entry {
            name: "task_delete_sync::sim_dag_flags",
            at: base + SIM_DAG_FLAGS_RVA,
            expected: &SIM_DAG_FLAGS_BYTES,
            with: sim_dag_set_flags_hook as *const () as usize,
        },
        Entry {
            name: "task_delete_sync::ped_ai_enter",
            at: base + PED_AI_ENTER_JMP_RVA,
            expected: &PED_AI_ENTER_JMP_BYTES,
            with: ped_ai_enter_hook as *const () as usize,
        },
    ];
    let calls = [
        Call {
            name: "task_delete_sync::ped_ai_leave",
            at: base + PED_AI_LEAVE_CALL_RVA,
            expected: PED_AI_LEAVE_CALL_BYTES,
            with: ped_ai_leave_hook as *const () as usize,
        },
        Call {
            name: "task_delete_sync::scoped_enter",
            at: base + SCOPED_ENTER_CALL_RVA,
            expected: SCOPED_ENTER_CALL_BYTES,
            with: scoped_acquire_hook as *const () as usize,
        },
        Call {
            name: "task_delete_sync::scoped_leave",
            at: base + SCOPED_LEAVE_CALL_RVA,
            expected: SCOPED_LEAVE_CALL_BYTES,
            with: scoped_release_hook as *const () as usize,
        },
    ];

    for e in &entries {
        if !in_image(e.at - base, e.expected.len()) {
            tracing::warn!(
                name = e.name,
                "task delete sync: not placed, RVA outside image"
            );
            return Err("see the line before".into());
        }
    }
    for c in &calls {
        if !in_image(c.at - base, c.expected.len()) {
            tracing::warn!(
                name = c.name,
                "task delete sync: not placed, RVA outside image"
            );
            return Err("see the line before".into());
        }
    }

    // SAFETY: bounds checked above; no title threads running yet.
    if let Err(error) = unsafe { replace::check_all(&entries, &calls) } {
        tracing::warn!(%error, "task delete sync: not placed, code check failed");
        return Err("see the line before".into());
    }

    FLAG_ADDR.store(base + FLAG_RVA, Ordering::Release);
    REFCOUNT_ADDR.store(base + REFCOUNT_RVA, Ordering::Release);

    let patches: [(usize, &[u8], &[u8]); 2] = [
        (base + PED_AI_ENTER_JNE_RVA, &PED_AI_ENTER_CONTEXT_BYTES[7..9], &PED_AI_ENTER_JNE_PATCH),
        (base + SCOPED_ENTER_LOAD_RVA, &SCOPED_ENTER_CONTEXT_BYTES[..7], &SCOPED_ENTER_LOAD_PATCH),
    ];
    // SAFETY: every site was compared above, none overlaps another; no title threads running yet.
    unsafe { replace::replace_all(&entries, &calls, &patches) }
}
