//! Moonshine: idle streamed geometry lies in the PC's memory, at the same
//! card address.
//!
//! The buffers of streamed geometry are reserved ones (`crate::sparse`): a
//! fixed range of addresses with memory behind it chunk by chunk. Nothing
//! says that memory must be the card's. Here a chunk no draw has named for a
//! while gets a piece of a heap in the PC's memory (`Kind::SystemTiles`), its
//! bytes copied by the card, and its address mapped there. Shaders, views and
//! root addresses stay as they are, and one that reads the chunk after all
//! reads it over the bus: a wrong guess costs time, never a picture. A chunk
//! named again goes back to the card.
//!
//! D3D12's documents do not say that a tile may lie in such a heap, nor that
//! it may not, so the first use is a test of the whole move on a queue of its
//! own ([`tested`]), bytes compared. `LARP_SHELF=0` turns all of it off;
//! `LARP_SHELF_MB` is the most that lies in the PC's memory.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::Interface;

const MB: u64 = 1 << 20;
/// Between two rounds of moves, and the bytes of one: its copies take under a
/// millisecond of the card's.
const EVERY_MS: u64 = 250;
const ROUND: u64 = 8 << 20;

pub(crate) fn moves(chunk: u64) -> usize {
    (ROUND / chunk.max(1)).clamp(1, 32) as usize
}

/// `LARP_TIDY`: geometry in smaller chunks, and their heaps kept packed: chunks of the emptiest heap go into the holes of
/// the others until it can be given back. In the first run of 4.57 half-empty chunks took 202 MB (596 at most) and holes in
/// the heaps some 90.
pub(crate) fn tidies() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::enabled_by_default("LARP_TIDY") && on())
}

/// Chunks moved from heap to heap, and the bytes free in the heaps.
static TIDIED: AtomicU64 = AtomicU64::new(0);
static HOLES: AtomicU64 = AtomicU64::new(0);

/// The heap whose chunks go elsewhere this round: on a card from 85 % on, with two heaps' worth of holes.
pub(crate) fn heap_to_empty(used: u64, budget: u64) -> Option<usize> {
    if !tidies() {
        return None;
    }
    let (heap, holes) = crate::heaps::emptiest();
    HOLES.store(holes, Relaxed);
    heap.filter(|_| holes >= 16 << 20 && used >= budget / 20 * 17)
}

pub(crate) fn tidied(chunks: u64) {
    TIDIED.fetch_add(chunks, Relaxed);
}
/// Named within this: in use.
pub(crate) const LIVE_MS: u64 = 1_000;
/// A chunk that moved stays where it is this long, unless it is needed.
const REST_MS: u64 = 60_000;
/// By default at most this much. The bus carries about 500 MB in a frame of
/// 33 ms: were all of it read after all, the frame could still hold it.
const MOST_MB: u64 = 256;

/// The cards it runs on: from here up there is room without it.
const CARD_MOST: u64 = 13 << 30;

/// The most by default, in MB: more on the smallest cards, half where the
/// PC itself has less than 16 GB (`ram`, 0: not known).
///
/// An 8 GB card may lend 512 MB where the PC has 24 GB and more: on Series X's settings the geometry grows from 0.9 to
/// 1.3 GB within minutes and the card ends some 400 MB over, where Windows moves out what it likes.
fn most_for(card: u64, ram: u64) -> u64 {
    let most = match card {
        0..0x1_c000_0000 => 384,
        0x1_c000_0000..0x2_4000_0000 if ram >= 23 << 30 => 512,
        _ => MOST_MB,
    };
    if ram != 0 && ram < 15 << 30 { most / 2 } else { most }
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        crate::enabled_by_default("LARP_SHELF")
            && crate::host::host().is_some_and(|h| !shared(h) && h.adapter_memory() < CARD_MOST)
            && crate::latch::open(crate::latch::SHELF)
    })
}

/// Whether the card's memory is the PC's anyway (a chip's own graphics).
fn shared(h: &crate::host::Host) -> bool {
    let mut arch = D3D12_FEATURE_DATA_ARCHITECTURE1::default();
    // SAFETY: a feature buffer of the indicated size.
    unsafe {
        h.device
            .CheckFeatureSupport(D3D12_FEATURE_ARCHITECTURE1, (&raw mut arch).cast(), size_of_val(&arch) as u32)
            .is_ok_and(|()| arch.UMA.as_bool())
    }
}

