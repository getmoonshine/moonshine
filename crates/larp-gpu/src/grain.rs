//! Moonshine: the soft shadow right under things, without its grain where something moves (`calm_shadows`, on unless
//! asked).
//!
//! The title makes that shadow from eight depth samples for every second pixel, other ones each frame
//! (`CS_ScreenSpaceBentConesCheckerboard`), and smooths it nowhere: the pass behind it takes the mean of the light of up
//! to sixteen frames (`CS_ScreenProbes_TemporalResolve_ReflectiveCaustics`), which does. Where the shadow changes, and near
//! all that moves, that pass keeps as good as none of those frames, so that a shadow does not trail behind its car. Under a
//! moving car every pixel then shows its own few samples: a grain around the wheels that is another one each frame, in every
//! fork. DLSS, FSR and XeSS keep it as detail; it is there with the title's own upscaler and with Ray Reconstruction too.
//!
//! Our version of that pass (`shaders/replace/34fb51b8a0312e82.compute.hlsl`) takes light from pixels around, of the same
//! surface, and the light of the frames before from where the shadow was then: a shadow goes with what throws it, and how far
//! that went is in the title's motion vectors. It needs no other shader, and it shows at once.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// In the word of ours the pass gets with its views' shifts, beside [`crate::rr::raw::HISTORY`]. The shifts take two bits
/// for each of its three raw views, from bit 0 on.
pub(crate) const CALM: u32 = 1 << 30;

static ASKED: AtomicBool = AtomicBool::new(true);

/// From the next frame on.
pub fn ask(on: bool) {
    if ASKED.swap(on, Relaxed) != on {
        tracing::info!(on, "calm shadows: the soft shadow under what moves is smoothed (calm_shadows)");
    }
}

/// Whether the pass is to smooth in the frame being recorded, whatever makes the picture larger.
pub(crate) fn calm() -> bool {
    ASKED.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pass_reads_the_bit_that_is_set() {
        let file = std::fs::read_to_string(format!("{}/../../shaders/replace/34fb51b8a0312e82.compute.hlsl", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(file.contains("((ud[1].w >> 30u) & 1u) != 0u"));
        assert_eq!((CALM.trailing_zeros(), CALM.count_ones()), (30, 1));
        assert_eq!(CALM & (crate::rr::raw::HISTORY | 0x3f), 0);
    }
}
