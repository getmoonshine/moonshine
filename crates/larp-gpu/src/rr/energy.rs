//! Raw reflections as bright as the title makes them (`raw_reflections`, [`super::raw`]).
//!
//! The title presses its samples of what surfaces mirror together with `x / (1 + s * Y(x))` before it takes their mean, and
//! spreads that again: a mean in which bright samples weigh less. In its raw form its resolve writes each pixel's own sample
//! as it is, and NVIDIA's model takes the plain mean of those: about twice as bright on floors that mirror something bright
//! (Darner's measure), with sparks from single bright rays. So right behind the resolve each sample is scaled by its weight
//! among its neighbours, first in a small group of them (`s1`), then that group's mean in a window (`s2`). The mean is the
//! title's then, and each pixel still has a sample of its own.
//!
//! From Darner v2026.12.24.04 (`dlss/rr/energy.rs` and `rr_energy.hlsl`; GPL-3.0-or-later). There the words of the rays say
//! which pixels have one. Here the resolve's own distances do, by their sign, which the resolve goes by itself.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::HostList;

use super::convert;

/// A program of the title's this pass comes behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Behind {
    /// The resolve of a grid as fine as the picture.
    Resolve,
    /// The blur after it, which in its raw form stores the colours it reads.
    Blur,
}

pub(crate) fn behind(hash: &str) -> Option<Behind> {
    match hash {
        "4031c6c05fa7ec48" => Some(Behind::Resolve),
        "dce085c07b9414b6" => Some(Behind::Blur),
        _ => None,
    }
}

/// Where the resolve has what this pass reads, in dwords: in its second table the samples, the distances, the surfaces, and
/// what it writes (twice the same).
pub(crate) const SAMPLES: u32 = 48;
pub(crate) const DISTANCES: u32 = 40;
pub(crate) const MATERIAL: u32 = 96;
pub(crate) const LIT: [u32; 2] = [120, 136];
/// In the table every program can read: by what light is scaled, how bright the picture is taken, the frame's constants, and
/// in those `s1`, `s2` and how many neighbours the title takes.
pub(crate) const SCALES: u32 = 176;
pub(crate) const EXPOSURE: u32 = 688;
pub(crate) const FRAME: u32 = 1032;
pub(crate) const PRESSED: [u64; 3] = [0x190, 0x90, 0x74];
/// Where the blur has the colours it reads, in its second table.
pub(crate) const BLURRED: u32 = 16;

/// A texture of the title's and how its program sees it.
pub(crate) type Seen = (usize, Option<[u32; 10]>);

/// What the resolve has bound.
#[derive(Clone)]
pub(crate) struct Bound {
    pub samples: usize,
    pub distances: Seen,
    pub material: Seen,
    pub exposure: Seen,
    pub lit: usize,
    /// The two scales on the card: the buffer, and where in it.
    pub scales: (ID3D12Resource, u64),
    /// The numbers at [`PRESSED`].
    pub pressed: [f32; 3],
}

/// What the resolve had bound last, and in which frame (the presents before it, and one).
struct Last(Option<(u64, Bound)>);
// SAFETY: D3D12 resources are free-threaded; reached under `LAST`'s lock.
unsafe impl Send for Last {}
static LAST: Mutex<Last> = Mutex::new(Last(None));

fn last() -> std::sync::MutexGuard<'static, Last> {
    LAST.lock().unwrap_or_else(|e| e.into_inner())
}

/// Right after the resolve was recorded into `list`: records the pass. Whether it did, and so left the list in a state of its
/// own.
pub(crate) fn resolved(list: &HostList, bound: Result<Bound, &'static str>) -> bool {
    let kept = bound.as_ref().ok().cloned().map(|bound| (crate::queue::presented() + 1, bound));
    let done = bound.map_err(str::to_owned).and_then(|bound| record(list, &bound));
    last().0 = kept.filter(|_| done.is_ok());
    static SAID: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
    match done {
        Ok(size) => {
            if !SAID[0].swap(true, Relaxed) {
                tracing::info!(?size, "raw reflections: as bright as the title makes them");
            }
            true
        }
        Err(why) => {
            if !SAID[1].swap(true, Relaxed) {
                tracing::warn!("raw reflections: they may be too bright: {why} (said once)");
            }
            false
        }
    }
}