pub(crate) fn most() -> u64 {
    static MOST: OnceLock<u64> = OnceLock::new();
    *MOST.get_or_init(|| {
        let asked = std::env::var("LARP_SHELF_MB").ok().and_then(|v| v.trim().parse().ok());
        let card = crate::host::host().map_or(0, |h| h.adapter_memory());
        let most = asked.unwrap_or_else(|| most_for(card, crate::pager::installed_memory().unwrap_or(0))).min(4096);
        tracing::info!(most_mb = most, card_mb = card / MB, asked = asked.is_some(), "shelf: the most idle geometry in the PC's memory");
        most * MB
    })
}

/// How long a chunk must have been idle to go, with `used` of `budget` in
/// use. `None`: there is room for all.
///
/// Only a card that is all but full: from 70 % on, as before 1.7, a run that
/// never went over its budget sent 321 chunks away and took 284 back. Each
/// round holds the graphics queue up, so a move must buy room that is short.
pub(crate) fn idle_ms(used: u64, budget: u64) -> Option<u64> {
    if budget == 0 {
        return None;
    }
    match (u128::from(used) * 100 / u128::from(budget)) as u64 {
        0..95 => None,
        95..98 => Some(15_000),
        _ => Some(8_000),
    }
}

/// How long a chunk stays on the card once it has come back `times`: twice
/// as long each time (A. Huang, ADAM, 2002: data moves once what it would
/// have saved adds up to what the move costs).
pub(crate) fn rest_ms(times: u8) -> u64 {
    REST_MS << times.min(5)
}

/// When each chunk of the pieces' range was last named by a bind.
static NAMED: OnceLock<Box<[AtomicU64]>> = OnceLock::new();

/// The pieces' range, `chunks` long, is watched from now on.
pub(crate) fn watch(chunks: usize) {
    if on() {
        NAMED.get_or_init(|| (0..chunks).map(|_| AtomicU64::new(0)).collect());
    }
}

pub(crate) fn name(chunk: usize) {
    if let Some(at) = NAMED.get().and_then(|all| all.get(chunk)) {
        crate::host::note_used(at);
    }
}

/// `None`: not watched, so not known.
pub(crate) fn named(chunk: usize) -> Option<u64> {
    Some(NAMED.get()?.get(chunk)?.load(Relaxed))
}

/// Chunks gone to the PC's memory and back since the start; bytes there now.
static GONE: AtomicU64 = AtomicU64::new(0);
static BACK: AtomicU64 = AtomicU64::new(0);

pub(crate) fn moved(gone: u64, back: u64) {
    GONE.fetch_add(gone, Relaxed);
    BACK.fetch_add(back, Relaxed);
}

/// Whether the card ever read geometry from the PC's memory this run, or is at the test of it. (Until 4.56 any graphics
/// crash turned the rule off for good, whether a chunk had ever moved or not.)
pub(crate) fn used() -> bool {
    ASKED.load(Relaxed) || GONE.load(Relaxed) != 0
}

/// How many of a round's moves bring chunks back, of `wanted` that a bind names again and `unused` that may go. With no
/// room on the card one comes back for each that goes: left where it is, it would be read over the bus every frame.
pub(crate) fn back_of(wanted: usize, unused: usize, room: bool, moves: usize) -> usize {
    if room { wanted.min(moves) } else { wanted.min(unused).min(moves / 2) }
}

static ASKED: AtomicBool = AtomicBool::new(false);

/// Whether a round is due now. Under the submission lock.
pub(crate) fn due() -> bool {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if !on() || NAMED.get().is_none() {
        return false;
    }
    let now = crate::host::now_ms();
    if now < NEXT.load(Relaxed) {
        return false;
    }
    NEXT.store(now + EVERY_MS, Relaxed);
    tested()
}

