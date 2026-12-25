//! From PengVIn 0.3.2 (`crates/pengvin-game/src/vehicle_lod_distances.rs`, GPL-3.0-or-later): its sites and its code, put in place by
//! `super`.
//!
//! Retail `1.0.2.1` append-site guard preventing stack buffer overflow in the vehicle
//! detail/LOD distance updater (`+0x3D4_3BD0`).
//!
//! **What goes wrong.** `title+0x3D4_3BD0(this)` (the vehicle detail updater, entity type `2`)
//! allocates a fixed 256-float (`0x400`-byte) stack buffer at `[rsp + 0x1B8]` (`capacity = 0x100`,
//! `count = 0`, `values[256]`) directly beneath its saved `xmm6..xmm15`, `rbx..r15`, and return
//! address (`[rsp + 0x6A8]`). It appends distances to that buffer via `title+0x51E_CDE0` once for
//! the vehicle's own position and then once for each extra position in the unbounded heap vector
//! `[this + 0x4C8]` (capacity) / `[this + 0x4CC]` (count) / `[this + 0x4D0]` (32-byte entries:
//! 16-byte position, 4-byte scale, 1-byte flag, 11 bytes padding).
//!
//! `title+0x314_B2A0` (invoked every frame via `+0x316_6BB0 -> +0x3C3_E3F0`) is the sole writer
//! appending to `[this + 0x4CC]` / `[this + 0x4D0]` (at `+0x314_BC94`) and does so with no
//! deduplication and no upper bound. Meanwhile `+0x3D4_3BD0` is time-sliced (500–1000 ms buckets),
//! paused while the Pause menu is open, and skipped for parked/distant vehicles when Fast
//! simulation (`entity_rates::parked`) is active — only resetting `[this + 0x4CC] = 0` on exit
//! (`+0x3D4_4BD4`). During a high-FPS pause (for example, 144–240 Hz menu pacing for several
//! seconds), hundreds or over a thousand duplicate entries accumulate. When `+0x3D4_3BD0` next
//! runs:
//!
//! - `+0x51E_CDE0` appends `1 + cam_count` floats per point (`cam_count = [0xAB5_6FA4]`, backed
//!   by a 6-slot table, or up to 2 floats when `cam_count == 0` and `+0x51E_D070()` is non-zero)
//!   with **no bounds check** against `capacity = 0x100`.
//! - The second loop (`+0x3D4_4369`) reads back index `i * (cam_count + 1) + 1 + cam` via
//!   `+0x3D4_3B20`, also with no bounds check.
//!
//! As soon as `(1 + count) * per_point > 256` (e.g., `count >= 128` with one secondary camera),
//! `+0x51E_CDE0` overwrites `xmm6..xmm15`, `rbx..r15`, the return address at `[rsp + 0x6A8]`,
//! caller frames, and with ~1,000+ entries walks straight into glibc's TLS `tcache` at the top of
//! the thread stack. `ret` at `+0x3D4_4C74` then faults with `#GP`, and the first host allocation
//! during SEH unwinding faults in `malloc` reading the corrupted `tcache` pointer.
//!
//! **What this does.** Verifies the retail bytes of both the append site (`+0x314_BC8F` /
//! `+0x314_BF57`) and the consumer (`+0x3D4_3BD0` / `+0x51E_CDE0`), and places a `call_stub`
//! guard at `+0x314_BC94` (outside `+0x3D4_3BD0..+0x3D4_4C75`, leaving `entity_rates/parked.rs`'s
//! `detail` digest untouched). Whenever `[rbp + 0x4CC]` reaches the stack buffer's safe limit
//! (`MAX_SAFE_EXTRA = 35`), the stub deduplicates `[rbp + 0x4D0]` in-place by its 21-byte
//! semantic payload down to at most `max_before_append` (`<= 34`) most recent distinct entries
//! before the retail store appends the incoming entry (`<= 35`). This bounds both the heap vector
//! during pauses and the count seen by `+0x3D4_3BD0`, whether Fast simulation is enabled or not.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Retail `1.0.2.1` vehicle detail/LOD distance updater (`+0x3D4_3BD0..+0x3D4_4C75`).
/// Digested by `entity_rates/parked.rs` (`detail`); this module must never modify bytes in this
/// range.
#[allow(dead_code)]
pub(in crate::gamecode) const DETAIL_UPDATE_RANGE: Range<usize> = 0x3D4_3BD0..0x3D4_4C75;

