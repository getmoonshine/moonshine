// From Prosecco 6.0.0 (city_positions.hlsli, GPL-3.0). The layouts: crate::rt `copy_layout`.
// Both formats keep the prefix table. Each result is the pool byte address
// of one full-precision corner. No position fetch when the triangle is absent.
uint3 rt_triangle(uint copy, uint geometry, uint primitive)
{
    if (copy == RT_NONE)
        return RT_NONE;
    uint header = rt_pool.Load(copy);
    uint geometries = header & 0x7fffffffu;
    if (geometry >= geometries)
        return RT_NONE;
    uint2 first = rt_pool.Load2(copy + 4u + 4u * geometry);
    if (primitive >= first.y - first.x)
        return RT_NONE;
    uint base = copy + 4u * (geometries + 2u);
    const uint3 corners = uint3(0u, 12u, 24u);
    if ((header & 0x80000000u) == 0u)
        return (base + 36u * (first.x + primitive)) + corners;
    uint descriptor = rt_pool.Load(base + 4u * geometry);
    uint start = copy + 4u * (descriptor & 0x7fffffffu);
    if ((descriptor & 0x80000000u) == 0u)
        return (start + 36u * primitive) + corners;
    uint indices = start + 12u * primitive;
    return indices + rt_pool.Load3(indices);
}
