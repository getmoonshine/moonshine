// Raw reflections (`raw_reflections`, off by default): rules for eight programs of the reflections, applied only where the
// option asks ([`super::set_raw_reflections`]). From Fidelity by 808squigg, by way of Anachronic 1.0.1-rc.1 (both
// GPL-3.0-or-later); what they change follows Beer by Foxhound's. The comments are Fidelity's, shortened where they speak
// of its other rules.
//
// While DLSS Ray Reconstruction takes the frames the title need not clean its reflections: NVIDIA's model does, and wants
// the rays as they were traced. Each program has four root constants (root parameter 2, user-data dwords 6 to 9, `s6` to
// `s9` as it is entered) of which it reads one at most, and writes over them soon after. The layer puts a word of its own
// in one it does not read (larp-gpu `rr/raw.rs`): 31, or a number for the frame, while Ray Reconstruction has the frames,
// and 0 otherwise. By 0 every rule computes what the title's code does.
//
// The programs are those that run where every pixel has a reflection of its own: traced at the size of the picture and
// resolved directly, not through the title's enlarging by two (`apps/larp`'s `gi_ultra.rs`).
&[
    // 4031c6c05fa7ec48, the opaque resolve. A group is 8 x 8 pixels, and a pixel reads a signed number, `v10`, at its own
    // position (0x328: table 1's dword 40, t397). At 0 the pixel has no reflection (0x334). Otherwise `|v10|` is a view
    // depth: the history is looked up where the point at that depth on the pixel's view ray falls in the last frame
    // (0x10e4-0x1110), the reflected point's mirror image. Below 0 it marks a pixel with a ray this frame (0x364,
    // `s[20:21]`). The pixel stores `current + (history - current) * w` for each of its colour's three numbers
    // (0x1ea0-0x1eb4), where `w`, `v13` (0x1e98), is `1 - 1 / n` for `n` frames kept (0x1e7c-0x1e94, `v11`) at a pixel with
    // a ray this frame, and 1.0 or 0.9 at one without (0x1e48-0x1e70: the history alone, or nearly).
    //
    // The rule: `1 - 1 / n` is shifted right by `s97`, the word, where it is made (0x1e94). It is a positive float, so by 31
    // it is 0.0 and a pixel with a ray this frame stores that ray's colour. The 0.9 becomes `s98` in place of the literal,
    // so the seven instructions after it move up a word and the shift takes the last. (Neither register is named by the
    // program.) A pixel without a ray this frame keeps the history, as the title has it: it has nothing else. The word is at
    // dword 7, `s7` as the program is entered: this program reads dword 6 (`s6` at 0x1080, the title's argument), and writes
    // `s7` at 0x38 before anything reads it.
    Code {
        len: 8768,
        fnv: 0xe827_beb1_db4e_c962,
        from: 0x0,
        to: 0xc,
        every_host: true,
        words: &[
            0xBEE1_0307, // 0 s_mov_b32 s97, s7: the word (v_nop, three words)
            0xBEE2_03FF, // 4 s_mov_b32 s98, 0.9
            0x3F66_6666,
        ],
    },
    Code {
        len: 8768,
        fnv: 0xe827_beb1_db4e_c962,
        from: 0x1e70,
        to: 0x1e98,
        every_host: true,
        words: &[
            0xD501_0004, // 1e70 v_cndmask_b32 v4, 1.0, s98, s[4:5] (lit(0x3f666666))
            0x0010_C4F2,
            0x0E12_1909, // 1e78 v_mul_legacy_f32 v9, v9, v12 (0x1e7c)
            0x0818_0F10, // 1e7c v_sub_f32 v12, v16, v7 (0x1e80)
            0x2012_12F2, // 1e80 v_max_f32 v9, 1.0, v9 (0x1e84)
            0x7E12_1109, // 1e84 v_cvt_i32_f32 v9, v9 (0x1e88)
            0x7E16_0B09, // 1e88 v_cvt_f32_i32 v11, v9 (0x1e8c)
            0x7E16_570B, // 1e8c v_rcp_iflag_f32 v11, v11 (0x1e90)
            0x0816_16F2, // 1e90 v_sub_f32 v11, 1.0, v11 (0x1e94)
            0x2C16_1661, // 1e94 v_lshrrev_b32 v11, s97, v11: no earlier frame mixed in
        ],
    },
    // dce085c07b9414b6, the blur after it. A pixel whose packed word (table 1's dword 24, `.y`) is not 0 (0x100) reads a
    // colour (0x11c: t389, the register the resolve reads its colour from) and stores it, or a weighted mean of it and its
    // neighbours' (0x24c-0x724), to u31 or u36, the registers the resolve stores to (0x848, 0x864). It takes the mean where
    // bit 2 of the word is clear (0x110-0x124) and two more tests hold; otherwise it branches to the store (0x788) with the
    // colour as it read it.
    //
    // The rule: the bit is `or`ed with `s97` where it is tested (0x110), so by 31 no pixel takes the mean and each stores the
    // colour it read. The `s_waitcnt` at 0x118, a no-op in translation, makes room: the `s_mov_b64` before it moves down a
    // word. The word is at dword 6: the program writes `s6` at 0x1c before anything reads it.
    Code {
        len: 2304,
        fnv: 0x6721_298c_9635_0f88,
        from: 0x0,
        to: 0xc,
        every_host: true,
        words: &[
            0xBEE1_0306, // 0 s_mov_b32 s97, s6: the word (v_nop, three words)
            0xBF80_0000, // 4 s_nop 0
            0xBF80_0000, // 8 s_nop 0
        ],
    },
    Code {
        len: 2304,
        fnv: 0x6721_298c_9635_0f88,
        from: 0x110,
        to: 0x11c,
        every_host: true,
        words: &[
            0xD771_0002, // 110 v_and_or_b32 v2, v2, 4, s97 (v_and_b32 v2, 4, v2): no mean taken
            0x0185_0902,
            0xBEB4_047E, // 118 s_mov_b64 s[52:53], exec (0x114; s_waitcnt lgkmcnt(0))
        ],
    },
    // 03e3e26783a5799b, CS_RayBudgeting_Cull_RayBinning (once a layer, opaque, glass and water: the layer in `s6`). A pixel
    // with a reflection to trace (`v21`, set at 0xa08) stays in EXEC at 0xa3c, and is given a ray this frame where `v20` is
    // not 0 (0xa4c): the title's pick, by the pixel's class in `v12`, of all four pixels of each 2x2 block, three, two or
    // one, turning with the frame (0x990-0xa00). The others are filled from their neighbours' rays. Nothing else reads `v20`.
    //
    // The rule: `v20` is `or`ed with `s97` in the `s_waitcnt` before the two tests (0xa38, a no-op in translation). By 31
    // every such pixel is given a ray.
    Code {
        len: 3456,
        fnv: 0xeb2a_d04b_8505_73f6,
        from: 0x0,
        to: 0xc,
        every_host: true,
        words: &[
            0xBEE1_0307, // 0 s_mov_b32 s97, s7: the word (v_nop, three words)
        ],
    },
    Code {
        len: 3456,
        fnv: 0xeb2a_d04b_8505_73f6,
        from: 0xa38,
        to: 0xa3c,
        every_host: true,
        words: &[
            0x3828_2861, // a38 v_or_b32 v20, s97, v20: a ray for every pixel (s_waitcnt lgkmcnt(0))
        ],
    },
    // The ray pre-passes, opaque (without and with steps on the screen) and water (the same). Each picks a place in a table of
    // 128 x 128 for a pixel's ray. By a number for the frame the place is another each frame and does not repeat every 128
    // pixels, so that what is left of the noise is noise. Keep the full render X (up to 16383) until the noise lookup. The
    // existing shift of Y by seven stays in place. BFI packs exactly the original low seven bits per axis for the stock path.
    // At these four sites only, `Lower::reflection_texel` uses the unwrapped inputs and the number at root dword 7. No
    // changes to slice selection, the sampling distribution stored in the table, ray count or resolve.
    //
    // 7168dd781ca7efb9
    Code {
        len: 12544,
        fnv: 0xaae9_fff3_0468_3566,
        from: 0x195c,
        to: 0x1964,
        every_host: true,
        words: &[
            0x3632_32FF, 0x0000_3FFF, // v_and_b32 v25, 0x3fff, v25
        ],
    },
    Code {
        len: 12544,
        fnv: 0xaae9_fff3_0468_3566,
        from: 0x1980,
        to: 0x198c,
        every_host: true,
        words: &[
            0xD54A_001A, // 1980 v_bfi_b32 v26, lit(0x3f80), v26, v25 (v_and_or_b32 v26, v26, lit(0x3f80), v25)
            0x0466_34FF,
            0x0000_3F80,
        ],
    },
    // fd8393c7f4e0e3da
    Code {
        len: 9472,
        fnv: 0xa722_cd79_7e15_a6b9,
        from: 0x1914,
        to: 0x191c,
        every_host: true,
        words: &[
            0x3622_22FF, 0x0000_3FFF, // v_and_b32 v17, 0x3fff, v17
        ],
    },
    Code {
        len: 9472,
        fnv: 0xa722_cd79_7e15_a6b9,
        from: 0x1930,
        to: 0x193c,
        every_host: true,
        words: &[
            0xD54A_0012, // 1930 v_bfi_b32 v18, lit(0x3f80), v18, v17 (v_and_or_b32 v18, v18, lit(0x3f80), v17)
            0x0446_24FF,
            0x0000_3F80,
        ],
    },
    // 049459e0c78e0d50
    Code {
        len: 3968,
        fnv: 0xd28b_9c54_f7b3_33fa,
        from: 0x5f4,
        to: 0x5fc,
        every_host: true,
        words: &[
            0x3634_34FF, 0x0000_3FFF, // v_and_b32 v26, 0x3fff, v26
        ],
    },
    Code {
        len: 3968,
        fnv: 0xd28b_9c54_f7b3_33fa,
        from: 0x67c,
        to: 0x688,
        every_host: true,
        words: &[
            0xD54A_001F, // 67c v_bfi_b32 v31, lit(0x3f80), v27, v26 (v_and_or_b32 v31, v27, lit(0x3f80), v26)
            0x046A_36FF,
            0x0000_3F80,
        ],
    },
    // 11276d0c8bbe180a
    Code {
        len: 6592,
        fnv: 0xdc7f_bbab_bafa_d7e6,
        from: 0x728,
        to: 0x730,
        every_host: true,
        words: &[
            0x3626_26FF, 0x0000_3FFF, // v_and_b32 v19, 0x3fff, v19
        ],
    },
    Code {
        len: 6592,
        fnv: 0xdc7f_bbab_bafa_d7e6,
        from: 0x734,
        to: 0x740,
        every_host: true,
        words: &[
            0xD54A_0027, // 734 v_bfi_b32 v39, lit(0x3f80), v20, v19 (v_and_or_b32 v39, v20, lit(0x3f80), v19)
            0x044E_28FF,
            0x0000_3F80,
        ],
    },
    // 441c0b3940ddfa2d, CS_TemporalResolveWater: the water's resolve at GI Ultra. (1069ceb574bc92ca, the glass's, is the same
    // program with other registers. Fidelity has these rules for it too, and tells Ray Reconstruction where glass is. The
    // layer here does not, so nothing would clean what glass shows: that is left to the title.)
    //
    // A group of 8 x 8 pixels first gathers the 10 x 10 texels around it (0x1c8-0x4e4). A texel takes the ray of its 2x2
    // block where the block's word (bits 24 and 25) names it as the pixel that traced (0x2d4-0x2f8); otherwise, and where the
    // word is -1 or has bit 29 (no ray), a ray at a random texel near it. Each is kept with its sign, + for the texel's own
    // ray. A pixel has a ray of its own where the centre's sign is + (`vcc`, made at 0x730; nothing writes it again before
    // the stores). The pixel then stores (0x1138), where it has history (`v21` not 0),
    // `current + (history - current) * s58` (0x10fc) with its own ray as `current`, or the history alone (clipped to the
    // window where the title asks) where it has none; and where it has no history the window's mean. It has none where its
    // point falls outside the last frame (0xd60), where the title's flag at the constants' 0x274 is 0 (0xd78), and where the
    // history's taps have no weight (0x1060).
    //
    // The rules. By 0 each computes what the title's code does.
    // - Whose ray a texel takes: the test drops its "another pixel of the block traced" term
    //   (`s_andn2_b64 s[2:3], s[2:3], s[98:99]`; `s[98:99]` is all ones by 31 and 0 by 0, made as the program is entered).
    //   With the cull's rule above every pixel traced, and each texel takes its own ray; one with no ray still takes a
    //   neighbour's. The four instructions after it move down a word, over an `s_nop`, and the branch is a word shorter.
    // - `s58` is cleared after its load (`s_andn2_b32 s58, s58, s98`, in the `s_waitcnt` at 0xf0; nothing else writes
    //   `s58`, and SCC is written again before anything reads it): a pixel with its own ray stores that ray, one without the
    //   history as before.
    // - A pixel with its own ray counts as having history: `v42`, which the program does not name, holds the word from its
    //   entry on, and is kept only where the pixel has its own ray (0xca8, in place of `v_mov_b32 v21, 0`). Where the title
    //   sets `v21` to 0 (0xcb4, in an `s_waitcnt`; 0x111c) or to whether the history's taps have weight (0x1068: 1 where they
    //   have, else 0), it is set to `v42` in place of the 0. Such a pixel stores its own ray where the title stores the
    //   window's mean: where the view uncovers a surface, at the first frame.
    Code {
        len: 4800,
        fnv: 0x804f_9c3b_337e_69ad,
        from: 0x0,
        to: 0x18,
        every_host: true,
        words: &[
            0xBEE1_0307, // 0 s_mov_b32 s97, s7: the word (v_nop, three words)
            0xBF07_8007, // 4 s_cmp_lg_u32 s7, 0
            0x85E2_80C1, // 8 s_cselect_b64 s[98:99], -1, 0
            0x7E54_0261, // c v_mov_b32 v42, s97 (v_nop, three words)
        ],
    },
    Code {
        len: 4800,
        fnv: 0x804f_9c3b_337e_69ad,
        from: 0xf0,
        to: 0xf4,
        every_host: true,
        words: &[
            0x8A3A_623A, // f0 s_andn2_b32 s58, s58, s98: no earlier frame mixed in (s_waitcnt lgkmcnt(0))
        ],
    },
    Code {
        len: 4800,
        fnv: 0x804f_9c3b_337e_69ad,
        from: 0x2ec,
        to: 0x300,
        every_host: true,
        words: &[
            0x8A82_6202, // 2ec s_andn2_b64 s[2:3], s[2:3], s[98:99]: each texel its own ray
            0x8882_0206, // 2f0 s_or_b64 s[2:3], s[6:7], s[2:3] (the title's 0x2ec)
            0x8880_0200, // 2f4 s_or_b64 s[0:1], s[0:1], s[2:3] (0x2f0)
            0xBE82_2400, // 2f8 s_and_saveexec_b64 s[2:3], s[0:1] (0x2f4)
            0xBF88_0040, // 2fc s_cbranch_execz 0x400 (0x2f8; s_nop)
        ],
    },
    Code {
        len: 4800,
        fnv: 0x804f_9c3b_337e_69ad,
        from: 0xca8,
        to: 0xcac,
        every_host: true,
        words: &[
            0x0254_5480, // ca8 v_cndmask_b32 v42, 0, v42, vcc: a ray of its own (v_mov_b32 v21, 0)
        ],
    },
    Code {
        len: 4800,
        fnv: 0x804f_9c3b_337e_69ad,
        from: 0xcb4,
        to: 0xcb8,
        every_host: true,
        words: &[
            0x7E2A_032A, // cb4 v_mov_b32 v21, v42 (s_waitcnt lgkmcnt(0))
        ],
    },
    Code {
        len: 4800,
        fnv: 0x804f_9c3b_337e_69ad,
        from: 0x1068,
        to: 0x1070,
        every_host: true,
        words: &[
            0xD501_0015, // 1068 v_cndmask_b32 v21, v42, 1, s[0:1] (v_cndmask_b32 v21, 0, 1, s[0:1])
            0x0001_032A,
        ],
    },
    Code {
        len: 4800,
        fnv: 0x804f_9c3b_337e_69ad,
        from: 0x111c,
        to: 0x1120,
        every_host: true,
        words: &[
            0x7E2A_032A, // 111c v_mov_b32 v21, v42 (v_mov_b32 v21, 0)
        ],
    },
]
