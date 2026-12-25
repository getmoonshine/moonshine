use crate::jobs::port::{
    near,
    replace::{ReplaceError, patch_group},
};
use std::arch::x86_64::*;

#[repr(C)]
struct Objects {
    _header: usize,
    handles: *mut u64,
    ids: *mut u32,
    distances: *mut u32,
    fields: [*mut u32; 10],
    _unused: [usize; 3],
    extra: *mut u32,
    _reserved: [usize; 2],
    flags: *mut u32,
    hits: *mut u64,
    hidden: *mut u64,
    _padding: usize,
    indices: *mut i32,
}

const _: () = {
    assert!(std::mem::offset_of!(Objects, fields) == 0x20);
    assert!(std::mem::offset_of!(Objects, extra) == 0x88);
    assert!(std::mem::offset_of!(Objects, flags) == 0xa0);
    assert!(std::mem::offset_of!(Objects, hidden) == 0xb0);
    assert!(std::mem::offset_of!(Objects, indices) == 0xc0);
};

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn scatter(dst: *mut Objects, src: *const Objects, count: usize) {
    unsafe {
        let lanes = _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7);
        let mut i = 0;
        while i < count {
            let indices = (*src).indices.add(i);
            let first = indices.read();
            if count - i >= 8 {
                let expected = _mm256_add_epi32(lanes, _mm256_set1_epi32(first));
                let actual = _mm256_loadu_si256(indices.cast());
                let diff = _mm256_xor_si256(expected, actual);
                if _mm256_testz_si256(diff, diff) != 0 {
                    let at = first as isize;
                    let merge = |to: *mut __m256i, from: *const __m256i| {
                        _mm256_storeu_si256(
                            to,
                            _mm256_or_si256(_mm256_loadu_si256(to), _mm256_loadu_si256(from)),
                        );
                    };
                    merge((*dst).flags.offset(at).cast(), (*src).flags.add(i).cast());
                    for j in [0, 4] {
                        merge(
                            (*dst).hidden.offset(at + j).cast(),
                            (*src).hidden.add(i + j as usize).cast(),
                        );
                        merge(
                            (*dst).hits.offset(at + j).cast(),
                            (*src).hits.add(i + j as usize).cast(),
                        );
                    }
                    i += 8;
                    continue;
                }
            }
            let end = (i + 8).min(count);
            while i < end {
                if i + 16 < count {
                    let ahead = (*src).indices.add(i + 16).read() as isize;
                    _mm_prefetch::<_MM_HINT_T0>((*dst).hidden.wrapping_offset(ahead).cast());
                    _mm_prefetch::<_MM_HINT_T0>((*dst).hits.wrapping_offset(ahead).cast());
                    _mm_prefetch::<_MM_HINT_T0>((*dst).flags.wrapping_offset(ahead).cast());
                }
                let at = (*src).indices.add(i).read() as isize;
                *(*dst).hidden.offset(at) |= *(*src).hidden.add(i);
                *(*dst).flags.offset(at) |= *(*src).flags.add(i);
                *(*dst).hits.offset(at) |= *(*src).hits.add(i);
                i += 1;
            }
        }
    }
}

pub(super) unsafe fn install(base: usize) -> Result<(), ReplaceError> {
    let body =
        unsafe { std::slice::from_raw_parts((base + 0x96f50) as *const u8, 0xadbb1 - 0x96f50) };
    if blake3::hash(body).to_hex().as_str()
        != "c261c088340a81ee9a1b547a828b7da3fb6f7c4d16984b075d6c964fd4332e06"
    {
        tracing::warn!("visibility: keeping the title's loops, instructions differ");
        return Ok(());
    }
    let call = |start, end, mut args: Vec<u8>, function: usize| {
        args.extend([0x48, 0xb8]);
        args.extend(function.to_le_bytes());
        args.extend([0xff, 0xd0]);
        args.extend(near::jump(base + start + args.len(), base + end).unwrap());
        (base + start, args)
    };
    let scatter_args = vec![
        0x48, 0x8b, 0x4c, 0x24, 0x78, 0x48, 0x8b, 0x54, 0x24, 0x68, 0x49, 0x89, 0xc0,
    ];
    let loops = [
        call(
            0xa5a2d,
            0xa5a8e,
            scatter_args,
            scatter as *const () as usize,
        ),
    ];
    match unsafe {
        patch_group(
            "visibility",
            loops.iter().map(|(at, code)| (*at, code.as_slice())),
        )
    } {
        Ok(()) => tracing::info!("visibility: merging eight objects at a time"),
        Err(error @ ReplaceError::NotPutBack { .. }) => return Err(error),
        Err(error) => tracing::warn!(%error, "visibility: keeping the title's loops"),
    }
    Ok(())
}