/// What the blur after the resolve did to the pass before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    /// It stores the plain samples again, over what the pass wrote.
    Undone,
    /// It reads what the pass wrote.
    Kept,
    /// It reads another texture.
    Unknown,
}

fn left(read: usize, samples: usize, lit: usize) -> Left {
    match read {
        r if r == samples => Left::Undone,
        r if r == lit => Left::Kept,
        _ => Left::Unknown,
    }
}

/// Right after the blur, which read the texture `read`: records the pass again where the blur undid it. Whether it did.
pub(crate) fn blurred(list: &HostList, read: Option<usize>) -> bool {
    let now = crate::queue::presented() + 1;
    let Some(bound) = last().0.as_ref().filter(|(frame, _)| *frame == now).map(|(_, bound)| bound.clone()) else {
        return false;
    };
    let left = read.map_or(Left::Unknown, |read| left(read, bound.samples, bound.lit));
    let again = left == Left::Undone && record(list, &bound).is_ok();
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(?left, again, "raw reflections: the blur behind them (said once)");
    }
    again
}

const SOURCE: &str = r#"
cbuffer Constants : register(b0) {
    uint width;
    uint height;
    // Of the frame's constants, and how many neighbours the title takes.
    float s1_const;
    float s2_const;
    float spatial_taps;
    // Where in `scales` the title's two are.
    uint scales_at;
};
Texture2D<float4> samples : register(t0);
// Below 0 where the pixel has a ray of this frame.
Texture2D<float> distances : register(t1);
Texture2D<float4> material : register(t2);
Texture2D<float4> exposure : register(t3);
ByteAddressBuffer scales : register(t4);
RWTexture2D<uint> lit : register(u0);

static const int WINDOW = 4;
static const float ALIKE_ROUGH = 0.1;
static const float3 LUMA = float3(0.2125, 0.7154, 0.0721);

groupshared float2 tile_yr[1024];
groupshared uint tile_n[1024];
groupshared float w2_tile[576];
groupshared float w1m_tile[256];
groupshared uint tile_traced;

uint hash_u32(uint x) {
    x ^= x >> 16;
    x *= 0x7feb352du;
    x ^= x >> 15;
    x *= 0x846ca68bu;
    x ^= x >> 16;
    return x;
}

float3 decode_normal(uint p) {
    float2 o = float2(p & 0xfffu, (p >> 12) & 0xfffu) * (2.0 / 4095.0) - 1.0;
    float z = 1.0 - abs(o.x) - abs(o.y);
    float t = saturate(-z);
    o.x += (o.x >= 0.0) ? -t : t;
    o.y += (o.y >= 0.0) ? -t : t;
    return normalize(float3(o.x, o.y, z));
}

// A direction in three signed numbers of 10 bits.
uint pack_n10(float3 n) {
    int3 q = int3(round(clamp(n, -1.0, 1.0) * 511.0));
    return (uint(q.x) & 1023u) | ((uint(q.y) & 1023u) << 10) | ((uint(q.z) & 1023u) << 20);
}

int3 unpack_n10(uint p) {
    return int3(int(p << 22) >> 22, int(p << 12) >> 22, int(p << 2) >> 22);
}

// 0.9 * 511 * 511.
static const int ALIKE_TURNED = 235009;

// R9G9B9E5, as the title stores it.
uint packed(float3 colour) {
    colour = clamp(colour, 0.0, 65408.0);
    float top = max(colour.r, max(colour.g, colour.b));
    int exponent = max(-16, int(floor(log2(max(top, 1e-30))))) + 16;
    float unit = exp2(float(exponent) - 24.0);
    if (floor(top / unit + 0.5) >= 512.0) {
        exponent += 1;
        unit *= 2.0;
    }
    uint3 mantissa = uint3(floor(colour / unit + 0.5));
    return mantissa.r | (mantissa.g << 9) | (mantissa.b << 18) | (uint(exponent) << 27);
}