/// Context around the sole extra-point append check in `title+0x314_B2A0`:
/// `mov rdx, [rsp+0x40]; mov eax, [rbp+0x4cc]; cmp eax, [rbp+0x4c8]; jne +0x2b1 (-> +0x314_BF57)`.
pub(in crate::gamecode) const APPEND_CONTEXT_RVA: usize = 0x314_BC8F;
pub(in crate::gamecode) const APPEND_CONTEXT_BYTES: [u8; 23] = [
    0x48, 0x8B, 0x54, 0x24, 0x40, 0x8B, 0x85, 0xCC, 0x04, 0x00, 0x00, 0x3B, 0x85, 0xC8, 0x04, 0x00,
    0x00, 0x0F, 0x85, 0xB1, 0x02, 0x00, 0x00,
];

/// Patch site inside `title+0x314_B2A0` replaced with `call near_stub; nop*7`:
/// `mov eax, dword ptr [rbp+0x4cc]; cmp eax, dword ptr [rbp+0x4c8]` (12 bytes).
/// No branch targets any byte in `APPEND_GUARD_RVA..APPEND_GUARD_RVA + 12` (the preceding branch
/// at `+0x314_BC62` targets `+0x314_BC8F`).
pub(in crate::gamecode) const APPEND_GUARD_RVA: usize = 0x314_BC94;
pub(in crate::gamecode) const APPEND_GUARD_BYTES: [u8; 12] = [
    0x8B, 0x85, 0xCC, 0x04, 0x00, 0x00, 0x3B, 0x85, 0xC8, 0x04, 0x00, 0x00,
];

/// Fast-path append store in `title+0x314_B2A0` (target of `jne` at `+0x314_BCA0`):
/// loads `[rbp+0x4d0]`, increments `[rbp+0x4cc]`, and writes `xmm7`, `xmm6`, and `cl` (`21` bytes)
/// into the 32-byte slot at `[rdi + rax*32]`.
pub(in crate::gamecode) const APPEND_STORE_RVA: usize = 0x314_BF57;
pub(in crate::gamecode) const APPEND_STORE_BYTES: [u8; 45] = [
    0x48, 0x8B, 0xBD, 0xD0, 0x04, 0x00, 0x00, 0x8D, 0x48, 0x01, 0x89, 0xC0, 0x89, 0x8D, 0xCC, 0x04,
    0x00, 0x00, 0x48, 0x8B, 0x8C, 0x24, 0xC8, 0x00, 0x00, 0x00, 0x48, 0xC1, 0xE0, 0x05, 0xC5, 0xF8,
    0x29, 0x3C, 0x07, 0xC5, 0xFA, 0x11, 0x74, 0x07, 0x10, 0x88, 0x4C, 0x07, 0x14,
];

/// `mov qword ptr [rsp+0x1b8], 0x100` (`atFixedArray<float, 256>` header init in `+0x3D4_3BD0`).
pub(in crate::gamecode) const STACK_ARRAY_INIT_RVA: usize = 0x3D4_3CE7;
pub(in crate::gamecode) const STACK_ARRAY_INIT_BYTES: [u8; 12] = [
    0x48, 0xC7, 0x84, 0x24, 0xB8, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
];

/// `mov r12d, dword ptr [rsi+0x4cc]` (extra-point count load in `+0x3D4_3BD0`).
pub(in crate::gamecode) const EXTRA_COUNT_LOAD_RVA: usize = 0x3D4_3E00;
pub(in crate::gamecode) const EXTRA_COUNT_LOAD_BYTES: [u8; 7] = [0x44, 0x8B, 0xA6, 0xCC, 0x04, 0x00, 0x00];

