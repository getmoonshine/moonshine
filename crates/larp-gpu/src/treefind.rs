//! Moonshine: `LARP_TREE_FIND=1` (off by default, not in the public version) says what throws the shadow in the middle of the
//! screen, with ray-traced sun shadows on.
//!
//! The game has a simple solid shape of each tree for rays, so a ray-traced shadow of one has no leaves. To give them any, a
//! tree must be told from a pole. Hiding things by their `InstanceMask` (4.90) showed that all that stands still has one kind.
//! But each piece of each thing has a record of its material, 116 bytes, which the shadow programs read. So the programs near
//! the camera have a second build (`shaders/replace/aim.hlsli`) that writes down the record of what the ray of the middle pixel
//! met. Here it is read, shown and logged. And which of the sun's shadow programs ran, every ten seconds: whether the maps,
//! which have the leaves, are made at all then.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Dwords a place has, and places there are (`aim.hlsli`).
const PLACE: usize = 64;
const PLACES: usize = 64;
/// Dwords of the count and the places.
pub(crate) const DWORDS: u32 = (4 + PLACE * PLACES) as u32;
/// The sun's programs whose use is counted.
const WATCHED: [(&str, &str); 14] = [
    ("191ecaed66eea3b1", "maps"), ("ab5455fc6abb804f", "maps, see-through"), ("be6ce5d849d51127", "maps, checkerboard"),
    ("922e1d0ee1e19a85", "maps, see-through, checkerboard"), ("0c028454b58543f0", "clear for maps"), ("eab96ed5d1684967", "clear for rays"),
    ("7b2c3c1db2298f44", "tiles shared out by cost"), ("1b665832ef2a0ca6", "tile counts"), ("c331a83aa58c3d33", "ray arguments"),
    ("a1b20bc47e3c9597", "far rays"), ("17829ac71aab4e8d", "far rays, spread"), ("2620618869072a85", "tiles by cost"),
    ("78002af174ef11fc", "normal cones"), ("5cf00dc39042edaf", "masks"),
];
static USED: [AtomicU32; WATCHED.len()] = [const { AtomicU32::new(0) }; WATCHED.len()];

/// Where the programs write, in this process; 0 before it is made.
static WRITTEN: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_TREE_FIND").is_ok_and(|v| v.trim() == "1"))
}

/// A list uses this pipeline.
pub(crate) fn used(name: &str) {
    if on() && let Some(i) = WATCHED.iter().position(|(hash, _)| name.contains(hash)) {
        USED[i].fetch_add(1, Relaxed);
    }
}

/// The buffer's part for it is at `at`, for good, in memory the card writes and this reads.
pub(crate) fn made(at: *const u32) {
    if !on() || at.is_null() || WRITTEN.swap(at as usize, AcqRel) != 0 {
        return;
    }
    let spawned = std::thread::Builder::new().name("larp-aim-test".into()).spawn(watch);
    if let Err(error) = spawned {
        tracing::warn!(%error, "aim test: no thread to read it");
    }
}

/// What a ray met.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Met {
    program: u32,
    /// Contribution, geometry, instance id, primitive.
    ids: [u32; 4],
    away: f32bits,
    index: u32,
    record: [u32; 29],
    thing: [u32; 17],
}
#[allow(non_camel_case_types)]
type f32bits = u32;

/// The place that was written last, if it is whole.
fn last(count: u32, place: impl Fn(usize) -> [u32; PLACE]) -> Option<Met> {
    let n = count.checked_sub(1)?;
    let w = place(n as usize % PLACES);
    if w[0] == 0 || w[0] != w[63] || count.wrapping_sub(w[0]) > PLACES as u32 {
        return None;
    }
    Some(Met {
        program: w[1],
        ids: [w[2], w[3], w[4], w[5]],
        away: w[6],
        index: w[7],
        record: w[8..37].try_into().expect("29"),
        thing: w[37..54].try_into().expect("17"),
    })
}

fn say(headline: String, figure: Option<String>) {
    crate::overlay::show_progress(larp_overlay::Notice::Limiter(larp_overlay::Limiter { headline, figure, tip: None, urgent: false }));
}

fn watch() {
    let at = WRITTEN.load(Acquire) as *const u32;
    // SAFETY: the mapping of the buffer, DWORDS dwords from here, kept for the process's life; the card writes to it meanwhile,
    // so each dword is read by itself and a place counts only where both its ends agree.
    let dword = |i: usize| unsafe { at.add(i).read_volatile() };
    let (mut seen, mut shown, mut counted) = (0, None::<u32>, Instant::now());
    let mut idle = 0;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let count = dword(0);
        let met = (count != seen).then(|| last(count, |p| std::array::from_fn(|i| dword(4 + p * PLACE + i)))).flatten();
        seen = count;
        if let Some(met) = met {
            idle = 0;
            if shown != Some(met.index) {
                shown = Some(met.index);
                tracing::info!(
                    index = met.index, program = format_args!("{:08x}", met.program), contribution = format_args!("{:#x}", met.ids[0]), geometry = met.ids[1],
                    id = format_args!("{:#x}", met.ids[2]), primitive = met.ids[3], away = f32::from_bits(met.away),
                    record = format_args!("{:08x?}", met.record), thing = format_args!("{:08x?}", met.thing), "aim test: this throws the shadow"
                );
                say(format!("Aim test: {}", met.index), Some("throws the shadow in the middle".into()));
            }
        } else {
            idle += 1;
            // (Two seconds without: no shadow there.)
            if idle == 8 && shown.take().is_some() || idle == 8 && seen == 0 {
                say("Aim test".into(), Some("point the middle of the screen at a shadow".into()));
            }
        }
        if counted.elapsed() > Duration::from_secs(10) {
            let seconds = counted.elapsed().as_secs_f32();
            counted = Instant::now();
            let used: BTreeMap<&str, String> =
                WATCHED.iter().zip(&USED).map(|((_, what), n)| (*what, format!("{:.1}", n.swap(0, Relaxed) as f32 / seconds))).collect();
            tracing::info!("aim test: the sun's shadow programs, times a second: {used:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_whole_place_is_read() {
        let place = |stamp: u32, end: u32| {
            let mut w: [u32; PLACE] = std::array::from_fn(|i| i as u32);
            (w[0], w[63]) = (stamp, end);
            w
        };
        assert_eq!(last(0, |_| unreachable!()), None);
        let met = last(66, |p| { assert_eq!(p, 1); place(66, 66) }).unwrap();
        assert_eq!((met.program, met.ids, met.away, met.index), (1, [2, 3, 4, 5], 6, 7));
        assert_eq!((met.record[0], met.record[28], met.thing[0], met.thing[16]), (8, 36, 37, 53));
        assert_eq!(last(66, |_| place(66, 2)), None, "still being written");
        assert_eq!(last(200, |_| place(66, 66)), None, "long ago");
        assert_eq!(DWORDS as usize * 4, 16 + 64 * 256);
    }
}