[numthreads(16, 16, 1)]
void even_out(uint3 gid : SV_GroupID, uint3 gtid : SV_GroupThreadID, uint3 dtid : SV_DispatchThreadID) {
    int2 dims = int2(width, height);
    int2 base = int2(gid.xy) * 16 - 8;

    float in_scale = asfloat(scales.Load(scales_at));
    float out_scale = asfloat(scales.Load(scales_at + 4u));
    float exposed = exposure[uint2(0, 0)].r;
    bool known = isfinite(exposed) && exposed > 0.0
        && isfinite(in_scale) && in_scale > 0.0
        && isfinite(out_scale) && out_scale > 0.0
        && s1_const >= 0.0 && s2_const > 0.0
        // (Each may be a number and their product none, which every pixel would then be.)
        && isfinite(in_scale * out_scale) && isfinite(s1_const * in_scale * exposed) && isfinite(s2_const * in_scale * exposed);
    float s1 = known ? s1_const * in_scale * exposed : 0.0;
    float s2 = known ? s2_const * in_scale * exposed : 0.0;
    float out_mul = known ? in_scale * out_scale : 1.0;
    uint group_size = spatial_taps >= 1.0 ? 1u + min(uint(round(spatial_taps)), 24u) : 3u;

    uint tid = gtid.y * 16u + gtid.x;
    if (tid == 0u) {
        tile_traced = 0u;
    }
    GroupMemoryBarrierWithGroupSync();

    // 32 x 32 pixels: how bright and rough they are, and which way they face. Moved by 8, so that the first of a thread is its own.
    float3 own = 0.0;
    [unroll]
    for (uint oy = 0; oy < 32; oy += 16) {
        [unroll]
        for (uint ox = 0; ox < 32; ox += 16) {
            uint lx = (gtid.x + 8u + ox) & 31u;
            uint ly = (gtid.y + 8u + oy) & 31u;
            int2 at = base + int2(lx, ly);
            float2 yr = float2(0.0, -1.0);
            uint facing = 0u;
            if (all(at >= 0) && all(at < dims) && distances[uint2(at)] < 0.0) {
                float3 c = samples[uint2(at)].rgb;
                c = isfinite(c) ? max(c, 0.0) : 0.0;
                if (ox == 0u && oy == 0u) {
                    own = c;
                    tile_traced = 1u;
                }
                float4 m = material[uint2(at)];
                uint3 b = uint3(saturate(m.rgb) * 255.0 + 0.5);
                yr = float2(dot(c, LUMA), m.a);
                facing = pack_n10(decode_normal(b.r | (b.g << 8) | (b.b << 16)));
            }
            tile_yr[ly * 32u + lx] = yr;
            tile_n[ly * 32u + lx] = facing;
        }
    }
    GroupMemoryBarrierWithGroupSync();

    // (Nothing traced here, or the title's numbers are none: what it wrote stays.)
    if (tile_traced == 0u || !known) {
        return;
    }

    // The second weight of the 24 x 24 in the middle, and the mean of the first for our own 16 x 16.
    for (uint idx = tid; idx < 576u; idx += 256u) {
        uint wy = idx / 24u;
        uint wx = idx - wy * 24u;
        uint lx = wx + 4u;
        uint ly = wy + 4u;
        float2 yr0 = tile_yr[ly * 32u + lx];
        if (yr0.y < 0.0) {
            w2_tile[wy * 24u + wx] = -1.0;
            continue;
        }
        int3 n0 = unpack_n10(tile_n[ly * 32u + lx]);
        float w1_0 = 1.0 / (1.0 + s1 * yr0.x);
        float sum_wy = w1_0 * yr0.x;
        float sum_w1 = w1_0;
        uint count = 1u;

        int2 pixel = base + int2(lx, ly);
        uint h0 = hash_u32(uint(pixel.x) * 1973u ^ uint(pixel.y) * 9277u ^ 17u);
        uint start = h0 % 81u;
        uint stride = 11u + 3u * ((h0 >> 8) & 15u);
        for (uint step = 0u; step < 81u && count < group_size; ++step) {
            uint k = (start + step * stride) % 81u;
            if (k == 40u)
                continue;
            uint other = uint(int(ly) + int(k / 9u) - 4) * 32u + uint(int(lx) + int(k % 9u) - 4);
            float2 yrn = tile_yr[other];
            if (yrn.y < 0.0 || abs(yrn.y - yr0.y) > ALIKE_ROUGH || dot(unpack_n10(tile_n[other]), n0) < ALIKE_TURNED)
                continue;
            float w1n = 1.0 / (1.0 + s1 * yrn.x);
            sum_wy += w1n * yrn.x;
            sum_w1 += w1n;
            count += 1u;
        }
        w2_tile[wy * 24u + wx] = 1.0 / (1.0 + s2 * (sum_wy / sum_w1));
        if (wx >= 4u && wx < 20u && wy >= 4u && wy < 20u) {
            w1m_tile[(wy - 4u) * 16u + (wx - 4u)] = sum_w1 / float(count);
        }
    }
    GroupMemoryBarrierWithGroupSync();

    // The mean of the second over the window, and the pixel's own sample by its weights.
    uint lx = gtid.x + 8u;
    uint ly = gtid.y + 8u;
    float2 yr0 = tile_yr[ly * 32u + lx];
    if (yr0.y < 0.0 || dtid.x >= width || dtid.y >= height) {
        return;
    }
    int3 n0 = unpack_n10(tile_n[ly * 32u + lx]);
    uint wx = gtid.x + 4u;
    uint wy = gtid.y + 4u;
    float sum_w2 = 0.0;
    float count_w2 = 0.0;
    for (int dy = -WINDOW; dy <= WINDOW; ++dy) {
        for (int dx = -WINDOW; dx <= WINDOW; ++dx) {
            float w2n = w2_tile[uint(int(wy) + dy) * 24u + uint(int(wx) + dx)];
            uint other = uint(int(ly) + dy) * 32u + uint(int(lx) + dx);
            if (w2n <= 0.0 || abs(tile_yr[other].y - yr0.y) > ALIKE_ROUGH || dot(unpack_n10(tile_n[other]), n0) < ALIKE_TURNED)
                continue;
            sum_w2 += w2n;
            count_w2 += 1.0;
        }
    }
    float w1_0 = 1.0 / (1.0 + s1 * yr0.x);
    float w2_0 = w2_tile[wy * 24u + wx];
    float w2_m = count_w2 > 0.0 ? sum_w2 / count_w2 : w2_0;
    lit[dtid.xy] = packed(own * ((w1_0 / w1m_tile[tid]) * (w2_0 / w2_m) * out_mul));
}
"#;

