// 34fb51b8a0312e82, compute: Temporal GI reprojection & accumulation (diffuse, specular, translucent, half-res RGB565).
// Runs every frame in 23/24 windows (0.207 ms avg / 0.318 ms max).
//
// Interface (matches translation 1:1):
// - b0, space0: UserData (8 dwords): ud[1].x = tab0, ud[1].y = tab1; ud[1].w is the host's: 2 bits for each raw
//   view's shift from bit 0 on, bit 31 while Ray Reconstruction gets the reflections raw (larp-gpu `rr::raw`), and
//   bit 30 while the light of pixels with few frames behind them is to be smoothed (larp-gpu `grain`)
// - t252, space1: descriptor table slot lists
// - t253, space1: per-slot raw buffer view byte shifts
// - s0, s1, space0: immediate static samplers
// - ResourceDescriptorHeap: CBVs, raw SRVs, Texture2D<float4> via tab0 / tab1
// - u0.., space2: RWTexture2D<float4> outputs as descriptor-table UAVs (.tuavs)
//
// Optimizations vs translated DXIL (2,110 IR insts, 83 raw loads, 155 selects, 98 branches):
// - Native [WaveSize(32)] [numthreads(8, 4, 1)] (1 exact Ampere wave per thread group).
// - Coalesces tab1 descriptor table fetches into Load3/Load4 batches (28 scalar loads -> 9).
// - Vectorizes all 4 bilateral reprojection taps into branchless float4 SIMD + single uniform normal check.
// - Skips 5 history/AO texture gathers + HDR blend when disoccluded (wSum <= 0).
// - Replaces branchy gather/shift/surface-class logic with branchless select+dot4.
// - Eliminates redundant CBV/raw/texture re-loads (cbMain+32 4x->1x, cbMain+256 5x->1x,
//   prevExp 3x->1x, cbTonemap+672 3x->1x, expLut/cbTonemap+144 2x->1x).
// - Unifies early-clear path and lazily skips view-ray alignment math unless specular/translucent blends.

cbuffer UserData : register(b0, space0)
{
    uint4 ud[2];
};

cbuffer CbMain : register(b128, space1)
{
    uint4 cbMain_d[33];
};

cbuffer CbTile : register(b129, space1)
{
    uint4 cbTile_d[158];
};

cbuffer CbPrevVP : register(b130, space1)
{
    uint4 cbPrevVP_d[30];
};

cbuffer CbTonemap : register(b131, space1)
{
    uint4 cbTonemap_d[43];
};

ByteAddressBuffer camBuf     : register(t128, space1);
ByteAddressBuffer expBuf     : register(t129, space1);
ByteAddressBuffer prevExpBuf : register(t130, space1);

Texture2D<float4> depthTex       : register(t0,  space2);
Texture2D<float4> tileMaskTex    : register(t1,  space2);
Texture2D<float4> gbufNormTex    : register(t2,  space2);
Texture2D<float4> gbufRoughTex   : register(t3,  space2);
Texture2D<float4> curDiffTex     : register(t4,  space2);
Texture2D<float4> gbufMatTex     : register(t5,  space2);
Texture2D<float4> mvTex          : register(t6,  space2);
Texture2D<float4> prevDepthTex   : register(t7,  space2);
Texture2D<float4> prevNormTex    : register(t8,  space2);
Texture2D<float4> prevMetaTex    : register(t9,  space2);
Texture2D<float4> prevDiffTex    : register(t10, space2);
Texture2D<float4> halfDepthAoTex : register(t11, space2);
Texture2D<float4> giFlagsTex     : register(t12, space2);
Texture2D<float4> expLutTex      : register(t13, space2);
Texture2D<float4> curSpecTex     : register(t14, space2);
Texture2D<float4> prevSpecTex    : register(t15, space2);
Texture2D<float4> curTransTex    : register(t16, space2);
Texture2D<float4> prevTransTex   : register(t17, space2);
Texture2D<float4> curHalfTex     : register(t18, space2);
Texture2D<float4> prevHalfTex    : register(t19, space2);

// Output textures: descriptor-table UAVs (`.tuavs`, space2), one per tab1 entry the
// program stores to (uavTab1_<byte offset of the entry>). The host binds the view the
// title's table names there, or a null UAV of the dimension when it holds none.
RWTexture2D<float4> uavTab1_512 : register(u0, space2);
RWTexture2D<float4> uavTab1_544 : register(u1, space2);
RWTexture2D<float4> uavTab1_576 : register(u2, space2);
RWTexture2D<float4> uavTab1_608 : register(u3, space2);
RWTexture2D<float4> uavTab1_640 : register(u4, space2);
RWTexture2D<float4> uavTab1_672 : register(u5, space2);
RWTexture2D<float4> uavTab1_704 : register(u6, space2);
RWTexture2D<float4> uavTab1_736 : register(u7, space2);
RWTexture2D<float4> uavTab1_768 : register(u8, space2);
RWTexture2D<float4> uavTab1_800 : register(u9, space2);
RWTexture2D<float4> uavTab1_832 : register(u10, space2);

ByteAddressBuffer t_tables : register(t252, space1);

SamplerState s0 : register(s0, space0);
SamplerState s1 : register(s1, space0);

static const uint NULL_VIEW_SLOT = 999999u;

static const float3 LUMA_WEIGHTS = float3(0.212500006f, 0.715399981f, 0.0720999986f);

uint srv_bias(uint idx)
{
    return ((ud[1].w >> (idx << 1u)) & 3u) << 2u;
}

uint table_word_at(uint table_dw_base, uint entry_byte_off)
{
    return t_tables.Load(table_dw_base + (entry_byte_off >> 3u));
}

float3 decode_oct(float2 e)
{
    float nz = 1.0f - abs(e.x) - abs(e.y);
    float t  = saturate(-nz);
    float2 xy = e + select(e >= 0.0f, -t, t);
    return normalize(float3(xy, nz));
}