/// `named`: chunks on the card by when a bind last named them: within a second, 8, 60, and longer ago; and those in the PC's
/// memory named within a second.
pub(crate) fn report(there: u64, geometry: u64, named: [u64; 5]) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = crate::host::now_ms();
    if now < LAST.load(Relaxed) + 30_000 {
        return;
    }
    LAST.store(now, Relaxed);
    tracing::info!(
        in_ram_mb = there / MB,
        geometry_mb = geometry / MB,
        gone = GONE.load(Relaxed),
        back = BACK.load(Relaxed),
        tidied = TIDIED.load(Relaxed),
        heap_holes_mb = HOLES.load(Relaxed) / MB,
        named = format_args!("{} {} {} {}", named[0] / MB, named[1] / MB, named[2] / MB, named[3] / MB),
        read_over_the_bus_mb = named[4] / MB,
        "shelf: idle geometry backed by the PC's memory (LARP_SHELF); `named`: MB on the card named within 1 s, 8 s, 60 s, longer ago"
    );
    // (Tens of thousands of pieces: not on the thread that sends frames.)
    let _ = std::thread::Builder::new().name("moonshine-geometry".into()).spawn(move || {
        let (pieces, live, twice, shared) = crate::pieces::account();
        tracing::info!(
            pieces, pieces_mb = live / MB, chunks_mb = geometry / MB, same_bytes_twice_mb = twice / MB, also_in_another_mb = shared / MB,
            "geometry: what the game's buffers take, the chunks that hold them, and buffers made over the same bytes as another"
        );
    });
}

/// Whether the host does it: the test runs once on a thread of its own, and
/// the answer is no until it has passed.
fn tested() -> bool {
    const UNKNOWN: u32 = 0;
    const RUNNING: u32 = 1;
    const YES: u32 = 2;
    const NO: u32 = 3;
    static STATE: AtomicU32 = AtomicU32::new(UNKNOWN);
    match STATE.load(Relaxed) {
        YES => true,
        UNKNOWN => {
            STATE.store(RUNNING, Relaxed);
            ASKED.store(true, Relaxed);
            let run = || {
                // Should the process end inside it, the next start skips it.
                crate::latch::trip(crate::latch::SHELF);
                let result = crate::host::host().ok_or_else(|| "no device".to_owned()).and_then(test);
                match result {
                    Ok(us) => {
                        ASKED.store(false, Relaxed);
                        crate::latch::reset(crate::latch::SHELF);
                        tracing::info!(us, "shelf: the driver backs card addresses with the PC's memory, bytes compared: on");
                        STATE.store(YES, Relaxed);
                    }
                    Err(why) => {
                        tracing::warn!(why, "shelf: the driver does not back card addresses with the PC's memory: off");
                        STATE.store(NO, Relaxed);
                    }
                }
            };
            if std::thread::Builder::new().name("moonshine-shelf-test".into()).spawn(run).is_err() {
                STATE.store(NO, Relaxed);
            }
            false
        }
        _ => false,
    }
}

const TILE: u64 = D3D12_TILED_RESOURCE_TILE_SIZE_IN_BYTES as u64;

fn pattern(salt: u32) -> Vec<u32> {
    (0..TILE as u32 / 4).map(|i| i.wrapping_mul(0x9E37_79B9) ^ salt).collect()
}