const GROUP: u32 = 16;

/// The pass, or why there is none. An error until it is made, on a thread of its own.
fn pass(device: &ID3D12Device) -> Result<&'static (ID3D12RootSignature, ID3D12PipelineState), String> {
    static MADE: convert::Behind<(ID3D12RootSignature, ID3D12PipelineState)> = convert::Behind::new();
    let device = device.clone();
    match MADE.get(move || {
        let root = convert::root_signature(&device).map_err(|e| format!("root signature: {e}"))?;
        let stage = convert::stage(&device, &root, SOURCE, windows::core::s!("even_out"))?;
        Ok((root, stage))
    }) {
        None => Err(MAKING.to_owned()),
        Some(made) => made.as_ref().map_err(String::clone),
    }
}

const MAKING: &str = "its pass is still being made";

/// Whether the texels of a texture of `format` can be seen as a word each.
fn word(format: DXGI_FORMAT) -> bool {
    matches!(format, DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_R32_UINT)
}

fn record(list: &HostList, bound: &Bound) -> Result<[u32; 2], String> {
    let Some(host) = crate::host::host() else {
        return Err("host device unavailable".to_owned());
    };
    if !bound.pressed.iter().all(|n| n.is_finite()) {
        return Err("the frame's constants are no numbers".to_owned());
    }
    let copy = |resource: usize| {
        let held = crate::resource::held_texture(resource).ok_or("one of its textures is released")?;
        if crate::resource::alias_of(held.get()).is_some() {
            return Err("one of its textures is another's memory");
        }
        crate::resource::host_copy_made(held.get()).ok_or("one of its textures has no host copy")
    };
    let [samples, distances, material, exposure, lit] =
        [bound.samples, bound.distances.0, bound.material.0, bound.exposure.0, bound.lit].map(copy);
    let (samples, distances, material, exposure, lit) = (samples?, distances?, material?, exposure?, lit?);
    // SAFETY: live D3D12 resources, all of them.
    let [from, far, surface, to] = [&samples, &distances, &material, &lit].map(|t| unsafe { t.texture.GetDesc() });
    let size = |d: &D3D12_RESOURCE_DESC| [u32::try_from(d.Width).unwrap_or(0), d.Height];
    let of = size(&to);
    if !matches!(from.Format, DXGI_FORMAT_R11G11B10_FLOAT | DXGI_FORMAT_R16G16B16A16_FLOAT)
        || !word(to.Format)
        || !to.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
        || [&from, &far, &surface].iter().any(|d| size(d) != of)
        || [&from, &to].iter().any(|d| !super::water::plain(d))
    {
        let text = |d: &D3D12_RESOURCE_DESC| format!("{}x{} format {}", d.Width, d.Height, d.Format.0);
        return Err(format!("the title writes {} from {}, {} and {}", text(&to), text(&from), text(&far), text(&surface)));
    }
    // (Of another shape or kind than the program reads it in, the host takes the device.)
    let view = |copy: &crate::resource::HostTexture, words: Option<&[u32; 10]>| {
        crate::descriptor::host::seen_by_the_title(copy, words)
            .filter(|desc| desc.as_ref().is_none_or(|d| d.ViewDimension == D3D12_SRV_DIMENSION_TEXTURE2D))
            .ok_or("one of its textures cannot be read as the title reads it")
    };
    let far = view(&distances, bound.distances.1.as_ref())?;
    let surface = view(&material, bound.material.1.as_ref())?;
    let light = view(&exposure, bound.exposure.1.as_ref())?;
    let pass = pass(&host.device)?;
    let table = convert::Table::new(list, &host.device).map_err(|e| format!("no views for it: {e}"))?;
    // The resolve just read and wrote them so, all of them.
    const READ: u32 = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0 as u32;
    for resource in [bound.samples, bound.distances.0, bound.material.0, bound.exposure.0] {
        crate::list::uses(list, resource as crate::object::This, READ);
    }
    crate::list::uses(list, bound.lit as crate::object::This, D3D12_RESOURCE_STATE_UNORDERED_ACCESS.0 as u32);
    crate::cardzones::own(list, "layer: raw reflections made as bright as the title's");
    table.srv(0, Some(&samples.texture), from.Format);
    table.seen(1, &distances.texture, far.as_ref());
    table.seen(2, &material.texture, surface.as_ref());
    table.seen(3, &exposure.texture, light.as_ref());
    let within = table.bytes(4, &bound.scales.0, bound.scales.1, 8);
    table.uav(0, Some(&lit.texture), DXGI_FORMAT_R32_UINT);
    for resource in [&samples.texture, &distances.texture, &material.texture, &exposure.texture, &lit.texture, &bound.scales.0] {
        list.keep(resource);
    }
    run(list, pass, &table, of, bound.pressed, within, &lit.texture);
    Ok(of)
}

