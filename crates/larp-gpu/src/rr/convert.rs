//! Compute pass that converts the title's G-buffer targets into the linear guides
//! expected by DLSS Ray Reconstruction (`NVSDK_NGX_Feature_SuperSamplingDenoising`):
//! - Diffuse albedo (`RGBA16F`, linearized via sRGB SRV when the backing is typeless)
//! - Specular albedo (`RGBA16F`, integrated with `EnvBRDFApprox2` from F0 and N·V)
//! - Normals + packed roughness (`RGBA16F`, `oct24` decoded + normalized, `1 - gloss`)
//! - Optional hit distance (`R16F`, from the title's reflections as [`super::hit`] kept them)

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use smallvec::SmallVec;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::{Map, Normals, Roughness, Specular};
use crate::barriers::{Texture, record_textures, srv_to_uav_around};
use crate::host::HostList;

pub(super) const NOV: f32 = 0.5;
pub(super) const UNWRITTEN: f32 = 0.5;
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const HIT_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16_FLOAT;
const REACTIVE_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8_UNORM;
const GROUP: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kinds {
    pub oct24: bool,
    pub rough_channel: u32,
    pub gloss: bool,
    pub specular: u32,
}

impl Kinds {
    pub(super) fn of(map: &Map) -> Kinds {
        Kinds {
            oct24: map.normals_kind == Normals::Oct24,
            rough_channel: if map.roughness == Roughness::Packed { 3 } else { 0 },
            gloss: matches!(map.roughness, Roughness::Gloss(_)),
            specular: match map.specular_kind {
                Specular::Albedo => 0,
                Specular::F0 => 1,
                Specular::F0Squared => 2,
            },
        }
    }

    fn defines(&self) -> String {
        format!(
            "#define OCT24 {}\n#define ROUGH_CHANNEL {}\n#define GLOSS {}\n#define SPECULAR {}\n#define UNWRITTEN {:?}\n",
            u32::from(self.oct24),
            self.rough_channel,
            u32::from(self.gloss),
            self.specular,
            UNWRITTEN
        )
    }
}

// The root signature is made in code ([`root_signature`]), not embedded with
// `[RootSignature(...)]`: Wine's `vkd3d-shader` compiler drops that
// attribute, and `CreateRootSignature` on its blob fails.
const SOURCE: &str = r#"
cbuffer Constants : register(b0) {
    uint width;
    uint height;
    float nov;
    uint camera;
    float3 right;
    float scale_x;
    float3 up;
    float scale_y;
    float3 back;
    uint flags;
    // The depth buffer's: a view depth of z is at (z * x + y) / (z * z_), with the numbers in this order.
    float3 planes;
};
static const float FAR = 65504.0;
Texture2D<float4> albedo_in : register(t0);
Texture2D<float4> normals_in : register(t1);
Texture2D<float4> rough_in : register(t2);
Texture2D<float4> specular_in : register(t3);
// The kept distances of the reflections; for keep_hit the title's.
Texture2D<float2> hit_in : register(t4);
Texture2D<float4> color_in : register(t5);
Texture2D<float> reactive_in : register(t6);
Texture2D<float> transparency_in : register(t7);
// The kept water; for keep_water the title's.
Texture2D<float4> water_in : register(t8);
Texture2D<float> water_depth_in : register(t9);
Texture2D<float> depth_in : register(t10);
// The kept distances of what water reflects.
Texture2D<float2> water_hit_in : register(t11);
RWTexture2D<float4> albedo_out : register(u0);
RWTexture2D<float4> specular_out : register(u1);
RWTexture2D<float4> normals_out : register(u2);
RWTexture2D<float> hit_out : register(u3);
RWTexture2D<unorm float> reactive_out : register(u4);
// For keep_water alone.
RWTexture2D<float> water_depth_out : register(u5);
RWTexture2D<unorm float4> water_out : register(u6);
// For keep_hit alone.
RWTexture2D<float2> hit_kept : register(u7);
RWTexture2D<float4> color_out : register(u8);

float3 oct24(float3 gba) {
    uint3 b = (uint3)round(saturate(gba) * 255.0);
    uint p = b.x | (b.y << 8) | (b.z << 16);
    float2 e = float2((float)(p & 0xfff), (float)((p >> 12) & 0xfff)) / 2047.5 - 1.0;
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = saturate(-n.z);
    n.x -= n.x >= 0.0 ? t : -t;
    n.y -= n.y >= 0.0 ? t : -t;
    return n;
}

float3 EnvBRDFApprox2(float3 SpecularColor, float alpha, float NoV) {
    NoV = saturate(abs(NoV));
    float4 X;
    X.x = 1.f;
    X.y = NoV;
    X.z = NoV * NoV;
    X.w = NoV * X.z;
    float4 Y;
    Y.x = 1.f;
    Y.y = alpha;
    Y.z = alpha * alpha;
    Y.w = alpha * Y.z;
    float2x2 M1 = float2x2(0.99044f, -1.28514f, 1.29678f, -0.755907f);
    float3x3 M2 = float3x3(1.f, 2.92338f, 59.4188f, 20.3225f, -27.0302f, 222.592f, 121.563f, 626.13f, 316.627f);
    float2x2 M3 = float2x2(0.0365463f, 3.32707f, 9.0632f, -9.04756f);
    float3x3 M4 = float3x3(1.f, 3.59685f, -1.36772f, 9.04401f, -16.3174f, 9.22949f, 5.56589f, 19.7886f, -20.2123f);
    float bias = dot(mul(M1, X.xy), Y.xy) * rcp(dot(mul(M2, X.xyw), Y.xyw));
    float scale = dot(mul(M3, X.xy), Y.xy) * rcp(dot(mul(M4, X.xzw), Y.xyw));
    bias *= saturate(SpecularColor.g * 50);
    return mad(SpecularColor, max(0, scale), max(0, bias));
}

// The roughness Ray Reconstruction is told. Flag 14 (crisp reflections): half of it for what is as good as a mirror, all of it
// from 0.6 on.
float told(float roughness) {
    return (flags & 16384u) != 0u ? roughness * lerp(0.5, 1.0, smoothstep(0.15, 0.6, roughness)) : roughness;
}

float3 view_ray(uint2 pixel) {
    float2 ndc = float2(((float)pixel.x + 0.5) / width * 2.0 - 1.0, 1.0 - ((float)pixel.y + 0.5) / height * 2.0);
    return normalize(ndc.x / scale_x * right + ndc.y / scale_y * up - back);
}

static const int2 BESIDE[8] = {
    int2(-1, 0), int2(1, 0), int2(0, -1), int2(0, 1), int2(-1, -1), int2(1, -1), int2(-1, 1), int2(1, 1)
};

// The picture's light without the values no light has: one of those stays in Ray Reconstruction's history and spreads.
// (This and spark(): Vodka 0.9.1, the second after larp-more-better's.)
float3 clean(float3 c) {
    return float3(isfinite(c.r) && c.r > 0.0 ? min(c.r, 65000.0) : 0.0,
        isfinite(c.g) && c.g > 0.0 ? min(c.g, 65000.0) : 0.0,
        isfinite(c.b) && c.b > 0.0 ? min(c.b, 65000.0) : 0.0);
}

float light_at(int2 at) {
    return dot(clean(color_in[at].rgb), float3(0.2126, 0.7152, 0.0722));
}

// How far a pixel is a lone spark, from the 3x3 around it. A bright one among bright ones (a sunlit wall, what a car's paint
// mirrors) keeps the frames before it.
float spark(int2 at) {
    float here = light_at(at);
    if (here <= 4.0) {
        return 0.0;
    }
    float sum = 0.0;
    float count = 0.0;
    [loop] for (int i = 0; i < 8; ++i) {
        int2 q = at + BESIDE[i];
        if (all(q >= 0) && q.x < (int)width && q.y < (int)height) {
            sum += light_at(q);
            count += 1.0;
        }
    }
    float contrast = saturate((here / max(sum / max(count, 1.0), 0.25) - 2.5) / 1.5);
    return saturate((here - 4.0) / 12.0) * 0.85 * contrast;
}

// The title's own way from a pixel to its texel, of reflections kept at `size`.
int2 texel_of(uint2 pixel, uint2 size) {
    return (int2)min((2 * pixel + 1) * size / (2 * uint2(width, height)), size - 1);
}

// What was kept at `t`, without its sign: 0 where nothing was traced, or another frame's is all there is. (Flags 8 to 10 are
// what this frame's were kept with. Outside the texture there are zeros.)
float kept(int2 t) {
    float2 k = hit_in[t];
    float d = abs(k.x);
    return (uint)round(k.y) == (flags >> 8 & 7u) && isfinite(d) && d >= 1e-3 ? d : 0.0;
}

// How far away what a pixel reflects is: FAR for a ray that left the scene, 0 where none is known. The sign says only whether
// the title had samples of its own there.
float reflected(uint2 pixel) {
    uint2 size;
    hit_in.GetDimensions(size.x, size.y);
    int2 t = texel_of(pixel, size);
    float d = kept(t);
    if ((flags & 1024u) != 0u) {
        // The view depth of what the mirror shows: the surface's is part of it.
        d = d == 0.0 ? 0.0 : d - abs(planes.y / (depth_in[pixel] * planes.z - planes.x));
        d = isfinite(d) && d >= 1e-3 ? d : 0.0;
    }
    // At an edge a texel for two by two pixels can be of the one that reflects nothing.
    [loop] for (int i = 0; i < 8 && d == 0.0 && (flags & 1024u) == 0u; ++i) {
        d = kept(t + BESIDE[i]);
    }
    // (The title has 10000 for a miss.)
    return d >= 9999.0 ? FAR : d;
}

