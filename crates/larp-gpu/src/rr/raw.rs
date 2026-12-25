//! Raw reflections (`raw_reflections`, off by default): while Ray Reconstruction takes the frames, the title hands its
//! reflections on as its rays found them, and NVIDIA's model cleans them in the title's place.
//!
//! By itself the title traces some of the pixels, fills the others from their neighbours, mixes in the frames before and
//! blurs: what the model gets is smooth already, and has lost what is small. With the option every pixel is given a ray of its
//! own and is resolved as it is (`apps/larp`, `gi_ultra`), and rules for eight of the title's programs leave the rest out
//! ([`larp_shader::emit::set_raw_reflections`]). Each rule waits for a word in a root constant that its program does not use
//! and the title does not set. Here is what the layer writes there: 0 for as long as nothing of ours cleans the picture, and
//! by 0 every program computes what the title's code does.
//!
//! From Fidelity by 808squigg, by way of Anachronic 1.0.1-rc.1 (both GPL-3.0-or-later).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

/// The root parameter of the title's four constants in these programs.
pub(crate) const PARAMETER: u8 = 2;

/// Each shift of the rules by it leaves nothing of a number, and none of their masks lets a bit through.
const ALL: u32 = 31;

/// So many presents after the last frame Ray Reconstruction took it still counts as the one that cleans.
const LATELY: u64 = 3;

/// Every pixel traced in one dispatch of 64 lanes a group, as many groups as there may be. The title sizes the trace by its
/// rays, and nothing splits it.
const MOST_PIXELS: u64 = 65_535 * 64;

/// A word of ours: in which of the four constants, and of which kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Word {
    pub dword: u32,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// [`ALL`].
    Leave,
    /// Another number each time, for the place in the title's table of noise.
    Number,
}

/// The word for the title's program `hash`.
pub(crate) fn word(hash: &str) -> Option<Word> {
    let (dword, kind) = match hash {
        // The opaque resolve; the budget, which names the pixels that get a ray; the water's resolve. (Not the glass's: the
        // guides have no glass, so nothing but the title cleans what it shows.)
        "4031c6c05fa7ec48" | "03e3e26783a5799b" | "441c0b3940ddfa2d" => (1, Kind::Leave),
        // The blur after the opaque resolve.
        "dce085c07b9414b6" => (0, Kind::Leave),
        // The four ray prepasses.
        "fd8393c7f4e0e3da" | "7168dd781ca7efb9" | "049459e0c78e0d50" | "11276d0c8bbe180a" => (1, Kind::Number),
        _ => return None,
    };
    Some(Word { dword, kind })
}

/// In the word of ours a replaced program gets with its views' shifts: the reflections of this frame are raw. The shifts take
/// two bits for each raw view from bit 0 on, and [`mixes_history`]'s program has three.
pub(crate) const HISTORY: u32 = 1 << 31;

/// Whether the title's program `hash` mixes the light of the frame before into its probes' reflections. Where the last frame
/// had a ray it finds the ray's colour, which is smooth when the title cleans the reflections and a single sample when it does
/// not: it then takes the probes' alone (`shaders/replace/34fb51b8a0312e82.compute.hlsl`).
pub(crate) fn mixes_history(hash: &str) -> bool {
    hash == "34fb51b8a0312e82"
}

static ARMED: AtomicBool = AtomicBool::new(false);

/// The title traces a ray for every pixel, and its programs have the rules. Before any of its threads runs.
pub fn arm() {
    ARMED.store(true, Relaxed);
}

/// The frame after the present in which Ray Reconstruction last took one, 0 for none.
static TAKEN: AtomicU64 = AtomicU64::new(0);

/// An upscaling was recorded, by Ray Reconstruction or without it, of a view of `render`.
pub(super) fn took(by_rr: bool, render: [u32; 2]) {
    let fits = u64::from(render[0]) * u64::from(render[1]) <= MOST_PIXELS;
    if ARMED.load(Relaxed) && by_rr && !fits {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(?render, "raw reflections: too many pixels for one trace, the title cleans them itself (said once)");
        }
    }
    TAKEN.store(if by_rr && fits { crate::queue::presented() + 1 } else { 0 }, Relaxed);
}

/// Whether Ray Reconstruction cleans frame `now`, where it `taken` one last.
fn cleans(taken: u64, now: u64) -> bool {
    taken != 0 && now.saturating_sub(taken) <= LATELY
}

