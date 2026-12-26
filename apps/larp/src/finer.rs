//! Sharper textures (`sharper_textures`, `LARP_SHARPER_TEXTURES`, off by default), and light in the whole of a large picture.
//!
//! Both from Darner v2026.12.25.01 (`engine/finer.rs` and `engine/small.rs` of its native renderer, GPL-3.0-or-later). Every
//! place is compared before anything is changed.
//!
//! **Textures.** Which levels of a texture the title loads goes by how large the thing is in the picture as it is drawn. Under
//! an upscaler that is smaller than the screen, while the samplers read finer levels for it: those are not there then. The
//! title has a scale for just that, but every quality of its streaming turns it off and takes 1 in its place ([`SCALE`]). That
//! 1 becomes a number of ours: how much larger the screen is than what is drawn, at most one level's worth. And from 28 m/s on
//! (about 100 km/h) the title holds back every texture that would get finer; that comparison ([`SPEED`]) reads a number of ours
//! too, the title's own or one nobody reaches. It takes video memory.
//!
//! **Light.** A ray names its probe with 16 bits. At the finest global illumination, which no console has, there is a probe for
//! every 8 pixels: 57,600 of them at 2560x1440, but 76,960 at 2960x1664 and 129,600 at 3840x2160. The rays of all past 65,536
//! went to the first ones again, and the lower part of the picture had no light but that of lamps. There they are 16 apart now.
//! And the second of the probes' two grids is held to a limit the title writes over with the outcome: once the finest quality
//! had been chosen it stayed that fine for good. The limit is a number in the code now.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

use larp_loader::DetourError;

/// `vmovss xmm0, [1.0]` in what the title does once a frame for its scales, the only place that takes this 1 for the textures.
const SCALE: usize = 0x00B1_8F8C;
const SCALE_CODE: [u8; 8] = [0xc5, 0xfa, 0x10, 0x05, 0x44, 0xdf, 0x4a, 0x05];
/// `vucomiss xmm0, [the speed]` in the function that holds back a texture which would get finer.
const SPEED: usize = 0x04FC_AB68;
const SPEED_CODE: [u8; 8] = [0xc5, 0xf8, 0x2e, 0x05, 0xc0, 0xcc, 0x90, 0x04];
/// The title's own number for it, in metres a second, which it writes at its start.
const ITS_SPEED: usize = 0x098D_7830;
const _: () = assert!(SPEED + 8 + 0x490_ccc0 == ITS_SPEED);
const NOBODY_S: f32 = 1.0e9;
/// One level finer has twice the texels in each direction.
const MOST: f32 = 2.0;
/// The title's own upscaler draws two thirds of the width and height.
const ITS_PART: f32 = 2.0 / 3.0;

/// The number in the 1's place, the one in the speed's, and the title's speed, as addresses (0: the code is another).
static OURS: AtomicUsize = AtomicUsize::new(0);
static FROM: AtomicUsize = AtomicUsize::new(0);
static ITS: AtomicUsize = AtomicUsize::new(0);

/// The number for so large a part of the screen's width that is drawn.
fn scale(on: bool, part: f32) -> f32 {
    if on && part > 0.0 { (1.0 / part).clamp(1.0, MOST) } else { 1.0 }
}

/// At every present.
fn frame() {
    let [ours, from, its] = [&OURS, &FROM, &ITS].map(|a| a.load(Acquire));
    if ours == 0 || from == 0 || its == 0 {
        return;
    }
    let on = larp_hle::settings::sharper_textures();
    // SAFETY: two numbers of ours and one of the title's, four bytes at an address of four's multiple each, there as long as
    // the process is.
    let [ours, from, its] = [ours, from, its].map(|at| unsafe { &*(at as *const AtomicU32) });
    let new = scale(on, larp_gpu::render_ratio().unwrap_or(ITS_PART));
    let was = f32::from_bits(ours.swap(new.to_bits(), Relaxed));
    from.store(if on { NOBODY_S.to_bits() } else { its.load(Relaxed) }, Relaxed);
    if was != new {
        tracing::info!(on, "sharper textures: loaded for a picture {new:.2} times as wide as the one that is drawn");
    }
}

/// Has the instruction at `at`, eight bytes whose last four say where its number is, read one of ours instead, `first` until it
/// is changed. Where that is.
///
/// # Safety
/// `at` is in the title's code, and nothing of it runs yet.
unsafe fn read_ours(at: usize, code: &[u8; 8], first: f32) -> Result<usize, DetourError> {
    let number = larp_loader::near_data(at, 4)?;
    // SAFETY: four bytes of ours, which nobody else has yet.
    unsafe { (number as *mut f32).write(first) };
    let mut new = *code;
    new[4..].copy_from_slice(&(number.wrapping_sub(at + code.len()) as i32).to_le_bytes());
    // SAFETY: by contract; the bytes are compared, and the instruction reads four bytes as before, near enough for it.
    unsafe { larp_loader::patch(at, code, &new) }?;
    Ok(number)
}

