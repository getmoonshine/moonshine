//! Ultra GI reflection ranges, adapted from aqu1nex (VODKA #533),
//! Nerr/larp-nerr f73e22b and sov87's larp-rt-ultra.
//! Each frame reset computes reciprocals of the three range lengths.
//! The unused Ultra preset ships with three zero denominators.
//!
//! The same table says at which levels reflections are traced on half the grid. Full-detail
//! reflections (`full_reflections`) take that one choice of Ultra's for the levels below it:
//! no other cost of Ultra's, no code of the title's and no shader changed. The switches were
//! found by Beer and came by way of larp-more-better and @freyandere (VODKA #5090).

pub(super) const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
pub(super) const TABLE: u32 = 0x06b4_d760;
const ROW: usize = 0x100;
pub(super) const SIZE: usize = ROW * 4;
const RANGES: [usize; 3] = [0x80, 0x90, 0xa0];
const SHIPPED: [[f32; 4]; 4] = [
    [0.5, 1.0, 0.5, 0.5],
    [0.75, 1.0, 0.75, 0.75],
    [0.0, 0.25, 0.0, 0.0],
    [1.0; 4],
];

/// Validate all twelve entries before changing the prepared copy. Use the
/// console's Medium ranges without touching Ultra's resolution or ray count.
pub(super) fn repair(table: &mut [u8]) -> bool {
    if table.len() != SIZE {
        return false;
    }
    for (row, expected) in SHIPPED.iter().enumerate() {
        for range in RANGES {
            for (word, value) in expected.iter().enumerate() {
                let at = row * ROW + range + word * 4;
                if table[at..at + 4] != value.to_le_bytes() {
                    return false;
                }
            }
        }
    }
    for range in RANGES {
        let start = ROW + range;
        table.copy_within(start..start + 16, 3 * ROW + range);
    }
    true
}

