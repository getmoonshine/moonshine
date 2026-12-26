// Moonshine: the shadows of lamps hold still (`LARP_STEADY_LAMPS`; the build with STEADY=1 lies in `shader-replace/steady`).
//
// The five programs that trace these shadows (CS_TraceShadowRays_{Full,FullAdaptive,Half,Quarter,Eighth}) mix each new ray
// into what the pixel had: old + (new - old) / n, n the frames it has been followed, three at most (two bits of the atlas).
// So a third of the edge of a soft shadow is one frame's luck, for good, and it crawls: under a console's softer picture
// less than in a sharp one. No upscaler comes before it, Ray Reconstruction neither.
//
// Here a pixel at its third frame or later takes an eighth of the new one. Reckoned with rays that hit by chance: the
// change from frame to frame is 0.04 to 0.4 of what it was in the middle of an edge, the light the same.
// - A pixel that stood in full light or full shadow and gets the other starts over, so what moves is halfway there in
//   two frames, as before.
// - The atlas keeps six bits of the root. An eighth of a small difference is less than its step, and a spot would stay
//   darker for good after a shadow went by. So the step is taken or not by chance, in proportion, and the last bit at once.
#ifndef STEADY
#define STEADY 0
#endif
#if STEADY
// The part of the new value (`old + part * change`). `seen`: the frames before this one; `count`: with it, as it is stored.
float steady_part(float seen, float old, float change, float chance, inout uint count)
{
    if (!(seen >= 3.0f) || change == 0.0f)
        return 1.0f / asfloat(count);
    if (abs(change) < 0.04f)
        return 1.0f;
    if (abs(change) > 0.75f && (old > 0.95f || old < 0.05f))
    {
        count = asuint(1.0f);
        return 1.0f / 3.0f;
    }
    float aim = clamp(old + 0.125f * change, 0.0f, 1.0f);
    float step = floor(63.0f * sqrt(aim));
    float low = (step / 63.0f) * (step / 63.0f);
    float next = min(step + 1.0f, 63.0f) / 63.0f;
    float high = next * next;
    float above = high > low ? (aim - low) / (high - low) : 0.0f;
    float kept = frac(chance * 61.7f) < above ? high : low;
    return (kept - old) / change;
}
#endif