float2 encode_oct_unorm(float3 n)
{
    float invL1 = 1.0f / (abs(n.x) + abs(n.y) + abs(n.z));
    float2 oct = n.xy * invL1;
    float negZ = saturate(-n.z * invL1);
    oct += select(oct >= 0.0f, negZ, -negZ);
    return oct * 0.5f + 0.5f;
}

uint pack_rgb9e5(float3 rgb)
{
    float3 c = min(max(rgb, 0.0f), 65408.0f);
    float maxC = max(1.52587891e-05f, max(c.x, max(c.y, c.z)));
    uint e = (asuint(maxC) + 125845504u) & 2139095040u;
    float bias = asfloat(e);
    uint r = asuint(bias + c.x) & 511u;
    uint g = asuint(bias + c.y);
    uint b = asuint(bias + c.z);
    return ((e << 4u) + 268435456u) | (b << 18u) | (g << 9u) | r;
}

float3 tonemap_fwd(float3 c, float s)
{
    return c / mad(s, dot(c, LUMA_WEIGHTS), 1.0f);
}

float3 tonemap_inv(float3 c, float s)
{
    return c / mad(-dot(c, LUMA_WEIGHTS), s, 1.0f);
}

float3 weighted_gather_rgb(float4 w, float4 gR, float4 gG, float4 gB)
{
    bool4 pos = (w > 0.0f);
    return float3(
        dot(select(pos, gR, 0.0f), w),
        dot(select(pos, gG, 0.0f), w),
        dot(select(pos, gB, 0.0f), w));
}

// Moonshine: a pixel whose light is the mean of fewer frames than this takes some of its surface's around it.
static const float CALM_FRAMES = 8.0f;
// Where from: eight pixels in two rings and four farther out, some on the title's traced half of the checkerboard, some off it.
static const int2 AROUND[12] = {
    int2( 2, 1), int2(-1, 2), int2(-2, -1), int2( 1, -2),
    int2( 3, -3), int2( 3, 3), int2(-3, 3), int2(-3, -3),
    int2( 5, 0), int2( 0, 5), int2(-5, 0), int2( 0, -5)
};
// A shadow goes with what throws it. Where something moves over a surface, this many frames are kept all the same: not
// from where the pixel was, but from where its shadow was, and no farther from this frame's than the pixels around are
// from each other (in deviations of theirs).
static const float KEPT_FRAMES = 5.0f;
static const float KEPT_NEAR = 1.0f;
static const float AROUND_WEIGHT[3] = { 0.8f, 0.5f, 0.35f };

// The light of the pixels around as a plane over the tilt of their normals from this pixel's (0, 0): sums of weight,
// tilt, tilt by tilt, light, light by tilt, and brightness squared.
struct Tilts
{
    float  w;
    float2 t;
    float3 tt;
    float3 y;
    float3 yu;
    float3 yv;
    float  yy;
};

// (By its bits: the compiler may take it that no number is infinite.)
bool finite(float3 v)
{
    return all((asuint(v) & 0x7f800000u) != 0x7f800000u);
}

void add(inout Tilts s, float w, float2 t, float3 y)
{
    // One pixel that is not a number stays one.
    if (!finite(y))
    {
        return;
    }
    float l = dot(y, LUMA_WEIGHTS);
    s.w  += w;
    s.t  += w * t;
    s.tt += w * float3(t.x * t.x, t.y * t.y, t.x * t.y);
    s.y  += w * y;
    s.yu += (w * t.x) * y;
    s.yv += (w * t.y) * y;
    s.yy += (w * l) * l;
}

// The plane where the tilt is this pixel's. What a normal map draws follows the tilt and stays; the grain does not, and goes.
// The more of the differences the tilt leaves unexplained, the flatter the plane: with nothing but grain it is the mean.
float3 light_here(Tilts s)
{
    if (s.w <= 0.0f)
    {
        return 0.0f;
    }
    float  k = 1.0f / s.w;
    float2 t = s.t * k;
    float3 y = s.y * k;
    float3 c = s.tt * k - float3(t.x * t.x, t.y * t.y, t.x * t.y) + float3(9.99999975e-06f, 9.99999975e-06f, 0.0f);
    float3 cu = s.yu * k - t.x * y;
    float3 cv = s.yv * k - t.y * y;
    float  l  = dot(y, LUMA_WEIGHTS);
    float  lu = dot(cu, LUMA_WEIGHTS);
    float  lv = dot(cv, LUMA_WEIGHTS);
    float  by_tilt = (c.y * lu * lu + c.x * lv * lv - 2.0f * c.z * lu * lv) / (c.x * c.y - c.z * c.z);
    float  grain = max(0.0f, s.yy * k - l * l - by_tilt);
    // (A slope as steep as the light is bright, over eight pixels' worth of weight.)
    c.xy += grain / (8.0f * l * l + 1.00000001e-07f);
    float  d = 1.0f / (c.x * c.y - c.z * c.z);
    float3 su = (c.y * cu - c.z * cv) * d;
    float3 sv = (c.x * cv - c.z * cu) * d;
    return clamp(y - su * t.x - sv * t.y, 0.0f, 2.0f * y);
}

float3 view_ray(float2 uv, float4 cam8, float4 cam24, float3 cam40)
{
    float2 ndc = float2(mad(uv.x, 2.0f, -1.0f), mad(uv.y, -2.0f, 1.0f));
    return float3(
        mad(cam8.z,  ndc.x, mad(cam8.w,  ndc.y, cam24.x)),
        mad(cam24.y, ndc.x, mad(cam24.z, ndc.y, cam24.w)),
        mad(cam40.x, ndc.x, mad(cam40.y, ndc.y, cam40.z)));
}

// Where a place was on the screen of the frame before, and how far away.
float3 uv_before(float3 at)
{
    float3 c = at.x * asfloat(cbPrevVP_d[26].xyw) + at.y * asfloat(cbPrevVP_d[27].xyw) + at.z * asfloat(cbPrevVP_d[28].xyw) + asfloat(cbPrevVP_d[29].xyw);
    return float3(float2(0.5f, -0.5f) * (c.xy / c.z) + 0.5f, c.z);
}