/// `mov r13, qword ptr [rsi+0x4d0]` (extra-point buffer pointer load in `+0x3D4_3BD0`).
pub(in crate::gamecode) const EXTRA_PTR_LOAD_RVA: usize = 0x3D4_3E15;
pub(in crate::gamecode) const EXTRA_PTR_LOAD_BYTES: [u8; 7] = [0x4C, 0x8B, 0xAE, 0xD0, 0x04, 0x00, 0x00];

/// `cmp dword ptr [rip+0x6e12d19], 0` (secondary camera count check resolving to `CAM_COUNT_RVA`).
pub(in crate::gamecode) const CAM_COUNT_CMP_RVA: usize = 0x3D4_4284;
pub(in crate::gamecode) const CAM_COUNT_CMP_BYTES: [u8; 7] = [0x83, 0x3D, 0x19, 0x2D, 0xE1, 0x06, 0x00];

/// `mov dword ptr [rsi+0x4cc], 0` (extra-point count reset in `+0x3D4_3BD0`'s exit path).
pub(in crate::gamecode) const EXTRA_RESET_RVA: usize = 0x3D4_4BD4;
pub(in crate::gamecode) const EXTRA_RESET_BYTES: [u8; 10] = [0xC7, 0x86, 0xCC, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];

/// Unguarded primary-camera push in `+0x51E_CDE0`:
/// `mov ecx, [r14+4]; lea eax, [rcx+1]; mov [r14+4], eax; vmovss [r14+rcx*4+8], xmm0`.
pub(in crate::gamecode) const APPEND_PUSH1_RVA: usize = 0x51E_CE45;
pub(in crate::gamecode) const APPEND_PUSH1_BYTES: [u8; 18] = [
    0x41, 0x8B, 0x4E, 0x04, 0x8D, 0x41, 0x01, 0x41, 0x89, 0x46, 0x04, 0xC4, 0xC1, 0x7A, 0x11, 0x44,
    0x8E, 0x08,
];

/// Unguarded secondary-camera push in `+0x51E_CDE0`:
/// `mov r9d, eax; inc eax; mov [r14+4], eax; vmovss [r14+r9*4+8], xmm5`.
pub(in crate::gamecode) const APPEND_PUSH2_RVA: usize = 0x51E_CF70;
pub(in crate::gamecode) const APPEND_PUSH2_BYTES: [u8; 16] = [
    0x41, 0x89, 0xC1, 0xFF, 0xC0, 0x41, 0x89, 0x46, 0x04, 0xC4, 0x81, 0x7A, 0x11, 0x6C, 0x8E, 0x08,
];

/// Global `u32` holding the active secondary-camera count (backed by a fixed 6-slot table whose
/// capacity is stored at `+0xAB5_6FA0`).
pub(in crate::gamecode) const CAM_COUNT_RVA: usize = 0xAB5_6FA4;

/// Fixed float capacity of the `[rsp + 0x1B8]` stack array in `+0x3D4_3BD0`.
pub(in crate::gamecode) const STACK_DISTANCES_CAP: usize = 0x100;

/// Maximum secondary cameras in the title's fixed table at `+0xAB5_6FB0` (`[+0xAB5_6FA0] == 6`).
pub(in crate::gamecode) const MAX_SECONDARY_CAMS: u32 = 6;

/// Worst-case safe extra-entry count when `cam_count <= 6`: `floor(256 / 7) - 1 = 35`.
pub(in crate::gamecode) const MAX_SAFE_EXTRA: usize = (STACK_DISTANCES_CAP / (MAX_SECONDARY_CAMS as usize + 1)) - 1;

