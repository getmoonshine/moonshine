//! Moonshine: what the title's final pass lays over the picture, left out on request.
//!
//! The pass darkens the top, the bottom and the sides of the screen (at night the top to a tenth, by Darner's reading of
//! the title's data), lays a texture over the whole of it, and darkens its corners. Each has a row under the picture's
//! effects (`dark_edges`, `screen_overlay`, `vignette`), kept unless asked.
//!
//! The pass itself does it, in the version of ours of the program the title draws the world with
//! (`shaders/replace/7c649c422f6208e4.pixel.hlsl`), by a word of user data the title's program does not have ([`word`]).
//! So no shader is made again, the switch shows at once, and what else that version does stays. To 4.85 the dark edges
//! were taken out of the title's own programs, of the pass and of the grid of local exposures it looks its exposure up
//! in: the version of ours was not used then, and square blocks could show in the sky. Now the grid stays as it is, the
//! pass looks it up by the colour it was made of, and takes the edges out of what it finds.
//!
//! The title's other versions of the pass (with film grain, with two gradings at once, with motion blur kept apart; none
//! was drawn with in a drive) keep the edges and the overlay, as they do in Darner. The corners' vignette goes out of all
//! of them, as before (`crate::shader_cache`).
//!
//! After Darner v2026.12.24.04 (`USER_POSTFX_STRIPS`, GPL-3.0-or-later), which looks the exposure up that way too, but
//! leaves the edges in what it finds: the top and the bottom of the screen come out brighter than without edges.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use larp_shader::emit::Strips;

/// The title's final pass over the world (`PS_Composite_97148495`).
const PASS: &str = "7c649c422f6208e4";
/// The dword of its user data the word goes into. The title's program has two, 8 and 9.
pub(crate) const DWORD: u32 = 10;
/// The kind of user data it is for the host (`larp_shader::emit::USER_...` are the translator's, to 0x10b).
pub(crate) const KIND: u32 = 0x4d53_0001;

/// The effects the word names, each by its bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Effect {
    DarkEdges = 1,
    Overlay = 2,
    /// The corners' vignette: the pass has it twice, before its tone curve and after. (Asked with the title's other
    /// programs too, [`crate::shader_cache::ask_vignette`]: those lose the second alone, from the next start on.)
    Vignette = 4,
}

static LEFT_OUT: AtomicU32 = AtomicU32::new(0);

/// Keeps `effect` or leaves it out, from the next frame on.
pub fn ask(effect: Effect, kept: bool) {
    let bit = effect as u32;
    let before = if kept { LEFT_OUT.fetch_and(!bit, Relaxed) } else { LEFT_OUT.fetch_or(bit, Relaxed) };
    if (before & bit == 0) != kept {
        tracing::info!(?effect, kept, "screen effects: the final pass");
    }
}

/// What the pass finds in its word.
pub(crate) fn word() -> u32 {
    LEFT_OUT.load(Relaxed)
}

/// Whether program `hash` of `stage` takes the word, in our version of it.
pub(crate) fn takes_word(hash: &str, stage: &str) -> bool {
    stage == "pixel" && hash == PASS
}

/// Whether our version of program `hash` leaves out by itself all that `strips` takes out of the title's: it is then used
/// as if nothing was asked.
pub(crate) fn by_itself(hash: &str, stage: &str, strips: Strips) -> bool {
    takes_word(hash, stage) && !strips.dof && !strips.heat_haze && !strips.gradient
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_effect_has_its_bit_in_the_word() {
        assert_eq!([Effect::DarkEdges, Effect::Overlay, Effect::Vignette].map(|e| e as u32), [1, 2, 4]);
        let source = std::fs::read_to_string(format!("{}/../../shaders/replace/{PASS}.pixel.hlsl", env!("CARGO_MANIFEST_DIR"))).unwrap();
        for bit in ["noEdges = (ud[2].z & 1u)", "noOverlay = (ud[2].z & 2u)", "noVignette = (ud[2].z & 4u)"] {
            assert_eq!(source.matches(bit).count(), 1, "{bit}");
        }
        assert_eq!(DWORD, 2 * 4 + 2, "ud[2].z");
        // Both of its darkenings of the corners.
        for guard in ["if (!noVignette && asuint(r260.w) != 0u)", "if (!noVignette && asuint(r220.w) != 0u)"] {
            assert_eq!(source.matches(guard).count(), 1, "{guard}");
        }
    }

    #[test]
    fn asking_twice_changes_nothing_and_keeping_puts_it_back() {
        for effect in [Effect::DarkEdges, Effect::Overlay, Effect::Vignette] {
            ask(effect, false);
            ask(effect, false);
            assert_ne!(LEFT_OUT.load(Relaxed) & effect as u32, 0);
            ask(effect, true);
            assert_eq!(LEFT_OUT.load(Relaxed) & effect as u32, 0);
        }
    }

    #[test]
    fn our_pass_stands_in_for_the_titles_only_where_it_does_all_that_is_asked() {
        let none = Strips::default();
        assert!(by_itself(PASS, "pixel", Strips { vignette: true, ..none }));
        assert!(!by_itself(PASS, "pixel", Strips { vignette: true, dof: true, ..none }));
        assert!(!by_itself("6318f669e4f17d65", "pixel", Strips { vignette: true, ..none }), "another version of the pass");
        assert!(!by_itself(PASS, "vertex", none));
    }

    #[test]
    fn the_kind_is_none_of_the_translators() {
        use larp_shader::emit::*;
        for theirs in [USER_MEMORY_BASE, USER_VIEW_ADDRESS, USER_VIEW_ADDRESS + 1, USER_VIEW_BIAS, USER_GROUP_BASE, USER_QUAD_MASK, USER_ZERO, USER_PROMOTED_SRV_SHIFTS] {
            assert_ne!(KIND, theirs);
        }
        assert!(KIND.wrapping_sub(sites::USER_RTAS) >= u32::from(sites::RTAS_VIEWS));
    }
}