/// A level's three switches for the half grid, one for each kind of surface.
const HALF_GRID: usize = 0x20;
const HALF: [u8; 12] = [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
const FULL: [u8; 12] = [0; 12];

/// The places in `table` to write [`FULL`] over [`HALF`]: every level below Ultra. None if a
/// level is not as shipped.
fn half_grids(table: &[u8]) -> Option<[usize; 3]> {
    let at = |row: usize| row * ROW + HALF_GRID;
    let is = |row: usize, grid: [u8; 12]| table.get(at(row)..at(row) + grid.len()) == Some(&grid[..]);
    ((0..3).all(|row| is(row, HALF)) && is(3, FULL)).then_some([at(0), at(1), at(2)])
}

/// Has reflections traced on the full grid at every level, if the option asks
/// (`full_reflections`, `LARP_FULL_REFLECTIONS`) and the title is the one we know.
///
/// # Safety
/// `base` is the title's mapped image with the hash `hash`; none of its threads runs yet.
pub(super) unsafe fn full_reflections(hash: &str, base: usize) {
    if !larp_hle::settings::full_reflections() {
        return;
    }
    if hash != BUILD {
        tracing::warn!("reflections: full detail is not known for this game version");
        return;
    }
    let start = base + TABLE as usize;
    // SAFETY: the table is in the image, by contract; nothing writes it.
    let places = half_grids(unsafe { std::slice::from_raw_parts(start as *const u8, SIZE) });
    let Some(places) = places else {
        tracing::warn!("reflections: unrecognized quality table, left as it is");
        return;
    };
    // One level alone may change: each is whole by itself.
    // SAFETY: as above.
    match places.iter().try_for_each(|at| unsafe { larp_loader::patch(start + at, &HALF, &FULL) }) {
        Ok(()) => tracing::info!("reflections: full detail at every quality level"),
        Err(e) => tracing::warn!("reflections: full detail not set at every level: {e}"),
    }
}

/// Which row of the table is in use (an i32), as the title's frame reset set it.
const IN_USE: usize = 0x06b4_def4;
/// How reflections get onto the picture (a byte): 0 as they are, 1 through a program that takes
/// them for half the picture's size and makes them as large as the picture.
const WAY: usize = 0x06b4_df58;

/// The title's code that raw reflections change: what it is, where, its bytes and ours.
const RAW: [(&str, usize, &[u8], &[u8]); 2] = [
    // Where the time of day says it of [`WAY`]. `seta [WAY]`; `mov byte [WAY], 0`.
    (
        "the way onto the picture",
        0x015e_b674,
        &[0x0f, 0x97, 0x05, 0xdd, 0x28, 0x56, 0x05],
        &[0xc6, 0x05, 0xdd, 0x28, 0x56, 0x05, 0x00],
    ),
    // Whether rays of opaque surfaces look for what they hit on the picture first. `setae al`;
    // `mov al, 0`, `nop`.
    ("where rays look first", 0x0359_2879, &[0x0f, 0x93, 0xc0], &[0xb0, 0x00, 0x90]),
];

/// Has the title hand its reflections on as its rays found them, if the option asks
/// (`raw_reflections`, `LARP_RAW_REFLECTIONS`): traced for every pixel at every quality level, put
/// onto the picture as they are, and every ray traced instead of looked up on the picture where it
/// can be. The rest is left out by the layer, and only while Ray Reconstruction takes the frames
/// (`larp_gpu::rr::raw`); without it the title cleans them itself, at that size.
///
/// The places were found by Beer (Foxhound's, v0.13.0) and sov87's larp-rt-ultra. With the
/// layer's part they came from Fidelity by 808squigg, by way of Anachronic 1.0.1-rc.1 (LITH). All
/// GPL-3.0-or-later.
///
/// # Safety
/// As for [`full_reflections`], which may have run before; no shader is translated yet.
pub(super) unsafe fn raw_reflections(hash: &str, base: usize, rr_at_start: bool) {
    if !larp_hle::settings::raw_reflections() {
        return;
    }
    if !rr_at_start {
        tracing::warn!("raw reflections: left out, they need DLSS with Ray Reconstruction on when the game starts");
        return;
    }
    if hash != BUILD {
        tracing::warn!("raw reflections: not known for this game version");
        return;
    }
    // SAFETY: places in the image, by contract; nothing of the title runs.
    match unsafe { place_raw(base) } {
        Ok(()) => {
            larp_shader::emit::set_raw_reflections(true);
            larp_gpu::rr::raw::arm();
            tracing::info!("raw reflections: on, a ray for every pixel for Ray Reconstruction to clean");
        }
        Err(why) => tracing::warn!("raw reflections: left out, {why}"),
    }
}

/// All of it or nothing.
///
/// # Safety
/// As for [`full_reflections`].
unsafe fn place_raw(base: usize) -> Result<(), String> {
    let table = base + TABLE as usize;
    // SAFETY: in the image, by contract.
    let read = |at: usize, len: usize| unsafe { std::slice::from_raw_parts(at as *const u8, len) };
    let grids = whole_grids(read(table, SIZE)).ok_or("the quality table is another")?;
    let mut places: Vec<(&str, usize, &[u8], &[u8])> = grids.into_iter().map(|at| ("the half grid", table + at, &HALF[..], &FULL[..])).collect();
    places.push(("the way onto the picture at the start", base + WAY, &[1], &[0]));
    places.extend(RAW.iter().map(|&(what, rva, theirs, ours)| (what, base + rva, theirs, ours)));
    // What is as it should be already stays (`LARP_TITLE_DENOISERS` changes one of them too).
    places.retain(|&(_, at, _, ours)| read(at, ours.len()) != ours);
    if let Some((what, at, ..)) = places.iter().find(|&&(_, at, theirs, _)| read(at, theirs.len()) != theirs) {
        return Err(format!("{what} at title+{:#x} is another", at - base));
    }
    for (done, &(what, at, theirs, ours)) in places.iter().enumerate() {
        // SAFETY: as above.
        if let Err(e) = unsafe { larp_loader::patch(at, theirs, ours) } {
            for &(what, at, theirs, ours) in &places[..done] {
                // SAFETY: as above.
                if let Err(e) = unsafe { larp_loader::patch(at, ours, theirs) } {
                    tracing::warn!("raw reflections: {what} at title+{:#x} was not taken back: {e}", at - base);
                }
            }
            return Err(format!("{what} at title+{:#x} was not changed: {e}", at - base));
        }
    }
    Ok(())
}

/// The places in `table` that still have the half grid, where every level has it or the whole one.
fn whole_grids(table: &[u8]) -> Option<Vec<usize>> {
    let mut half = Vec::new();
    for row in 0..4 {
        let at = row * ROW + HALF_GRID;
        match table.get(at..at + FULL.len())? {
            grid if grid == FULL => {}
            grid if grid == HALF && row < 3 => half.push(at),
            _ => return None,
        }
    }
    Some(half)
}

static GRID_BASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Tells Ray Reconstruction's guides on which grid the title traces its reflections.
pub(super) fn say_grid(hash: &str, base: usize) {
    if hash == BUILD {
        GRID_BASE.store(base, std::sync::atomic::Ordering::Release);
        larp_gpu::rr::hit::ask_grid(|| {
            let base = GRID_BASE.load(std::sync::atomic::Ordering::Acquire);
            let read = |rva: usize| {
                // SAFETY: an aligned number of the mapped title's, which stays mapped.
                unsafe { ((base + rva) as *const i32).read_volatile() }
            };
            let row = usize::try_from(read(IN_USE)).ok().filter(|row| *row < 4)?;
            // The first of the three, the opaque surfaces'.
            u32::try_from(read(TABLE as usize + row * ROW + HALF_GRID)).ok().filter(|half| *half < 2)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_reflections_take_the_whole_grid_where_it_is_not_yet() {
        let mut table = fixture();
        assert_eq!(whole_grids(&table), None, "not as shipped");
        for row in 0..4 {
            let at = row * ROW + HALF_GRID;
            table[at..at + 12].copy_from_slice(if row < 3 { &HALF } else { &FULL });
        }
        assert_eq!(whole_grids(&table), Some(vec![0x20, 0x120, 0x220]));
        // Full-detail reflections came first.
        for row in 0..3 {
            table[row * ROW + HALF_GRID..][..12].copy_from_slice(&FULL);
        }
        assert_eq!(whole_grids(&table), Some(vec![]));
        table[3 * ROW + HALF_GRID..][..12].copy_from_slice(&HALF);
        assert_eq!(whole_grids(&table), None, "the last level is not as shipped");
        assert_eq!(whole_grids(&table[..SIZE - ROW]), None);
    }

    #[test]
    fn raw_reflections_change_as_many_bytes_as_there_were() {
        for (what, _, theirs, ours) in RAW {
            assert_eq!(theirs.len(), ours.len(), "{what}");
            assert_ne!(theirs, ours, "{what}");
        }
        // Both name the same byte: the distance counts from the end of the instruction, and both are as long.
        assert_eq!(RAW[0].2[3..7], RAW[0].3[2..6]);
        assert_eq!(RAW[0].1 + 7 + 0x0556_28dd, WAY);
    }

    #[test]
    fn full_detail_changes_only_the_half_grids_below_ultra() {
        let mut table = fixture();
        assert_eq!(half_grids(&table), None, "not as shipped");
        for row in 0..4 {
            let at = row * ROW + HALF_GRID;
            table[at..at + 12].copy_from_slice(if row < 3 { &HALF } else { &FULL });
        }
        assert_eq!(half_grids(&table), Some([0x20, 0x120, 0x220]));
        assert_eq!(half_grids(&table[..SIZE - ROW]), None);
        for row in 0..4 {
            let mut other = table;
            other[row * ROW + HALF_GRID + 4] ^= 1;
            assert_eq!(half_grids(&other), None, "level {row}");
        }
        // The ranges repaired above are elsewhere, in either order.
        assert!(repair(&mut table));
        assert_eq!(half_grids(&table), Some([0x20, 0x120, 0x220]));
    }

    fn fixture() -> [u8; SIZE] {
        let mut table = [0xa5; SIZE];
        for (row, values) in SHIPPED.iter().enumerate() {
            for range in RANGES {
                for (word, value) in values.iter().enumerate() {
                    let at = row * ROW + range + word * 4;
                    table[at..at + 4].copy_from_slice(&value.to_le_bytes());
                }
            }
        }
        table
    }

    #[test]
    fn only_the_three_empty_ultra_ranges_change() {
        let mut table = fixture();
        let old = table;
        assert!(repair(&mut table));
        for offset in 0..SIZE {
            let expected = if (0x380..0x3b0).contains(&offset) {
                old[offset - 2 * ROW]
            } else {
                old[offset]
            };
            assert_eq!(table[offset], expected);
        }
        for range in RANGES {
            let at = 3 * ROW + range;
            let read = |i: usize| f32::from_le_bytes(table[i..i + 4].try_into().unwrap());
            assert_eq!((read(at + 4) - read(at)).recip(), 4.0);
        }
        let repaired = table;
        assert!(!repair(&mut table));
        assert_eq!(table, repaired);
    }

    #[test]
    fn unexpected_or_truncated_tables_remain_intact() {
        let mut table = fixture();
        assert!(!repair(&mut table[..SIZE - 1]));
        assert_eq!(table, fixture());
        for row in 0..4 {
            for range in RANGES {
                let mut table = fixture();
                table[row * ROW + range + 15] ^= 0x80;
                let before = table;
                assert!(!repair(&mut table));
                assert_eq!(table, before);
            }
        }
    }
}
