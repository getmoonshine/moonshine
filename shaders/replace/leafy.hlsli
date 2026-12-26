// Moonshine: leaves in the ray-traced shadows of trees (`shader-replace/leafy`, `LARP_LEAFY_SHADOWS=0` without).
//
// For rays the game has a simple shape of a tree's leaves, and its shadow programs let every piece of a material of type 3 stop
// the sun: whole blots. What such a piece looks like is in its record: for leaves the cut-off of their picture (+84) is 0.1. So
// where a ray meets one of those, it now stops only if there is a leaf at that place, and goes on through the gap otherwise.
// The leaves are made up, in the thing's own space, so they stay with it; the game's pictures cannot be used, the simple shape
// has no place on them. Seen on a round tree, palms and shrubs; trunks, poles, cars and houses have other records.
//
// Only the second build of these programs has it: in the plain one LEAF_HERE and LEAF_AT are nothing.
#ifdef LEAFY
#define LEAF_CELL 0.19f
#define LEAF_CLUMP 0.6f
#define LEAF_LEAST 0.66f
#define LEAF_MORE 0.68f
#define LEAF_LONG 0.2f
#define LEAF_WIDE 0.094f
static float3 leaf_at = 0.0f.xxx;
// p: where the ray meets the shape, in the thing's own space, in metres.
uint leaf_hash(uint x) { x ^= x >> 16u; x *= 0x7feb352du; x ^= x >> 15u; x *= 0x846ca68bu; x ^= x >> 16u; return x; }
float leaf_part(uint x) { return float(x & 1023u) * (1.0f / 1023.0f); }
bool leaf_solid(float3 p)
{
    // Leaves in cells, one each, turned any way: a flat egg, at most 40 by 19 centimetres.
    float3 g = p * (1.0f / LEAF_CELL) - 0.5f;
    float3 c = floor(g);
    int3 cell = int3(c);
    // A twig's worth of them is thick or thin.
    float3 b = floor(p * (1.0f / LEAF_CLUMP));
    int3 clump = int3(b);
    uint t = leaf_hash(uint(clump.x) * 73856093u ^ uint(clump.y) * 19349663u ^ uint(clump.z) * 83492791u);
    float many = LEAF_LEAST + LEAF_MORE * leaf_part(t);
    for (uint i = 0u; i < 8u; ++i)
    {
        int3 q = cell + int3(int(i & 1u), int((i >> 1u) & 1u), int(i >> 2u));
        uint h = leaf_hash(uint(q.x) * 1597334677u ^ uint(q.y) * 3812015801u ^ uint(q.z) * 2798796415u);
        if (leaf_part(h >> 22u) > many)
            continue;
        uint k = leaf_hash(h + 0x9e3779b9u);
        float3 at = p - (float3(q) + 0.5f + 0.5f * (float3(leaf_part(h), leaf_part(h >> 10u), leaf_part(k)) - 0.5f)) * LEAF_CELL;
        float z = leaf_part(k >> 10u) * 2.0f - 1.0f;
        float a = leaf_part(k >> 20u) * 6.2831853f;
        float r = sqrt(max(1.0f - z * z, 0.0f));
        float along = dot(at, float3(r * cos(a), r * sin(a), z));
        float off = dot(at, at) - along * along;
        float reach = 1.0f - along * along * (1.0f / (LEAF_LONG * LEAF_LONG));
        if (reach > 0.0f && off < reach * reach * (LEAF_WIDE * LEAF_WIDE))
            return true;
    }
    return false;
}

// A record of type 3, at `record` of view `list` (`shift`: where that view begins).
bool leaf_stops(uint list, uint record, uint shift)
{
    uint cut = asuint(asfloat(heap_ByteAddressBuffer(list).Load<uint>(min(record + 84u + shift, 2147483584u))));
    return cut != 0x3dcccccdu || leaf_solid(leaf_at);
}
#define LEAF_AT leaf_at = rq.CandidateObjectRayOrigin() + rq.CandidateTriangleRayT() * rq.CandidateObjectRayDirection();
#define LEAF_HERE(list, record, shift) && leaf_stops(list, record, shift)
#else
#define LEAF_AT
#define LEAF_HERE(list, record, shift)
#endif
