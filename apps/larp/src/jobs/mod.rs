//! Moonshine: jobs of the game's own processor work for retail 1.0.2.1, done by faster code with the same results, from
//! PengVIn (Unstable, 22 December 2026, commit 628b3745; `apps/pengvin/src/title/native_jobs`, GPL-3.0-or-later).
//!
//! The functions are compared with those a job was written for before anything is written: where they differ (another
//! build, or a hook of ours in it) the game keeps its own and the log says so. In groups with a switch each, all off
//! unless `1` ([`GROUPS`]).
//!
//! Left out of PengVIn's: its job queue and what shares work out over it (`ready`, `fan`, `simulation` and their users),
//! what reads memory that may be gone under a fault handler of Linux's (`peek`, `strays`), the locks (`idle_locks`,
//! `waiters`, `claims`, `lanes`, `waits`), what changes how memory is tidied or written back (`heap`, `slack`, `writeback`,
//! `light_volumes`, `texture_table`), and Fast Simulation (`entity_rates`), which changes what the game does.
//!
//! They need the release's `-C target-cpu=x86-64-v3`: without it the small vector helpers become calls, up to 20 times slower.
#![allow(unsafe_op_in_unsafe_fn, clippy::all, clippy::pedantic, dead_code)]

mod alone;
mod body;
mod chores;
mod coronas;
mod decide;
mod draws;
mod image;
mod instance_indices;
mod port;
mod prepare;
mod scene;
mod single;
mod sweeps;
mod visibility;
mod visible;

use crate::jobs::port::replace::{Entry, ReplaceError, replace_all};
use std::arch::x86_64::*;

type Group = fn(usize) -> Result<(), ReplaceError>;

/// A group's switch, what it is, and what puts it in. All of the first, and in the second what is behind what
/// (`visible::covers`, `maps`, `occluders`) and `visibility`, were run against the game's own functions out of its file
/// on random input: the same bits every time. Of the third, most only fetch what the game's own function then reads.
/// The others are PengVIn's word.
const GROUPS: [(&str, &str, Group); 5] = [
    ("LARP_JOBS", "animation, draw order, roads, overlaps and small loops", checked),
    ("LARP_JOBS_SIGHT", "what can be seen", |base| {
        // SAFETY: `install`'s caller's.
        unsafe {
            visibility::install(base)?;
            visible::install(base)
        }
    }),
    ("LARP_JOBS_BODY", "people and cars", |_| {
        body::install(false)?;
        alone::install()
    }),
    ("LARP_JOBS_DRAWS", "lights and materials", |_| {
        instance_indices::install();
        prepare::install()
    }),
    ("LARP_JOBS_REST", "choices, areas and upkeep", |base| {
        decide::install();
        single::install()?;
        // SAFETY: `install`'s caller's.
        unsafe { install_dependency_updates(base) }?;
        chores::install()?;
        scene::install()?;
        sweeps::install()
    }),
];

fn checked(base: usize) -> Result<(), ReplaceError> {
    let leaves: [(&str, usize, &[u8], usize); 3] = [
        ("index_lookup", 0x4_7DC0, &[0x56, 0x83, 0x79, 0x1C, 0x00], lookup as *const () as usize),
        ("recycle_buckets", 0x55A_E100, &[0x56, 0x48, 0x8B, 0x81, 0x10, 0x00, 0x0F, 0x00], recycle as *const () as usize),
        (
            "release_dependencies",
            0x4E5_3AD0,
            &[0x48, 0x0F, 0xBF, 0xC2, 0x48, 0xC7, 0xC2, 0xE0, 0xFD, 0xFF, 0xFF],
            release_dependencies as *const () as usize,
        ),
    ];
    for (name, at, expected, with) in leaves {
        // SAFETY: `install`'s caller's; the build is known.
        image::kept(name, unsafe { replace_all(&[Entry { name, at: base + at, expected, with }], &[]) })?;
    }
    decide::checked();
    body::checked()?;
    draws::install()?;
    single::checked()?;
    coronas::install()
}

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// Puts the jobs into the image at `base`, if it is the build they are for. After every other hook: what one of ours
/// changed no longer compares, and stays. An error leaves code of the game half replaced: it must not run then.
///
/// # Safety
/// The image for `hash` is mapped at `base` for the process, and no thread runs its code yet.
pub unsafe fn install(hash: &str, base: usize) -> Result<(), String> {
    let asked = |key: &str| std::env::var(key).is_ok_and(|v| v.trim() == "1");
    if hash != BUILD || !GROUPS.iter().any(|(switch, ..)| asked(switch)) {
        return Ok(());
    }
    if !(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("popcnt")) {
        tracing::warn!("jobs: the processor has no AVX2, the game keeps its own");
        return Ok(());
    }
    image::mapped(base);
    for (switch, what, group) in GROUPS {
        if !asked(switch) {
            continue;
        }
        let before = port::replace::count();
        group(base).map_err(|e| format!("the game's code is half replaced ({what}): {e}. Turn {switch} off and start again"))?;
        tracing::info!(what, switch, places = port::replace::count() - before, "jobs: the game's own replaced by faster ones");
    }
    Ok(())
}