/// Records the pass over `size` pixels with everything in `table`; `lit` is what it writes, open to that before and after.
fn run(
    list: &HostList,
    (root, stage): &(ID3D12RootSignature, ID3D12PipelineState),
    table: &convert::Table,
    size: [u32; 2],
    pressed: [f32; 3],
    scales_at: u32,
    lit: &ID3D12Resource,
) {
    let mut words = [0u32; convert::CONSTANTS as usize];
    words[..2].copy_from_slice(&size);
    words[2..5].copy_from_slice(&pressed.map(f32::to_bits));
    words[5] = scales_at;
    list.keep(&table.heap);
    let written = [crate::host::uav_barrier_for(lit)];
    list.note_gpu_work();
    list.flush_pending_barriers();
    // SAFETY: an open list, the ring's shader-visible heap, a root signature and a stage made for each other.
    unsafe {
        list.list.ResourceBarrier(&written);
        list.list.SetDescriptorHeaps(&[Some(table.heap.clone())]);
        list.list.SetComputeRootSignature(root);
        list.list.SetPipelineState(stage);
        list.list.SetComputeRoot32BitConstants(0, convert::CONSTANTS, words.as_ptr().cast(), 0);
        list.list.SetComputeRootDescriptorTable(1, table.gpu);
        list.list.Dispatch(size[0].div_ceil(GROUP), size[1].div_ceil(GROUP), 1);
        list.list.ResourceBarrier(&written);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_behind_the_resolve_and_its_blur() {
        assert_eq!(behind("4031c6c05fa7ec48"), Some(Behind::Resolve));
        assert_eq!(behind("dce085c07b9414b6"), Some(Behind::Blur));
        // The water's, the glass's, and the way through half the picture's size.
        for other in ["441c0b3940ddfa2d", "1069ceb574bc92ca", "71883e40620a567a", ""] {
            assert_eq!(behind(other), None, "{other}");
        }
    }

    #[test]
    fn a_blur_undoes_it_only_from_the_plain_samples() {
        assert_eq!(left(7, 7, 8), Left::Undone);
        assert_eq!(left(8, 7, 8), Left::Kept);
        assert_eq!(left(9, 7, 8), Left::Unknown);
    }

    #[test]
    fn the_distances_are_those_the_guides_take() {
        let resolve = super::super::hit::resolve("4031c6c05fa7ec48").unwrap();
        assert_eq!(resolve.distances, DISTANCES);
    }

    #[test]
    fn the_shader_names_each_view_once_and_only_those_of_the_table() {
        assert!(!SOURCE.contains("RootSignature"));
        for register in ["t0", "t1", "t2", "t3", "t4", "u0"] {
            assert_eq!(SOURCE.matches(&format!("register({register})")).count(), 1, "{register}");
        }
        crate::host::compile(SOURCE, windows::core::s!("even_out"), windows::core::s!("cs_5_1")).unwrap();
    }

    const READABLE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE;

    /// `bytes` in memory the card reads.
    fn uploaded(device: &ID3D12Device, bytes: &[u8]) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
        let mut desc = crate::poolheap::buffer_desc(bytes.len() as u64);
        desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let mut buffer: Option<ID3D12Resource> = None;
        // SAFETY: a mapped buffer of so many bytes.
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut buffer).unwrap();
            let buffer = buffer.unwrap();
            let mut at = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut at)).unwrap();
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast(), bytes.len());
            buffer.Unmap(0, None);
            buffer
        }
    }

    /// A texture whose texel at `x`, `y` holds the four bytes `texel` gives, open to a shader's reads.
    fn filled(list: &HostList, device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT, texel: impl Fn(u32, u32) -> [u8; 4]) -> ID3D12Resource {
        let texture = convert::create_texture(device, size, format).unwrap();
        let mut placed = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        // SAFETY: a live texture of one subresource.
        unsafe { device.GetCopyableFootprints(&texture.GetDesc(), 0, 1, 0, Some(&mut placed), None, None, None) };
        let pitch = placed.Footprint.RowPitch as usize;
        let mut bytes = vec![0u8; pitch * size[1] as usize];
        for y in 0..size[1] {
            for x in 0..size[0] {
                let at = y as usize * pitch + x as usize * 4;
                bytes[at..at + 4].copy_from_slice(&texel(x, y));
            }
        }
        let buffer = uploaded(device, &bytes);
        list.keep(&buffer);
        // SAFETY: an open list, the buffer holds the texture as `placed` says.
        unsafe {
            list.list.ResourceBarrier(&[crate::host::transition(&texture, READABLE, D3D12_RESOURCE_STATE_COPY_DEST)]);
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffer),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: placed },
            };
            list.list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.list.ResourceBarrier(&[crate::host::transition(&texture, D3D12_RESOURCE_STATE_COPY_DEST, READABLE)]);
        }
        texture
    }

    /// What an `R9G9B9E5` word shows.
    fn shown(word: u32) -> [f32; 3] {
        let unit = 2f32.powi((word >> 27) as i32 - 24);
        [0, 9, 18].map(|at| (word >> at & 511) as f32 * unit)
    }

    /// What a pixel has: its sample (grey), its distance, its roughness, and which of two ways it faces.
    #[derive(Clone, Copy)]
    struct Pixel {
        sample: f32,
        distance: f32,
        rough: f32,
        turned: bool,
    }

    const PLAIN: Pixel = Pixel { sample: 1.0, distance: -5.0, rough: 0.2, turned: false };
    const BEFORE: u32 = 0x1234_5678;

    /// The words the pass leaves where each was [`BEFORE`].
    fn even_out(size: [u32; 2], pressed: [f32; 3], scales: [f32; 2], exposure: f32, pixel: impl Fn(u32, u32) -> Pixel) -> Vec<u32> {
        let host = crate::host::host().unwrap();
        let device = &host.device;
        let pass = loop {
            match pass(device) {
                Ok(pass) => break pass,
                Err(why) => assert_eq!(why, MAKING),
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let list = host.new_list().unwrap();
        // (Floats of one component, seen as grey: the sample's view is of four.)
        let samples = filled(&list, device, size, DXGI_FORMAT_R11G11B10_FLOAT, |x, y| grey(pixel(x, y).sample).to_le_bytes());
        let distances = filled(&list, device, size, DXGI_FORMAT_R32_FLOAT, |x, y| pixel(x, y).distance.to_le_bytes());
        let material = filled(&list, device, size, DXGI_FORMAT_R8G8B8A8_UNORM, |x, y| {
            let p = pixel(x, y);
            // Two numbers of 12 bits: straight ahead, or to a side.
            let normal: u32 = if p.turned { 4095 | 2048 << 12 } else { 2048 | 2048 << 12 };
            (normal | ((p.rough * 255.0).round() as u32) << 24).to_le_bytes()
        });
        let light = filled(&list, device, [1, 1], DXGI_FORMAT_R32_FLOAT, |_, _| exposure.to_le_bytes());
        let lit = filled(&list, device, size, DXGI_FORMAT_R32_UINT, |_, _| BEFORE.to_le_bytes());
        // The two scales 20 bytes into a buffer, among numbers that are none.
        let mut bytes = vec![0xffu8; 256];
        bytes[20..24].copy_from_slice(&scales[0].to_le_bytes());
        bytes[24..28].copy_from_slice(&scales[1].to_le_bytes());
        let scales = uploaded(device, &bytes);
        let table = convert::Table::new(&list, device).unwrap();
        table.srv(0, Some(&samples), DXGI_FORMAT_R11G11B10_FLOAT);
        table.seen(1, &distances, None);
        table.seen(2, &material, None);
        table.seen(3, &light, None);
        let within = table.bytes(4, &scales, 20, 8);
        assert_eq!(within, 4);
        table.uav(0, Some(&lit), DXGI_FORMAT_R32_UINT);
        for resource in [&samples, &distances, &material, &light, &scales] {
            list.keep(resource);
        }
        let written = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        // SAFETY: an open list and live textures, all through.
        unsafe { list.list.ResourceBarrier(&[crate::host::transition(&lit, READABLE, written)]) };
        run(&list, pass, &table, size, pressed, within, &lit);
        unsafe { list.list.ResourceBarrier(&[crate::host::transition(&lit, written, D3D12_RESOURCE_STATE_COPY_SOURCE)]) };
        let (buffer, placed) = crate::capture::read_back(device, &list.list, &lit).unwrap();
        list.close();
        // SAFETY: a queue of the test's own runs the closed list; the fence is waited for, and the buffer holds the texture.
        let words = unsafe {
            use windows::core::Interface;
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            queue.ExecuteCommandLists(&[Some(list.list.cast().unwrap())]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.Signal(&fence, 1).unwrap();
            // No event: the call returns when the fence is there.
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).unwrap();
            device.GetDeviceRemovedReason().unwrap();
            let mut at = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut at)).unwrap();
            let row = placed.Footprint.RowPitch as usize;
            (0..size[1] as usize)
                .flat_map(|y| (0..size[0] as usize).map(move |x| at.cast::<u8>().add(y * row + x * 4).cast::<u32>().read()))
                .collect()
        };
        list.release();
        words
    }

    /// `value` in all three numbers of an `R11G11B10_FLOAT` word, cut to what the least of them can hold.
    fn grey(value: f32) -> u32 {
        // Five bits of exponent like a half float's, six and five of fraction.
        let half = |bits: u32| {
            if value <= 0.0 {
                return 0;
            }
            let exponent = value.log2().floor();
            let fraction = ((value / 2f32.powf(exponent) - 1.0) * 32.0).round() as u32 * (1 << (bits - 5));
            (((exponent as i32 + 15) as u32) << bits) + fraction
        };
        half(6) | half(6) << 11 | half(5) << 22
    }

    /// A pixel's own number of a seeded row of them, 0 to 1.
    fn chance(x: u32, y: u32) -> f32 {
        let mut n = x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B) ^ 0x51;
        n = (n ^ n >> 15).wrapping_mul(0x2C1B_3C6D);
        n = (n ^ n >> 12).wrapping_mul(0x297A_2D39);
        ((n ^ n >> 15) >> 8) as f32 / (1 << 24) as f32
    }

    #[test]
    #[ignore = "requires D3D12; the pass itself on textures of its own, no title"]
    fn an_even_surface_stays_as_bright_as_it_is() {
        // Not a multiple of a group's pixels in either direction.
        let size = [50, 35];
        for (scales, level) in [([1.0, 1.0], 2.0), ([0.5, 3.0], 3.0)] {
            let words = even_out(size, [1.0, 1.0, 2.0], scales, 1.0, |_, _| Pixel { sample: 2.0, ..PLAIN });
            for (i, word) in words.iter().enumerate() {
                assert!(shown(*word).iter().all(|n| (n - level).abs() <= level / 200.0), "pixel {i}: {:?}, not {level}", shown(*word));
            }
        }
    }

    #[test]
    #[ignore = "requires D3D12; the pass itself on textures of its own, no title"]
    fn pixels_without_a_ray_keep_what_the_title_wrote_and_count_for_nothing() {
        let size = [48, 32];
        // Every third without one, by a distance above 0 or at it, and what is there far brighter than the rest.
        let ray = |x: u32, y: u32| (x + y) % 3 != 0;
        let words = even_out(size, [1.0, 1.0, 2.0], [1.0, 1.0], 1.0, |x, y| {
            if ray(x, y) { PLAIN } else { Pixel { sample: 500.0, distance: if x % 2 == 0 { 0.0 } else { 7.0 }, ..PLAIN } }
        });
        for (i, word) in words.iter().enumerate() {
            let (x, y) = (i as u32 % size[0], i as u32 / size[0]);
            if ray(x, y) {
                assert!((shown(*word)[0] - 1.0).abs() < 0.01, "{x} {y}: {:?}", shown(*word));
            } else {
                assert_eq!(*word, BEFORE, "{x} {y}");
            }
        }
        // Nor does a frame whose numbers are none change anything.
        for (scales, exposure) in [([f32::NAN, 1.0], 1.0), ([1.0, 0.0], 1.0), ([1.0, 1.0], 0.0), ([1.0, 1.0], f32::INFINITY)] {
            let words = even_out([16, 16], [1.0, 1.0, 2.0], scales, exposure, |_, _| PLAIN);
            assert!(words.iter().all(|word| *word == BEFORE), "{scales:?} {exposure}");
        }
    }

    #[test]
    #[ignore = "requires D3D12; the pass itself on textures of its own, no title"]
    fn few_bright_rays_are_worth_what_the_titles_mean_makes_of_them() {
        // One of eight rays finds a light of 100, the others 0.1: their plain mean is 12.6.
        let size = [128, 96];
        let bright = |x: u32, y: u32| chance(x, y) < 0.125;
        let words = even_out(size, [1.0, 1.0, 2.0], [1.0, 1.0], 1.0, |x, y| Pixel { sample: if bright(x, y) { 100.0 } else { 0.1 }, ..PLAIN });
        let mean = words.iter().map(|word| shown(*word)[0]).sum::<f32>() / words.len() as f32;
        // The title's: of the means of three rays weighted by `1 / (1 + Y)` each, weighted by the same of themselves.
        let weight = |y: f32| 1.0 / (1.0 + y);
        let (mut of, mut all) = (0.0, 0.0);
        for (k, chance) in [(0.0, 0.669_92), (1.0, 0.287_11), (2.0, 0.041_02), (3.0, 0.001_95)] {
            let (a, b) = (k * weight(100.0), (3.0 - k) * weight(0.1));
            let level = (a * 100.0 + b * 0.1) / (a + b);
            of += chance * weight(level) * level;
            all += chance * weight(level);
        }
        let titles: f32 = of / all;
        assert!((titles - 0.255).abs() < 0.001, "{titles}");
        assert!((mean / titles - 1.0).abs() < 0.12, "a mean of {mean}, the title's is {titles}");
        // And no pixel is a spark any more.
        let most = words.iter().map(|word| shown(*word)[0]).fold(0.0, f32::max);
        assert!(most < 4.0, "{most}");
    }

    #[test]
    #[ignore = "requires D3D12; the pass itself on textures of its own, no title"]
    fn surfaces_unlike_each_other_do_not_share_their_light() {
        let size = [48, 48];
        let edge = |x: u32| x >= 21;
        for (what, other) in [("rougher", Pixel { rough: 0.6, ..PLAIN }), ("turned", Pixel { turned: true, ..PLAIN })] {
            let words = even_out(size, [1.0, 1.0, 2.0], [1.0, 1.0], 1.0, |x, _| {
                if edge(x) { Pixel { sample: 50.0, ..other } } else { Pixel { sample: 0.5, ..PLAIN } }
            });
            for (i, word) in words.iter().enumerate() {
                let level = if edge(i as u32 % size[0]) { 50.0 } else { 0.5 };
                assert!((shown(*word)[0] / level - 1.0).abs() < 0.01, "{what}, pixel {i}: {:?}, not {level}", shown(*word));
            }
        }
    }
}
