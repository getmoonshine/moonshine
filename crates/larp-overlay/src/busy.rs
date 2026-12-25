//! What the boot screen says it is up to. Not true, only good company.

/// Three seconds each, at four ticks a second.
const TICKS: u32 = 12;

/// Their number is prime, so any step through them meets every one before the first comes again.
const LINES: [&str; 41] = [
    "Tuning the engine",
    "Wiping off the dust",
    "Blowing on the cartridge, just in case",
    "Letting the clutch out slowly",
    "Finding the good screwdriver",
    "Untangling the controller cable",
    "Topping up the moonlight",
    "Asking the palm trees to hold still",
    "Putting the alligators back",
    "Checking under the seats for change",
    "Convincing the traffic to move",
    "Filling the potholes, most of them",
    "Turning it off and on again",
    "Teaching the pelicans to land",
    "Ironing the ocean",
    "Kicking the tires",
    "Reading the manual, finally",
    "Buffing out the scratches",
    "Waking up the neon",
    "Adding a little more humidity",
    "Hiding the evidence",
    "Looking for the other glove",
    "Parking badly on purpose",
    "Counting the flamingos twice",
    "Tightening one last bolt",
    "Losing one last bolt",
    "Warming up the sun",
    "Bribing the frame rate",
    "Straightening the horizon",
    "Rolling the windows down",
    "Arguing with the GPS",
    "Refilling the swamp",
    "Sweeping sand off the road",
    "Jump-starting the city",
    "Taping down the loose wires",
    "Feeding the hamster",
    "Pretending this part is hard",
    "Rehearsing the sunset",
    "Tasting the batch",
    "Checking the mirrors",
    "Keeping it between the lines",
];

/// One line, and how much of it shows: it fades in and out.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Busy {
    pub line: &'static str,
    pub shade: f32,
}

/// The lines in an order of this run's own.
#[derive(Debug)]
pub struct Lines {
    at: usize,
    step: usize,
    tick: u32,
}

impl Lines {
    pub fn new(seed: u32) -> Self {
        // The clock's last digits are often zeros.
        let seed = (seed ^ (seed >> 15)).wrapping_mul(0x9E37_79B1) as usize >> 8;
        Self { at: seed % LINES.len(), step: 1 + (seed / LINES.len()) % (LINES.len() - 1), tick: 0 }
    }

    /// What to show for the next quarter of a second.
    pub fn tick(&mut self) -> Busy {
        let shade = match self.tick {
            0 => 0.35,
            t if t == TICKS - 1 => 0.35,
            1 => 0.75,
            t if t == TICKS - 2 => 0.75,
            _ => 1.0,
        };
        let busy = Busy { line: LINES[self.at], shade };
        self.tick += 1;
        if self.tick == TICKS {
            self.tick = 0;
            self.at = (self.at + self.step) % LINES.len();
        }
        busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{self, Face, TextStyle};

    #[test]
    fn every_line_shows_once_before_any_comes_again() {
        for seed in [0, 1, 100, 123_456_700, 999_999_900, u32::MAX] {
            let mut lines = Lines::new(seed);
            let mut seen: Vec<_> = (0..LINES.len()).map(|_| (0..TICKS).map(|_| lines.tick()).last().unwrap().line).collect();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), LINES.len(), "seed {seed}");
        }
    }

    #[test]
    fn every_line_fits_the_boot_screen() {
        for line in LINES {
            assert!(text::measure(line, TextStyle::new(Face::Regular, 11.0)) < 440.0, "{line}");
        }
    }
}