/// # Safety
/// The title of this build is mapped at `base` and nothing of it runs yet.
unsafe fn textures(base: usize) -> Result<(), DetourError> {
    // SAFETY: by contract. (The second only once the first is in: either alone does no harm.)
    let (ours, from) = unsafe { (read_ours(base + SCALE, &SCALE_CODE, 1.0)?, read_ours(base + SPEED, &SPEED_CODE, NOBODY_S)?) };
    ITS.store(base + ITS_SPEED, Release);
    FROM.store(from, Release);
    OURS.store(ours, Release);
    larp_gpu::queue::on_present(frame);
    Ok(())
}

/// `mov r15d, [the limit]`; `mov r15d, 32`, `nop`.
const LIMIT: usize = 0x01EE_803F;
const LIMIT_CODE: [u8; 7] = [0x44, 0x8B, 0x3D, 0x42, 0x5C, 0xC6, 0x04];
const LIMIT_OURS: [u8; 7] = [0x41, 0xBF, 32, 0, 0, 0, 0x90];
/// The title's function that makes the probes' buffers for a picture's size and a quality, with one pointer.
const SETUP: usize = 0x01EE_7BC0;
const SETUP_CODE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
/// What it asks for the picture's two sides, with the same pointer.
const SIDES: [usize; 2] = [0x007B_4DC0, 0x007B_4D80];
const SIDES_CODE: [[u8; 5]; 2] = [[0x56, 0x48, 0x83, 0xec, 0x50]; 2];
/// The finest quality's own numbers: how many pixels apart the probes are, and how many lie at one place.
const HOW_FAR: usize = super::gi_ultra::TABLE as usize + 0x300;
const OWN: [u32; 2] = [8, 1];
/// So many can be told apart.
const PROBES: u64 = 1 << 16;

static ITS_SETUP: AtomicUsize = AtomicUsize::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);

/// How far apart they are in a picture with these sides: what the quality asks for, or the next of the title's distances with
/// which a ray can name every one.
fn apart([own, deep]: [u32; 2], sides: [u32; 2]) -> u32 {
    let all = |by: u32| sides.iter().map(|side| u64::from(side.div_ceil(by))).product::<u64>() * u64::from(deep);
    [own, 16, 32].into_iter().find(|&by| by >= own && all(by) <= PROBES).unwrap_or(32)
}

extern "system" fn setup(reset: usize) {
    let base = BASE.load(Acquire);
    // SAFETY: the title's functions with the pointer it gave, as it calls them itself first thing; its own number, on a page it
    // writes to, which only the function below reads.
    let (sides, far) = unsafe {
        let side = |at: usize| std::mem::transmute::<usize, extern "system" fn(usize) -> u32>(base + at)(reset);
        (SIDES.map(side), &*((base + HOW_FAR) as *const AtomicU32))
    };
    let by = apart(OWN, sides);
    if far.swap(by, Relaxed) != by {
        tracing::info!("light probes: {by} pixels apart at the finest quality, for a picture of {} by {}", sides[0], sides[1]);
    }
    // SAFETY: the function whose place this took, with its own argument.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize)>(ITS_SETUP.load(Acquire))(reset) }
}

/// # Safety
/// As for [`textures`].
unsafe fn probes(base: usize) -> Result<(), DetourError> {
    // SAFETY: the title's code and its own table, by contract.
    unsafe {
        for (at, code) in SIDES.iter().zip(SIDES_CODE) {
            if ((base + at) as *const [u8; 5]).read_unaligned() != code {
                return Err(DetourError::OtherCode(base + at));
            }
        }
        if ((base + HOW_FAR) as *const [u32; 2]).read_unaligned() != OWN {
            return Err(DetourError::OtherCode(base + HOW_FAR));
        }
        BASE.store(base, Release);
        larp_loader::detour(base + SETUP, &SETUP_CODE, &[], setup as *const () as usize, &ITS_SETUP)?;
        larp_loader::patch(base + LIMIT, &LIMIT_CODE, &LIMIT_OURS)
    }
}