// The same for what water reflects. Here the title has a miss below 0. Flags 11 and 12 are the turn they were kept in.
float water_reflected(uint2 pixel) {
    uint2 size;
    water_hit_in.GetDimensions(size.x, size.y);
    int2 t = texel_of(pixel, size);
    float d = 0.0;
    [loop] for (int i = -1; i < 8 && d == 0.0; ++i) {
        float2 k = water_hit_in[i < 0 ? t : t + BESIDE[max(i, 0)]];
        if ((uint)round(k.y) == (flags >> 11 & 3u) && isfinite(k.x)) {
            d = k.x;
        }
    }
    return d < 0.0 ? FAR : min(d, FAR);
}

void scene(uint3 id) {
    if ((flags & 8192u) != 0u) {
        color_out[id.xy] = float4(clean(color_in[id.xy].rgb), 1.0);
    }
    if ((flags & 1u) != 0u) {
        hit_out[id.xy] = reflected(id.xy);
    }
    if ((flags & 2u) != 0u) {
        float bias;
        if ((flags & 4u) != 0u) {
            bias = saturate(reactive_in[id.xy]);
        } else {
            bias = spark((int2)id.xy);
        }
        if ((flags & 8u) != 0u) {
            bias = max(bias, saturate(transparency_in[id.xy]));
        }
        reactive_out[id.xy] = bias;
    }
    float4 normal_texel = normals_in[id.xy];
    float3 albedo = albedo_in[id.xy].rgb;
    float3 specular = specular_in[id.xy].rgb;
    if (!any(normal_texel.rgb) && !any(albedo) && !any(specular)) {
        albedo_out[id.xy] = float4(UNWRITTEN, UNWRITTEN, UNWRITTEN, 1.0);
        specular_out[id.xy] = float4(0.0, 0.0, 0.0, 1.0);
        normals_out[id.xy] = float4(0.0, 0.0, 0.0, 0.0);
        return;
    }
#if OCT24
    float3 n = oct24(normal_texel.gba);
#else
    float3 n = normal_texel.rgb;
#endif
    float length_squared = dot(n, n);
    n = length_squared > 1e-12 ? n * rsqrt(length_squared) : float3(0.0, 0.0, 1.0);
    float roughness = saturate(rough_in[id.xy][ROUGH_CHANNEL]);
#if GLOSS
    roughness = 1.0 - roughness;
#endif
#if SPECULAR == 2
    float3 x2 = specular * specular;
    // Match the title's material mask F0 decode: x^2 * (2 - x^2).
    specular = x2 * (2.0 - x2);
#endif
    float n_dot_v = nov;
    if (camera != 0) {
        n_dot_v = dot(n, -view_ray(id.xy));
    }
#if SPECULAR != 0
    specular = EnvBRDFApprox2(specular, roughness * roughness, n_dot_v);
#endif
    albedo_out[id.xy] = float4(albedo, 1.0);
    specular_out[id.xy] = float4(specular, 1.0);
    normals_out[id.xy] = float4(n, told(roughness));
}

// Where water is in front of what the G-buffer holds, its own surface goes to the guides: Ray
// Reconstruction then takes what it reflects for a reflection and cleans it. Water has no colour
// of its own here: all of its light is reflected or comes from below. The larger depth is the
// nearer. Flags 6 and 7 are the turn this frame's water was kept in: another turn's is left.
void water(uint2 pixel) {
    float4 texel = water_in[pixel];
    uint bits = (uint)round(saturate(texel.a) * 255.0);
    uint gloss = bits & 63u;
    float depth = water_depth_in[pixel];
    float behind = depth_in[pixel];
    bool there = bits >> 6 == (flags >> 6 & 3u) && any(texel.rgb) && gloss != 0u && depth > 0.0 && depth <= 1.0;
    if (!there || !(behind >= 0.0 && depth >= behind * 0.999)) {
        return;
    }
    float3 n = normalize(oct24(texel.rgb));
    float roughness = (float)gloss / 63.0;
    float n_dot_v = camera != 0 ? saturate(dot(n, -view_ray(pixel))) : nov;
    albedo_out[pixel] = float4(0.0, 0.0, 0.0, 1.0);
    specular_out[pixel] = float4(EnvBRDFApprox2(float3(0.02, 0.02, 0.02), roughness * roughness, n_dot_v), 1.0);
    normals_out[pixel] = float4(n, told(roughness));
    if ((flags & 1u) != 0u) {
        // Not that of the ground's reflections.
        hit_out[pixel] = (flags & 32u) != 0u ? water_reflected(pixel) : 0.0;
    }
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height) {
        return;
    }
    scene(id);
    if ((flags & 16u) != 0u) {
        water(id.xy);
    }
}

[numthreads(8, 8, 1)]
void keep_water(uint3 id : SV_DispatchThreadID) {
    if (id.x < width && id.y < height) {
        float4 texel = water_in[id.xy];
        uint gloss = (uint)round(saturate(texel.a) * 255.0) & 63u;
        water_out[id.xy] = float4(texel.rgb, (float)((flags & 192u) | gloss) / 255.0);
        water_depth_out[id.xy] = water_depth_in[id.xy];
    }
}

[numthreads(8, 8, 1)]
void keep_hit(uint3 id : SV_DispatchThreadID) {
    if (id.x < width && id.y < height) {
        hit_kept[id.xy] = float2(hit_in[id.xy].x, (float)(flags >> 8));
    }
}
"#;

/// The 32-bit root constants at `b0`.
pub(super) const CONSTANTS: u32 = 20;
/// The table's shader resource views, `t0..t10`, from its start.
const SRVS: u32 = 12;
/// The table's unordered access views, `u0..u8`, after the SRVs: the [`GUIDES`], then the kept
/// water's depth and surface ([`super::water`]), the kept distances ([`super::hit`]) and the
/// picture itself ([`Guide::Color`]).
const UAVS: u32 = 9;

/// The root table's ranges, as [`Table`] fills a slot.
fn ranges() -> [D3D12_DESCRIPTOR_RANGE; 2] {
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: at,
    };
    [
        range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, SRVS, 0),
        range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, UAVS, SRVS),
    ]
}

/// Root parameter 0: the constants; 1: the table over `ranges`.
fn params(ranges: &[D3D12_DESCRIPTOR_RANGE; 2]) -> [D3D12_ROOT_PARAMETER; 2] {
    [
        crate::host::root_param_constants(0, CONSTANTS),
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: ranges.len() as u32,
                    pDescriptorRanges: ranges.as_ptr(),
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
    ]
}

pub(super) fn root_signature(device: &ID3D12Device) -> windows::core::Result<ID3D12RootSignature> {
    let ranges = ranges();
    crate::host::root_signature_from_params(device, &params(&ranges))
}

pub(super) struct Made {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    /// The shader's `keep_water`, or why there is none: the guides do without the water then.
    keep: Result<ID3D12PipelineState, String>,
    /// The same for the distances of reflections: its `keep_hit`.
    keep_hit: Result<ID3D12PipelineState, String>,
}

unsafe impl Send for Made {}
unsafe impl Sync for Made {}

impl Made {
    fn new(device: &ID3D12Device, kinds: Kinds) -> Result<Made, String> {
        let source = format!("{}{SOURCE}", kinds.defines());
        let root = root_signature(device).map_err(|e| format!("root signature: {e}"))?;
        let pipeline = |entry| stage(device, &root, &source, entry);
        let pso = pipeline(windows::core::s!("main"))?;
        let (keep, keep_hit) = (pipeline(windows::core::s!("keep_water")), pipeline(windows::core::s!("keep_hit")));
        Ok(Made { root, pso, keep, keep_hit })
    }
}

/// `entry` of `source` as a stage for `root`.
pub(super) fn stage(device: &ID3D12Device, root: &ID3D12RootSignature, source: &str, entry: windows::core::PCSTR) -> Result<ID3D12PipelineState, String> {
    let code = crate::host::compile(source, entry, windows::core::s!("cs_5_1")).map_err(|e| format!("HLSL compile: {e}"))?;
    // SAFETY: valid compiled DXBC blob; the root signature is live.
    unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        })
    }
    .map_err(|e| format!("CreateComputePipelineState: {e}"))
}

/// Something made once on a thread of its own, for callers that must not
/// wait for it. The conversion pass is first asked for on one of the title's
/// threads, and the driver can take longer to make its pipeline than the
/// title's watchdog (30 s) allows.
pub(super) struct Behind<T> {
    asked: AtomicBool,
    made: OnceLock<Result<T, String>>,
}

impl<T: Send + Sync + 'static> Behind<T> {
    pub(super) const fn new() -> Behind<T> {
        Behind { asked: AtomicBool::new(false), made: OnceLock::new() }
    }

    /// What `make` made, or why it failed (a panic is a failure too); `None`
    /// until it is done. The first call starts it, and no call waits for it.
    pub(super) fn get(&'static self, make: impl FnOnce() -> Result<T, String> + Send + 'static) -> Option<&'static Result<T, String>> {
        if let Some(made) = self.made.get() {
            return Some(made);
        }
        if !self.asked.swap(true, Ordering::Relaxed)
            && let Err(e) = crate::pipeline::worker_builder()
                .name("larp-rr-convert".into())
                .spawn(move || {
                    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(make));
                    _ = self.made.set(made.unwrap_or_else(|_| Err("panicked while being made".to_owned())));
                })
        {
            _ = self.made.set(Err(format!("no thread to make it on: {e}")));
        }
        None
    }
}

