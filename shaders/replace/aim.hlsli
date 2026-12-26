// Moonshine's aim test (`LARP_TREE_FIND=1`, `crates/larp-gpu/src/treefind.rs`): what threw the shadow in the middle of the
// screen. Only the second build of these programs has it (`shader-replace/aim`); in the plain one AIM_HIT is nothing.
#ifdef AIM
RWByteAddressBuffer aim_out : register(u252, space1);
// Behind what else counts in that buffer (`rt.rs`, `AIM_AT`): how many were written, then 64 places of 64 dwords.
#define AIM_AT 34064u

uint aim_load(uint root, uint table, uint at)
{
    uint list = asuint(asfloat(table_lists.Load<uint>((min((((root + table) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
    uint shift = asuint(asfloat(view_shifts.Load<uint>((min((min(list, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
    return asuint(asfloat(heap_ByteAddressBuffer(NonUniformResourceIndex(min(list, 999999u))).Load<uint>(min(at + shift, 2147483584u))));
}

void aim_hit(uint program, float2 at_screen, uint root, uint records, uint things, uint contribution, uint geometry, uint id, uint primitive, float t)
{
    if (any(abs(at_screen - 0.5f) > float2(0.0011f, 0.0019f)))
        return;
    uint n;
    aim_out.InterlockedAdd(AIM_AT, 1u, n);
    uint at = AIM_AT + 16u + (n & 63u) * 256u;
    uint index = (contribution & 16383u) + geometry;
    aim_out.Store(at + 4u, program);
    aim_out.Store4(at + 8u, uint4(contribution, geometry, id, primitive));
    aim_out.Store2(at + 24u, uint2(asuint(t), index));
    for (uint i = 0u; i < 29u; ++i)
        aim_out.Store(at + 32u + 4u * i, aim_load(root, records, index * 116u + 4u * i));
    for (uint j = 0u; j < 17u; ++j)
        aim_out.Store(at + 148u + 4u * j, aim_load(root, things, ((id >> 10u) & 8191u) * 68u + 4u * j));
    // (Whole only where both are the same.)
    aim_out.Store(at + 252u, n + 1u);
    aim_out.Store(at, n + 1u);
}
#define AIM_HIT(program, x, y, root, records, things) aim_hit(program, float2(x, y), root, records, things, rq.CommittedInstanceContributionToHitGroupIndex(), \
    rq.CommittedGeometryIndex(), rq.CommittedInstanceID(), rq.CommittedPrimitiveIndex(), rq.CommittedRayT())
#else
#define AIM_HIT(program, x, y, root, records, things)
#endif