/// # Safety
/// The title with the hash `hash` is mapped at `base` and nothing of it runs yet.
pub(super) unsafe fn install(hash: &str, base: usize) {
    if hash != super::gi_ultra::BUILD {
        return;
    }
    // SAFETY: by contract.
    match unsafe { textures(base) } {
        Ok(()) => tracing::info!(on = larp_hle::settings::sharper_textures(), "sharper textures: ready (sharper_textures)"),
        Err(e) => tracing::warn!("sharper textures: the option does nothing: {e}"),
    }
    if std::env::var("LARP_LIGHT_PROBES").is_ok_and(|v| v.trim() == "0") {
        return;
    }
    // SAFETY: by contract.
    if let Err(e) = unsafe { probes(base) } {
        tracing::warn!("light probes: left as they are: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_much_finer_as_the_screen_is_larger_and_never_more_than_a_level() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} {b}");
        near(scale(true, 2.0 / 3.0), 1.5);
        near(scale(true, 0.5), 2.0);
        near(scale(true, 1.0 / 3.0), MOST);
        for part in [1.0, 1.5, 0.0, f32::NAN] {
            assert_eq!(scale(true, part), 1.0, "{part}");
        }
        assert_eq!(scale(false, 0.5), 1.0);
    }

    /// The two instructions as they are in the title, somewhere of our own.
    #[test]
    fn an_instruction_reads_our_number() {
        for code in [SCALE_CODE, SPEED_CODE] {
            let place = Box::leak(Box::new([0u64; 1]));
            place[0] = u64::from_le_bytes(code);
            let at = place.as_ptr() as usize;
            // SAFETY: eight bytes nobody runs.
            let number = unsafe { read_ours(at, &code, 28.0) }.unwrap();
            // SAFETY: the same, and the number that was made for them.
            let (now, value) = unsafe { ((at as *const [u8; 8]).read_volatile(), (number as *const f32).read_volatile()) };
            assert_eq!(now[..4], code[..4], "the same instruction");
            let away = i32::from_le_bytes(now[4..].try_into().unwrap());
            assert_eq!((at + 8).wrapping_add_signed(away as isize), number);
            assert_eq!((value, number % 4), (28.0, 0));
            // SAFETY: the same.
            assert!(unsafe { read_ours(at, &code, 1.0) }.is_err(), "it is another instruction now");
        }
    }

    #[test]
    fn a_ray_can_name_every_probe() {
        for (w, h, by) in [
            (1280, 720, 8), (1920, 1080, 8), (2560, 1440, 8), (2048, 2048, 8), (2048, 2049, 16), (2960, 1664, 16),
            (3440, 1440, 16), (3840, 2160, 16), (5120, 2160, 16), (7680, 4320, 32),
        ] {
            assert_eq!(apart(OWN, [w, h]), by, "{w} by {h}");
            assert!(w.div_ceil(by) * h.div_ceil(by) <= 65536);
        }
        assert_eq!([[3840, 2160], [7680, 4320]].map(|sides| apart([32, 4], sides)), [32; 2]);
    }

    /// On the game's own file, laid out as it runs (`MOONSHINE_GAME_EXE`): every place is what this expects, and only those
    /// change.
    #[test]
    #[ignore = "needs the game's program"]
    fn it_fits_the_game() {
        let file = std::fs::read(std::env::var("MOONSHINE_GAME_EXE").unwrap()).unwrap();
        let four = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        let two = |at: usize| usize::from(u16::from_le_bytes(file[at..at + 2].try_into().unwrap()));
        let pe = four(0x3c);
        let mut image = vec![0u8; four(pe + 24 + 56)];
        for i in 0..two(pe + 6) {
            let at = pe + 24 + two(pe + 20) + 40 * i;
            let (size, to, len, from) = (four(at + 8), four(at + 12), four(at + 16), four(at + 20));
            let len = len.min(size.max(1)).min(file.len().saturating_sub(from));
            image[to..to + len].copy_from_slice(&file[from..from + len]);
        }
        assert_eq!(image[0x06b4_dc88..][..4], 32u32.to_le_bytes(), "the limit is what every quality but the finest has");
        let before = image.clone();
        let base = image.as_mut_ptr() as usize;
        // SAFETY: a copy that nothing runs.
        unsafe { textures(base).and_then(|()| probes(base)) }.unwrap();
        let mut places: Vec<usize> = (0..image.len()).filter(|&i| image[i] != before[i]).collect();
        places.dedup_by_key(|at| *at & !15);
        println!("changed near {places:x?}");
        assert!(places.iter().all(|at| [SCALE, SPEED, SETUP, LIMIT].iter().any(|place| at.abs_diff(*place) < 16)));
        assert!(!places.is_empty());
        std::mem::forget(image);
    }
}