#[repr(C)]
struct Buckets {
    slots: *mut *mut Node,
    capacity: u32,
    _reserved: u32,
    count: u32,
    _storage: [u8; 20],
    free: *mut Node,
}

#[repr(C)]
struct Node {
    free_next: *mut Node,
    _payload: [u8; 24],
    next: *mut Node,
}

const _: () = {
    assert!(std::mem::offset_of!(Buckets, count) == 0x10);
    assert!(std::mem::offset_of!(Buckets, free) == 0x28);
    assert!(std::mem::offset_of!(Node, next) == 0x20);
};

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn recycle(owner: *mut u8) -> *mut Buckets {
    unsafe {
        let table = owner.add(0xf0010).cast::<*mut Buckets>().read();
        let capacity = (*table).capacity as usize;
        let mut left = (*table).count;
        if left != 0 && capacity != 0 {
            let slots = (*table).slots;
            let mut head = (*table).free;
            let mut i = 0;
            while left != 0 && capacity - i >= 16 {
                let mut used = 0;
                for j in (0..16).step_by(4) {
                    let row = _mm256_loadu_si256(slots.add(i + j).cast());
                    let empty = _mm256_cmpeq_epi64(row, _mm256_setzero_si256());
                    used |= (!(_mm256_movemask_pd(_mm256_castsi256_pd(empty)) as u32) & 15) << j;
                }
                while used != 0 && left != 0 {
                    let at = i + used.trailing_zeros() as usize;
                    used &= used - 1;
                    release_chain(slots.add(at), &mut head, &mut left);
                }
                i += 16;
            }
            while left != 0 && i < capacity {
                if !slots.add(i).read().is_null() {
                    release_chain(slots.add(i), &mut head, &mut left);
                }
                i += 1;
            }
            (*table).free = head;
        }
        (*table).count = 0;
        owner.add(0xf001c).cast::<u32>().write(0x3000);
        table
    }
}

