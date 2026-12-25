//! Frames well above those around them.
//!
//! The hitch line has a fixed threshold, far over the frames that make the 1% low. This one follows the frame time:
//! a frame half as long again as the usual one, and at least 8 ms over it, gets a line too, at most [`MOST`] a run.

use std::sync::atomic::{AtomicU32, Ordering};

const MOST: u32 = 600;

/// The usual frame, in microseconds; 0 before the first.
static USUAL: AtomicU32 = AtomicU32::new(0);
static SAID: AtomicU32 = AtomicU32::new(0);

/// The usual frame after one of `dt`, and whether `dt` stands out from it. A long frame moves it by no more than a
/// frame at the limit would.
fn step(usual: u32, dt: u32) -> (u32, bool) {
    if usual == 0 {
        return (dt.min(100_000), false);
    }
    let limit = (usual.saturating_mul(3) / 2).max(usual.saturating_add(8_000));
    let seen = i64::from(dt.min(limit));
    let next = i64::from(usual) + (seen - i64::from(usual)) / 32;
    (next.max(1) as u32, dt > limit)
}

/// Counts a frame of `dt` microseconds: whether it gets a line.
pub(crate) fn frame(dt: u32) -> bool {
    let (next, bump) = step(USUAL.load(Ordering::Relaxed), dt);
    USUAL.store(next, Ordering::Relaxed);
    bump && SAID.fetch_add(1, Ordering::Relaxed) < MOST
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_frames_that_stand_out_count() {
        let mut usual = 0;
        for _ in 0..200 {
            let (next, bump) = step(usual, 30_000);
            assert!(!bump);
            usual = next;
        }
        assert_eq!(usual, 30_000);
        assert!(!step(usual, 44_000).1);
        assert!(step(usual, 46_000).1);
        // One freeze does not hide the next bump.
        let (after, bump) = step(usual, 900_000);
        assert!(bump && after < 31_000);
        // A slower place becomes the usual one.
        for _ in 0..400 {
            usual = step(usual, 50_000).0;
        }
        assert!(usual > 49_000 && !step(usual, 52_000).1);
    }
}