/// The pass for `kinds`. An error until it is made, so DLSS SR upscales
/// meanwhile ([`super::gather`]).
fn made(device: &ID3D12Device, kinds: Kinds) -> Result<&'static Made, String> {
    static MADE: Behind<(Kinds, Made)> = Behind::new();
    let device = device.clone();
    let entry = MADE.get(move || {
        let res = Made::new(&device, kinds).map(|m| (kinds, m));
        match &res {
            Ok(_) => tracing::info!(?kinds, "Ray Reconstruction: G-buffer conversion pass ready"),
            Err(why) => tracing::warn!("Ray Reconstruction: conversion pass failed: {why}"),
        }
        res
    });
    match entry {
        None => Err("G-buffer conversion pass still being made".to_owned()),
        Some(Ok((k, m))) if *k == kinds => Ok(m),
        Some(Ok((k, _))) => Err(format!("compiled for {k:?}, asked for {kinds:?}")),
        Some(Err(why)) => Err(why.clone()),
    }
}

/// As [`made`], for the G-buffer the run is set to.
pub(super) fn made_for_map(device: &ID3D12Device) -> Result<&'static Made, String> {
    match super::map() {
        Some(Ok(map)) if map.converts() => made(device, Kinds::of(map)),
        _ => Err("the G-buffer is not converted".to_owned()),
    }
}

pub(super) struct Input<'a> {
    pub texture: &'a ID3D12Resource,
    pub view_format: u32,
}

/// The turns of kept water the shader tells apart: the two bits of alpha the roughness leaves.
pub(super) const TURNS: u32 = 4;

/// The kept water ([`super::water`]) and the scene it stands in, as the pass reads them.
pub(super) struct Water {
    pub surface: ID3D12Resource,
    pub depth: ID3D12Resource,
    /// The turn they were kept in, below [`TURNS`].
    pub turn: u32,
    pub scene_depth: (ID3D12Resource, DXGI_FORMAT),
    /// How far its reflections reach ([`super::hit`]), and the turn that was kept in.
    pub hit: Option<(ID3D12Resource, u32)>,
}

/// In what is kept beside a distance, over the turn: it is the view depth of what a mirror shows.
pub(super) const MIRROR: u32 = TURNS;

/// The kept distances of the reflections ([`super::hit`]), as the pass reads them.
pub(super) struct Hit {
    pub texture: ID3D12Resource,
    /// The turn they were kept in, below [`TURNS`].
    pub turn: u32,
    /// Where they are the view depths of what mirrors show: the scene's depth, and its planes ([`planes`]).
    pub mirror: Option<((ID3D12Resource, DXGI_FORMAT), [f32; 3])>,
}

impl Hit {
    fn kept_with(&self) -> u32 {
        self.turn | if self.mirror.is_some() { MIRROR } else { 0 }
    }
}

/// What a depth buffer's numbers follow from, of the matrix from view to clip (vectors are rows): a view depth of `z` is
/// at `(z * p[0] + p[1]) / (z * p[2])`.
pub(super) fn planes(to_clip: &[[f32; 4]; 4]) -> Option<[f32; 3]> {
    let p = [to_clip[2][2], to_clip[3][2], to_clip[2][3]];
    (p.iter().all(|n| n.is_finite()) && p[1] != 0.0 && p[2] != 0.0).then_some(p)
}

pub(super) fn view_format(input: &Input<'_>) -> DXGI_FORMAT {
    // SAFETY: live D3D12 resource.
    let own = unsafe { input.texture.GetDesc() }.Format;
    if super::typeless(own.0 as u32) { DXGI_FORMAT(input.view_format as i32) } else { own }
}

/// A ring slot holds the entire descriptor table.
const VIEWS: u32 = SRVS + UAVS;
/// The slots of views the ring starts with: a slot is taken each
/// conversion and free again once the list that named it has run, so a
/// slot per frame the card may still be on, with room to spare.
const RING_SLOTS: usize = 6;
/// The most slots a ring grows to; past it a conversion's views take a
/// heap of their own, as each frame's did before the ring.
const RING_MOST: usize = 48;

/// A shader-visible heap of views kept for the run, in slots of [`VIEWS`]:
/// a slot's token is held by the list that names its views
/// ([`HostList::hold`]) until the list has run and is reset, so a slot whose
/// token the ring alone holds is read by nothing on the card and may be
/// written again.
struct Ring<H> {
    heap: H,
    tokens: Vec<Arc<()>>,
    next: usize,
}

impl<H> Ring<H> {
    fn new(heap: H, slots: usize) -> Ring<H> {
        Ring { heap, tokens: (0..slots).map(|_| Arc::new(())).collect(), next: 0 }
    }

    /// The next slot no list holds, in turn from the one after the last
    /// taken, with its token.
    fn take(&mut self) -> Option<(usize, Arc<()>)> {
        let len = self.tokens.len();
        let slot = (0..len).map(|i| (self.next + i) % len).find(|&s| Arc::strong_count(&self.tokens[s]) == 1)?;
        // The list's release of the token (after its run) before our
        // writes to the slot's views.
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        self.next = (slot + 1) % len;
        Some((slot, self.tokens[slot].clone()))
    }
}

/// The descriptors of a ring of `slots` slots.
fn ring_descriptors(slots: usize) -> u32 {
    VIEWS * slots as u32
}

/// Where slot `slot`'s views start in the heap, for descriptors `step`
/// bytes apart.
fn slot_offset(slot: usize, step: usize) -> usize {
    slot * VIEWS as usize * step
}

/// A slot of `ring`: its heap, its index and its token. With every slot
/// held the ring grows to twice its slots in a new heap made by `make`
/// (the lists holding the old heap's slots keep that heap alive); `None`
/// past [`RING_MOST`].
fn ring_slot<H: Clone, E>(
    ring: &mut Option<Ring<H>>,
    make: impl FnOnce(usize) -> Result<H, E>,
) -> Result<Option<(H, usize, Arc<()>)>, E> {
    if let Some(r) = ring.as_mut()
        && let Some((slot, token)) = r.take()
    {
        return Ok(Some((r.heap.clone(), slot, token)));
    }
    let slots = ring.as_ref().map_or(RING_SLOTS, |r| r.tokens.len() * 2);
    if slots > RING_MOST {
        return Ok(None);
    }
    let r = ring.insert(Ring::new(make(slots)?, slots));
    Ok(r.take().map(|(slot, token)| (r.heap.clone(), slot, token)))
}

struct HeldRing(Option<Ring<ID3D12DescriptorHeap>>);
// SAFETY: a D3D12 descriptor heap is free-threaded; reached under `RING`'s lock.
unsafe impl Send for HeldRing {}
static RING: Mutex<HeldRing> = Mutex::new(HeldRing(None));

fn view_heap(device: &ID3D12Device, descriptors: u32) -> windows::core::Result<ID3D12DescriptorHeap> {
    // SAFETY: plain creation of a shader-visible heap.
    unsafe {
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: descriptors,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        })
    }
}

/// The heap and slot this conversion writes its views to: a slot of the
/// ring, held by `list` until it has run.
fn views_slot(list: &HostList, device: &ID3D12Device) -> windows::core::Result<(ID3D12DescriptorHeap, usize)> {
    let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    let mut grown = None;
    let taken = ring_slot(&mut ring.0, |slots| {
        grown = Some(slots);
        view_heap(device, ring_descriptors(slots))
    })?;
    if let Some(slots) = grown {
        tracing::info!(slots, "Ray Reconstruction: a ring of {} guide views made", ring_descriptors(slots));
    }
    if let Some((heap, slot, token)) = taken {
        list.hold(Box::new(token));
        return Ok((heap, slot));
    }
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tracing::warn!("Ray Reconstruction: all {RING_MOST} guide view slots are held by lists; a heap of their own (said once)");
    }
    Ok((view_heap(device, VIEWS)?, 0))
}

/// The conversion's outputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guide {
    Albedo,
    Specular,
    Normals,
    Hit,
    Reactive,
    /// The picture without the values no light has, for raw reflections: a ray's own colour can
    /// be none.
    Color,
}

impl Guide {
    fn format(self) -> DXGI_FORMAT {
        match self {
            Guide::Albedo | Guide::Specular | Guide::Normals | Guide::Color => FORMAT,
            Guide::Hit => HIT_FORMAT,
            Guide::Reactive => REACTIVE_FORMAT,
        }
    }
}

/// The targets made for one render size: the three guides always, the hit
/// distance and the reactive mask from the first frame that has their
/// input, then kept while the size holds (an input that comes and goes
/// makes nothing again).
struct Targets<T> {
    size: [u32; 2],
    guides: [T; 3],
    hit: Option<T>,
    reactive: Option<T>,
    color: Option<T>,
}

/// A conversion's outputs: the hit distance and the reactive mask or the picture only
/// where their input is.
pub(super) struct Outputs<T = ID3D12Resource> {
    pub albedo: T,
    pub specular: T,
    pub normals: T,
    pub hit: Option<T>,
    pub reactive: Option<T>,
    pub color: Option<T>,
}

/// This frame's targets from `held`, made with `make` where the size
/// changed or an output `want`ed (hit distance, reactive mask, picture) has none.
fn fill<T: Clone, E>(
    held: &mut Option<Targets<T>>,
    size: [u32; 2],
    want: [bool; 3],
    mut make: impl FnMut(Guide) -> Result<T, E>,
) -> Result<Outputs<T>, E> {
    // The old size's go first: the card need not hold both sizes at once.
    let t = match held.take().filter(|t| t.size == size) {
        Some(t) => held.insert(t),
        None => {
            let guides = [make(Guide::Albedo)?, make(Guide::Specular)?, make(Guide::Normals)?];
            held.insert(Targets { size, guides, hit: None, reactive: None, color: None })
        }
    };
    if want[0] && t.hit.is_none() {
        t.hit = Some(make(Guide::Hit)?);
    }
    if want[1] && t.reactive.is_none() {
        t.reactive = Some(make(Guide::Reactive)?);
    }
    if want[2] && t.color.is_none() {
        t.color = Some(make(Guide::Color)?);
    }
    let [albedo, specular, normals] = t.guides.clone();
    Ok(Outputs {
        albedo,
        specular,
        normals,
        hit: t.hit.clone().filter(|_| want[0]),
        reactive: t.reactive.clone().filter(|_| want[1]),
        color: t.color.clone().filter(|_| want[2]),
    })
}

