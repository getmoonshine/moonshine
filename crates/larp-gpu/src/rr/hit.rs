//! How far away what a surface reflects is, for Ray Reconstruction's guides.
//!
//! The title's resolve of its reflections is the last to read it: later in the frame that memory is another texture's. So it
//! is kept right behind the resolve, as the water's surface is ([`super::water`]), in a texture of ours together with the
//! turn it was kept in. The title has two such resolves of what the G-buffer holds ([`resolve`]):
//! - `71883e40620a567a`, where the title filters the reflections and makes them larger itself. Table 1's dword 16 has the
//!   distance, below 0 where the filter before it had samples (`63381c3250b287fa`, 0x10fc and 0x13b4) and above 0 where it
//!   had none. The resolve takes the sign off too (0xec4).
//! - `4031c6c05fa7ec48`, where every pixel has a ray of its own and they are resolved as they are ([`super::raw`]). Table 1's
//!   dword 40 has the view depth of what the mirror shows: the surface's view depth and the ray's length together (Fidelity's
//!   `mirror_distance`, 808squigg, by way of Anachronic 1.0.1-rc.1; GPL-3.0-or-later).
//!
//! Water has its own rays and its own resolve, `9a33a94e28209a2f` or, every pixel traced, `441c0b3940ddfa2d`. Both read in
//! table 1's dword 16 how far the rays went, below 0 where one left the scene (0x584 to 0x5f0 of the second). Vodka 0.9.1
//! has the water's distances for the guides from the same texture, by where the prepass wrote it (after larp-more-better).
//!
//! Until 4.84 the guide was read at the end of the frame from table 1's dword 56 of the filter `63381c3250b287fa`. That is
//! the surface's own view depth (0x7bc, and 0x91c on: the eye's ray times it is where the surface is), no ray's length: a
//! reflection was said to be as far behind its mirror as the mirror is from the eye.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::convert;
use super::water::{Turns, plain};
use crate::host::HostList;

/// Ours: the title's number, and the turn with [`convert::MIRROR`].
pub(super) const KEPT: DXGI_FORMAT = DXGI_FORMAT_R16G16_FLOAT;

/// Whose reflections: those of what the G-buffer holds, or the water's in front of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    Scene,
    Water,
}

/// Where a resolve of the title's reflections has what the guides want, in dwords of its table 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Resolve {
    pub of: Of,
    /// The view's constants ([`super::View::of_constants`]).
    pub camera: Option<u32>,
    pub distances: u32,
    /// They are the view depths of what the mirrors show.
    pub mirror: bool,
}

pub(crate) fn resolve(hash: &str) -> Option<Resolve> {
    let scene = |camera, distances, mirror| Resolve { of: Of::Scene, camera: Some(camera), distances, mirror };
    Some(match hash {
        "71883e40620a567a" => scene(152, 16, false),
        "4031c6c05fa7ec48" => scene(144, 40, true),
        // At half the picture's size or at all of it (`global_illumination_quality` ultra, and for raw reflections).
        "9a33a94e28209a2f" | "441c0b3940ddfa2d" => Resolve { of: Of::Water, camera: None, distances: 16, mirror: false },
        _ => return None,
    })
}

struct Kept {
    size: [u32; 2],
    texture: ID3D12Resource,
}

struct Hits {
    turns: Turns,
    mirror: bool,
    kept: Option<Kept>,
}

impl Hits {
    const NEW: Hits = Hits { turns: Turns::new(), mirror: false, kept: None };
}
// SAFETY: D3D12 resources are free-threaded; reached under `HITS`' lock.
unsafe impl Send for Hits {}
static HITS: Mutex<[Hits; 2]> = Mutex::new([Hits::NEW; 2]);

fn hits() -> std::sync::MutexGuard<'static, [Hits; 2]> {
    HITS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lets the textures go. Distances are kept again once Ray Reconstruction has another view.
pub(super) fn release() {
    let kept = hits().each_mut().map(|hits| {
        hits.turns.release();
        hits.kept.take()
    });
    drop(kept);
}

/// Forgets distances left in a frame that is `stale`; the textures stay.
pub(super) fn forget(stale: impl Fn(u64) -> bool) {
    hits().iter_mut().for_each(|hits| hits.turns.forget(&stale));
}

/// The texture the title's water ray prepass last wrote how far its rays reach to, and in which frame.
static WATER_RAYS: Mutex<Option<(usize, u64)>> = Mutex::new(None);

pub(crate) fn note_water_rays(resource: Option<usize>) {
    *WATER_RAYS.lock().unwrap_or_else(|e| e.into_inner()) = resource.map(|r| (r, crate::queue::presented() + 1));
}

