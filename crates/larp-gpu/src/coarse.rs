//! Moonshine: a pixel program run once for a block of pixels (variable-rate shading).
//!
//! The materials' cost is their pixel programs (`crate::plainpaint`): some 2,800 steps over
//! triangles of two or three pixels, each shaded in whole quads. A program as long in the
//! read race costs 2.4 of its 5.5 ms for the steps alone. With a rate of 2x2 a quad covers
//! 4x4 pixels; which pixels a triangle covers, and depth, stay as fine as they were.
//!
//! - `LARP_COARSE_TEST=1`: in turns (`crate::lab`), materials at 2x2, materials at 1x2, and
//!   all that is drawn into the world at 2x2.
//! - `LARP_COARSE=1`: materials at 2x2 all the time, to see how it looks in play.
//!
//! Tried on 12/22 (3.3, RTX 5060, seven turns each): 0.79 (error 0.70), -0.67 (1.26) and 0.60
//! (0.70) ms saved, which is nothing, and the road shimmered at night. No longer in the
//! launcher.
//!
//! Both off by default. The card itself goes back to every pixel where a program asks for
//! what a block cannot give (its depth, its samples).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;

use crate::lab::{Aim, Idea, on};

fn asked(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.trim() == "1")
}

/// Whether rates take turns.
pub(crate) fn testing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked("LARP_COARSE_TEST"))
}

/// Whether any draw may get a rate: a switch is on and the card can.
#[inline]
pub(crate) fn possible() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if !testing() && !asked("LARP_COARSE") {
            return false;
        }
        let mut o = D3D12_FEATURE_DATA_D3D12_OPTIONS6::default();
        let tier = crate::host::host().map_or(0, |h| {
            // SAFETY: the structure of that question.
            let told = unsafe {
                h.device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS6, (&raw mut o).cast(), size_of_val(&o) as u32)
            };
            if told.is_ok() { o.VariableShadingRateTier.0 } else { 0 }
        });
        tracing::info!(tier, turns = testing(), "coarse: pixel programs run for blocks of pixels (LARP_COARSE, LARP_COARSE_TEST)");
        tier > 0
    })
}

/// The rate of a draw now.
pub(crate) fn rate(aim: Aim) -> D3D12_SHADING_RATE {
    rate_of(aim, testing(), if on(Idea::CoarseMaterials) {
        Some(Idea::CoarseMaterials)
    } else if on(Idea::CoarseRows) {
        Some(Idea::CoarseRows)
    } else if on(Idea::CoarseWorld) {
        Some(Idea::CoarseWorld)
    } else {
        None
    })
}

fn rate_of(aim: Aim, turns: bool, idea: Option<Idea>) -> D3D12_SHADING_RATE {
    let material = aim.colours >= crate::plainpaint::MATERIAL_TARGETS;
    // (Full-screen passes have no depth; those to small pictures have few pixels as it is.)
    let world = material || (aim.colours > 0 && aim.writes_depth.is_some() && aim.pixels >= crate::lab::SMALL_PICTURE);
    match idea {
        None if !turns && material => D3D12_SHADING_RATE_2X2,
        Some(Idea::CoarseMaterials) if material => D3D12_SHADING_RATE_2X2,
        Some(Idea::CoarseRows) if material => D3D12_SHADING_RATE_1X2,
        Some(Idea::CoarseWorld) if world => D3D12_SHADING_RATE_2X2,
        _ => D3D12_SHADING_RATE_1X1,
    }
}

/// Draws bound at a coarse rate, and rates set.
static DONE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Gives `list` the draw's rate; `last` is the list and rate set last (a list begins at 1x1).
pub(crate) fn set(list: &crate::host::HostList, last: &mut (u64, i32), aim: Aim) {
    let (id, rate) = (list.id(), rate(aim));
    let has = if last.0 == id { last.1 } else { D3D12_SHADING_RATE_1X1.0 };
    if rate != D3D12_SHADING_RATE_1X1 {
        DONE[0].fetch_add(1, Relaxed);
    }
    if has != rate.0 {
        DONE[1].fetch_add(1, Relaxed);
        // SAFETY: an open graphics list on a card that has rates; none are combined.
        unsafe { list.list7.RSSetShadingRate(rate, None) };
    }
    *last = (id, rate.0);
}

/// With the frame-rate line.
pub(crate) fn line(frames: f64) {
    if possible() {
        let [coarse, sets] = DONE.each_ref().map(|n| format!("{:.0}", n.swap(0, Relaxed) as f64 / frames));
        tracing::info!(coarse, sets, "coarse: draws a frame whose pixel programs run for blocks, and changes of rate");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_turn_takes_its_own_draws() {
        let aim = |colours, writes_depth| Aim { colours, writes_depth, pixels: 1968.0 * 1104.0, square: false };
        let (material, solid, effect, depth) = (aim(6, Some(true)), aim(2, Some(false)), aim(1, None), aim(0, Some(true)));
        let rates = |turns, idea| [material, solid, effect, depth].map(|a| rate_of(a, turns, idea).0);
        assert_eq!(rates(true, None), [0; 4]);
        assert_eq!(rates(false, None), [5, 0, 0, 0]);
        assert_eq!(rates(true, Some(Idea::CoarseMaterials)), [5, 0, 0, 0]);
        assert_eq!(rates(true, Some(Idea::CoarseRows)), [1, 0, 0, 0]);
        assert_eq!(rates(true, Some(Idea::CoarseWorld)), [5, 5, 0, 0]);
    }
}