struct HeldTargets(Option<Targets<ID3D12Resource>>);
// SAFETY: D3D12 resources are free-threaded; reached under `TARGETS`' lock.
unsafe impl Send for HeldTargets {}
static TARGETS: Mutex<HeldTargets> = Mutex::new(HeldTargets(None));

pub(super) fn release_targets() {
    let targets = TARGETS.lock().unwrap_or_else(|e| e.into_inner()).0.take();
    drop(targets);
    // Lists that still name the ring's heap keep it.
    let ring = RING.lock().unwrap_or_else(|e| e.into_inner()).0.take();
    drop(ring);
}

const DEFAULT_HEAP: D3D12_HEAP_PROPERTIES = D3D12_HEAP_PROPERTIES {
    Type: D3D12_HEAP_TYPE_DEFAULT,
    CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_UNKNOWN,
    MemoryPoolPreference: D3D12_MEMORY_POOL_UNKNOWN,
    CreationNodeMask: 0,
    VisibleNodeMask: 0,
};

/// A texture of the guides' or for them, counted in the memory account until it is destroyed.
pub(super) fn create_texture(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> windows::core::Result<ID3D12Resource> {
    let mut texture: Option<ID3D12Resource> = None;
    // SAFETY: committed texture created in `D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE` (`LAYOUT_SHADER_RESOURCE`).
    unsafe {
        device.CreateCommittedResource(
            &DEFAULT_HEAP,
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(size[0]),
                Height: size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
            None,
            &mut texture,
        )?;
    }
    let texture = texture.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    crate::hostmem::committed(crate::hostmem::Pool::RayReconstruction, &DEFAULT_HEAP, &texture);
    Ok(texture)
}

fn targets(device: &ID3D12Device, size: [u32; 2], want: [bool; 3]) -> Result<Outputs, String> {
    let mut held = TARGETS.lock().unwrap_or_else(|e| e.into_inner());
    fill(&mut held.0, size, want, |guide| {
        let made = create_texture(device, size, guide.format());
        if made.is_ok() {
            tracing::info!(?size, ?guide, "Ray Reconstruction: guide texture made");
        }
        made
    })
    .map_err(|e| format!("failed creating {}x{} RR guide textures: {e}", size[0], size[1]))
}

/// A slot of views to fill, in the order of the root table.
pub(super) struct Table {
    device: ID3D12Device,
    pub(super) heap: ID3D12DescriptorHeap,
    start: usize,
    step: usize,
    pub(super) gpu: D3D12_GPU_DESCRIPTOR_HANDLE,
}

impl Table {
    pub(super) fn new(list: &HostList, device: &ID3D12Device) -> windows::core::Result<Table> {
        let (heap, slot) = views_slot(list, device)?;
        // SAFETY: plain reads of a live heap's places.
        let (step, cpu, gpu) = unsafe {
            (
                device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize,
                heap.GetCPUDescriptorHandleForHeapStart().ptr,
                heap.GetGPUDescriptorHandleForHeapStart().ptr,
            )
        };
        let offset = slot_offset(slot, step);
        Ok(Table { device: device.clone(), heap, start: cpu + offset, step, gpu: D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu + offset as u64 } })
    }

    fn at(&self, view: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        debug_assert!(view < VIEWS);
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.start + view as usize * self.step }
    }

    /// `t<register>`, a null view for no texture.
    pub(super) fn srv(&self, register: u32, texture: Option<&ID3D12Resource>, format: DXGI_FORMAT) {
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        };
        // SAFETY: a view of a live resource into a slot no list on the card names ([`Ring`]).
        unsafe { self.device.CreateShaderResourceView(texture, Some(&desc), self.at(register)) };
    }

    /// `t<register>`, a texture as `desc` describes it (none: as it is).
    pub(super) fn seen(&self, register: u32, texture: &ID3D12Resource, desc: Option<&D3D12_SHADER_RESOURCE_VIEW_DESC>) {
        // SAFETY: as in `srv`.
        unsafe { self.device.CreateShaderResourceView(texture, desc.map(std::ptr::from_ref), self.at(register)) };
    }

    /// `t<register>`, the `len` bytes at `offset` of a buffer. A view of bytes begins at a multiple of 16: how far into it they are.
    pub(super) fn bytes(&self, register: u32, buffer: &ID3D12Resource, offset: u64, len: u32) -> u32 {
        let within = (offset % 16) as u32;
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    FirstElement: (offset - u64::from(within)) / 4,
                    NumElements: (within + len) / 4,
                    StructureByteStride: 0,
                    Flags: D3D12_BUFFER_SRV_FLAG_RAW,
                },
            },
        };
        // SAFETY: as in `srv`.
        unsafe { self.device.CreateShaderResourceView(buffer, Some(&desc), self.at(register)) };
        within
    }

    /// `u<register>`, a null view for no texture (the shader's writes to it go nowhere).
    pub(super) fn uav(&self, register: u32, texture: Option<&ID3D12Resource>, format: DXGI_FORMAT) {
        let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV::default() },
        };
        // SAFETY: as in `srv`.
        unsafe { self.device.CreateUnorderedAccessView(texture, None, Some(&desc), self.at(SRVS + register)) };
    }
}

