//! Moonshine: the title's streaming budgets go down while the card is overfull, and come back after.
//!
//! The title streams by ten budgets, one for each sort of thing, set once at its start. On an 8 GB card with a 4K picture
//! that was too much for some places: in a run of 25 December the card held 7.1 to 7.3 GB of the 6.9 Windows gives it for
//! two minutes. Windows then moves memory over the bus in the middle of frames: the frame rate fell from 22 to 15, and 587
//! of the run's 690 long frames were in those minutes. The textures were thinned to the last level all the while
//! (`crate::cardmem`), and the title went on holding 3.6 GB, since nobody told it that it was too much.
//!
//! So while the card is over what Windows gives it, the budgets go down a step at a time, to [`LEAST`] at the least; the
//! title lets go of what matters least to it (`crate::pager::breathe`). Once there is room again, and the textures have
//! most of their detail back, the budgets come back, slower. A card with room never gets here.
//! In a run of 26 December that was not enough: the least was reached in nine seconds, and the card stayed 200 to 590 MB over
//! for two minutes more. So a card that is still far over ([`FAR`]) after that goes on down, much slower, to [`DEEPEST`].
//! `LARP_BREATHING_BUDGETS=0`: without.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const WHOLE: u32 = 1000;
/// Thousandths of the budgets that always stay.
const LEAST: u32 = 600;
/// And of a card that stays [`FAR`] over.
const DEEPEST: u32 = 400;
const FAR: u64 = 150 << 20;
/// Frames in a row far over from one step to the next below [`LEAST`].
const DEEP_EVERY: u32 = 60;
const DOWN: u32 = 30;
const UP: u32 = 20;
/// Frames in a row over before the first step, and from one step down to the next.
const PATIENCE: u32 = 20;
const DOWN_EVERY: u32 = 12;
/// Frames in a row with [`ROOM`] from one step up to the next.
const UP_EVERY: u32 = 90;
/// What must be free, of what Windows gives, for a step up: more than a step gives back, so that it does not swing.
const ROOM: u64 = 320 << 20;
/// The textures come back first: no step up while they are thinned past this level.
const TEXTURES_FIRST: u32 = 2;

#[derive(Debug, Clone, Copy)]
struct Breath {
    share: u32,
    over: u32,
    far: u32,
    clear: u32,
}

impl Breath {
    const NEW: Self = Self { share: WHOLE, over: 0, far: 0, clear: 0 };

    /// One frame: the new share, if it changes.
    fn step(&mut self, used: u64, budget: u64, level: u32) -> Option<u32> {
        if budget == 0 {
            return None;
        }
        if used > budget {
            self.clear = 0;
            self.over += 1;
            if self.over >= PATIENCE && self.share > LEAST {
                self.over = PATIENCE - DOWN_EVERY;
                self.share = self.share.saturating_sub(DOWN).max(LEAST);
                return Some(self.share);
            }
            self.far = if used > budget + FAR && self.share <= LEAST { self.far + 1 } else { 0 };
            if self.far >= DEEP_EVERY && self.share > DEEPEST {
                self.far = 0;
                self.share = self.share.saturating_sub(DOWN).max(DEEPEST);
                return Some(self.share);
            }
            return None;
        }
        (self.over, self.far) = (0, 0);
        if self.share == WHOLE || used + ROOM > budget || level > TEXTURES_FIRST {
            self.clear = 0;
            return None;
        }
        self.clear += 1;
        if self.clear < UP_EVERY {
            return None;
        }
        self.clear = 0;
        self.share = (self.share + UP).min(WHOLE);
        Some(self.share)
    }
}

static BREATH: Mutex<Breath> = Mutex::new(Breath::NEW);
/// How far down the last line said it was.
static SAID: AtomicU32 = AtomicU32::new(WHOLE);

