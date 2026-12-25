//! Moonshine: Boost (`LARP_BOOST=1`), a frame rate held by drawing less while frames come late.
//!
//! There is a rate to hold: `LARP_BOOST_FPS`, or the title's own. Frames are kept evenly apart (the frame pacer is on
//! with it), and not closer than that. When a good part of the last ones came later than the rate allows, [`ease`]
//! falls within a second or so from 1 to [`FLOOR`]; it comes back over several, once they have been in time for a while,
//! so that nothing goes in and out from one frame to the next. What it does is in `larp`'s `gamecode`: small things far
//! off go sooner, as with a lower Object distance, and cars take their simpler models sooner. Big things keep theirs.
//!
//! `LARP_BOOST_TURNS=1`: all the way down in turns with plain frames (`crate::lab`), to measure what it can give.
//! Two switches keep the same even pace and draw all there is: `LARP_LOCK_30=1` holds 30, and `LARP_EVEN_FRAMES=1` lets frames out
//! as the card finishes them (`crate::host::card_pace_us`). Both let the title run ahead (`crate::submitahead`), so that a
//! frame's making and the wait for the card do not add up to one long gap.
//!
//! A `boost:` line every 30 seconds says how often it was needed.
//!
//! And the loading screens are calm ([`rest_until`], `LARP_CALM_LOADING=0` without): a picture of a dozen draws came 700 to 1,000
//! times a second where no rate was set, with the card and a processor core at it for nothing while the game loads.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The least share of a small thing's distance.
const FLOOR: f32 = 0.75;
/// The least share of a car model's.
const CARS: f32 = 0.6;
/// Fewer draws than any place in the world has: a menu.
const WORLD: u64 = 2000;
/// A longer frame is a load, not play.
const LOAD_US: u32 = 500_000;

static EASE: AtomicU32 = AtomicU32::new(0x3F80_0000);

/// A loading screen has 1 to 16 draws. The map and every menu have more than this.
const PICTURE: u64 = 40;
/// So many such frames in a row before they are held back.
const PICTURES: u32 = 60;
const SIXTIETH: Duration = Duration::from_micros(16_667);

/// Frames in a row that drew no more than a loading screen.
static STILL: AtomicU32 = AtomicU32::new(0);

fn still(row: u32, draws: u64) -> u32 {
    if draws <= PICTURE { row.saturating_add(1) } else { 0 }
}

/// When the frame that begins `now` may go on; `last` is when the one before it did.
fn rest(row: u32, last: Option<Instant>, now: Instant) -> Option<Instant> {
    last.map(|t| t + SIXTIETH).filter(|&t| row >= PICTURES && t > now && t <= now + SIXTIETH)
}

/// A frame of the title's begins: until when to hold it, in a loading screen that nothing else holds.
pub(crate) fn rest_until(now: Instant) -> Option<Instant> {
    static ON: OnceLock<bool> = OnceLock::new();
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if !*ON.get_or_init(|| crate::enabled_by_default("LARP_CALM_LOADING")) {
        return None;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let until = rest(STILL.load(Relaxed), *last, now);
    *last = Some(until.unwrap_or(now));
    until
}

fn set(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.trim() == "1")
}

pub(crate) fn turns() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| set("LARP_BOOST_TURNS"))
}

/// Whether it holds a rate.
pub(crate) fn holds() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| set("LARP_BOOST") && !turns())
}

/// 30 frames a second, evenly.
fn locked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = set("LARP_LOCK_30");
        if on {
            tracing::info!("locked 30: a frame every 33.3 ms, evenly (LARP_LOCK_30=1)");
        }
        on
    })
}

/// Frames as the card finishes them.
pub(crate) fn steady() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = set("LARP_EVEN_FRAMES") && !locked();
        if on {
            tracing::info!("steady frames: let out as the card finishes them, the title a frame ahead (LARP_EVEN_FRAMES=1)");
        }
        on
    })
}

/// Whether frames are kept evenly apart whatever the setting.
pub(crate) fn paces() -> bool {
    holds() || locked() || steady()
}

/// Whether the title goes on while its last frame is sent.
pub(crate) fn runs_ahead() -> bool {
    locked() || steady()
}

/// Whether [`ease`] can be other than 1 in this run.
pub fn boost_on() -> bool {
    holds() || turns()
}

/// The rate asked for.
pub(crate) fn rate() -> Option<u32> {
    static RATE: OnceLock<Option<u32>> = OnceLock::new();
    *RATE.get_or_init(|| {
        if locked() {
            return Some(30);
        }
        let rate = std::env::var("LARP_BOOST_FPS").ok()?.trim().parse().ok().filter(|r| (20..=240).contains(r));
        rate.filter(|_| holds())
    })
}

/// What the distance of small things is multiplied by now.
pub fn boost_ease() -> f32 {
    f32::from_bits(EASE.load(Relaxed))
}

/// What the distances of a car's models are multiplied by now.
pub fn boost_cars() -> f32 {
    cars(boost_ease())
}

