//! Moonshine: the soft shadow right under things, without its grain where something moves (`calm_shadows`, on unless
//! asked).
//!
//! The title makes that shadow from eight depth samples for every second pixel, other ones each frame
//! (`CS_ScreenSpaceBentConesCheckerboard`), and smooths it nowhere: the pass behind it takes the mean of the light of up
//! to sixteen frames (`CS_ScreenProbes_TemporalResolve_ReflectiveCaustics`), which does. Where the shadow changes, and near
//! all that moves, that pass keeps as good as none of those frames, so that a shadow does not trail behind its car. Under a
//! moving car every pixel then shows its own few samples. A console's upscaler (TAAU) blurs that away; DLSS, FSR and XeSS
//! take it for detail and keep it: a grain around the wheels, in every fork.
//!
//! Our version of that pass (`shaders/replace/34fb51b8a0312e82.compute.hlsl`) takes light from pixels around, of the same
//! surface, in place of the frames that are missing, where this says so ([`calm`]). It needs no other shader, and it shows
//! at once.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// In the word of ours the pass gets with its views' shifts, beside [`crate::rr::raw::HISTORY`]. The shifts take two bits
/// for each of its three raw views, from bit 0 on.
pub(crate) const CALM: u32 = 1 << 30;

/// So many presents after the last frame Ray Reconstruction took it still counts as the one that cleans.
const LATELY: u64 = 3;

static ASKED: AtomicBool = AtomicBool::new(true);
/// The frame after the present in which Ray Reconstruction last took one, 0 for none.
static TAKEN: AtomicU64 = AtomicU64::new(0);

/// From the next frame on.
pub fn ask(on: bool) {
    if ASKED.swap(on, Relaxed) != on {
        tracing::info!(on, "calm shadows: the soft shadow under what moves is smoothed (calm_shadows)");
    }
}

/// An upscaling was recorded, by Ray Reconstruction or without it.
pub(crate) fn took(by_rr: bool) {
    TAKEN.store(if by_rr { crate::queue::presented() + 1 } else { 0 }, Relaxed);
}

/// Whether the pass is to smooth in the frame being recorded: not for the title's own upscaler, which blurs the grain
/// itself, nor for Ray Reconstruction, which is made for the samples as they are.
pub(crate) fn calm() -> bool {
    wanted(ASKED.load(Relaxed), crate::dlss::on(), TAKEN.load(Relaxed), crate::queue::presented() + 1)
}

fn wanted(asked: bool, upscaled_by_us: bool, taken: u64, now: u64) -> bool {
    asked && upscaled_by_us && (taken == 0 || now.saturating_sub(taken) > LATELY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_upscalers_that_keep_the_grain_get_it_smoothed() {
        assert!(wanted(true, true, 0, 100));
        assert!(!wanted(false, true, 0, 100), "off");
        assert!(!wanted(true, false, 0, 100), "the title's own upscaler blurs it");
        assert!(!wanted(true, true, 98, 100) && !wanted(true, true, 100, 100), "Ray Reconstruction cleans");
        assert!(wanted(true, true, 90, 100), "it no longer does");
    }

    #[test]
    fn the_pass_reads_the_bit_that_is_set() {
        let file = std::fs::read_to_string(format!("{}/../../shaders/replace/34fb51b8a0312e82.compute.hlsl", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(file.contains("((ud[1].w >> 30u) & 1u) != 0u"));
        assert_eq!((CALM.trailing_zeros(), CALM.count_ones()), (30, 1));
        assert_eq!(CALM & (crate::rr::raw::HISTORY | 0x3f), 0);
    }
}