/// Once a frame, with the card's use, what Windows gives it, and the textures' level (`crate::cardmem` `pressure_tick`).
pub(crate) fn tick(used: u64, budget: u64, level: u32) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| crate::enabled_by_default("LARP_BREATHING_BUDGETS")) {
        return;
    }
    let Ok(mut breath) = BREATH.try_lock() else { return };
    let step = breath.step(used, budget, level);
    let now = breath.share;
    drop(breath);
    // While it is down, every half minute or so: what each of the ten holds, and may hold.
    static FRAMES: AtomicU32 = AtomicU32::new(0);
    if now < WHOLE && FRAMES.fetch_add(1, Relaxed) % 600 == 599 && let Some([held_mb, may_hold_mb]) = crate::pager::categories() {
        tracing::info!(share = now, card_mb = used >> 20, windows_gives_mb = budget >> 20, level, ?held_mb, ?may_hold_mb,
            "breathing budgets: still down; what the title streams, by its ten sorts");
    }
    let Some(share) = step else { return };
    let Some([held_mb, may_hold_mb]) = crate::pager::breathe(share) else { return };
    // The ends, and every tenth between.
    if share == WHOLE || share == LEAST || share == DEEPEST || share.abs_diff(SAID.load(Relaxed)) >= 90 || SAID.load(Relaxed) == WHOLE {
        SAID.store(share, Relaxed);
        tracing::info!(
            share,
            card_mb = used >> 20,
            windows_gives_mb = budget >> 20,
            level,
            ?held_mb,
            ?may_hold_mb,
            "breathing budgets: the title may stream {share} thousandths of its budgets (LARP_BREATHING_BUDGETS=0: always all)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;
    const GIVES: u64 = 6876 * MB;

    fn run(b: &mut Breath, used: u64, level: u32, frames: u32) -> Vec<u32> {
        (0..frames).filter_map(|_| b.step(used, GIVES, level)).collect()
    }

    #[test]
    fn a_card_with_room_is_left_alone() {
        let mut b = Breath::NEW;
        assert!(run(&mut b, 6875 * MB, 4, 10_000).is_empty());
        assert!(run(&mut b, GIVES, 4, 10_000).is_empty(), "full to the brim is not over");
        assert!((0..100).all(|_| b.step(9000 * MB, 0, 0).is_none()), "Windows says nothing");
    }

    #[test]
    fn a_short_spike_changes_nothing() {
        let mut b = Breath::NEW;
        for _ in 0..50 {
            assert!(run(&mut b, 7300 * MB, 4, PATIENCE - 1).is_empty());
            assert!(run(&mut b, 6800 * MB, 4, 1).is_empty());
        }
    }

    #[test]
    fn it_goes_down_to_the_least_within_200_frames_and_no_further() {
        let mut b = Breath::NEW;
        let steps = run(&mut b, 7300 * MB, 4, 200);
        assert_eq!((steps[0], *steps.last().unwrap()), (970, LEAST));
        assert!(steps.windows(2).all(|w| w[0] > w[1]));
        assert!(run(&mut b, GIVES + FAR, 4, 5_000).is_empty(), "over, but not far");
    }

    #[test]
    fn a_card_that_stays_far_over_goes_on_down_slowly() {
        let mut b = Breath::NEW;
        run(&mut b, 7400 * MB, 4, 200);
        assert_eq!(b.share, LEAST);
        b.far = 0;
        assert!(run(&mut b, 7400 * MB, 4, DEEP_EVERY - 1).is_empty());
        assert_eq!(run(&mut b, 7400 * MB, 4, 1), [570]);
        assert!(run(&mut b, 7400 * MB, 4, DEEP_EVERY - 1).is_empty());
        run(&mut b, 6900 * MB, 4, 1);
        assert!(run(&mut b, 7400 * MB, 4, DEEP_EVERY - 1).is_empty(), "in a row");
        assert_eq!(*run(&mut b, 7400 * MB, 4, 5_000).last().unwrap(), DEEPEST);
        assert!(run(&mut b, 7400 * MB, 4, 5_000).is_empty(), "and no further");
        assert_eq!(*run(&mut b, 6000 * MB, 0, 5_000).last().unwrap(), WHOLE, "and comes back whole");
    }

    #[test]
    fn it_comes_back_whole_but_after_the_textures_and_only_with_room() {
        let mut b = Breath::NEW;
        run(&mut b, 7300 * MB, 4, 200);
        assert!(run(&mut b, 6700 * MB, 0, 5_000).is_empty(), "no room");
        assert!(run(&mut b, 6000 * MB, 3, 5_000).is_empty(), "the textures first");
        let steps = run(&mut b, 6000 * MB, 2, 5_000);
        assert_eq!((steps[0], *steps.last().unwrap()), (620, WHOLE));
        assert!(run(&mut b, 3000 * MB, 0, 5_000).is_empty());
    }

    #[test]
    fn a_step_up_cannot_put_the_card_over_again() {
        // The most a step gives back: UP thousandths of every budget, on a card of any size under the title's own 6236 MB.
        const { assert!(ROOM > 6236 * MB * UP as u64 / 1000 * 2) };
    }
}