fn cars(ease: f32) -> f32 {
    1.0 - (1.0 - ease) / (1.0 - FLOOR) * (1.0 - CARS)
}

struct Hold {
    ease: f32,
    /// The share of late ones among the last frames.
    late: f32,
    /// Frames in a row with hardly any late.
    calm: u32,
}

impl Hold {
    const NEW: Hold = Hold { ease: 1.0, late: 0.0, calm: 0 };

    /// A frame came `us` after the last, where `target` is what the rate allows.
    fn frame(&mut self, us: u32, target: u32) {
        let late = us > target + target / 16;
        self.late += (f32::from(u8::from(late)) - self.late) * 0.08;
        if self.late > 0.35 {
            self.calm = 0;
            self.ease = (self.ease - 0.01).max(FLOOR);
        } else if self.late < 0.1 {
            self.calm += 1;
            if self.calm > 90 {
                self.ease = (self.ease + 0.001).min(1.0);
            }
        } else {
            self.calm = 0;
        }
    }
}

/// A frame was presented `us` after the last, with `draws`.
pub(crate) fn frame(us: u32, draws: u64) {
    STILL.store(still(STILL.load(Relaxed), draws), Relaxed);
    if turns() {
        let ease = if crate::lab::on(crate::lab::Idea::Boost) { FLOOR } else { 1.0 };
        EASE.store(ease.to_bits(), Relaxed);
        return;
    }
    if !holds() || us > LOAD_US || draws < WORLD {
        return;
    }
    static HOLD: Mutex<Hold> = Mutex::new(Hold::NEW);
    static SEEN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
    let target = rate().map_or_else(crate::frame::interval_us, |r| 1_000_000 / r);
    if target == 0 {
        return;
    }
    let ease = {
        let mut hold = HOLD.lock().unwrap_or_else(|e| e.into_inner());
        hold.frame(us, target);
        hold.ease
    };
    EASE.store(ease.to_bits(), Relaxed);
    let [frames, eased, sum, time] = &SEEN;
    frames.fetch_add(1, Relaxed);
    eased.fetch_add(u64::from(ease < 0.999), Relaxed);
    sum.fetch_add((ease * 1000.0) as u64, Relaxed);
    if time.fetch_add(u64::from(us), Relaxed) + u64::from(us) >= 30_000_000 {
        let [frames, eased, sum, time] = SEEN.each_ref().map(|c| c.swap(0, Relaxed) as f64);
        tracing::info!(
            hold_fps = format_args!("{:.0}", 1e6 / f64::from(target)), fps = format_args!("{:.1}", frames * 1e6 / time.max(1.0)),
            eased_percent = format_args!("{:.0}", eased * 100.0 / frames.max(1.0)),
            small_things = format_args!("{:.2}", sum / 1000.0 / frames.max(1.0)),
            "boost: the last half minute: how much of it was eased, and the share of their distance small things kept"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(hold: &mut Hold, frames: u32, us: impl Fn(u32) -> u32) {
        (0..frames).for_each(|i| hold.frame(us(i), 22_222));
    }

    #[test]
    fn late_frames_ease_and_frames_in_time_bring_it_back() {
        let mut h = Hold::NEW;
        // In time, with a hitch now and then: nothing changes.
        run(&mut h, 600, |i| if i % 60 == 0 { 60_000 } else { 22_300 });
        assert_eq!(h.ease, 1.0);
        run(&mut h, 60, |_| 27_000);
        assert_eq!(h.ease, FLOOR);
        // Not at once back, and not in one step.
        run(&mut h, 60, |_| 22_000);
        assert_eq!(h.ease, FLOOR);
        run(&mut h, 150, |_| 22_000);
        assert!(h.ease > FLOOR && h.ease < 0.95);
        run(&mut h, 300, |_| 22_000);
        assert_eq!(h.ease, 1.0);
    }

    #[test]
    fn between_the_two_it_stays() {
        let mut h = Hold { ease: 0.85, late: 0.2, calm: 0 };
        run(&mut h, 500, |i| if i % 5 == 0 { 27_000 } else { 22_000 });
        assert_eq!(h.ease, 0.85);
    }

    #[test]
    fn only_a_loading_screen_is_held_to_sixty() {
        let ms = Duration::from_millis;
        let t = Instant::now();
        let row = (0..100).fold(0, |row, _| still(row, 11));
        assert_eq!(rest(row, Some(t), t + ms(1)), Some(t + SIXTIETH));
        // Slow enough by itself, the first one, or not for long yet.
        assert_eq!(rest(row, Some(t), t + ms(33)), None);
        assert_eq!(rest(row, None, t), None);
        assert_eq!(rest(PICTURES - 1, Some(t), t + ms(1)), None);
        // One frame of a menu or of the world, and it is over.
        assert_eq!(still(row, 300), 0);
    }

    #[test]
    fn cars_follow() {
        assert_eq!(cars(1.0), 1.0);
        assert!((cars(FLOOR) - CARS).abs() < 1e-6);
    }
}