/// The whole of a move and back on a queue of its own: a tile of the card's
/// is written, copied to a tile of the PC's and its address mapped there;
/// read and written through the address there; then back the same way.
fn test(host: &'static crate::host::Host) -> Result<u128, String> {
    use crate::hostmem::Pool::{Geometry, ReadBack, Upload};
    let began = std::time::Instant::now();
    let device = &host.device;
    let e = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: TILE,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let card = crate::heaps::tiles(device, crate::heaps::Kind::CardTilesFixed, Geometry, TILE).ok_or("no card tile")?;
    let pc = crate::heaps::tiles(device, crate::heaps::Kind::SystemTiles, Geometry, TILE).ok_or("no heap in the PC's memory")?;
    let on_card = host.uav_buffer_from(card.heap(), card.at(), TILE).ok_or("no buffer in the card tile")?;
    let on_pc = host.uav_buffer_from(pc.heap(), pc.at(), TILE).ok_or("no buffer in the PC tile")?;
    let (up, data) = host.upload_buffer(Upload, 2 * TILE).ok_or("no upload memory")?;
    let down = host.read_back_buffer(ReadBack, 3 * TILE).ok_or("no read-back memory")?;
    let (first, second) = (pattern(0x5a5a_1234), pattern(0xa5a5_4321));
    // SAFETY: the mapping holds both, and nothing is in flight.
    unsafe {
        std::ptr::copy_nonoverlapping(first.as_ptr().cast::<u8>(), data, TILE as usize);
        std::ptr::copy_nonoverlapping(second.as_ptr().cast::<u8>(), data.add(TILE as usize), TILE as usize);
    }
    // SAFETY: creations, and work on live objects that is waited for below
    // before any of them goes. Each list is closed before it is sent.
    unsafe {
        let mut made: Option<ID3D12Resource> = None;
        device.CreateReservedResource(&desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made).map_err(e("reserved buffer"))?;
        let tiled = made.ok_or("no reserved buffer")?;
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
            .map_err(e("queue"))?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(e("fence"))?;
        let map = |tiles: &crate::heaps::Tiles| {
            let at = D3D12_TILED_RESOURCE_COORDINATE::default();
            let size = D3D12_TILE_REGION_SIZE { NumTiles: 1, ..Default::default() };
            let (flags, offset, count) = (D3D12_TILE_RANGE_FLAG_NONE, (tiles.at() / TILE) as u32, 1u32);
            queue.UpdateTileMappings(
                &tiled, 1, Some(&at), Some(&size), tiles.heap(), 1, Some(&flags), Some(&offset), Some(&count),
                D3D12_TILE_MAPPING_FLAG_NONE,
            );
        };
        let mut lists = Vec::new();
        let mut copy = |copies: &[(&ID3D12Resource, u64, &ID3D12Resource, u64)]| -> Result<(), String> {
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(e("allocator"))?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).map_err(e("list"))?;
            for &(to, at, from, offset) in copies {
                list.CopyBufferRegion(to, at, from, offset, TILE);
            }
            list.Close().map_err(e("close"))?;
            queue.ExecuteCommandLists(&[Some(list.cast().map_err(e("cast"))?)]);
            lists.push((allocator, list));
            Ok(())
        };
        map(&card);
        copy(&[(&tiled, 0, &up, 0)])?;
        copy(&[(&on_pc, 0, &tiled, 0)])?;
        map(&pc);
        copy(&[(&down, 0, &tiled, 0)])?;
        copy(&[(&tiled, 0, &up, TILE)])?;
        copy(&[(&down, TILE, &on_pc, 0), (&on_card, 0, &on_pc, 0)])?;
        map(&card);
        copy(&[(&down, 2 * TILE, &tiled, 0)])?;
        queue.Signal(&fence, 1).map_err(e("signal"))?;
        let event = CreateEventW(None, false, false, None).map_err(e("event"))?;
        let waited = fence.SetEventOnCompletion(1, event).map(|()| WaitForSingleObject(event, 10_000));
        let _ = CloseHandle(event);
        if !matches!(waited, Ok(WAIT_OBJECT_0)) {
            // The card may still be at it: nothing of it is released.
            std::mem::forget((lists, tiled, queue, fence, on_card, on_pc, up, down, card, pc));
            return Err("the card did not finish the test in 10 s".into());
        }
        device.GetDeviceRemovedReason().map_err(e("device"))?;
        let mut ptr = std::ptr::null_mut();
        down.Map(0, None, Some(&mut ptr)).map_err(e("map"))?;
        let words = std::slice::from_raw_parts(ptr.cast::<u32>(), 3 * TILE as usize / 4);
        let mut parts = words.chunks_exact(TILE as usize / 4);
        let same = [&first, &second, &second].map(|want| parts.next() == Some(&want[..]));
        down.Unmap(0, Some(&D3D12_RANGE::default()));
        // The buffer that maps the tiles before the tiles.
        drop((lists, tiled, queue, fence));
        if same != [true; 3] {
            return Err(format!("bytes differ: {same:?}"));
        }
    }
    Ok(began.elapsed().as_micros())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_go_sooner_the_fuller_the_card_is() {
        assert_eq!(idle_ms(1, 0), None);
        assert_eq!(idle_ms(94, 100), None);
        assert_eq!([95, 98, 120].map(|n| idle_ms(n, 100).unwrap()), [15_000, 8_000, 8_000]);
        assert_eq!([0, 1, 2, 9].map(rest_ms), [60_000, 120_000, 240_000, 1_920_000]);
    }

    #[test]
    fn on_a_full_card_a_chunk_comes_back_for_one_that_goes() {
        assert_eq!([(9, 0, true), (9, 9, false), (1, 9, false), (9, 1, false), (9, 0, false)].map(|(w, u, r)| back_of(w, u, r, 4)), [4, 2, 1, 1, 0]);
    }

    #[test]
    fn small_cards_shelve_more_and_small_pcs_less() {
        assert_eq!(most_for(6 << 30, 32 << 30), 384);
        assert_eq!(most_for(8 << 30, 32 << 30), 512);
        assert_eq!(most_for(8 << 30, 16 << 30), 256);
        assert_eq!(most_for(12 << 30, 32 << 30), 256);
        assert_eq!(most_for(12 << 30, 0), 256);
        assert_eq!(most_for(8 << 30, 8 << 30), 128);
    }
}