/// Offset of the extra-point capacity (`u32`) on the vehicle detail component.
#[allow(dead_code)]
pub(in crate::gamecode) const EXTRA_CAP_OFFSET: usize = 0x4C8;
/// Offset of the extra-point count (`u32`) on the vehicle detail component.
pub(in crate::gamecode) const EXTRA_COUNT_OFFSET: usize = 0x4CC;
/// Offset of the extra-point heap array pointer (`*mut [u8; 32]`) on the component.
pub(in crate::gamecode) const EXTRA_PTR_OFFSET: usize = 0x4D0;
/// Stride in bytes of each extra-point element (`shl rax, 5`).
pub(in crate::gamecode) const EXTRA_ENTRY_STRIDE: usize = 0x20;
/// Semantic byte prefix of each 32-byte extra-point element (`0..16` vec4 pos, `16..20` f32 scale,
/// `20` u8 flag; bytes `21..32` are unwritten padding).
pub(in crate::gamecode) const EXTRA_KEY_LEN: usize = 21;

const ANCHORS: [(usize, &[u8]); 9] = [
    (APPEND_CONTEXT_RVA, &APPEND_CONTEXT_BYTES),
    (APPEND_STORE_RVA, &APPEND_STORE_BYTES),
    (STACK_ARRAY_INIT_RVA, &STACK_ARRAY_INIT_BYTES),
    (EXTRA_COUNT_LOAD_RVA, &EXTRA_COUNT_LOAD_BYTES),
    (EXTRA_PTR_LOAD_RVA, &EXTRA_PTR_LOAD_BYTES),
    (CAM_COUNT_CMP_RVA, &CAM_COUNT_CMP_BYTES),
    (EXTRA_RESET_RVA, &EXTRA_RESET_BYTES),
    (APPEND_PUSH1_RVA, &APPEND_PUSH1_BYTES),
    (APPEND_PUSH2_RVA, &APPEND_PUSH2_BYTES),
];

static CAM_COUNT: AtomicUsize = AtomicUsize::new(0);
static CLAMPED: AtomicU64 = AtomicU64::new(0);

/// Maximum extra entries in `[this + 0x4CC]` that fit in the 256-float stack buffer alongside the
/// vehicle's own primary position (`1 + extra` total points).
///
/// `+0x51E_CDE0` appends `1 + cam_count` floats per point when `cam_count > 0` (up to `7` for the
/// 6-slot secondary-camera table), or up to `2` floats when `cam_count == 0` and `+0x51E_D070()`
/// is non-zero. Bounding by `max(cam_count + 1, 7)` keeps both `+0x51E_CDE0`'s writes and
/// `+0x3D4_3B20`'s reads strictly inside the 256-float buffer even if `cam_count` rises up to its
/// 6-slot capacity.
#[inline]
pub(in crate::gamecode) fn max_extra_entries(cam_count: u32) -> usize {
    let per_point = cam_count.saturating_add(1).max(MAX_SECONDARY_CAMS + 1) as usize;
    (STACK_DISTANCES_CAP / per_point).saturating_sub(1)
}

/// Maximum extra entries allowed in `[rbp + 0x4CC]` *before* the retail append at `+0x314_BF5E`
/// adds one more entry, so the post-append count stays `<= max_extra_entries(cam_count)`.
#[inline]
pub(in crate::gamecode) fn max_before_append(cam_count: u32) -> usize {
    max_extra_entries(cam_count).saturating_sub(1)
}

/// Compacts `entries` in-place when `entries.len() > max_extra`, keeping up to `max_extra` most
/// recent distinct entries (compared on their 21-byte semantic payload `[0..21]`) in chronological
/// order. Returns the new entry count (`<= max_extra`).
pub(in crate::gamecode) fn compact_extra_entries(entries: &mut [[u8; EXTRA_ENTRY_STRIDE]], max_extra: usize) -> usize {
    if entries.len() <= max_extra {
        return entries.len();
    }
    let cap = max_extra.min(MAX_SAFE_EXTRA);
    if cap == 0 {
        return 0;
    }
    let mut kept = [[0u8; EXTRA_ENTRY_STRIDE]; MAX_SAFE_EXTRA];
    let mut kept_len = 0usize;
    for entry in entries.iter().rev() {
        let key = &entry[..EXTRA_KEY_LEN];
        if !kept[..kept_len].iter().any(|k| &k[..EXTRA_KEY_LEN] == key) {
            kept[kept_len] = *entry;
            kept_len += 1;
            if kept_len == cap {
                break;
            }
        }
    }
    kept[..kept_len].reverse();
    entries[..kept_len].copy_from_slice(&kept[..kept_len]);
    kept_len
}