/// Whether the reflections of the frame being recorded are to be raw. One answer for all of a frame's programs: which rays
/// are traced and how they are resolved belong together.
pub(crate) fn live() -> bool {
    if !ARMED.load(Relaxed) {
        return false;
    }
    // The frame above, its answer in the lowest bit.
    static SAID: AtomicU64 = AtomicU64::new(0);
    static TURNS: AtomicU32 = AtomicU32::new(0);
    let now = crate::queue::presented() + 1;
    let said = SAID.load(Relaxed);
    if said >> 1 == now {
        return said & 1 != 0;
    }
    let on = super::ready() && cleans(TAKEN.load(Relaxed), now);
    match SAID.compare_exchange(said, now << 1 | u64::from(on), Relaxed, Relaxed) {
        Ok(_) => {
            if on != (said & 1 != 0) {
                let turns = TURNS.fetch_add(1, Relaxed) + 1;
                if turns <= 10 || turns.is_multiple_of(100) {
                    tracing::info!(turns, "raw reflections: {}", if on { "Ray Reconstruction has them as they were traced" } else { "the title cleans them itself" });
                }
            }
            on
        }
        // Another thread's answer, for this frame or a later one.
        Err(said) => said & 1 != 0,
    }
}

impl Word {
    /// What the program finds in the constant this time; `None` leaves it as the title set it.
    pub(crate) fn now(self) -> Option<u32> {
        ARMED.load(Relaxed).then(|| match self.kind {
            _ if !live() => 0,
            Kind::Leave => ALL,
            Kind::Number => number(),
        })
    }
}

/// Never 0, and another one each time.
fn number() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    NEXT.fetch_add(1, Relaxed) | 0x8000_0000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_eight_programs_with_rules_have_a_word() {
        let leave = |dword| Some(Word { dword, kind: Kind::Leave });
        let number = Some(Word { dword: 1, kind: Kind::Number });
        for (hash, its) in [
            ("4031c6c05fa7ec48", leave(1)),
            ("dce085c07b9414b6", leave(0)),
            ("03e3e26783a5799b", leave(1)),
            ("441c0b3940ddfa2d", leave(1)),
            ("fd8393c7f4e0e3da", number),
            ("7168dd781ca7efb9", number),
            ("049459e0c78e0d50", number),
            ("11276d0c8bbe180a", number),
            // The glass's resolve, the title's way through half the picture's size, and its mask of materials.
            ("1069ceb574bc92ca", None),
            ("71883e40620a567a", None),
            ("63381c3250b287fa", None),
            ("f0c91b4d2578f5bf", None),
            ("", None),
        ] {
            assert_eq!(word(hash), its, "{hash}");
        }
    }

    #[test]
    fn the_probes_history_has_a_bit_that_no_shift_takes() {
        assert!(mixes_history("34fb51b8a0312e82") && !mixes_history("2dc364df5d3278b8"));
        let file = |name: &str| std::fs::read_to_string(format!("{}/../../shaders/replace/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let views = file("34fb51b8a0312e82.compute.srvs").lines().filter(|l| l.starts_with(|c: char| c.is_ascii_digit())).count();
        assert_eq!((views, HISTORY.trailing_zeros()), (3, 31));
        assert!(!std::path::Path::new(&format!("{}/../../shaders/replace/34fb51b8a0312e82.compute.uavs", env!("CARGO_MANIFEST_DIR"))).exists());
        assert!(file("34fb51b8a0312e82.compute.hlsl").contains("(ud[1].w >> 31u) != 0u"));
        assert!(file("34fb51b8a0312e82.compute.srvs").contains("shift 7"));
    }

    #[test]
    fn a_short_miss_of_ray_reconstruction_changes_nothing() {
        assert!(cleans(100, 100) && cleans(100, 101) && cleans(100, 103));
        assert!(!cleans(100, 104), "the title cleans again");
        assert!(!cleans(0, 1) && !cleans(0, 100), "never taken, or by another since");
        // Lists of a frame before the last present.
        assert!(cleans(100, 99));
    }

    #[test]
    fn without_the_option_every_word_is_the_titles_own() {
        assert_eq!(word("4031c6c05fa7ec48").map(Word::now), Some(None));
        assert_eq!(word("fd8393c7f4e0e3da").map(Word::now), Some(None));
    }

    #[test]
    fn numbers_are_never_nought_and_never_the_last_one() {
        let some: Vec<u32> = (0..100).map(|_| number()).collect();
        assert!(some.iter().all(|n| *n != 0));
        assert!(some.windows(2).all(|w| w[0] != w[1]));
    }
}