#[inline(always)]
unsafe fn release_chain(slot: *mut *mut Node, head: &mut *mut Node, left: &mut u32) {
    unsafe {
        let mut node = slot.read();
        while !node.is_null() {
            let next = (*node).next;
            (*node).free_next = *head;
            *head = node;
            *left = left.wrapping_sub(1);
            node = next;
        }
        slot.write(std::ptr::null_mut());
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Pair {
    key: u32,
    value: u32,
}

#[repr(C)]
struct Indices {
    _header: [u8; 24],
    capacity: u32,
    entries: u32,
    slots: *const Pair,
    single: *const u8,
    _rest: [u8; 60],
    count: u16,
}

const _: () = {
    assert!(std::mem::offset_of!(Indices, slots) == 0x20);
    assert!(std::mem::offset_of!(Indices, single) == 0x28);
    assert!(std::mem::offset_of!(Indices, count) == 0x6c);
};

unsafe extern "win64" fn lookup(map: *const Indices, key: u32, result: *mut u32) -> bool {
    unsafe {
        if (*map).entries == 0 {
            let count = (*map).count as u32;
            if key < count {
                result.write_unaligned(key);
                return true;
            }
            if count == 1 && (*map).single.add(0x1c).cast::<u32>().read() == key {
                result.write_unaligned(0);
                return true;
            }
            return false;
        }
        let capacity = (*map).capacity;
        if key == u32::MAX || capacity == 0 {
            return false;
        }
        let mask = capacity - 1;
        let mut index = key & mask;
        let slots = (*map).slots;
        loop {
            let pair = slots.add(index as usize);
            let found = (*pair).key;
            if found == key {
                result.write_unaligned((*pair).value);
                return true;
            }
            if found == u32::MAX {
                return false;
            }
            index = (index + 1) & mask;
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn release_dependencies(graph: *mut u8, job: i16) {
    unsafe { update_dependencies::<false>(graph, job as u32) };
}

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn add_dependencies(graph: *mut u8, job: u32) {
    unsafe { update_dependencies::<true>(graph, job) };
}

const STRIDE: usize = 0x220;

#[inline(always)]
unsafe fn update_dependencies<const ADD: bool>(graph: *mut u8, job: u32) {
    unsafe {
        let rows = graph.add(0x1aa0).cast::<*const u8>().read();
        let row = rows.add(job as usize * STRIDE);
        let counts = graph.add(0x310);
        let update = |offset: usize, half: bool| {
            let load = |p: *const u8| {
                if half {
                    _mm256_zextsi128_si256(_mm_loadu_si128(p.cast()))
                } else {
                    _mm256_loadu_si256(p.cast())
                }
            };
            let store = |p: *mut u8, value| {
                if half {
                    _mm_storeu_si128(p.cast(), _mm256_castsi256_si128(value));
                } else {
                    _mm256_storeu_si256(p.cast(), value);
                }
            };
            let mut carry = load(row.add(offset));
            let mut pending = _mm256_setzero_si256();
            if _mm256_testz_si256(carry, carry) != 0 {
                for bit in 0..7 {
                    pending = _mm256_or_si256(pending, load(counts.add(bit * STRIDE + offset)));
                }
                store(counts.add(7 * STRIDE + offset), pending);
                return;
            }
            for bit in 0..7 {
                let plane = counts.add(bit * STRIDE + offset);
                let old = load(plane);
                let next = _mm256_xor_si256(old, carry);
                carry = if ADD {
                    _mm256_and_si256(old, carry)
                } else {
                    _mm256_andnot_si256(old, carry)
                };
                pending = _mm256_or_si256(pending, next);
                store(plane, next);
            }
            store(counts.add(7 * STRIDE + offset), pending);
        };
        let head = counts.addr() & 16;
        if head != 0 {
            update(0, true);
        }
        for offset in (head..STRIDE - head).step_by(32) {
            update(offset, false);
        }
        if head != 0 {
            update(STRIDE - 16, true);
        }
        if !ADD {
            graph.add(0x1850).write(1);
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn merge_pending(out: *mut u8, pending: *const u8) {
    unsafe {
        for offset in (0..STRIDE).step_by(32) {
            let active = _mm256_loadu_si256(pending.add(offset).cast());
            let blocked = _mm256_loadu_si256(out.add(STRIDE + offset).cast());
            _mm256_storeu_si256(out.add(offset).cast(), _mm256_or_si256(active, blocked));
        }
    }
}

unsafe fn install_dependency_updates(base: usize) -> Result<(), ReplaceError> {
    use crate::jobs::port::{near, replace::patch_group};

    let increment = base + 0x4e5_4025;
    let combine = base + 0x4e5_421e;
    let matches = |at: usize, len: usize, digest: &str| {
        let original = unsafe { std::slice::from_raw_parts(at as *const u8, len) };
        blake3::hash(original).to_hex().as_str() == digest
    };
    if !matches(
        increment,
        0x110,
        "3a4b78fb2563100f6be6e4e2d8270e01d4f676c85fb86f05776803399c2a5c70",
    ) || !matches(
        combine,
        0x3aa,
        "d1adfa199fa78e72c655613be52b0135679f6a102fbbd861927ec96e4b34f38c",
    ) {
        tracing::warn!("job dependencies: keeping the title's loops, instructions differ");
        return Ok(());
    }
    let mut add = vec![
        0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x48, 0x83, 0xec, 0x28, 0x89, 0xc2, 0x48, 0xb8,
    ];
    add.extend((add_dependencies as *const () as usize).to_le_bytes());
    add.extend([
        0xff, 0xd0, 0x48, 0x83, 0xc4, 0x28, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x59, 0x58,
    ]);
    add.extend(near::jump(increment + add.len(), increment + 0x110).unwrap());
    let mut merge = vec![0x48, 0xb8];
    merge.extend((merge_pending as *const () as usize).to_le_bytes());
    merge.extend([
        0xff, 0xd0, 0x4c, 0x89, 0xf1, 0x4c, 0x89, 0xe2, 0x49, 0x89, 0xd8, 0x45, 0x89, 0xe9, 0x48,
        0x89, 0xf8,
    ]);
    merge.extend(near::jump(combine + merge.len(), combine + 0x3aa).unwrap());
    let loops = [(increment, add.as_slice()), (combine, merge.as_slice())];
    match unsafe { patch_group("job dependencies", loops) } {
        Ok(()) => Ok(()),
        Err(error @ ReplaceError::NotPutBack { .. }) => Err(error),
        Err(error) => {
            tracing::warn!(%error, "job dependencies: keeping the title's loops");
            Ok(())
        }
    }
}