/// Compacts `[this + 0x4CC]` / `[this + 0x4D0]` prior to an append so that after the incoming
/// entry is stored, the list still fits in `+0x3D4_3BD0`'s 256-float stack buffer. Returns
/// `Some((old_count, new_count))` if the count was reduced.
///
/// # Safety
/// If `this` is non-null, it must point to a valid vehicle detail component whose `[+0x4CC]`
/// `u32` count matches the readable/writable length of `[+0x4D0]` when non-null.
pub(in crate::gamecode) unsafe fn sanitize_before_append(this: *mut u8, cam_count: u32) -> Option<(u32, u32)> {
    if this.is_null() {
        return None;
    }
    // SAFETY: caller guarantees `this` points to a live component with `u32` count at `+0x4CC`
    // and array pointer at `+0x4D0`.
    unsafe {
        let count_ptr = this.add(EXTRA_COUNT_OFFSET).cast::<u32>();
        let count = count_ptr.read();
        if count == 0 {
            return None;
        }
        let data_ptr = this
            .add(EXTRA_PTR_OFFSET)
            .cast::<*mut [u8; EXTRA_ENTRY_STRIDE]>()
            .read();
        if data_ptr.is_null() {
            count_ptr.write(0);
            return Some((count, 0));
        }
        let limit = max_before_append(cam_count);
        if (count as usize) <= limit {
            return None;
        }
        let entries = std::slice::from_raw_parts_mut(data_ptr, count as usize);
        let kept = compact_extra_entries(entries, limit) as u32;
        count_ptr.write(kept);
        Some((count, kept))
    }
}

extern "system" fn compact_before_append(component: *mut u8) {
    let cam_count_addr = CAM_COUNT.load(Ordering::Relaxed);
    let cam_count = if cam_count_addr != 0 {
        // SAFETY: 4-byte-aligned global inside the mapped title image (bounds checked at install).
        unsafe { (cam_count_addr as *const u32).read_volatile() }
    } else {
        MAX_SECONDARY_CAMS
    };
    // SAFETY: `component` is `rbp` at `title+0x314_BC94` (the vehicle detail component).
    if let Some((old_count, new_count)) = unsafe { sanitize_before_append(component, cam_count) } {
        let clamped = CLAMPED.fetch_add(1, Ordering::Relaxed) + 1;
        if clamped == 1 || clamped.is_power_of_two() {
            tracing::info!(
                clamped,
                old_count,
                new_count,
                cam_count,
                "vehicle LOD distances: compacted extra-point list before append (title+0x314bc94)"
            );
        }
    }
}