/// Whether the water's resolve reads what the prepass wrote, `now` or in the frame before the last present.
fn from_rays(noted: Option<(usize, u64)>, distances: usize, now: u64) -> bool {
    noted.is_some_and(|(resource, frame)| resource == distances && now.abs_diff(frame) <= 1)
}

/// How much smaller than the picture the title traces its reflections, in halvings: 0 or 1, or `None` before it has said.
static GRID: OnceLock<fn() -> Option<u32>> = OnceLock::new();

/// Has the title asked for it from now on.
pub fn ask_grid(of_title: fn() -> Option<u32>) {
    let _ = GRID.set(of_title);
}

/// The texels a view of `render` has of a texture of `size`: a texel for each pixel, or one for two by two of them. Without
/// the title's word for the `halvings` only a texture of just that size is known.
fn part(size: [u32; 2], render: [u32; 2], halvings: Option<u32>) -> Option<[u32; 2]> {
    let of = |halvings: u32| {
        // (Which way half an odd size is rounded is not known. A texture made larger than its view is.)
        let least = render.map(|n| n >> halvings);
        let most = render.map(|n| n.div_ceil(1 << halvings));
        (size[0] >= least[0] && size[1] >= least[1]).then(|| [size[0].min(most[0]), size[1].min(most[1])])
    };
    match halvings {
        Some(halvings) => of(halvings),
        None => [0, 1].into_iter().filter_map(of).find(|part| *part == size),
    }
}

/// The format to read a texture of `format` with, whose first number is the distance.
fn numbers(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R32G32B32A32_TYPELESS | DXGI_FORMAT_R32G32B32A32_FLOAT => DXGI_FORMAT_R32G32B32A32_FLOAT,
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R32G32_TYPELESS | DXGI_FORMAT_R32G32_FLOAT => DXGI_FORMAT_R32G32_FLOAT,
        DXGI_FORMAT_R16G16_TYPELESS | DXGI_FORMAT_R16G16_FLOAT => DXGI_FORMAT_R16G16_FLOAT,
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_R32_FLOAT => DXGI_FORMAT_R32_FLOAT,
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_R16_FLOAT => DXGI_FORMAT_R16_FLOAT,
        _ => return None,
    })
}

/// Right after `resolve` was recorded into `list` with `distances`: records the copy of them. Whether it did, and so left the
/// list in a state of its own.
pub(crate) fn keep(list: &HostList, resolve: Resolve, distances: usize) -> bool {
    match record(list, resolve, distances) {
        Ok(recorded) => recorded,
        Err(why) => {
            static SAID: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
            if !SAID[resolve.of as usize].swap(true, Relaxed) {
                tracing::info!(of = ?resolve.of, "Ray Reconstruction: how far reflections reach is left out of the guides: {why} (said once)");
            }
            false
        }
    }
}

fn record(list: &HostList, resolve: Resolve, distances: usize) -> Result<bool, String> {
    // The conversion runs on the graphics queue. A write from another could meet its read.
    if list.compute {
        return Err("they are resolved on the compute queue".to_owned());
    }
    let Some(host) = crate::host::host() else {
        return Err("host device unavailable".to_owned());
    };
    let Resolve { of, mirror, .. } = resolve;
    let now = crate::queue::presented() + 1;
    if of == Of::Water && !from_rays(*WATER_RAYS.lock().unwrap_or_else(|e| e.into_inner()), distances, now) {
        return Err("the resolve reads another texture than its rays wrote".to_owned());
    }
    let held = crate::resource::held_texture(distances).ok_or("their texture is released")?;
    if crate::resource::alias_of(held.get()).is_some() {
        return Err("their texture is another's memory".to_owned());
    }
    let copy = crate::resource::host_copy_made(held.get()).ok_or("their texture has no host copy")?;
    // SAFETY: a live D3D12 resource.
    let desc = unsafe { copy.texture.GetDesc() };
    let size = [u32::try_from(desc.Width).unwrap_or(0), desc.Height];
    let view = numbers(desc.Format).filter(|_| plain(&desc)).ok_or_else(|| format!("their texture is {}x{} format {}", size[0], size[1], desc.Format.0))?;
    let halvings = if mirror { Some(0) } else { GRID.get().and_then(|title| title()) };
    // Held to the end: a turn is recorded whole before the next.
    let mut hits = hits();
    let hits = &mut hits[of as usize];
    let Some(render) = hits.turns.view(now) else {
        return Ok(false);
    };
    let Some(size) = part(size, render, halvings) else {
        return Err(format!("their texture is {}x{} for a view of {}x{}", size[0], size[1], render[0], render[1]));
    };
    let made = convert::made_for_map(&host.device)?;
    let Some(turn) = hits.turns.next(now) else {
        return Err("two views of its size have reflections in one frame".to_owned());
    };
    if hits.kept.as_ref().is_none_or(|kept| kept.size != size) {
        hits.kept = None;
        let texture = convert::create_texture(&host.device, size, KEPT).map_err(|e| format!("no texture to keep them in: {e}"))?;
        hits.kept = Some(Kept { size, texture });
        let texture = format_args!("{}x{} format {}", desc.Width, desc.Height, view.0);
        tracing::info!(?of, ?size, ?render, texture, mirror, "Ray Reconstruction: how far reflections reach joins the guides");
    }
    let Some(kept) = &hits.kept else {
        return Err("no texture to keep them in".to_owned());
    };
    convert::record_keep_hit(list, &host.device, made, size, turn, mirror, (&copy.texture, view), &kept.texture)?;
    hits.turns.keep(turn, now);
    hits.mirror = mirror;
    Ok(true)
}