/// Fills the conversion's views, a null one for each input and output this frame has not.
#[allow(clippy::too_many_arguments)]
fn make_views(
    table: &Table,
    inputs: &[Input<'_>; 4],
    hit: Option<&Hit>,
    color: Option<&ID3D12Resource>,
    masks: &crate::dlss::RrMasks,
    water: Option<&Water>,
    outputs: &[Option<&ID3D12Resource>; 5],
    picture: Option<&ID3D12Resource>,
) {
    // SAFETY: live resources.
    let own = |t: Option<&ID3D12Resource>, or| t.map_or(or, |t| unsafe { t.GetDesc() }.Format);
    for (i, input) in (0..).zip(inputs) {
        table.srv(i, Some(input.texture), view_format(input));
    }
    table.srv(4, hit.map(|h| &h.texture), super::hit::KEPT);
    table.srv(5, color, own(color, FORMAT));
    for (i, mask) in (6..).zip(masks) {
        let (resource, format) = mask.as_ref().map_or((None, REACTIVE_FORMAT), |(r, f)| (Some(r), *f));
        table.srv(i, resource, format);
    }
    table.srv(8, water.map(|w| &w.surface), super::water::SURFACE);
    table.srv(9, water.map(|w| &w.depth), super::water::DEPTH);
    // (The upscaling's own depth, whichever asks for it.)
    let scene = water.map(|w| &w.scene_depth).or_else(|| hit.and_then(|h| h.mirror.as_ref()).map(|(depth, _)| depth));
    table.srv(10, scene.map(|(depth, _)| depth), scene.map_or(super::water::DEPTH, |(_, view)| *view));
    table.srv(11, water.and_then(|w| w.hit.as_ref()).map(|(texture, _)| texture), super::hit::KEPT);
    for (i, (output, guide)) in (0..).zip(outputs.iter().zip(GUIDES)) {
        table.uav(i, *output, guide.format());
    }
    table.uav(5, None, super::water::DEPTH);
    table.uav(6, None, super::water::SURFACE);
    table.uav(7, None, super::hit::KEPT);
    table.uav(8, picture, FORMAT);
}

/// The outputs in the order of the shader's `u0..u4`.
const GUIDES: [Guide; 5] = [Guide::Albedo, Guide::Specular, Guide::Normals, Guide::Hit, Guide::Reactive];

/// What a conversion has besides the G-buffer.
#[derive(Clone, Copy, Debug, Default)]
struct Has {
    /// What the distances were kept with ([`Hit::kept_with`]).
    hit: Option<u32>,
    reactive: bool,
    masks: [bool; 2],
    /// The turn the water was kept in.
    water: Option<u32>,
    /// The turn its distances were.
    water_hit: Option<u32>,
    /// The picture is written too.
    color: bool,
}

impl Has {
    fn flags(self) -> u32 {
        let Has { hit, reactive, masks, water, water_hit, color } = self;
        let kept = water.unwrap_or(0) | hit.unwrap_or(0) << 2 | water_hit.unwrap_or(0) << 5 | u32::from(color) << 7;
        [hit.is_some(), reactive, reactive && masks[0], reactive && masks[1], water.is_some(), water_hit.is_some()]
            .into_iter()
            .rev()
            .fold(kept, |flags, bit| flags << 1 | u32::from(bit))
    }
}

/// Beyond what [`Has::flags`] sets: the shader's `told`.
const CRISP: u32 = 1 << 14;

fn constants(render: [u32; 2], view: Option<super::View>, has: Has) -> [u32; CONSTANTS as usize] {
    let camera = view.filter(|v| v.scale[0] > 0.0 && v.scale[1] > 0.0);
    let mut words = [0; CONSTANTS as usize];
    words[..4].copy_from_slice(&[render[0], render[1], NOV.to_bits(), u32::from(camera.is_some())]);
    words[15] = has.flags();
    if let Some(v) = camera {
        for (row, axis) in v.view_to_world.iter().take(3).enumerate() {
            words[4 + row * 4..7 + row * 4].copy_from_slice(&[axis[0], axis[1], axis[2]].map(f32::to_bits));
        }
        (words[7], words[11]) = (v.scale[0].to_bits(), v.scale[1].to_bits());
    }
    words
}

/// Records `pso` over `size` pixels with `table`, the textures of ours it `writes` made writable
/// for it and readable again after.
fn run(
    list: &HostList,
    (root, pso): (&ID3D12RootSignature, &ID3D12PipelineState),
    table: &Table,
    words: &[u32; CONSTANTS as usize],
    writes: &[&ID3D12Resource],
) {
    for texture in writes {
        list.keep(*texture);
    }
    list.keep(&table.heap);
    let (to_uav, to_srv): (SmallVec<[Texture; 6]>, SmallVec<[Texture; 6]>) =
        writes.iter().map(|t| srv_to_uav_around(t)).map(|[to_uav, to_srv]| (to_uav, to_srv)).unzip();
    list.note_gpu_work();
    // The title's transitions to what this pass reads go first.
    list.flush_pending_barriers();
    record_textures(&list.list, &to_uav);
    // SAFETY: open command list, the ring's shader-visible heap & compiled root signature/PSO.
    unsafe {
        list.list.SetDescriptorHeaps(&[Some(table.heap.clone())]);
        list.list.SetComputeRootSignature(root);
        list.list.SetPipelineState(pso);
        list.list.SetComputeRoot32BitConstants(0, CONSTANTS, words.as_ptr().cast(), 0);
        list.list.SetComputeRootDescriptorTable(1, table.gpu);
        list.list.Dispatch(words[0].div_ceil(GROUP), words[1].div_ceil(GROUP), 1);
    }
    record_textures(&list.list, &to_srv);
}

/// Copies the title's water surface and depth to ours ([`super::water`]), both of `size`, marked
/// as of `turn`.
pub(super) fn record_keep(
    list: &HostList,
    device: &ID3D12Device,
    made: &Made,
    size: [u32; 2],
    turn: u32,
    from: [(&ID3D12Resource, DXGI_FORMAT); 2],
    [surface, depth]: [&ID3D12Resource; 2],
) -> Result<(), String> {
    let pso = made.keep.as_ref().map_err(String::clone)?;
    let table = Table::new(list, device).map_err(|e| format!("no views for it: {e}"))?;
    for (register, (texture, view)) in (8..).zip(from) {
        list.keep(texture);
        table.srv(register, Some(texture), view);
    }
    table.uav(5, Some(depth), super::water::DEPTH);
    table.uav(6, Some(surface), super::water::SURFACE);
    let words = constants(size, None, Has { water: Some(turn), ..Has::default() });
    run(list, (&made.root, pso), &table, &words, &[depth, surface]);
    Ok(())
}

/// Copies the title's distances of the reflections to ours ([`super::hit`]), both of `size`, marked as of `turn`.
#[allow(clippy::too_many_arguments)]
pub(super) fn record_keep_hit(
    list: &HostList,
    device: &ID3D12Device,
    made: &Made,
    size: [u32; 2],
    turn: u32,
    mirror: bool,
    from: (&ID3D12Resource, DXGI_FORMAT),
    to: &ID3D12Resource,
) -> Result<(), String> {
    let pso = made.keep_hit.as_ref().map_err(String::clone)?;
    let table = Table::new(list, device).map_err(|e| format!("no views for it: {e}"))?;
    list.keep(from.0);
    table.srv(4, Some(from.0), from.1);
    table.uav(7, Some(to), super::hit::KEPT);
    let words = constants(size, None, Has { hit: Some(turn | if mirror { MIRROR } else { 0 }), ..Has::default() });
    run(list, (&made.root, pso), &table, &words, &[to]);
    Ok(())
}

/// The picture as it goes to the upscaler, and what is made of it.
#[derive(Clone, Copy)]
pub(super) enum Picture<'a> {
    /// The mask of pixels whose earlier frames count for less: the title's own masks, or lone sparks.
    Mask(&'a ID3D12Resource),
    /// The picture again, without the values no light has, and no mask: a mask would keep the noise of raw reflections.
    Clean(&'a ID3D12Resource),
}

#[allow(clippy::too_many_arguments)]
pub(super) fn record(
    list: &HostList,
    render: [u32; 2],
    kinds: Kinds,
    inputs: &[Input<'_>; 4],
    hit: Option<&Hit>,
    picture: Option<Picture<'_>>,
    view: Option<super::View>,
    water: Option<&Water>,
) -> Result<Outputs, String> {
    let Some(host) = crate::host::host() else {
        return Err("host device unavailable".to_owned());
    };
    let made = made(&host.device, kinds)?;
    let [mask, clean] = [matches!(picture, Some(Picture::Mask(_))), matches!(picture, Some(Picture::Clean(_)))];
    let color = picture.map(|p| match p {
        Picture::Mask(color) | Picture::Clean(color) => color,
    });
    let outputs = targets(&host.device, render, [hit.is_some(), mask, clean])?;
    let present = [Some(&outputs.albedo), Some(&outputs.specular), Some(&outputs.normals), outputs.hit.as_ref(), outputs.reactive.as_ref()];
    let table = Table::new(list, &host.device).map_err(|e| format!("failed creating RR guide descriptor heap: {e}"))?;
    let masks = crate::dlss::take_rr_masks();
    make_views(&table, inputs, hit, color, &masks, water, &present, outputs.color.as_ref());
    for (texture, _) in masks.iter().flatten() {
        list.keep(texture);
    }
    let water_hit = water.and_then(|w| w.hit.as_ref());
    for texture in water.iter().flat_map(|w| [&w.surface, &w.depth]).chain(hit.map(|h| &h.texture)).chain(water_hit.map(|(t, _)| t)) {
        list.keep(texture);
    }
    let has = Has {
        hit: hit.map(Hit::kept_with),
        reactive: mask,
        masks: masks.each_ref().map(Option::is_some),
        water: water.map(|w| w.turn),
        water_hit: water_hit.map(|(_, turn)| *turn),
        color: clean,
    };
    let writes: SmallVec<[&ID3D12Resource; 6]> = present.into_iter().flatten().chain(&outputs.color).collect();
    let mut words = constants(render, view, has);
    words[15] |= u32::from(super::crisp()) * CRISP;
    if let Some((_, planes)) = hit.and_then(|h| h.mirror.as_ref()) {
        words[16..19].copy_from_slice(&planes.map(f32::to_bits));
    }
    run(list, (&made.root, &made.pso), &table, &words, &writes);
    drop(writes);
    Ok(outputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_conversion_pass_is_made_behind_and_never_waited_for() {
        use std::sync::mpsc;
        use std::time::Duration;
        static SLOT: Behind<u32> = Behind::new();
        let (release, held) = mpsc::channel::<()>();
        let (done, finished) = mpsc::channel();
        // A driver that answers only once the caller has gone on: a caller
        // that waited for it would time out here.
        let first = SLOT.get(move || {
            done.send(held.recv_timeout(Duration::from_secs(5)).is_ok()).unwrap();
            Ok(7)
        });
        assert!(first.is_none(), "nothing is made yet");
        // Asked again meanwhile: not made twice, not waited for.
        assert!(SLOT.get(|| panic!("made twice")).is_none());
        release.send(()).unwrap();
        assert!(finished.recv().unwrap(), "the first caller waited for the pass");
        assert_eq!(SLOT.made.wait(), &Ok(7));
        assert_eq!(SLOT.get(|| panic!("made twice")), Some(&Ok(7)));

        // A failure is kept, not tried again every frame.
        static FAILED: Behind<u32> = Behind::new();
        assert!(FAILED.get(|| Err("refused".to_owned())).is_none());
        assert_eq!(FAILED.made.wait(), &Err("refused".to_owned()));
        assert_eq!(FAILED.get(|| panic!("made twice")), Some(&Err("refused".to_owned())));

        // A panic is told like a failure, not left "still being made".
        static PANICKED: Behind<u32> = Behind::new();
        assert!(PANICKED.get(|| panic!("on purpose")).is_none());
        assert_eq!(PANICKED.made.wait(), &Err("panicked while being made".to_owned()));
    }

    #[test]
    fn convert_hlsl_compiles_for_default_kinds() {
        let map = Map::parse(super::super::BUILT_IN).unwrap();
        let source = format!("{}{SOURCE}", Kinds::of(&map).defines());
        for entry in [windows::core::s!("main"), windows::core::s!("keep_water"), windows::core::s!("keep_hit")] {
            let code = crate::host::compile(&source, entry, windows::core::s!("cs_5_1"))
                .expect("RR convert HLSL must compile under FXC cs_5_1");
            assert!(!code.is_empty());
        }
    }

    #[test]
    fn root_signature_is_made_in_code_and_matches_the_shader() {
        // Wine's vkd3d-shader compiler drops an embedded root signature, so
        // the shader must not depend on one.
        assert!(!SOURCE.contains("RootSignature"));
        for t in 0..SRVS {
            assert_eq!(SOURCE.matches(&format!("register(t{t})")).count(), 1, "t{t}");
        }
        assert!(!SOURCE.contains(&format!("register(t{SRVS})")));
        for u in 0..UAVS {
            assert_eq!(SOURCE.matches(&format!("register(u{u})")).count(), 1, "u{u}");
        }
        assert!(!SOURCE.contains(&format!("register(u{UAVS})")));
        assert_eq!(GUIDES.len() + 4, UAVS as usize, "the guides, the kept water's depth and surface, the kept distances, the picture");

        // The table as `Table` fills a slot: the SRVs, then the UAVs.
        let ranges = ranges();
        let laid = |r: &D3D12_DESCRIPTOR_RANGE| (r.RangeType, r.NumDescriptors, r.OffsetInDescriptorsFromTableStart);
        assert_eq!(laid(&ranges[0]), (D3D12_DESCRIPTOR_RANGE_TYPE_SRV, SRVS, 0));
        assert_eq!(laid(&ranges[1]), (D3D12_DESCRIPTOR_RANGE_TYPE_UAV, UAVS, SRVS));
        assert!(ranges.iter().all(|r| r.BaseShaderRegister == 0 && r.RegisterSpace == 0));

        let params = params(&ranges);
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            ..Default::default()
        };
        let mut blob = None;
        // SAFETY: `desc` points at the live `params` and `ranges`.
        unsafe { D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None) }
            .expect("the RR convert root signature serializes");
        assert!(blob.is_some());
    }

    /// The body of the first block in [`SOURCE`] opened by `header`, braces matched.
    fn block_after(header: &str) -> &'static str {
        let start = SOURCE.find(header).unwrap_or_else(|| panic!("no `{header}` in the shader")) + header.len();
        let mut depth = 1;
        for (i, c) in SOURCE[start..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' if depth == 1 => return &SOURCE[start..start + i],
                '}' => depth -= 1,
                _ => {}
            }
        }
        panic!("`{header}` block never closes")
    }

    #[test]
    fn optional_guides_are_written_only_when_their_input_is_there() {
        // A frame without the input binds a null view for the optional target:
        // the shader writes it only under its flag.
        for (flag, write) in [
            ("if ((flags & 1u) != 0u) {", "hit_out[id.xy] ="),
            ("if ((flags & 2u) != 0u) {", "reactive_out[id.xy] ="),
            ("if ((flags & 8192u) != 0u) {", "color_out[id.xy] ="),
        ] {
            assert_eq!(SOURCE.matches(write).count(), 1, "`{write}` once in the shader");
            assert!(block_after(flag).contains(write), "`{write}` sits under `{flag}`");
        }
    }

    #[test]
    fn mask_combine_uses_independent_inputs_only_with_a_reactive_output() {
        for (masks, flags) in [([false, false], 2), ([true, false], 6), ([false, true], 10), ([true, true], 14)] {
            let flags_of = |has| constants([1280, 720], None, has)[15];
            assert_eq!(flags_of(Has { reactive: true, masks, ..Has::default() }), flags);
            assert_eq!(flags_of(Has { hit: Some(0), masks, ..Has::default() }), 1);
            assert_eq!(flags_of(Has { hit: Some(0), reactive: true, masks, water: Some(2), ..Has::default() }), flags + 17 + (2 << 6));
            // The distances' turn and what they are stand over the water's.
            let all = Has { hit: Some(3 | MIRROR), reactive: true, masks, water: Some(3), water_hit: Some(2), color: true };
            assert_eq!(flags_of(all), flags + 17 + 32 + (3 << 6) + (7 << 8) + (2 << 11) + 8192);
        }
        assert_eq!(Has { water: Some(0), ..Has::default() }.flags(), 16);
        let all = Has { hit: Some(7), reactive: true, masks: [true; 2], water: Some(3), water_hit: Some(3), color: true };
        assert_eq!(all.flags() & CRISP, 0);
        assert!(SOURCE.contains(&format!("(flags & {CRISP}u) != 0u ? roughness * lerp(0.5, 1.0")));
        assert_eq!(SOURCE.matches("told(roughness));").count(), 2, "the scene and the water");
    }

    /// Waits for the pass, which is made on a thread of its own.
    fn ready(device: &ID3D12Device, kinds: Kinds) -> &'static Made {
        loop {
            match made(device, kinds) {
                Ok(made) => return made,
                Err(why) => assert!(why.contains("still being made"), "{why}"),
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// A finite half float.
    fn half(bits: u16) -> f32 {
        let (exponent, fraction) = (i32::from(bits >> 10 & 31), f32::from(bits & 1023));
        let size = if exponent == 0 { fraction * 2f32.powi(-24) } else { (1.0 + fraction / 1024.0) * 2f32.powi(exponent - 15) };
        if bits >> 15 == 0 { size } else { -size }
    }

    const ROW: usize = 8;

    /// Fills the 8x1 (or 1x1) `texture` at rest with `pixels`.
    fn upload(list: &HostList, device: &ID3D12Device, texture: &ID3D12Resource, pixels: &[u8]) {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
        let mut desc = crate::poolheap::buffer_desc(256);
        desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let mut buffer: Option<ID3D12Resource> = None;
        let rest = D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE;
        // SAFETY: a mapped buffer of 256 bytes, one row of at most eight pixels, and live resources.
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut buffer).unwrap();
            let buffer = buffer.unwrap();
            let mut at = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut at)).unwrap();
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), at.cast(), pixels.len());
            buffer.Unmap(0, None);
            let mut placed = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            device.GetCopyableFootprints(&texture.GetDesc(), 0, 1, 0, Some(&mut placed), None, None, None);
            list.keep(&buffer);
            list.list.ResourceBarrier(&[crate::host::transition(texture, rest, D3D12_RESOURCE_STATE_COPY_DEST)]);
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffer),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: placed },
            };
            list.list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.list.ResourceBarrier(&[crate::host::transition(texture, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
        }
    }

    /// The first component of each pixel of the first row of `texture` at rest, once the list ran.
    fn copied(list: &HostList, device: &ID3D12Device, texture: &ID3D12Resource) -> ID3D12Resource {
        let rest = D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE;
        // SAFETY: an open list and a live texture.
        unsafe { list.list.ResourceBarrier(&[crate::host::transition(texture, rest, D3D12_RESOURCE_STATE_COPY_SOURCE)]) };
        let (buffer, _) = crate::capture::read_back(device, &list.list, texture).unwrap();
        // SAFETY: as above.
        unsafe { list.list.ResourceBarrier(&[crate::host::transition(texture, D3D12_RESOURCE_STATE_COPY_SOURCE, rest)]) };
        buffer
    }

    fn first_of(buffer: &ID3D12Resource, pixel: usize) -> [f32; ROW] {
        let mut at = std::ptr::null_mut();
        // SAFETY: a read-back buffer that holds a row of eight pixels of `pixel` bytes.
        unsafe {
            buffer.Map(0, None, Some(&mut at)).unwrap();
            std::array::from_fn(|x| half(at.cast::<u8>().add(x * pixel).cast::<u16>().read()))
        }
    }

    #[test]
    #[ignore = "requires D3D12; the pass itself on a row of eight pixels, no title"]
    fn kept_water_replaces_the_guides_where_it_is_in_front_and_only_in_its_turn() {
        let host = crate::host::host().unwrap();
        let device = &host.device;
        let kinds = Kinds::of(&Map::parse(super::super::BUILT_IN).unwrap());
        let made = ready(device, kinds);
        let size = [ROW as u32, 1];
        let list = host.new_list().unwrap();
        let texture = |size, format, pixels: Vec<u8>| {
            let t = create_texture(device, size, format).unwrap();
            upload(&list, device, &t, &pixels);
            t
        };
        let floats = |v: [f32; ROW]| v.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
        // Half floats: 1.0 is 0x3c00, 7.0 is 0x4700.
        let ones = || [0x00, 0x3c].repeat(4 * ROW);
        let g_buffer: Vec<_> = (0..4).map(|_| texture(size, FORMAT, ones())).collect();
        let inputs: [Input<'_>; 4] = std::array::from_fn(|i| Input { texture: &g_buffer[i], view_format: 0 });
        // In front, behind, level, just behind, no surface, no roughness, and two that are no depth.
        let depths = [0.5, 0.1, 0.2, 0.1997, 0.5, 0.5, f32::NAN, f32::INFINITY];
        let is_water = [true, false, true, false, false, false, false, false];
        let texel = |x: usize| if x == 4 { [0, 0, 0, 20] } else { [90, 91, 92, if x == 5 { 0xc0 } else { 20 }] };
        let title_surface = texture(size, super::super::water::SURFACE, (0..ROW).flat_map(texel).collect());
        let title_depth = texture(size, super::super::water::DEPTH, floats(depths));
        let scene_depth = texture(size, super::super::water::DEPTH, floats([0.2; ROW]));
        // -7, of turn 1: the sign is the title's, for samples of its own.
        let scene_hit = Hit { texture: texture([1, 1], super::super::hit::KEPT, vec![0x00, 0xc7, 0x00, 0x3c]), turn: 1, mirror: None };
        // Turn 2 is 0x4000: 3 m (0x4200) for the first pixels, a miss (below 0) for the others.
        let reach = |x: usize| if x < 2 { [0x00, 0x42, 0x00, 0x40] } else { [0x00, 0xc2, 0x00, 0x40] };
        let water_hit = texture(size, super::super::hit::KEPT, (0..ROW).flat_map(reach).collect());
        let surface = create_texture(device, size, super::super::water::SURFACE).unwrap();
        let depth = create_texture(device, size, super::super::water::DEPTH).unwrap();

        let mut seen = Vec::new();
        for (turn, scene) in (0..TURNS).zip([false, true, false, true]) {
            let from = [(&title_surface, super::super::water::SURFACE), (&title_depth, super::super::water::DEPTH)];
            record_keep(&list, device, made, size, turn, from, [&surface, &depth]).unwrap();
            let water = |turn| Water {
                surface: surface.clone(),
                depth: depth.clone(),
                turn,
                scene_depth: (scene_depth.clone(), DXGI_FORMAT_R32_FLOAT),
                hit: Some((water_hit.clone(), 2)),
            };
            // The second time for the water of another frame than was kept last.
            for wet in [true, false] {
                let water = water(if wet { turn } else { (turn + 1) % TURNS });
                let made = record(&list, size, kinds, &inputs, scene.then_some(&scene_hit), None, None, Some(&water)).unwrap();
                assert_eq!(made.hit.is_some(), scene);
                let hit = made.hit.as_ref().map(|hit| copied(&list, device, hit));
                seen.push((scene, wet, copied(&list, device, &made.albedo), hit));
            }
        }
        list.close();
        // SAFETY: a queue of the test's own runs the closed list; the fence is waited for.
        unsafe {
            use windows::core::Interface;
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            queue.ExecuteCommandLists(&[Some(list.list.cast().unwrap())]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.Signal(&fence, 1).unwrap();
            // No event: the call returns when the fence is there.
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).unwrap();
            device.GetDeviceRemovedReason().unwrap();
        }
        for (scene, wet, albedo, hit) in seen {
            let case = format!("scene hit {scene}, wet {wet}");
            let water: [bool; ROW] = first_of(&albedo, 8).map(|red| red == 0.0);
            assert_eq!(water, if wet { is_water } else { [false; ROW] }, "{case}");
            if let Some(hit) = hit {
                let its: [f32; ROW] = std::array::from_fn(|x| if !water[x] { 7.0 } else if x < 2 { 3.0 } else { 65504.0 });
                assert_eq!(first_of(&hit, 2), its, "{case}");
            }
        }
        list.release();
        release_targets();
    }

    /// Runs what `list` holds on a queue of the test's own and waits for it.
    fn execute(list: &HostList, device: &ID3D12Device) {
        list.close();
        // SAFETY: a queue of the test's own runs the closed list; the fence is waited for.
        unsafe {
            use windows::core::Interface;
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            queue.ExecuteCommandLists(&[Some(list.list.cast().unwrap())]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.Signal(&fence, 1).unwrap();
            // No event: the call returns when the fence is there.
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).unwrap();
            device.GetDeviceRemovedReason().unwrap();
        }
    }

    #[test]
    #[ignore = "requires D3D12; both passes on a row of eight pixels, no title"]
    fn kept_distances_reach_the_guide_as_far_as_the_reflections_do() {
        let host = crate::host::host().unwrap();
        let device = &host.device;
        let kinds = Kinds::of(&Map::parse(super::super::BUILT_IN).unwrap());
        let made = ready(device, kinds);
        let size = [ROW as u32, 1];
        let list = host.new_list().unwrap();
        let texture = |size, format, pixels: Vec<u8>| {
            let t = create_texture(device, size, format).unwrap();
            upload(&list, device, &t, &pixels);
            t
        };
        let floats = |v: &[f32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let g_buffer: Vec<_> = (0..4).map(|_| texture(size, FORMAT, [0x00, 0x3c].repeat(4 * ROW))).collect();
        let inputs: [Input<'_>; 4] = std::array::from_fn(|i| Input { texture: &g_buffer[i], view_format: 0 });

        // Half the picture's size: the title's own samples, a miss, nothing traced, and what it took from around.
        let filtered = texture([4, 1], DXGI_FORMAT_R32G32_FLOAT, floats(&[-5.0, 9.0, 10000.0, 9.0, 0.0, 9.0, 2.5, 9.0]));
        // The picture's size: the view depths of what mirrors ten metres away show.
        let shown = texture(size, DXGI_FORMAT_R32_FLOAT, floats(&[-13.0, 13.0, 0.0, -10.0, -9.0, 20000.0, -10.5, f32::NAN]));
        // The depth buffer of a view from 0.1 m to 1000 m, the near plane at 1.
        let to_clip = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.1 / 999.9, -1.0], [0.0, 0.0, 100.0 / 999.9, 0.0]];
        let planes = planes(&to_clip).unwrap();
        let depth = (-10.0 * planes[0] + planes[1]) / (-10.0 * planes[2]);
        let scene_depth = texture(size, super::super::water::DEPTH, floats(&[depth; ROW]));

        const FAR: f32 = 65504.0;
        let mut seen = Vec::new();
        for (from, view, at, mirror, its) in [
            (&filtered, DXGI_FORMAT_R32G32_FLOAT, [4, 1], false, [5.0, 5.0, FAR, FAR, FAR, FAR, 2.5, 2.5]),
            (&shown, DXGI_FORMAT_R32_FLOAT, size, true, [3.0, 3.0, 0.0, 0.0, 0.0, FAR, 0.5, 0.0]),
        ] {
            let to = create_texture(device, at, super::super::hit::KEPT).unwrap();
            record_keep_hit(&list, device, made, at, 3, mirror, (from, view), &to).unwrap();
            // Then for a frame whose distances were never kept.
            for turn in [3, 2] {
                let hit = Hit { texture: to.clone(), turn, mirror: mirror.then(|| ((scene_depth.clone(), DXGI_FORMAT_R32_FLOAT), planes)) };
                let made = record(&list, size, kinds, &inputs, Some(&hit), None, None, None).unwrap();
                seen.push((mirror, turn, if turn == 3 { its } else { [0.0; ROW] }, copied(&list, device, made.hit.as_ref().unwrap())));
            }
        }
        execute(&list, device);
        for (mirror, turn, its, hit) in seen {
            let there = first_of(&hit, 2);
            // (Half floats: 13 m and 10 m are whole there.)
            assert!(there.iter().zip(its).all(|(a, b)| (a - b).abs() < 0.01), "mirror {mirror}, turn {turn}: {there:?}, not {its:?}");
        }
        list.release();
        release_targets();
    }

    #[test]
    #[ignore = "requires D3D12; the pass itself on a row of eight pixels, no title"]
    fn the_picture_is_cleaned_or_its_lone_sparks_are_marked() {
        let host = crate::host::host().unwrap();
        let device = &host.device;
        let kinds = Kinds::of(&Map::parse(super::super::BUILT_IN).unwrap());
        ready(device, kinds);
        let size = [ROW as u32, 1];
        let list = host.new_list().unwrap();
        let g_buffer: Vec<_> = (0..4).map(|_| {
            let t = create_texture(device, size, FORMAT).unwrap();
            upload(&list, device, &t, &[0x00, 0x3c].repeat(4 * ROW));
            t
        }).collect();
        let inputs: [Input<'_>; 4] = std::array::from_fn(|i| Input { texture: &g_buffer[i], view_format: 0 });
        let picture = |red: [f32; ROW]| {
            let t = create_texture(device, size, DXGI_FORMAT_R32G32B32A32_FLOAT).unwrap();
            let pixels: Vec<u8> = red.iter().flat_map(|r| [*r, *r, *r, 1.0]).flat_map(f32::to_le_bytes).collect();
            // (A row of 128 bytes.)
            upload(&list, device, &t, &pixels);
            t
        };
        let odd = picture([1.0, f32::NAN, f32::INFINITY, -2.0, 1e9, 0.0, 0.5, f32::NEG_INFINITY]);
        // Three as bright as each other, and one far brighter than what is around it.
        let bright = picture([10.0, 10.0, 10.0, 0.0, 0.0, 20.0, 0.0, 3.0]);
        let cleaned = record(&list, size, kinds, &inputs, None, Some(Picture::Clean(&odd)), None, None).unwrap();
        assert!(cleaned.reactive.is_none(), "no mask with it");
        let cleaned = copied(&list, device, cleaned.color.as_ref().unwrap());
        let marked = record(&list, size, kinds, &inputs, None, Some(Picture::Mask(&bright)), None, None).unwrap();
        assert!(marked.color.is_none());
        let marked = copied(&list, device, marked.reactive.as_ref().unwrap());
        execute(&list, device);
        assert_eq!(first_of(&cleaned, 8), [1.0, 0.0, 0.0, 0.0, 64992.0, 0.0, 0.5, 0.0]);
        let mut at = std::ptr::null_mut();
        // SAFETY: a read-back buffer that holds a row of eight bytes.
        let bytes: [u8; ROW] = unsafe {
            marked.Map(0, None, Some(&mut at)).unwrap();
            at.cast::<[u8; ROW]>().read()
        };
        assert_eq!(bytes, [0, 0, 0, 0, 0, 217, 0, 0]);
        list.release();
        release_targets();
    }

    #[test]
    fn water_replaces_the_guides_only_where_it_is_in_front() {
        let water = block_after("void water(uint2 pixel) {");
        let (before, after) = water.split_once("return;").unwrap();
        assert!(before.contains("bits >> 6 == (flags >> 6 & 3u)"), "only the water kept for this frame");
        assert!(!before.contains("_out["), "no guide is written before the test");
        assert_eq!(after.matches("_out[pixel] =").count(), 4);
        assert!(block_after("if ((flags & 16u) != 0u) {").contains("water(id.xy);"));
    }

    #[test]
    fn specular_decode_matches_material_masks() {
        assert!(SOURCE.contains("float3 x2 = specular * specular;"));
        assert!(SOURCE.contains("specular = x2 * (2.0 - x2);"));
    }

    #[test]
    fn mask_combine_uses_luminance_only_without_a_title_mask() {
        let title = block_after("if ((flags & 4u) != 0u) {");
        assert_eq!(title.trim(), "bias = saturate(reactive_in[id.xy]);");
        let fallback = block_after("} else {");
        assert_eq!(fallback.trim(), "bias = spark((int2)id.xy);");
        assert!(SOURCE.contains("return saturate((here - 4.0) / 12.0) * 0.85 * contrast;"));
        let glass = block_after("if ((flags & 8u) != 0u) {");
        assert_eq!(glass.trim(), "bias = max(bias, saturate(transparency_in[id.xy]));");
    }

    #[test]
    fn oct24_extracts_x_from_low_12_bits_and_y_from_high_12_bits() {
        assert!(SOURCE.contains("float2((float)(p & 0xfff), (float)((p >> 12) & 0xfff))"));
        let decode = |gba: [u8; 3]| -> [f32; 3] {
            let p = u32::from(gba[0]) | (u32::from(gba[1]) << 8) | (u32::from(gba[2]) << 16);
            let ex = (p & 0xfff) as f32 / 2047.5 - 1.0;
            let ey = ((p >> 12) & 0xfff) as f32 / 2047.5 - 1.0;
            let mut n = [ex, ey, 1.0 - ex.abs() - ey.abs()];
            let t = (-n[2]).clamp(0.0, 1.0);
            n[0] -= if n[0] >= 0.0 { t } else { -t };
            n[1] -= if n[1] >= 0.0 { t } else { -t };
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            [n[0] / len, n[1] / len, n[2] / len]
        };
        let xq = 3071u32; // ~+0.5 in [0, 4095]
        let yq = 1024u32; // ~-0.5 in [0, 4095]
        let p = xq | (yq << 12);
        let gba = [(p & 0xff) as u8, ((p >> 8) & 0xff) as u8, ((p >> 16) & 0xff) as u8];
        let n = decode(gba);
        assert!(n[0] > 0.4 && n[1] < -0.4 && n[2] < 0.1);
    }

    /// A ring slot from `ring`, its heap a count of the heaps `made` so far
    /// with the slots it was made for.
    fn slot(ring: &mut Option<Ring<(u32, usize)>>, made: &mut u32) -> Option<((u32, usize), usize, Arc<()>)> {
        ring_slot(ring, |slots| {
            *made += 1;
            Ok::<_, ()>((*made, slots))
        })
        .unwrap()
    }

    #[test]
    fn ring_holds_twenty_one_views_a_slot() {
        assert_eq!(VIEWS, 21);
        assert_eq!(ring_descriptors(RING_SLOTS), 21 * RING_SLOTS as u32);
        assert_eq!(ring_descriptors(2 * RING_SLOTS), 42 * RING_SLOTS as u32);
    }

    #[test]
    fn a_slot_starts_a_whole_slot_of_views_after_the_one_before() {
        let step = 32;
        assert_eq!(slot_offset(0, step), 0);
        assert_eq!(slot_offset(1, step), 21 * 32);
        assert_eq!(slot_offset(RING_SLOTS - 1, step), (RING_SLOTS - 1) * 21 * 32);
    }

    #[test]
    fn one_heap_serves_every_frame_once_each_list_has_run() {
        let (mut ring, mut made) = (None, 0);
        let mut slots = Vec::new();
        for _ in 0..40 {
            let (heap, at, token) = slot(&mut ring, &mut made).expect("a slot");
            assert_eq!(heap, (1, RING_SLOTS), "the ring's one heap, never another");
            slots.push(at);
            // The list ran and was reset: its hold on the slot goes.
            drop(token);
        }
        assert_eq!(made, 1);
        let walk: Vec<usize> = (0..40).map(|i| i % RING_SLOTS).collect();
        assert_eq!(slots, walk, "slots taken in turn, wrapping past the last");
    }

    #[test]
    fn a_slot_a_list_still_holds_is_never_handed_out() {
        let (mut ring, mut made) = (None, 0);
        let mut flying: Vec<(usize, Arc<()>)> = Vec::new();
        for _ in 0..RING_SLOTS * 4 {
            let (_, at, token) = slot(&mut ring, &mut made).expect("a slot");
            assert!(flying.iter().all(|(s, _)| *s != at), "slot {at} handed out while a list holds it");
            flying.push((at, token));
            // Three lists in flight: the oldest finishes as the next records.
            if flying.len() > 3 {
                flying.remove(0);
            }
        }
        assert_eq!(made, 1);
    }

    #[test]
    fn every_slot_held_grows_the_ring_into_a_new_heap() {
        let (mut ring, mut made) = (None, 0);
        let held: Vec<_> = (0..RING_SLOTS).map(|_| slot(&mut ring, &mut made).expect("a slot")).collect();
        assert!(held.iter().all(|(heap, _, _)| *heap == (1, RING_SLOTS)));
        let (heap, at, _token) = slot(&mut ring, &mut made).expect("a slot of a grown ring");
        assert_eq!(heap, (2, 2 * RING_SLOTS));
        assert_eq!(at, 0);
        // The old heap's slots stay held by their lists, untouched.
        assert!(held.iter().all(|(_, _, token)| Arc::strong_count(token) == 1));
    }

    #[test]
    fn the_ring_stops_growing_at_its_most() {
        let (mut ring, mut made) = (None, 0);
        let mut held = Vec::new();
        while let Some(taken) = slot(&mut ring, &mut made) {
            held.push(taken);
            assert!(held.len() <= 2 * RING_MOST, "the ring grows without end");
        }
        let largest = held.iter().map(|((_, slots), _, _)| *slots).max();
        assert_eq!(largest, Some(RING_MOST));
    }

    #[test]
    #[ignore = "requires D3D12; real guide textures, no title, no DLSS"]
    fn a_frame_reset_without_dlss_lets_the_guides_go() {
        let host = crate::host::host().unwrap();
        targets(&host.device, [64, 32], [true, true, true]).unwrap();
        assert!(TARGETS.lock().unwrap().0.is_some());
        crate::dlss::resetting();
        assert!(TARGETS.lock().unwrap().0.is_none());
    }

    #[test]
    #[ignore = "requires D3D12; real guide textures and the ring's heap, no title"]
    fn conversions_on_one_list_share_the_ring_heap_until_the_list_is_released() {
        let host = crate::host::host().unwrap();
        let size = [64, 32];
        let textures: Vec<_> = (0..4).map(|_| create_texture(&host.device, size, FORMAT).unwrap()).collect();
        let inputs: [Input<'_>; 4] = std::array::from_fn(|i| Input { texture: &textures[i], view_format: 0 });
        let kinds = Kinds::of(&Map::parse(super::super::BUILT_IN).unwrap());
        ready(&host.device, kinds);
        let list = host.new_list().unwrap();
        let first = record(&list, size, kinds, &inputs, None, None, None, None).unwrap();
        let second = record(&list, size, kinds, &inputs, None, Some(Picture::Mask(&textures[0])), None, None).unwrap();
        assert!(first.hit.is_none() && first.reactive.is_none());
        assert!(second.reactive.is_some(), "a colour input makes the reactive mask");
        assert_eq!(first.albedo, second.albedo, "the guides are kept, not made again");
        let held = |ring: &Ring<ID3D12DescriptorHeap>| ring.tokens.iter().filter(|t| Arc::strong_count(t) > 1).count();
        {
            let ring = RING.lock().unwrap();
            let ring = ring.0.as_ref().expect("the ring is made");
            assert_eq!(ring.tokens.len(), RING_SLOTS, "two conversions fit the first ring");
            assert!(list.kept_for_test(&ring.heap), "the list keeps the ring's heap");
            assert_eq!(held(ring), 2, "each conversion holds its own slot");
        }
        list.close();
        list.release();
        {
            let ring = RING.lock().unwrap();
            assert_eq!(held(ring.0.as_ref().unwrap()), 0, "a released list holds no slot");
        }
        release_targets();
    }

    fn fill_counted(
        held: &mut Option<Targets<(Guide, u32)>>,
        size: [u32; 2],
        want: [bool; 3],
        made: &mut Vec<Guide>,
    ) -> Outputs<(Guide, u32)> {
        fill(held, size, want, |g| {
            made.push(g);
            Ok::<_, ()>((g, made.len() as u32))
        })
        .unwrap()
    }

    #[test]
    fn no_hit_distance_or_colour_makes_only_the_three_guides() {
        let (mut held, mut made) = (None, Vec::new());
        let out = fill_counted(&mut held, [1920, 1080], [false; 3], &mut made);
        assert_eq!(made, [Guide::Albedo, Guide::Specular, Guide::Normals]);
        assert!(out.hit.is_none() && out.reactive.is_none());
    }

    #[test]
    fn an_optional_target_is_made_when_first_asked_and_kept_while_unasked() {
        let (mut held, mut made) = (None, Vec::new());
        fill_counted(&mut held, [1920, 1080], [false; 3], &mut made);
        let asked = fill_counted(&mut held, [1920, 1080], [true, true, false], &mut made);
        assert_eq!(made[3..], [Guide::Hit, Guide::Reactive]);
        let unasked = fill_counted(&mut held, [1920, 1080], [false; 3], &mut made);
        assert!(unasked.hit.is_none() && unasked.reactive.is_none(), "not bound when its input is absent");
        let again = fill_counted(&mut held, [1920, 1080], [true, false, false], &mut made);
        assert_eq!(made.len(), 5, "nothing made again for a hit distance that comes back");
        assert_eq!(again.hit, asked.hit);
        assert!(again.reactive.is_none());
    }

    #[test]
    fn a_new_render_size_makes_the_targets_again() {
        let (mut held, mut made) = (None, Vec::new());
        let first = fill_counted(&mut held, [1920, 1080], [true, false, false], &mut made);
        let second = fill_counted(&mut held, [2560, 1440], [false; 3], &mut made);
        assert_eq!(made[4..], [Guide::Albedo, Guide::Specular, Guide::Normals]);
        assert_ne!(first.albedo, second.albedo);
        let third = fill_counted(&mut held, [2560, 1440], [true, false, false], &mut made);
        assert_eq!(made.last(), Some(&Guide::Hit), "the hit target of the old size went with it");
        assert_ne!(third.hit, first.hit);
    }
}