/// Builds the near stub called from `title+0x314_BC94` (over `mov eax, [rbp+0x4cc]; cmp eax,
/// [rbp+0x4c8]`).
///
/// Register/stack contract at `+0x314_BC94`:
/// - `rsp % 16 == 0` in `+0x314_B2A0` (8 callee-saved pushes + `sub rsp, 0x1138`), so entry to
///   this stub has `rsp % 16 == 8`.
/// - `rbp` holds the vehicle detail component; `xmm6`/`xmm7` hold the incoming scale/position
///   (preserved by Win64 callee-saved ABI).
/// - `rdx` is the only live volatile register across `+0x314_BC94` (used at `+0x314_BF84`).
/// - On return, `eax` holds `[rbp+0x4cc]` and `ZF` reflects `cmp eax, [rbp+0x4c8]` for the
///   immediately following `jne +0x314_BF57`.
pub(in crate::gamecode) fn append_guard_stub(helper_addr: usize) -> Vec<u8> {
    let slow_path = {
        let mut s = Vec::with_capacity(32);
        // push rdx                      ; saves live rdx and aligns rsp % 16 == 0
        s.push(0x52);
        // sub rsp, 0x20                 ; Win64 shadow space, rsp % 16 == 0
        s.extend_from_slice(&[0x48, 0x83, 0xEC, 0x20]);
        // mov rcx, rbp                  ; arg0 = vehicle detail component
        s.extend_from_slice(&[0x48, 0x89, 0xE9]);
        // mov rax, imm64                ; compact_before_append
        s.extend_from_slice(&[0x48, 0xB8]);
        s.extend_from_slice(&(helper_addr as u64).to_le_bytes());
        // call rax
        s.extend_from_slice(&[0xFF, 0xD0]);
        // add rsp, 0x20
        s.extend_from_slice(&[0x48, 0x83, 0xC4, 0x20]);
        // pop rdx
        s.push(0x5A);
        // mov eax, dword ptr [rbp+0x4cc] ; reload compacted count
        s.extend_from_slice(&[0x8B, 0x85, 0xCC, 0x04, 0x00, 0x00]);
        s
    };

    let skip = i8::try_from(slow_path.len()).expect("slow path fits in rel8");
    let mut stub = Vec::with_capacity(11 + slow_path.len() + 7);
    // mov eax, dword ptr [rbp+0x4cc]
    stub.extend_from_slice(&[0x8B, 0x85, 0xCC, 0x04, 0x00, 0x00]);
    // cmp eax, MAX_SAFE_EXTRA (35)
    stub.extend_from_slice(&[0x83, 0xF8, MAX_SAFE_EXTRA as u8]);
    // jb .done
    stub.extend_from_slice(&[0x72, skip as u8]);
    stub.extend_from_slice(&slow_path);
    // .done:
    // cmp eax, dword ptr [rbp+0x4c8]
    stub.extend_from_slice(&[0x3B, 0x85, 0xC8, 0x04, 0x00, 0x00]);
    // ret
    stub.push(0xC3);
    stub
}

fn within_image(size: usize, rva: usize, len: usize) -> bool {
    rva.checked_add(len).is_some_and(|end| end <= size)
}

/// Installs the retail `1.0.2.1` append-site guard preventing stack buffer overflow in
/// `title+0x3D4_3BD0` while leaving `+0x3D4_3BD0..+0x3D4_4C75` untouched.
///
/// # Safety
/// `base..base + size` must be the mapped title image, stay mapped for the rest of the process,
/// and no title thread may be executing yet.
pub(in crate::gamecode) unsafe fn install(base: usize, size: usize) -> Result<(), String> {
    if !within_image(size, CAM_COUNT_RVA, size_of::<u32>()) {
        tracing::warn!(
            rva = format_args!("{CAM_COUNT_RVA:#x}"),
            image_size = format_args!("{size:#x}"),
            "vehicle LOD distances: guard not placed, camera count RVA outside image"
        );
        return Err("see the line before".into());
    }
    for (rva, expected) in ANCHORS {
        if !within_image(size, rva, expected.len()) {
            tracing::warn!(
                rva = format_args!("{rva:#x}"),
                image_size = format_args!("{size:#x}"),
                "vehicle LOD distances: guard not placed, RVA outside image"
            );
            return Err("see the line before".into());
        }
        // SAFETY: bounds checked above; caller guarantees mapped image.
        let found = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) };
        if found != expected {
            tracing::warn!(
                rva = format_args!("{rva:#x}"),
                "vehicle LOD distances: guard not placed, retail bytes differ"
            );
            return Err("see the line before".into());
        }
    }
    CAM_COUNT.store(base + CAM_COUNT_RVA, Ordering::Relaxed);
    let stub = append_guard_stub(compact_before_append as *const () as usize);
    // SAFETY: verified 12-byte instruction pair at `+0x314_BC94` with no mid-sequence branch
    // targets; stub preserves all live registers; title is not running yet.
    unsafe { super::detour::call_stub(base + APPEND_GUARD_RVA, &APPEND_GUARD_BYTES, &stub) }
}