/// The newest distances of a view, for the one upscaling that asks.
pub(super) struct Taken {
    pub texture: ID3D12Resource,
    pub turn: u32,
    pub mirror: bool,
    pub frame: u64,
}

/// To be asked by every upscaling of a view of `render` Ray Reconstruction is wanted for, before it can fail: distances one
/// leaves are not the next one's.
pub(super) fn take(of: Of, render: [u32; 2]) -> Option<Taken> {
    let mut hits = hits();
    let hits = &mut hits[of as usize];
    let (turn, frame) = hits.turns.take(render, crate::queue::presented() + 1)?;
    let kept = hits.kept.as_ref()?;
    Some(Taken { texture: kept.texture.clone(), turn, mirror: hits.mirror, frame })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_are_a_views_at_its_size_or_at_half_of_it() {
        for (size, render, halvings, its) in [
            ([1280, 720], [1280, 720], Some(0), Some([1280, 720])),
            ([640, 360], [1280, 720], Some(1), Some([640, 360])),
            // Rounded up, down, and a texture made for a larger view.
            ([1147, 645], [2293, 1290], Some(1), Some([1147, 645])),
            ([1146, 645], [2293, 1290], Some(1), Some([1146, 645])),
            ([1920, 1080], [2293, 1290], Some(1), Some([1147, 645])),
            ([1280, 720], [1280, 720], Some(1), Some([640, 360])),
            ([640, 360], [1280, 720], Some(0), None),
            ([320, 180], [1280, 720], Some(1), None),
            ([1280, 300], [1280, 720], Some(1), None),
            // The title has not said it yet.
            ([1280, 720], [1280, 720], None, Some([1280, 720])),
            ([640, 360], [1280, 720], None, Some([640, 360])),
            ([1146, 645], [2293, 1290], None, Some([1146, 645])),
            ([1920, 1080], [2293, 1290], None, None),
            ([320, 180], [1280, 720], None, None),
        ] {
            assert_eq!(part(size, render, halvings), its, "{size:?} of {render:?} at {halvings:?}");
        }
    }

    #[test]
    fn only_the_resolves_have_distances() {
        for (hash, its) in [
            ("71883e40620a567a", Some((Of::Scene, 16, false))),
            ("4031c6c05fa7ec48", Some((Of::Scene, 40, true))),
            ("9a33a94e28209a2f", Some((Of::Water, 16, false))),
            ("441c0b3940ddfa2d", Some((Of::Water, 16, false))),
            // The filter, whose dword 56 is the surface's depth, and the glass's resolve.
            ("63381c3250b287fa", None),
            ("1069ceb574bc92ca", None),
        ] {
            assert_eq!(resolve(hash).map(|r| (r.of, r.distances, r.mirror)), its, "{hash}");
        }
        assert_eq!(numbers(DXGI_FORMAT_R8G8B8A8_UNORM), None);
        assert_eq!(numbers(DXGI_FORMAT_R16G16B16A16_TYPELESS), Some(DXGI_FORMAT_R16G16B16A16_FLOAT));
    }

    #[test]
    fn the_waters_distances_are_what_its_prepass_wrote_in_this_frame() {
        assert!(from_rays(Some((0x10, 7)), 0x10, 7) && from_rays(Some((0x10, 7)), 0x10, 8));
        assert!(!from_rays(Some((0x10, 7)), 0x20, 7), "another texture");
        assert!(!from_rays(Some((0x10, 7)), 0x10, 9), "another frame's");
        assert!(!from_rays(None, 0x10, 7));
    }
}