// How far the brightness of the pixels around is from its mean, mostly.
float deviation(Tilts s)
{
    float k = 1.0f / max(s.w, 9.99999975e-06f);
    float mean = dot(s.y, LUMA_WEIGHTS) * k;
    return sqrt(max(0.0f, s.yy * k - mean * mean));
}

// The light of the frames before, no farther from this frame's than the pixels around are from each other.
float3 held_near(float3 was, float3 now, float dev)
{
    float far = abs(dot(was - now, LUMA_WEIGHTS));
    return now + (was - now) * min(1.0f, (KEPT_NEAR * dev + 0.00100000005f) / max(far, 9.99999975e-06f));
}

// Where to look for what moves: around, more of it above, in metres.
static const float2 MOVERS[12] = {
    float2(0.0f, -0.35f), float2(0.45f, -0.2f), float2(-0.45f, -0.2f), float2(0.0f, 0.4f),
    float2(0.0f, -0.9f), float2(0.8f, -0.6f), float2(-0.8f, -0.6f), float2(1.0f, 0.1f), float2(-1.0f, 0.1f),
    float2(0.0f, -1.5f), float2(1.3f, -0.8f), float2(-1.3f, -0.8f)
};

[WaveSize(32)]
[numthreads(8, 4, 1)]
void main(uint3 dtid : SV_DispatchThreadID)
{
    const uint2 pix = dtid.xy;
    const float2 pixF = float2(pix);
    const uint t1Base = (ud[1].y >> 5u) << 2u;

    // 1. Load main CBV and screen-bounds early-out.
    float4 screenParams = asfloat(cbMain_d[1]);
    float2 maxCoord = screenParams.xy - 1.0f;
    if ((pixF.x > maxCoord.x) | (pixF.y > maxCoord.y))
    {
        return;
    }

    uint4 cbMain32 = cbMain_d[2];
    const uint enableReproj = cbMain32.x;
    const uint packFlag     = cbMain32.w;

    const uint camBias = srv_bias(0u);

    // 2. Depth == 0 or optional 16x16 tile skip mask -> unified early clear.
    float depth = depthTex.Load(int3(pix, 0)).x;
    bool doClear = (depth == 0.0f);
    if (!doClear)
    {
        uint2 tileEnable = cbTile_d[157].zw; // +2512 .zw
        if ((tileEnable.x != 0u) & (tileEnable.y != 0u))
        {
            doClear = (asuint(tileMaskTex.Load(int3(pix >> 4u, 0)).x) != 0u);
        }
    }

    if (doClear)
    {
        if (packFlag != 0u)
        {
            RWTexture2D<float4> outDiffP = uavTab1_736;
            RWTexture2D<float4> outSpecP = uavTab1_640;
            outDiffP[pix] = 0.0f;
            outSpecP[pix] = 0.0f;
        }
        else
        {
            RWTexture2D<float4> outDiffU = uavTab1_704;
            RWTexture2D<float4> outSpecU = uavTab1_672;
            outDiffU[pix] = 0.0f;
            outSpecU[pix] = 0.0f;
        }

        float clearDepth = asfloat(camBuf.Load(camBias + 56u));
        RWTexture2D<float4> outLinearDepth = uavTab1_512;
        RWTexture2D<float4> outNormalOct   = uavTab1_576;
        outLinearDepth[pix] = clearDepth.xxxx;
        outNormalOct[pix]   = 0.0f;
        return;
    }

    // 3. Load only the immediate G-buffer / diffuse SRVs here (defer late history,
    //    specular, translucent, half-res, and UAV descriptor loads to point-of-use
    //    to avoid holding ~20 unused descriptor VGPRs live across bilateral reprojection).
    const float2 uv = saturate((pixF + 0.5f) * screenParams.zw);

    // 4. Load current G-buffer, exposure, camera basis, and motion vector.
    float2 expCur = asfloat(expBuf.Load2(srv_bias(1u)));

    float3 normRGB   = gbufNormTex.Load(int3(pix, 0)).xyz;
    uint   roughWord = asuint(gbufRoughTex.Load(int3(pix, 0)).x);
    uint   matFlags  = asuint(gbufMatTex.Load(int3(pix, 0)).y);
    float3 curDiff   = curDiffTex.Load(int3(pix, 0)).xyz * expCur.x;
    float2 mv        = mvTex.SampleLevel(s0, uv, 0.0f).xy;

    float4 cam8    = asfloat(camBuf.Load4(camBias + 8u));
    float4 cam24   = asfloat(camBuf.Load4(camBias + 24u));
    float3 cam40   = asfloat(camBuf.Load3(camBias + 40u));
    float2 mvScale = asfloat(camBuf.Load2(camBias + 76u));

    // Decode 24-bit packed 12+12 octahedral normal.
    uint3 n8 = uint3(255.0f * normRGB);
    uint n24 = n8.x | (n8.y << 8u) | (n8.z << 16u);
    float2 octRaw = mad(0.000488400517f, float2(n24 & 4095u, (n24 >> 12u) & 4095u), -1.0f);
    float3 N = decode_oct(octRaw);

    // Decode roughness and material surface class (branchless).
    uint roughBits3 = (roughWord >> 4u) & 7u;
    uint roughBits4 = roughWord & 15u;
    bool roughBit7  = ((roughWord >> 7u) & 1u) != 0u;
    float rough3 = (float)roughBits3 * 0.142857149f;
    float rough4 = (float)roughBits4 * 0.0666666701f;

    uint matId3 = matFlags & 7u;
    uint matId2 = matFlags & 3u;
    bool isMat1 = (matId2 == 1u);
    bool isMat2 = (matId3 == 2u);
    bool isMat1Or2 = isMat1 | isMat2;
    uint surfaceClass = select(isMat1, 1u,
        select(isMat2, 2u,
        select((matId3 == 3u) | ((matFlags & 64u) != 0u), 3u, 0u)));

    // Reconstruct linear depth and view/world-relative position.
    float2 ndc = float2(mad(uv.x, 2.0f, -1.0f), mad(uv.y, -2.0f, 1.0f));
    float linearZ = cam8.x / ((cam8.y + 1.0f) - depth);
    float3 rayDir = float3(
        mad(cam8.z,  ndc.x, mad(cam8.w,  ndc.y, cam24.x)),
        mad(cam24.y, ndc.x, mad(cam24.z, ndc.y, cam24.w)),
        mad(cam40.x, ndc.x, mad(cam40.y, ndc.y, cam40.z)));
    float3 pos = rayDir * linearZ;

    // Reprojected UV and gather coordinates.
    float2 prevUV = mad(mvScale, mv, uv);
    float2 prevPixF = mad(screenParams.xy, prevUV, -0.5f);
    float2 gatherUV = (floor(prevPixF) + 1.0f) * screenParams.zw;

    // 5. Temporal reprojection and diffuse GI accumulation.
    float4 reprojW = 0.0f;
    float3 diffOut = curDiff;
    float  blendFactor = 0.0f;
    float  specHistFactor = 1.0f;
    int    effHistCount = 1;
    int    meanOf = 1;
    bool   hasHistory = false;
    float3 histDiff = 0.0f;
    float  keep = 0.0f;
    float4 travelW = 0.0f;
    float2 travelUV = 0.0f;
    float  negMaxPrevDepth = asfloat(0x80000000u);
    float  prevExp = 0.0f;
    bool4  prevProbe = true;

    bool reprojInBounds = (enableReproj != 0u) &
        (abs(mad(prevUV.x, 2.0f, -1.0f)) < 1.0f) &
        (abs(mad(prevUV.y, -2.0f, 1.0f)) < 1.0f);

    if (reprojInBounds)
    {
        float4 gPrevSigned = prevDepthTex.GatherRed(s0, gatherUV);
        float4 gPrevDepth = abs(gPrevSigned);
        prevProbe = gPrevSigned < 0.0f;
        float4 gPrevNormX = prevNormTex.GatherRed(s0, gatherUV);
        float4 gPrevNormY = prevNormTex.GatherGreen(s0, gatherUV);
        uint4  gPrevMeta  = asuint(prevMetaTex.GatherRed(s0, gatherUV));

        // Reproject current position through previous view-projection to gauge parallax speed.
        float4 r0 = asfloat(cbPrevVP_d[26]);
        float4 r1 = asfloat(cbPrevVP_d[27]);
        float4 r2 = asfloat(cbPrevVP_d[28]);
        float4 r3 = asfloat(cbPrevVP_d[29]);

        float3 clipXYW = pos.x * r0.xyw + pos.y * r1.xyw + pos.z * r2.xyw + r3.xyw;
        float2 clipNdc = clipXYW.xy / clipXYW.z;
        float du = mad(-0.5f, clipNdc.x, prevUV.x - 0.5f);
        float dv = prevUV.y - mad(clipNdc.y, -0.5f, 0.5f);
        float uvDiff = sqrt(du * du + dv * dv);
        float motionFactor = saturate(999.999939f * uvDiff);
        float normalMotionTerm = saturate(250.0f * uvDiff);

        float maxPrevDepth = max(max(gPrevDepth.w, gPrevDepth.z), max(gPrevDepth.x, gPrevDepth.y));
        negMaxPrevDepth = -maxPrevDepth;

        float2 cbMain256 = asfloat(cbMain_d[16].zw); // +256 .zw
        float  depthRejSlow = asfloat(cbMain_d[7].w); // +112 .w
        float  depthRejScale = select(motionFactor > 0.5f, cbMain256.x, depthRejSlow);
        float  depthBias = cbMain256.y;

        uint3 cbMain128 = cbMain_d[8].yzw; // +128 .yzw
        int   maxHistA = asint(cbMain128.x);
        int   maxHistB = asint(cbMain128.y);
        float normalRejParam = asfloat(cbMain128.z);

        // Vectorized 4-tap bilateral reprojection weights (Gather order: .w=(0,0), .z=(1,0), .x=(0,1), .y=(1,1)).
        int2 basePos = int2(prevPixF);
        int2 maxCoordI = int2(maxCoord);
        bool x0Ok = (basePos.x >= 0) & (basePos.x < maxCoordI.x);
        bool x1Ok = ((basePos.x + 1) >= 0) & ((basePos.x + 1) < maxCoordI.x);
        bool y0Ok = (basePos.y >= 0) & (basePos.y < maxCoordI.y);
        bool y1Ok = ((basePos.y + 1) >= 0) & ((basePos.y + 1) < maxCoordI.y);
        bool4 tapValid = and(bool4(x0Ok & y1Ok, x1Ok & y1Ok, x1Ok & y0Ok, x0Ok & y0Ok), (gPrevDepth != 0.0f));

        float invSafeZ = 1.0f / max(9.99999975e-06f, linearZ);
        float4 dz = gPrevDepth - linearZ;
        float4 relDz = min(abs(dz), abs(dz + depthBias)) * invSafeZ;
        uint4  tapClass = gPrevMeta >> 6u;
        float4 tapRough2 = (float4)((gPrevMeta >> 4u) & 3u) * 0.333333343f;
        float4 tapHist = (float4)(gPrevMeta & 15u);

        float4 disocc = select(tapClass == surfaceClass, saturate(relDz * depthRejScale), 1.0f);
        float accNormalConf = 0.0f;

        if (normalRejParam > 0.0f)
        {
            float4 ex = mad(gPrevNormX, 2.0f, -1.0f);
            float4 ey = mad(gPrevNormY, 2.0f, -1.0f);
            float4 nz = 1.0f - abs(ex) - abs(ey);
            float4 t  = saturate(-nz);
            float4 ox = ex + select(ex >= 0.0f, -t, t);
            float4 oy = ey + select(ey >= 0.0f, -t, t);
            float4 invL = rsqrt(ox * ox + oy * oy + nz * nz);
            float4 ndot = (ox * N.x + oy * N.y + nz * N.z) * invL;
            disocc = select(ndot < 0.75f, 1.0f, disocc);

            float normalMotionScale = normalRejParam * normalMotionTerm;
            float4 nConf = select(tapValid, saturate(100.0f * ((0.00999999978f - normalMotionScale) + ndot)), 0.0f);
            float maxNConf = max(max(nConf.x, nConf.y), max(nConf.z, nConf.w));
            accNormalConf = select((surfaceClass - 1u) < 2u, maxNConf, select(any(tapValid), 1.0f, 0.0f));
        }

        float2 f = frac(prevPixF);
        float2 omf = 1.0f - f;
        float4 bilinW = float4(omf.x * f.y, f.x * f.y, f.x * omf.y, omf.x * omf.y);
        reprojW = select(tapValid, bilinW * (1.0f - disocc), 0.0f);

        float wSum = reprojW.x + reprojW.y + reprojW.z + reprojW.w;
        if (wSum > 0.0f)
        {
            float invWSum = 1.0f / wSum;
            reprojW *= invWSum;

            float histSum = dot(reprojW, tapHist);
            int histCount = (int)mad(histSum, 1.0f, 0.5f) + 1;

            float4 depthPenalty = mad(-0.5f * saturate(64.0f * relDz), motionFactor, 1.0f);
            float reprojConf = dot(reprojW, depthPenalty) * accNormalConf;

            // Load previous exposure, previous diffuse history, and half-res bilateral AO.
            prevExp = asfloat(prevExpBuf.Load(srv_bias(2u)));

            float4 gDiffR = prevDiffTex.GatherRed(s1, gatherUV);
            float4 gDiffG = prevDiffTex.GatherGreen(s1, gatherUV);
            float4 gDiffB = prevDiffTex.GatherBlue(s1, gatherUV);
            float3 prevDiff = weighted_gather_rgb(reprojW, gDiffR, gDiffG, gDiffB) * prevExp;

            float3 cbMain512 = asfloat(cbMain_d[32].xyz);
            float  useRoughDisocc = asfloat(cbMain_d[13].w); // +208 .w
            float  specHistScale  = asfloat(cbMain_d[30].z); // +480 .z

            float conf = reprojConf;
            if (((matFlags & 23u) != 3u) & (useRoughDisocc > 0.0f) & !roughBit7 & (matId3 != 5u))
            {
                float4 gHalfZ = halfDepthAoTex.GatherGreen(s1, uv);
                float2 halfF = frac(mad(cbMain512.xy, uv, -0.5f));
                float2 halfOmf = 1.0f - halfF;
                float invSafeZ2 = 1.0f / max(0.00100000005f, linearZ);

                float4 halfPass = select(abs(gHalfZ - linearZ) * invSafeZ2 < 0.0500000007f, 1.0f, 0.0f);
                float4 hw = halfPass * float4(
                    halfF.y * halfOmf.x,
                    halfF.x * halfF.y,
                    halfF.x * halfOmf.y,
                    halfOmf.x * halfOmf.y);

                float halfAo = 1.0f;
                if (any(hw > 0.0f))
                {
                    float4 gHalfAo = halfDepthAoTex.GatherRed(s1, uv);
                    halfAo = dot(gHalfAo, hw) / (hw.x + hw.y + hw.z + hw.w);
                }

                float ao1 = saturate(halfAo);
                float ao2 = ao1 * ao1;
                float ao4 = ao2 * ao2;
                float prevRough2 = dot(reprojW, tapRough2);
                float2 cbMain176 = asfloat(cbMain_d[11].zw); // +176 .zw
                float invDenom = 1.0f / (cbMain176.x - cbMain176.y);
                invDenom = select(isinf(invDenom), abs(invDenom), invDenom);
                float roughRamp = saturate((abs(rough3 - prevRough2) - cbMain176.y) * invDenom);
                float roughMod = mad(cbMain512.z, rough3 - 1.0f, 1.0f);
                conf = (reprojConf * ao4) * roughRamp * roughMod;
            }

            float2 cbMain400 = asfloat(cbMain_d[25].xy);
            float roughMod4 = select(isMat1Or2 & (cbMain400.x > 0.0f), mad(cbMain400.y, 1.0f - rough4, rough4), rough4);

            specHistFactor = specHistScale * roughMod4;
            effHistCount = min((int)max(1.0f, 16.0f * conf * specHistFactor), histCount);
            int clampedHist = min(select(isMat1Or2, maxHistB, maxHistA), effHistCount);
            blendFactor = 1.0f - (1.0f / (float)clampedHist);
            meanOf = clampedHist;
            hasHistory = true;
            histDiff = prevDiff;
        }
    }

    // 5b. Moonshine: the soft shadow right under things is eight depth samples for every second pixel, another eight each
    // frame, and the mean of sixteen frames makes it smooth. Where it changes (`halfDepthAoTex`, the title's dilated mask
    // of that) and near what moves, the title keeps as good as no frames, so that the shadow follows at once: under a
    // moving car every pixel shows its own eight samples. DLSS and FSR keep that as detail, a grain, and the title's
    // own upscaler shows it too. There the light is the mean of pixels around, on the same surface, and of the frames before
    // where the shadow was then.
    uint  giFlags = asuint(giFlagsTex.Load(int3(pix, 0)).y);
    bool  hasSpec = ((giFlags >> 2u) & 1u) != 0u;
    float3 curSpecRaw = 0.0f;
    if (hasSpec)
    {
        curSpecRaw = curSpecTex.Load(int3(pix, 0)).xyz * expCur.x;
    }
    float calm = saturate((CALM_FRAMES - (float)meanOf) * (1.0f / 6.0f));
    const bool smooths = ((ud[1].w >> 30u) & 1u) != 0u;
    if (smooths)
    {
        // A pixel that is not a number would stay one through the frames, and reach the pixels beside it.
        hasHistory = hasHistory && finite(histDiff);
    }
    if (smooths & (surfaceClass == 0u) & ((calm > 0.0f) | !finite(curDiff) | !finite(curSpecRaw)))
    {
        // Two directions along the surface.
        float  side = select(N.z >= 0.0f, 1.0f, -1.0f);
        float  fa = -1.0f / (side + N.z);
        float  fb = N.x * N.y * fa;
        float3 alongU = float3(1.0f + side * N.x * N.x * fa, side * fb, -side * N.x);
        float3 alongV = float3(fb, side + N.y * N.y * fa, -N.y);

        Tilts diff = (Tilts)0;
        Tilts spec = (Tilts)0;
        add(diff, 1.0f, 0.0f, select(curDiff > 1.0f, sqrt(curDiff), curDiff));
        add(spec, 1.0f, 0.0f, tonemap_fwd(curSpecRaw, 1.0f));
        float  toPlane = dot(pos, N);
        float  perDepth = 1.0f / max(9.99999975e-06f, linearZ);
        [loop]
        for (uint i = 0u; i < 12u; ++i)
        {
            int2 at = int2(pix) + AROUND[i];
            if (any(at < 0) | any(at > int2(maxCoord)))
            {
                continue;
            }
            float d = depthTex.Load(int3(at, 0)).x;
            if (d == 0.0f)
            {
                continue;
            }
            float2 atUV  = (float2(at) + 0.5f) * screenParams.zw;
            float2 atNdc = float2(mad(atUV.x, 2.0f, -1.0f), mad(atUV.y, -2.0f, 1.0f));
            float3 atRay = float3(
                mad(cam8.z,  atNdc.x, mad(cam8.w,  atNdc.y, cam24.x)),
                mad(cam24.y, atNdc.x, mad(cam24.z, atNdc.y, cam24.w)),
                mad(cam40.x, atNdc.x, mad(cam40.y, atNdc.y, cam40.z)));
            float  atZ  = cam8.x / ((cam8.y + 1.0f) - d);
            float  off  = (dot(atRay * atZ, N) - toPlane) * perDepth;
            uint3  a8   = uint3(255.0f * gbufNormTex.Load(int3(at, 0)).xyz);
            uint   a24  = a8.x | (a8.y << 8u) | (a8.z << 16u);
            float3 atN  = decode_oct(mad(0.000488400517f, float2(a24 & 4095u, (a24 >> 12u) & 4095u), -1.0f));
            float  same = saturate(dot(atN, N));
            same *= same;
            // (Half of it at 0.6% of the distance off the plane: 6 cm at 10 m.)
            float  w = AROUND_WEIGHT[i >> 2u] * same * same * exp2(-30000.0f * off * off);
            if (w > 0.00100000005f)
            {
                float2 tilt = float2(dot(atN, alongU), dot(atN, alongV));
                float3 l = curDiffTex.Load(int3(at, 0)).xyz * expCur.x;
                add(diff, w, tilt, select(l > 1.0f, sqrt(l), l));
                if (hasSpec)
                {
                    float3 g = curSpecTex.Load(int3(at, 0)).xyz * expCur.x;
                    // (0: that pixel's reflection is a ray's, not the probes'.)
                    if (any(g > 0.0f))
                    {
                        add(spec, w, tilt, tonemap_fwd(g, 1.0f));
                    }
                }
            }
        }
        float3 here = light_here(diff);
        here = select(here > 1.0f, here * here, here);
        curDiff = finite(curDiff) ? lerp(curDiff, here, calm) : here;
        if (hasSpec)
        {
            here = light_here(spec);
            here /= max(1.0f - dot(here, LUMA_WEIGHTS), 0.00100000005f);
            curSpecRaw = finite(curSpecRaw) ? lerp(curSpecRaw, here, calm) : here;
        }
        diffOut = curDiff;

        // What moves around here, no farther than a metre and a half: where it was in the frame before, taken that it goes
        // along this surface (what is as high as the camera does not say). Of what they say the one nearest to the mean, as
        // a wheel turns.
        float  perPixel = linearZ * 2.0f * length(float3(cam8.z, cam24.y, cam40.x)) * screenParams.z;
        float3 found[12];
        float3 sum = 0.0f;
        float  sumOf = 0.0f;
        uint   count = 0u;
        [loop]
        for (uint m = 0u; m < 12u; ++m)
        {
            float2 to = float2(pix) + 0.5f + MOVERS[m] * min(1.0f / max(perPixel, 9.99999975e-06f), 0.125f * screenParams.y);
            if (any(to < 0.0f) | any(to > maxCoord))
            {
                continue;
            }
            float d = depthTex.Load(int3(to, 0)).x;
            if (d == 0.0f)
            {
                continue;
            }
            float2 toUV = (floor(to) + 0.5f) * screenParams.zw;
            float  toZ  = cam8.x / ((cam8.y + 1.0f) - d);
            float3 at   = toZ * view_ray(toUV, cam8, cam24, cam40);
            float  says = saturate(1.33333337f * (dot(at, N) / toPlane - 0.25f));
            if (abs(toZ - linearZ) > 4.0f | says <= 0.0f)
            {
                continue;
            }
            float2 way = mad(mvScale, mvTex.Load(int3(to, 0)).xy, toUV) - uv_before(at).xy;
            if (dot(way * screenParams.xy, way * screenParams.xy) > 0.0625f)
            {
                float3 ray = view_ray(toUV + way, cam8, cam24, cam40);
                float3 was = ray * (dot(at, N) / dot(ray, N)) - at;
                // (Two metres in a frame is 430 km/h at 60.)
                if (finite(was) && dot(was, was) < 4.0f)
                {
                    found[count++] = was;
                    sum += says * was;
                    sumOf += says;
                }
            }
        }
        if (count != 0u && enableReproj != 0u)
        {
            sum /= sumOf;
            float3 went = found[0];
            for (uint m = 1u; m < count; ++m)
            {
                float3 a = found[m] - sum;
                float3 b = went - sum;
                went = select(dot(a, a) < dot(b, b), found[m], went);
            }
            // The frame before there, where it is this same plane.
            float3 there  = uv_before(pos + went);
            float2 wasPix = mad(screenParams.xy, prevUV + (there.xy - uv_before(pos).xy), -0.5f);
            travelUV = (floor(wasPix) + 1.0f) * screenParams.zw;
            if (all(wasPix >= 0.0f) & all(wasPix < maxCoord))
            {
                float  wasZ = abs(there.z);
                float4 zs   = prevDepthTex.GatherRed(s0, travelUV);
                uint4  mt   = asuint(prevMetaTex.GatherRed(s0, travelUV));
                float2 fr   = frac(wasPix);
                float2 of   = 1.0f - fr;
                float4 near = saturate(2.0f - 100.0f * abs(abs(zs) - wasZ) / max(wasZ, 9.99999975e-06f));
                travelW = select((mt >> 6u) == 0u & zs != 0.0f, near, 0.0f) * float4(of.x * fr.y, fr.x * fr.y, fr.x * of.y, of.x * of.y);
                float all4 = dot(travelW, 1.0f);
                if (all4 > 0.25f)
                {
                    travelW /= all4;
                    keep = calm * (1.0f - 1.0f / KEPT_FRAMES);
                    prevExp = asfloat(prevExpBuf.Load(srv_bias(2u)));
                    float3 was = weighted_gather_rgb(travelW, prevDiffTex.GatherRed(s1, travelUV), prevDiffTex.GatherGreen(s1, travelUV),
                        prevDiffTex.GatherBlue(s1, travelUV)) * prevExp;
                    if (finite(was))
                    {
                        float3 now = select(curDiff > 1.0f, sqrt(curDiff), curDiff);
                        was = held_near(select(was > 1.0f, sqrt(was), was), now, deviation(diff));
                        // The title's own few frames go in after this.
                        now = lerp(now, was, keep);
                        curDiff = select(now > 1.0f, now * now, now);
                        diffOut = curDiff;
                    }
                    // (Below 0: that pixel had the probes' reflection too.)
                    float4 sw = select(zs < 0.0f, travelW, 0.0f);
                    float  s4 = dot(sw, 1.0f);
                    if (hasSpec && s4 > 0.25f)
                    {
                        was = weighted_gather_rgb(sw / s4, prevSpecTex.GatherRed(s1, travelUV), prevSpecTex.GatherGreen(s1, travelUV),
                            prevSpecTex.GatherBlue(s1, travelUV)) * prevExp;
                        if (finite(was))
                        {
                            float3 now = tonemap_fwd(curSpecRaw, 1.0f);
                            now = lerp(now, held_near(tonemap_fwd(was, 1.0f), now, deviation(spec)), keep);
                            curSpecRaw = now / max(1.0f - dot(now, LUMA_WEIGHTS), 0.00100000005f);
                        }
                    }
                }
            }
        }
    }

    if (hasHistory)
    {
        // Perceptually compressed HDR temporal blend for diffuse GI.
        float3 prevComp = select(histDiff > 1.0f, sqrt(histDiff), histDiff);
        float3 curComp  = select(curDiff  > 1.0f, sqrt(curDiff),  curDiff);
        float3 blended  = lerp(curComp, prevComp, blendFactor);
        diffOut = select(blended > 1.0f, blended * blended, blended);
    }

    // 6. Store diffuse GI, signed linear depth, octahedral normal, and packed history metadata.
    float3 diffFinal = diffOut * expCur.y;
    bool hasTrans = (giFlags & 8u) != 0u;

    if (packFlag != 0u)
    {
        RWTexture2D<float4> outDiffP = uavTab1_736;
        outDiffP[pix] = asfloat(pack_rgb9e5(diffFinal)).xxxx;
    }
    else
    {
        RWTexture2D<float4> outDiffU = uavTab1_704;
        outDiffU[pix] = float4(diffFinal, 0.0f);
    }

    RWTexture2D<float4> outLinearDepth = uavTab1_512;
    RWTexture2D<float4> outMeta        = uavTab1_544;
    RWTexture2D<float4> outNormalOct   = uavTab1_576;

    outLinearDepth[pix] = select(hasSpec, -linearZ, linearZ).xxxx;
    outNormalOct[pix]   = float4(encode_oct_unorm(N), 0.0f, 0.0f);

    uint rough2Packed = (uint)(0.428571463f * (float)roughBits3);
    uint metaWord = (surfaceClass << 6u) | (rough2Packed << 4u) | (uint)min(15, effHistCount);
    outMeta[pix] = asfloat(metaWord).xxxx;

    // Lazily compute shared tonemap parameters and view-ray alignment only when needed.
    uint packSpecFlag = cbTonemap_d[42].x;

    float tonemapScale = 0.0f;
    float viewAlign = 0.0f;
    if (hasSpec | (hasTrans & (blendFactor > 0.0f)))
    {
        tonemapScale = asfloat(cbTonemap_d[9].x) * expLutTex.Load(int3(0, 0, 0)).x;

        if (blendFactor > 0.0f)
        {
            float3 pr0 = asfloat(cbMain_d[21].xyz);
            float3 pr1 = asfloat(cbMain_d[22].xyz);
            float3 pr2 = asfloat(cbMain_d[23].xyz);
            float2 prevNdc = float2(mad(prevUV.x, 2.0f, -1.0f), mad(prevUV.y, -2.0f, 1.0f));
            float3 prevRay = float3(
                mad(pr0.x, prevNdc.x, mad(pr0.y, prevNdc.y, pr0.z)),
                mad(pr1.x, prevNdc.x, mad(pr1.y, prevNdc.y, pr1.z)),
                mad(pr2.x, prevNdc.x, mad(pr2.y, prevNdc.y, pr2.z)));
            float3 prevDir = normalize(prevRay * negMaxPrevDepth);
            float3 curDir  = normalize(pos);
            viewAlign = saturate((-dot(curDir, prevDir) - 0.995000005f) * 200.000198f);
        }
    }

    // 7. Specular GI temporal accumulation.
    if (hasSpec)
    {
        float3 curSpec = curSpecRaw;
        float3 tmSpec  = tonemap_fwd(curSpec, tonemapScale);

        if (blendFactor > 0.0f)
        {
            float4 gSpecR = prevSpecTex.GatherRed(s1, gatherUV);
            float4 gSpecG = prevSpecTex.GatherGreen(s1, gatherUV);
            float4 gSpecB = prevSpecTex.GatherBlue(s1, gatherUV);
            // The sign of the depth before says whose colour the history holds: below 0 the probes', else a ray's. The
            // console mixes both, and its rays' colours are smooth by then. Raw ones are not: one of them would stay as
            // a stain. So while the reflections are raw only the probes' are taken; four of them keep their weights, and
            // with none left it is the current sample. After Darner (GPL-3.0-or-later), which does it always.
            float4 specW = reprojW;
            float  specBlend = (blendFactor * specHistFactor) * viewAlign;
            if ((ud[1].w >> 31u) != 0u)
            {
                specW = select(prevProbe, reprojW, 0.0f);
                float specSum = specW.x + specW.y + specW.z + specW.w;
                bool  anyProbe = specSum > 0.0f;
                specW = select(all(prevProbe), specW, specW / select(anyProbe, specSum, 1.0f));
                specBlend = select(anyProbe, specBlend, 0.0f);
            }
            float3 prevSpec = weighted_gather_rgb(specW, gSpecR, gSpecG, gSpecB) * prevExp;
            if (smooths && !finite(prevSpec))
            {
                prevSpec = 0.0f;
                specBlend = 0.0f;
            }
            float3 tmPrevSpec = tonemap_fwd(prevSpec, tonemapScale);
            tmSpec = lerp(tmSpec, tmPrevSpec, specBlend);
        }

        float3 specFinal = tonemap_inv(tmSpec, tonemapScale) * expCur.y;

        if (packSpecFlag != 0u)
        {
            RWTexture2D<float4> outSpec2P = uavTab1_608;
            outSpec2P[pix] = asfloat(pack_rgb9e5(specFinal)).xxxx;
        }
        else
        {
            RWTexture2D<float4> outSpec2U = uavTab1_800;
            outSpec2U[pix] = float4(specFinal, 0.0f);
        }

        RWTexture2D<float4> outSpecAlways = uavTab1_768;
        outSpecAlways[pix] = float4(specFinal, 0.0f);
    }

    // 8. Secondary specular / translucent GI temporal accumulation.
    float3 transFinal = 0.0f;
    if (hasTrans)
    {
        float3 transVal = curTransTex.Load(int3(pix, 0)).xyz * expCur.x;

        if (blendFactor > 0.0f)
        {
            float4 gTR = prevTransTex.GatherRed(s1, gatherUV);
            float4 gTG = prevTransTex.GatherGreen(s1, gatherUV);
            float4 gTB = prevTransTex.GatherBlue(s1, gatherUV);
            float4 tw = select((gTR + gTG + gTB) > 0.0f, reprojW, 0.0f);
            float twSum = tw.x + tw.y + tw.z + tw.w;
            if (twSum > 0.0f)
            {
                float3 prevTransRaw = weighted_gather_rgb(tw, gTR, gTG, gTB) / twSum;
                if (any(prevTransRaw > 0.0f))
                {
                    float3 tmTrans     = tonemap_fwd(transVal, tonemapScale);
                    float3 tmPrevTrans = tonemap_fwd(prevTransRaw * prevExp, tonemapScale);
                    tmTrans = lerp(tmTrans, tmPrevTrans, (blendFactor * specHistFactor) * viewAlign);
                    transVal = tonemap_inv(tmTrans, tonemapScale);
                }
            }
        }

        transFinal = transVal * expCur.y;
    }

    if (packSpecFlag != 0u)
    {
        RWTexture2D<float4> outSpecP = uavTab1_640;
        outSpecP[pix] = select(hasTrans, asfloat(pack_rgb9e5(transFinal)).xxxx, 0.0f);
    }
    else
    {
        RWTexture2D<float4> outSpecU = uavTab1_672;
        outSpecU[pix] = float4(transFinal, 0.0f);
    }

    // 9. Half-resolution 6-5-5 temporal accumulation (even pixels only).
    if (((pix.x | pix.y) & 1u) == 0u)
    {
        uint2 halfPix = pix >> 1u;
        uint cur16 = asuint(curHalfTex.Load(int3(halfPix, 0)).x);
        float3 c = float3(
            saturate((float)(cur16 & 63u) * 0.0158730168f),
            saturate((float)((cur16 >> 6u) & 31u) * 0.0322580636f),
            saturate((float)((cur16 >> 11u) & 31u) * 0.0322580636f));

        if ((saturate(prevUV.x) == prevUV.x) & (saturate(prevUV.y) == prevUV.y))
        {
            uint2 prevHalfPix = uint2(round(prevPixF * 0.5f));
            uint prev16 = asuint(prevHalfTex.Load(int3(prevHalfPix, 0)).x);
            float3 p = float3(
                saturate((float)(prev16 & 63u) * 0.0158730168f),
                saturate((float)((prev16 >> 6u) & 31u) * 0.0322580636f),
                saturate((float)((prev16 >> 11u) & 31u) * 0.0322580636f));
            c = lerp(c, p, blendFactor);
        }

        uint p0 = (uint)(63.0f * saturate(c.x));
        uint p1 = (uint)(31.0f * saturate(c.y));
        uint p2 = (uint)(31.0f * saturate(c.z));
        uint packed16 = p0 | (p1 << 6u) | (p2 << 11u);

        RWTexture2D<float4> outHalfTex = uavTab1_832;
        outHalfTex[halfPix] = asfloat(packed16).xxxx;
    }
}
