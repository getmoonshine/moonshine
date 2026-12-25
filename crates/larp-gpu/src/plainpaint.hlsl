// The materials' pixel program of `LARP_PAINT=1`'s plain turns (`plainpaint.rs`):
// reads nothing. dxc -T ps_6_0 -E main -Fo plainpaint.dxil plainpaint.hlsl
struct Out { float4 t[8] : SV_Target; };
Out main()
{
    Out o;
    [unroll] for (uint i = 0; i < 8; i++) o.t[i] = 0.5;
    return o;
}
