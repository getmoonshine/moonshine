//! Moonshine: other ways to write a program than the ones in use, for `larp-gpu` to race on the card (`trial`,
//! `LARP_JUDGE=1`). Inside [`with`] a translation on this thread turns the named choices round; the choices
//! themselves are switches read once a run, which stay as they are for every other translation. None changes what a
//! program binds, so a program written either way runs with the same root signature.

use std::cell::Cell;

/// Every float operation may be reordered and fused by the driver, those too whose operands feed a check for
/// infinities or a division. The race compares the results.
pub const FAST: u32 = 1;
/// Loops with one entry, one exit and one way round.
pub const LOOPS: u32 = 2;
/// Bit fields and small multiplies as shifts and masks.
pub const PLAIN: u32 = 4;
/// Values are kept, not worked out again near their use, and reads stay where the game has them.
pub const KEEP: u32 = 8;
/// No branches around lighting that comes to nothing.
pub const FLAT: u32 = 16;
/// Reads of memory as narrow as the game's.
pub const NARROW: u32 = 32;
/// Packed values by single steps.
pub const STEPS: u32 = 64;

/// Not a way to write a program but a test's: its texture reads left out, where that spoils the picture alone.
pub const NO_TEXTURES: u32 = 128;
/// The same with its reads of memory.
pub const NO_MEMORY: u32 = 256;

/// Reads beside each other in one, those too that are each held inside their buffer (`opt::join`).
pub const JOINED: u32 = 512;
/// The flakes in a car's paint end sooner far off.
pub const SPARKLE: u32 = 1024;

/// A lane goes through its own lights only, not its wave's (`opt::own`).
pub const OWN_LIGHTS: u32 = 2048;

/// The two halves of a console wave each go their own way, where the usual form has them meet (`by_hash::Rule::WaveWide`).
pub const HALVES: u32 = 4096;

/// The programs [`HALVES`] is for, in order: `CS_IrradianceCache_Shade` and `_ShadeSecondary`. 132 group barriers become 4,
/// and a quarter of the code goes. Their light loops test a lane's own bit, so nothing changes there. Their volume loops
/// have each lane weigh every volume any lane of the wave found (`by_hash::WHOLE`): apart, those found by its half. A
/// volume of another lane's cell alone should not reach the point, and `Primary_Shade`, with the same loops, always ran so.
pub const HALVES_PROGRAMS: &[u64] = &[0xa53a_7977_fe76_2268, 0xbe14_e72d_8636_2031];

/// Whether the halves go apart: in a race, or as the race was won ([`PROVEN`]).
pub(crate) fn apart() -> bool {
    on(HALVES)
}

/// Programs that won their race (`crate::judge` of the GPU layer) on an RTX 5060, in order, and the way they won with:
/// each beat the usual form by a tenth or more in the race and again in its final, with the same results. Behind the
/// name: how much quicker, in percent, in either. The surfaces ran in turns (`crate::parts` of that layer, 4.27), one
/// short race each: less sure. Used on NVIDIA unless `LARP_PROVEN=0`.
#[rustfmt::skip]
const PROVEN: &[(u64, u32)] = &[
    (0x010a_50ce_68d0_2c16, LOOPS), // InterpolateStrands: 38, 35
    (0x098f_c28e_4434_7a00, FAST), // InterpolateStrands: 21, 13
    (0x0a5d_4f90_47b3_dce4, PLAIN), // IntegrateIrradianceSH: 38, 17
    (0x1547_305c_505a_7559, LOOPS), // InterpolateStrands: 30, 35
    (0x19ac_d330_dacc_8f32, LOOPS), // a surface, VehicleLiveryOffDetailMapsOffDeferred_NoDeform: 11
    (0x21d2_7f78_5da6_d2b1, LOOPS), // InterpolateStrands: 36, 34
    (0x25c5_ee50_63e1_a41f, FAST), // InterpolateStrands: 21, 20
    (0x2af1_5279_e972_b948, JOINED), // a surface, VehicleLiveryOffOnlyDeferred_NoDeform: 42
    (0x3cf3_9f44_95b9_08d0, LOOPS), // SkinningDefaultVelocity: 38, 35
    (0x43e2_4028_d4a1_faef, LOOPS), // a surface, DeferredTextured: 14
    (0x47ec_4323_5084_505f, LOOPS), // a surface, DeferredTextured: 18
    (0x5b6e_ed17_c131_f881, LOOPS), // InterpolateStrands: 37, 33
    (0x6a04_b371_a8e2_6853, LOOPS), // ZeroOperation: 43, 11
    (0x77a7_af30_c430_cd16, LOOPS), // InterpolateStrands: 39, 34
    (0x8080_af82_aaac_33df, LOOPS), // InterpolateStrands: 40, 31
    (0x8866_d7d1_9733_564c, LOOPS), // a surface, VehicleLiveryOffDetailMapsOffDeferred: 26
    (0x9aa3_6296_68b8_e7ab, LOOPS), // InterpolateStrands: 35, 30
    (0xa53a_7977_fe76_2268, HALVES), // IrradianceCache_Shade: 14, over 393 pairs of turns (4.30)
    (0xb3e7_781d_53ff_8326, FLAT), // InterpolateStrands: 38, 28
    (0xb48d_48f8_304e_5bd3, LOOPS), // ScreenProbe_RayMiss: 25, 30
    (0xc47e_03e0_e394_6741, FAST | LOOPS), // SolvePerVertConstraint: 17, 16
    (0xee26_678c_df63_cf32, FLAT), // InterpolateStrands: 16, 18
    (0xf7c4_f227_a2a4_c4b2, FAST), // InterpolateStrands: 31, 30
    (0xf8f5_0ab8_5e7b_10bb, LOOPS), // DrawBatch: 30, 34
];

/// The programs [`OWN_LIGHTS`] is for, in order: those that light points of bounced light (`IrradianceCache_Shade` and its
/// kin, `Primary_Shade`) and what reflections hit (`RaytracingResolve`), whose lanes lie far from each other. Found by
/// writing every one of the game's so and counting the walks that went over.
#[rustfmt::skip]
pub const OWN_PROGRAMS: &[u64] = &[
    0x002f_8eb4_802d_eb36, 0x0094_11de_14bd_af7c, 0x0158_32d7_2477_fb26, 0x015c_cbad_2657_9e10,
    0x019b_bbc1_4964_fa81, 0x01a0_989d_ed26_08aa, 0x01cc_eb8d_45b5_2bf8, 0x024f_c71d_30ec_f62b,
    0x029e_551e_fc53_f959, 0x02af_016b_8128_4952, 0x02f7_c70b_1180_ad08, 0x031a_0cdf_7eea_05e4,
    0x043d_f98b_e027_0424, 0x04d4_6e79_34e1_fe24, 0x04f9_0cb1_9f94_0759, 0x05b9_39a0_705f_27ed,
    0x05ba_1830_5811_2919, 0x05ef_21a2_132d_b12d, 0x0698_9306_fb3b_54c2, 0x072f_5fe9_6efd_27e1,
    0x0753_e7f1_ebeb_1681, 0x0778_69cd_9b14_56ee, 0x07c6_ecf2_f7ff_4e69, 0x0801_d2ce_0fa5_e5e0,
    0x08ef_5b2a_a4d1_f252, 0x08f9_14ee_c26d_44e7, 0x091c_5b97_15bf_60ca, 0x0926_a680_fc26_dcba,
    0x09a1_42d2_6dee_cbba, 0x0a12_de46_c4d5_db08, 0x0ab9_2d33_b280_0cac, 0x0ac6_7171_6428_1c2d,
    0x0ae6_9044_bfd1_5035, 0x0aed_4662_a44c_df61, 0x0b3d_1562_9115_8496, 0x0bb6_4e3e_583c_4899,
    0x0bce_a570_530f_53d9, 0x0c01_20fc_b5aa_c198, 0x0cdb_9046_5313_3be0, 0x0d0e_7097_e89f_d890,
    0x0e8b_a5f6_5ada_ded2, 0x0efa_55e3_d495_2b26, 0x0f09_96fe_e054_5c14, 0x0f13_95e5_942c_a3b2,
    0x0f1e_a383_d368_b3c9, 0x0f68_78cf_07be_69b5, 0x0fbd_0340_052e_beb6, 0x110e_0d0b_ac2f_89a9,
    0x11bb_63df_fff0_8dcc, 0x1227_7d3f_e5b0_9f57, 0x12e3_75a4_a2dd_b4eb, 0x12ef_a841_43ac_3f9c,
    0x1351_f0ef_aa45_2416, 0x1378_934c_8174_f649, 0x137d_e2f8_a7ef_881c, 0x1459_863b_79e1_c6c1,
    0x1472_200c_a409_949b, 0x1512_b6b8_1c40_72ed, 0x154b_14f2_e160_15a1, 0x157d_961d_c763_b8a4,
    0x1662_2000_e3a3_0bf0, 0x168a_c102_b408_8dc9, 0x17ab_f892_ce45_874a, 0x17e3_2bc9_dbc5_54e2,
    0x1840_6421_ee8b_6e8f, 0x185f_ca8f_e0f3_c45b, 0x19c4_8e8d_f252_5284, 0x19de_2179_f549_fd39,
    0x1a72_961f_b4e9_1af0, 0x1b20_028f_c5fa_e124, 0x1b72_691c_4555_6780, 0x1be5_f31a_9bf4_5d93,
    0x1bea_280a_c0b0_105d, 0x1c02_f813_1c50_8c75, 0x1c13_2587_74db_7662, 0x1c26_8875_ec1a_e9b3,
    0x1c28_88d0_f2ee_3578, 0x1c60_50da_9b53_6890, 0x1c6c_a577_7439_0d61, 0x1c7d_12f6_1284_dde9,
    0x1cc4_a387_e7ab_270f, 0x1d85_ce5c_f064_5144, 0x1e05_feba_7731_51c1, 0x1e0a_f752_7af3_431b,
    0x1e1d_0a49_71e4_6f74, 0x1e49_47ea_da3d_9ee3, 0x1f7d_589e_25ac_7ae7, 0x1f8e_2bb1_d26f_9a53,
    0x1ff0_5fa9_d679_3947, 0x2006_d876_c438_c7f2, 0x2007_e47e_566d_5ca3, 0x203f_78ef_ece5_bbdf,
    0x20ed_134d_fe21_2910, 0x210b_038b_2c2a_6589, 0x2133_abe5_e36f_8449, 0x2192_5d87_ec79_4b3c,
    0x2208_774e_d891_9ab6, 0x228e_926c_4faa_c818, 0x22e1_0ac0_ddb8_bb73, 0x2302_56e2_0bfd_61ab,
    0x231d_2daa_6678_9312, 0x249d_03a5_04be_80d3, 0x254d_39dc_062c_cbd2, 0x2582_aab1_c7e6_68e5,
    0x25ec_3eb5_6b6b_4711, 0x26c3_7a5d_b501_97e6, 0x26d7_21e2_d277_c03b, 0x26fb_f87d_883e_1381,
    0x27a4_1d4c_8582_9617, 0x27ce_027e_7188_bed3, 0x27d1_334b_3958_bd4c, 0x27f3_7945_8a43_87e7,
    0x2815_8d32_2104_bce2, 0x291b_e4e5_0b12_72f1, 0x2964_f72e_0663_3f7c, 0x29b2_a8ec_6424_f269,
    0x29cc_57bb_8d70_4fdc, 0x2a22_7f58_5782_15a1, 0x2a49_e9ee_73aa_c24d, 0x2a4d_50f2_e99c_cc76,
    0x2ab2_457e_d761_7293, 0x2b7f_7490_8db2_fd5e, 0x2bf9_1065_944b_cff4, 0x2c2c_efe0_6f04_8390,
    0x2c3c_2602_cf51_d780, 0x2c6e_ff2f_d3d9_67c3, 0x2c8e_e60b_fd04_125f, 0x2cc6_decf_9a73_aedd,
    0x2d98_5a6f_d3ae_6e5d, 0x2de0_5f43_518e_9170, 0x2def_80b5_a666_7abc, 0x2e28_ea6f_b9da_d3c2,
    0x2ef2_8b3f_055c_f523, 0x2ef7_ed9b_fc24_9bff, 0x2fe0_7814_6e70_45ff, 0x3072_7a8e_4a68_fc64,
    0x310a_75ec_f7e2_c0e6, 0x3257_f01e_42c5_5983, 0x3266_52d2_3fe7_3e99, 0x32ea_e53e_f249_8b71,
    0x334c_f8d4_ab5e_2968, 0x33e4_acc9_4ea8_5bab, 0x345c_d621_73c3_75c7, 0x34e0_2886_9986_bcaf,
    0x3525_6c37_0615_e650, 0x353b_2ff8_b104_0ce4, 0x365a_74ae_25a0_2341, 0x369e_1cf9_bc7d_c155,
    0x36a6_31c5_7b93_f93b, 0x36bc_bae3_c6ee_20b3, 0x371f_c6b7_dad5_f271, 0x3780_1617_a570_a3c1,
    0x3800_28da_a270_6e89, 0x389d_2a50_fc6e_6018, 0x38a5_2b25_8e5d_26bb, 0x3934_246f_b674_f317,
    0x3961_3a32_023e_4def, 0x398d_9722_80d6_62ef, 0x3a22_184f_3b17_f637, 0x3a59_b63b_97ad_1abd,
    0x3a65_9496_1b92_47e7, 0x3ad0_a1c1_e5f5_91d2, 0x3b16_8eb0_6ebd_1f89, 0x3b47_ec04_e064_477f,
    0x3b74_1eb7_70b9_9f1f, 0x3b7b_226a_0af4_5f46, 0x3b9d_6c2d_daae_83d8, 0x3bc3_bfd1_cec3_5a7f,
    0x3be6_6cd8_abe8_095d, 0x3c5e_dc27_25a3_9f30, 0x3cf8_a8fc_81e6_458d, 0x3d03_a8a8_8ad6_670e,
    0x3d10_c5ac_254b_9a3d, 0x3d54_7602_bded_b4eb, 0x3d7a_f3f3_75b8_62bd, 0x3e05_36ff_12f1_a0fa,
    0x3e7e_04c0_3727_b40c, 0x3ec3_7174_114f_18dc, 0x3fa1_fda3_5402_c93f, 0x4076_9e6c_239f_937d,
    0x40a3_2233_402d_b4cb, 0x40be_5789_9866_8a29, 0x4121_071b_5398_393a, 0x4121_7059_b1eb_768a,
    0x4128_68f4_42f3_638e, 0x4181_9a1d_0f88_5f45, 0x4397_16b7_afba_87b0, 0x43a9_fcb6_c263_6c61,
    0x43c7_2d85_c4d8_6ffe, 0x44a6_3aac_0ea8_9a86, 0x44ab_1bd3_cd64_59a6, 0x44df_b4c9_f4f5_8355,
    0x45d2_5d3d_28d7_248a, 0x464f_5ba0_daa4_d1bb, 0x4653_9424_133f_9b74, 0x4697_ffef_9784_0f87,
    0x46a7_f7fa_e3d2_a65c, 0x46c2_5132_e6d2_2a04, 0x46dc_6c87_0454_c7a6, 0x470a_bab5_c440_c9c8,
    0x4764_46ed_cac7_d521, 0x4799_75ca_9ff7_e370, 0x4831_be51_e2dd_bb5b, 0x4865_4f1a_6ce7_f688,
    0x48ec_c7b4_d096_8151, 0x4993_5789_e06a_9b08, 0x49c9_aea8_6d41_6b02, 0x49f2_638c_5dde_0b23,
    0x4a55_d212_cc63_c4ad, 0x4a94_c9ad_f5b2_a83d, 0x4b46_61fd_9113_cd4a, 0x4b89_a97e_d9df_be2d,
    0x4c57_3a76_d2ee_ba04, 0x4c78_0a47_1589_d843, 0x4c93_9cff_28c2_e1d6, 0x4ca6_0aaf_ca49_0f58,
    0x4e0e_2e2b_e4ae_c51c, 0x4e69_dc87_70bf_27fc, 0x4eac_a33e_f0b5_c5ac, 0x4f0d_3d0c_96a7_54f7,
    0x4f89_5b74_b86a_c34f, 0x5002_dc85_5d7c_1bdd, 0x501f_0865_fdf4_5dfd, 0x503c_f21e_e399_2b39,
    0x5068_b601_7357_05a4, 0x5094_9ebf_ee9e_b51d, 0x50fe_6dbe_276e_004f, 0x511b_165e_8c6f_13f1,
    0x5134_0b47_03f0_e042, 0x514b_2105_ad3d_15de, 0x5152_9682_c38a_2bc1, 0x5153_7126_2d6d_a9f5,
    0x5175_3502_5e08_4ebd, 0x51b4_b188_1981_e654, 0x5201_8f93_785d_6723, 0x52ab_310c_43b9_f99c,
    0x52b8_4c47_ea41_1af2, 0x5375_22c6_2080_5a34, 0x54c8_e659_7f9c_b705, 0x5585_8df1_827e_d9d0,
    0x569d_5818_db75_55f3, 0x56e5_46e0_8e2e_0bf5, 0x57a3_fad0_3cac_36af, 0x57a8_9b3e_2e61_ac25,
    0x57a9_9301_636e_ec5a, 0x58a0_85bb_8210_cccc, 0x5904_bb0b_d887_a152, 0x5926_80ab_3803_1b20,
    0x595f_2141_e585_c320, 0x5a51_983c_7d66_607b, 0x5b07_cf10_2c5f_b661, 0x5b9f_648f_b542_38f9,
    0x5bb4_f587_ecce_90c4, 0x5c82_b795_26ec_2376, 0x5d06_1e6a_ed59_c57d, 0x5d14_dbfb_09c8_184f,
    0x5d4a_d8bd_a637_1f79, 0x5dc7_c4ab_c75d_1545, 0x5ddd_2ca3_80fd_74d8, 0x5e92_d32f_d0c1_15f1,
    0x5ece_cdeb_8cd2_35c2, 0x5f53_4ee8_ed14_f12f, 0x5f8c_f29b_7636_48eb, 0x5f97_0e9e_4759_4541,
    0x5fdb_c49b_328e_81d2, 0x604a_8dee_ada9_0f0c, 0x6180_e676_25d7_1b41, 0x61d7_c333_3b73_892d,
    0x62d2_680b_4de7_7b54, 0x631d_7f5b_c269_2fd2, 0x6429_1515_aee9_dee9, 0x6498_50fa_d69f_9228,
    0x64cc_fcf6_dbda_1152, 0x6508_0b29_d91a_422f, 0x65e3_b4b0_759b_4d0a, 0x65f8_02ba_40eb_4a87,
    0x6640_4798_a567_d7db, 0x664a_24a1_9f9d_f45a, 0x6741_1716_42c9_3081, 0x67c3_5520_04ac_a7aa,
    0x67fb_9cdd_cf54_3d91, 0x681f_89ee_dac2_69a3, 0x687a_6c8d_bd8d_7389, 0x690e_a04f_96a1_4884,
    0x6a00_947a_db96_51a9, 0x6a19_b6c5_2002_3886, 0x6a20_509b_65f9_a5f1, 0x6a60_8f20_53e6_04b5,
    0x6a7f_cb54_bf24_6310, 0x6b5f_333e_886b_1030, 0x6c86_597c_4a6c_9c5a, 0x6ce2_2dd1_4d87_6fc0,
    0x6d1f_1af8_7409_128d, 0x6deb_f18b_ceee_5f8d, 0x6ea3_2501_4572_ed8d, 0x6ecb_5deb_3af4_0c9c,
    0x6f85_9da7_a888_02de, 0x7007_ec7e_2ae0_0712, 0x7019_cc71_ca38_4dc7, 0x706c_4f9c_b0f4_cbfd,
    0x70b1_e13d_e6df_8585, 0x70e7_8ff3_961d_953a, 0x7196_1bdd_346c_45f8, 0x7197_96c2_b324_593d,
    0x71ac_5a0b_99a5_1edd, 0x71d5_752d_4d13_974c, 0x721c_6b98_cc12_9aa5, 0x72ee_7db2_a361_ed65,
    0x72ff_c690_df10_1ebb, 0x7364_921e_d673_344b, 0x741a_9dbb_1172_6187, 0x7477_b30d_3a90_be1a,
    0x747c_bfa1_7dd7_b24d, 0x7493_0ddd_74e3_6464, 0x7514_cdc5_4e3c_9502, 0x755e_dfc1_003a_cdc6,
    0x7583_5efd_55ca_7167, 0x7583_98ef_7c32_ee31, 0x759a_ade8_ac03_d23d, 0x75cb_dae3_b2da_61bf,
    0x7658_f143_3b3e_e4b8, 0x76cf_c873_3e52_1f35, 0x7722_237b_2d9f_9568, 0x7758_64f2_dfc8_8998,
    0x775d_94fa_817e_fe16, 0x7761_5112_be1f_c7e3, 0x77af_7ade_e630_83f5, 0x7818_5548_3aad_9a70,
    0x781e_845d_3e7d_dced, 0x788d_8560_1b22_821f, 0x7954_7b8d_831b_bcb0, 0x797b_9088_0091_722f,
    0x79e8_f081_1d07_f017, 0x7c7c_52f5_9ed8_d8d8, 0x7c80_10df_a98a_4a9e, 0x7cb3_38ec_aeac_0aa9,
    0x7ce8_3073_9b01_8ff3, 0x7d3d_547e_81d1_d118, 0x7dcd_3a41_2a15_7e2c, 0x7e23_fb9a_6be4_71fa,
    0x7e27_2e40_4d9a_61d1, 0x7e39_630e_36c5_9e15, 0x7ea1_d4d3_aca2_0da4, 0x7f05_ddab_7717_99a9,
    0x7f0b_6f36_3e03_b1fb, 0x7f4e_f84f_10ee_483b, 0x7f6c_3d8d_319e_6d29, 0x7fb2_16a0_c6de_e3a9,
    0x811e_c827_9c97_c1f6, 0x81c7_c8d1_bd09_a944, 0x8354_7e5a_9e05_81a7, 0x8487_07be_5ef2_843c,
    0x84a0_6428_e6e4_55ab, 0x84d6_f253_344d_b38e, 0x858c_b998_4a20_a09d, 0x8592_f1d4_f803_5dc0,
    0x85c4_2c66_4890_10c0, 0x85df_3e0b_2a2e_72af, 0x8638_0b03_6b00_d3fc, 0x8694_15c2_d19e_36f6,
    0x86ec_5195_c2fa_82af, 0x871f_1215_f671_882c, 0x8747_9c00_5e2b_4043, 0x88d6_48c9_0512_4388,
    0x88ef_1209_4a20_a42c, 0x88f6_e5d9_3449_43be, 0x891b_d7a5_134b_f22d, 0x896c_d6b4_8e0b_735e,
    0x89cc_3adb_9b3b_587e, 0x89d4_abe4_9e73_0d80, 0x8a06_8d3c_7bcc_cc01, 0x8a13_d3da_7f64_b8d1,
    0x8aae_6058_589b_edbc, 0x8b78_9540_787c_e9b8, 0x8ba1_3a83_55a5_3b91, 0x8c99_10d1_77e9_22b6,
    0x8cd8_c852_0c79_1196, 0x8d5d_3f97_3690_50bd, 0x8da5_0e10_dd1d_5cdf, 0x8dc9_19cd_dcf1_ee78,
    0x8ddb_224e_f5dd_08ab, 0x8dfd_f0d1_c35e_cea8, 0x8e86_96b9_16e3_b141, 0x901e_a503_9cef_0f12,
    0x9096_00ef_f697_581d, 0x90b0_2e69_b900_16a6, 0x9118_e859_d349_ab3f, 0x9211_a9c1_bb57_341b,
    0x9264_6708_c365_1a59, 0x92bf_545a_f375_8416, 0x9422_aad3_6669_2af1, 0x9453_e092_e33f_7f9c,
    0x945f_aaed_7eda_27dd, 0x9494_f1b9_9c92_c281, 0x94ba_76b4_f1e2_67dd, 0x94ca_5843_3790_47d8,
    0x94f5_0b50_20a6_9895, 0x9506_d52d_41ab_fd92, 0x9588_ffb2_478b_45fc, 0x97c8_165d_c4f7_7bea,
    0x9898_a993_d489_6967, 0x98b2_8a02_8bb1_ab2a, 0x9a13_e9c1_3c57_411f, 0x9a6e_b0b3_5e95_6927,
    0x9aa6_1fc9_3f91_d095, 0x9b12_35ce_3bb3_d161, 0x9b18_e7f3_33c1_d4f9, 0x9b48_4cbe_dc2d_7cfc,
    0x9baa_27bb_6588_9d34, 0x9cdb_bfa2_055a_c39a, 0x9cfd_9c09_2e1d_5a97, 0x9d18_0fa0_ccd5_2a27,
    0x9d49_62b0_3185_c07b, 0x9dc1_b864_9775_4e73, 0x9dd2_8e16_445d_6477, 0x9e5d_eb7c_c4c2_e068,
    0x9e64_4939_6406_69fc, 0x9e88_ce62_2749_2d86, 0x9edf_8a82_67e7_7699, 0x9eeb_a5c4_a5cc_1bff,
    0x9f1e_01df_5796_c330, 0x9fb1_ebea_2c1a_32d4, 0xa0a0_74e2_d868_e618, 0xa0ce_4bef_0ae9_7c3f,
    0xa126_6cc7_391a_e0d6, 0xa1bb_b095_cb9b_a1c2, 0xa235_2b9e_2e96_87eb, 0xa2d8_80ad_5dea_1f45,
    0xa356_d933_075c_6552, 0xa374_b2c9_62e6_58ae, 0xa39a_e782_4fe6_71cc, 0xa3f1_68d1_790b_bff9,
    0xa416_9662_a354_9d17, 0xa438_ee47_aaa8_8b91, 0xa47d_0bb7_c7e1_e8ca, 0xa4df_980a_1c65_fdbe,
    0xa539_9b21_4713_f180, 0xa53a_7977_fe76_2268, 0xa57b_5ad3_2276_f8c0, 0xa5dc_db5a_b74b_eaeb,
    0xa5ed_733f_cbc9_048d, 0xa60f_2ec7_c2ff_300b, 0xa627_31e9_0739_f195, 0xa653_98c1_1dbc_32ca,
    0xa664_ce85_c7ed_8514, 0xa706_3551_ab31_b18b, 0xa732_84b6_0aa3_03ed, 0xa7ae_f9e1_57cc_c7fb,
    0xa7bb_eaed_c8e6_3360, 0xa7d9_b706_b346_5142, 0xa81d_e501_c6f6_ddcd, 0xa887_48f4_d223_a920,
    0xa893_b565_f109_94b2, 0xa97b_0de6_386e_ca68, 0xa9da_8d8c_2187_3245, 0xaa10_7f09_0718_11ca,
    0xaa22_1f46_9520_e809, 0xaac9_1f96_d755_5409, 0xaae1_43ad_4554_b35b, 0xab19_eae0_7e10_1c34,
    0xac8b_0f8a_8a9e_0c79, 0xad1c_f51b_8a6c_7096, 0xad66_a7c4_bb2a_77d9, 0xad87_67d2_da84_35b8,
    0xadc7_6dda_a3a1_3d20, 0xadd2_d88b_8878_85ee, 0xafca_4e78_16c7_0b95, 0xafe3_fb6e_266a_a5d1,
    0xb05d_94d3_4dca_4d2b, 0xb084_beb3_ae6e_27e3, 0xb1b9_0a2b_3a76_dbaa, 0xb243_3b5b_9845_e711,
    0xb24f_f526_0e7c_73cd, 0xb261_0b50_1662_71d1, 0xb2a7_9b56_df1b_85a1, 0xb2ff_2ef0_d6c9_8dd7,
    0xb364_2a96_ba44_3130, 0xb3a4_28c1_444c_8e47, 0xb3d1_9bbf_be97_1a8b, 0xb421_33da_5f18_f92a,
    0xb507_5976_aab8_a28f, 0xb511_98ae_aa43_4f1a, 0xb55f_324f_b9f9_fd51, 0xb56c_b522_7f57_e719,
    0xb671_c90c_ad4a_71ee, 0xb69e_f139_ecd3_b757, 0xb74e_f432_b198_9b12, 0xb7a7_fb5b_a593_4a89,
    0xb7c3_5dde_db2c_5cc3, 0xb7fc_9aa1_61db_dff0, 0xb80c_d30e_37e3_fa05, 0xb829_a51c_2c2d_4551,
    0xb836_83e4_8aba_b9bd, 0xb849_f3f7_5c47_a541, 0xb967_e77f_0832_eab9, 0xba1d_9b18_a9a5_71c1,
    0xba8d_7e91_86d1_3c60, 0xbb9c_7015_8c1e_22f8, 0xbba6_6bbd_55cb_d9a0, 0xbc76_13a3_8819_a1f2,
    0xbd23_2dec_3bec_4319, 0xbd2f_4c28_4a45_b3bc, 0xbd48_d109_e0b6_5217, 0xbddf_cc32_48f5_1318,
    0xbe14_e72d_8636_2031, 0xbe25_4519_c3e1_5f64, 0xbe85_f65a_5865_6cec, 0xbe91_ff7e_ef5b_7852,
    0xbecf_87cc_d8fd_c1d7, 0xbf1a_5424_e1b2_4d5b, 0xbff3_7585_17ad_9142, 0xc0b9_134f_a622_f802,
    0xc115_81d6_3846_6192, 0xc1c7_f6c2_e8d5_d2a5, 0xc2f4_8c28_4c42_6430, 0xc3cb_00c5_82d2_6394,
    0xc402_3b5d_a8f2_ce0d, 0xc414_29a8_461b_2032, 0xc45f_e323_80ec_2ef4, 0xc478_48ab_e71e_05bb,
    0xc4a6_e4fc_f36a_2033, 0xc59b_ba94_2079_b5d6, 0xc5a3_550a_de4c_767e, 0xc5bf_838f_820f_cc2e,
    0xc5ee_a470_6e29_0002, 0xc60f_282e_136b_76c7, 0xc629_ea49_5ad5_be01, 0xc816_8a63_4714_84b5,
    0xc896_e7b5_4e00_286a, 0xc898_bcae_5656_e417, 0xc8a9_2fb8_6f31_447f, 0xc8d8_2097_d68a_feae,
    0xc915_8941_815a_ee62, 0xc985_aaf5_07dd_3152, 0xca20_fb3e_42f8_4692, 0xca27_a20b_6913_26fa,
    0xca39_62cb_8c67_4650, 0xcb10_06bb_4ef5_10ad, 0xccb2_ef0f_6122_3a15, 0xccc6_eb3a_3ef3_e935,
    0xce09_86e9_22fd_40d1, 0xce4a_a8c4_600d_85c5, 0xcea6_cddd_5326_f6f0, 0xcf00_00f4_537a_dc5e,
    0xcf4c_e294_accd_d428, 0xcf9b_c2ab_0b87_e572, 0xcfb2_1609_d5f6_a845, 0xcfbf_2108_3054_0a52,
    0xd013_0073_bb6f_7a7d, 0xd03d_2f08_eac2_2af2, 0xd159_096c_20e5_be8d, 0xd21a_e5d0_eaaa_c74c,
    0xd295_a7bb_8b39_cd5d, 0xd2b0_73bd_d272_bda7, 0xd2c5_2fcd_9369_85b4, 0xd2ee_ffa9_f876_f56a,
    0xd37e_e2c1_b91e_b44a, 0xd391_7417_a4e4_f05d, 0xd3c2_bcd6_9864_ab66, 0xd432_89c1_1944_a7a1,
    0xd434_3b9a_6e4f_2717, 0xd46d_fa0a_9022_64ca, 0xd46f_9bb8_0b40_a33f, 0xd4f6_7ba4_e4e6_95fa,
    0xd578_4d99_1f31_64ab, 0xd5b9_c94a_30d7_cf28, 0xd5ef_4f2b_b16d_9fa3, 0xd66a_8e12_bc1b_27f9,
    0xd69f_7577_0edf_6e01, 0xd6a3_7102_5bcf_7e02, 0xd6db_a265_fd10_bc2b, 0xd6e3_a104_264d_d4c6,
    0xd779_2cca_59ed_128f, 0xd7ad_7fca_cbe5_2893, 0xd7ef_f81e_fdc9_6061, 0xd84c_0ca9_2452_e526,
    0xd8dd_e91b_9e50_a4cc, 0xd96e_054e_72a7_2ab2, 0xd996_0eda_3ab4_c793, 0xd9c7_3fe6_83ef_7785,
    0xd9ef_db70_d39c_1c86, 0xdab8_612e_a72a_c214, 0xdb0b_0fd0_2ddc_8a93, 0xdb40_7448_7392_0422,
    0xdbba_7e08_0e26_ec20, 0xdbda_d6ff_83aa_db1c, 0xdbdf_9f9d_f42b_2c69, 0xdc65_695e_569a_b466,
    0xdd00_2690_745e_c22d, 0xdd17_c8da_5c1c_c0d5, 0xdd18_ab2b_9c21_b361, 0xde31_4b30_ec34_ee35,
    0xde4e_3af6_6d68_d980, 0xde63_a341_789d_addc, 0xdf1c_34cb_6d9d_bcfa, 0xdf28_ea82_c24d_c056,
    0xdf68_7340_27b2_d0c3, 0xdfa0_cc44_b459_11d6, 0xdfee_f669_b851_78f5, 0xdffa_fa60_5262_9c85,
    0xe05a_2c13_64dd_1988, 0xe09b_484b_7400_df95, 0xe107_201b_7701_a928, 0xe148_ad14_c65c_1dfd,
    0xe14c_a287_9156_a091, 0xe14f_f497_47e4_3acb, 0xe1a6_549a_4718_256b, 0xe1b7_3b0e_1f8d_3c72,
    0xe211_ec7b_2591_9742, 0xe2bb_b611_de65_11d4, 0xe30d_21f0_d7cc_0880, 0xe315_87e8_b64a_7e25,
    0xe45b_aebc_6a72_e818, 0xe480_4e5d_8753_7072, 0xe500_d9c6_7eb7_cec1, 0xe574_2545_a359_1526,
    0xe592_9e83_3978_d558, 0xe596_f88f_20c3_ec8f, 0xe5c6_b41b_b2ad_b46c, 0xe5d4_1b7e_3006_b249,
    0xe5fc_a2b9_5c85_3817, 0xe685_f008_0b14_4a9c, 0xe79b_0196_ae5e_27d5, 0xe79d_d4bd_900b_4200,
    0xe812_77c8_be37_103b, 0xe824_63da_e16a_79ee, 0xe920_d925_82cb_15f1, 0xe932_a28b_aa58_153e,
    0xea27_5444_6fe2_e1d0, 0xea55_f4b1_64fa_2fb0, 0xeaeb_10a2_2b9d_6d7d, 0xeb47_e845_b2cb_0eba,
    0xeb62_e8e1_0b72_f527, 0xebd6_6fe3_453f_755d, 0xec5b_cfd7_dd20_c68d, 0xec85_44c3_b04d_de27,
    0xec99_2130_e4f7_387e, 0xecd6_7a43_8c64_e75d, 0xecdc_3a46_f8db_7a5d, 0xed9d_f95f_1d43_fd4f,
    0xedd6_b833_25de_97ca, 0xee0f_481d_a452_0f33, 0xee4c_89fe_a116_872c, 0xee63_6271_b480_f425,
    0xefdb_8133_aabc_37fe, 0xf018_c205_b519_9d39, 0xf064_1885_a831_1319, 0xf0af_a89e_cfb6_944e,
    0xf0de_d3c8_f537_287b, 0xf0fa_d1ae_48ad_b805, 0xf169_0b76_6e32_ad76, 0xf170_f741_28b8_5209,
    0xf191_4c6c_99d9_577d, 0xf1d5_66c1_e044_b018, 0xf2b0_5cae_4e26_c094, 0xf32e_9279_590a_a073,
    0xf3c0_0fa8_63de_bb3b, 0xf3c7_2658_d0a6_42e1, 0xf421_5fc6_f4a1_1aa9, 0xf429_d615_1c64_ce9e,
    0xf447_e1cd_a168_409b, 0xf606_667f_e7c6_b893, 0xf60e_a2c9_d69c_ac35, 0xf639_f0fc_07d7_a39b,
    0xf655_d721_9b80_23ec, 0xf6a0_d66f_51a0_8d1f, 0xf736_07ad_12ab_905d, 0xf753_7175_09f8_ea20,
    0xf770_aa17_80a8_878e, 0xf7b5_88a6_cdd6_0598, 0xf885_8586_452e_1ae7, 0xf96d_5cb8_d72d_9461,
    0xfa05_6dc3_e38c_de75, 0xfbdc_c8e0_4b7f_68d6, 0xfc0c_d9b8_9add_e3ab, 0xfc0d_cb1f_5312_423f,
    0xfc31_1dcf_2edb_1fe9, 0xfc40_d615_85d7_a20a, 0xfcdd_5aab_1f58_e5ee, 0xfcf8_79f8_a407_a4a9,
    0xfdfd_1675_ebbd_57bc, 0xfea2_76ef_543c_780c, 0xfeb2_0711_9a4a_496c, 0xff26_2438_1144_7aed,
    0xffa2_3aec_3187_f880, 0xffb8_9aac_3c3b_d89c,
];

/// Those worth a race of their own, and two that go together.
pub const RACED: &[(&str, u32)] = &[
    ("own lights", OWN_LIGHTS),
    ("free math", FAST),
    ("shaped loops", LOOPS),
    ("plain integers", PLAIN),
    ("values kept", KEEP),
    ("no branches", FLAT),
    ("narrow reads", NARROW),
    ("free math and shaped loops", FAST | LOOPS),
];

thread_local! {
    static NOW: Cell<u32> = const { Cell::new(0) };
    static WON: Cell<u32> = const { Cell::new(0) };
    static WENT: Cell<usize> = const { Cell::new(0) };
}

/// `choice` as it is, or turned round where a race asks for `trick`.
pub(crate) fn turned(trick: u32, choice: bool) -> bool {
    choice != on(trick)
}

pub(crate) fn on(trick: u32) -> bool {
    (NOW.get() | WON.get()) & trick != 0
}

/// The program this thread translates from now on.
pub(crate) fn program(hash: u64, nvidia: bool) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = nvidia && *ON.get_or_init(|| super::lower::env_switch_on("LARP_PROVEN"));
    WON.set(if on { PROVEN.binary_search_by_key(&hash, |p| p.0).map_or(0, |i| PROVEN[i].1) } else { 0 });
}

pub(crate) fn went(reads: usize) {
    WENT.set(WENT.get().max(reads));
}

/// The reads left out by this thread's translations since the last call.
pub fn reads_gone() -> usize {
    WENT.replace(0)
}

/// Translates in `f` with `tricks`.
pub fn with<R>(tricks: u32, f: impl FnOnce() -> R) -> R {
    struct Back(u32);
    impl Drop for Back {
        fn drop(&mut self) {
            NOW.set(self.0);
        }
    }
    let _back = Back(NOW.replace(tricks));
    f()
}

/// The names of `tricks`.
pub fn name(tricks: u32) -> &'static str {
    RACED.iter().find(|r| r.1 == tricks).map_or("as it is", |r| r.0)
}

#[test]
fn a_program_that_won_is_written_that_way_and_the_next_is_not() {
    assert!(PROVEN.is_sorted_by_key(|p| p.0));
    program(PROVEN[0].0, true);
    assert!(on(PROVEN[0].1));
    program(PROVEN[0].0, false);
    assert!(!on(PROVEN[0].1));
    program(1, true);
    assert_eq!(WON.get(), 0);
}

#[test]
fn a_race_leaves_the_choices_as_they_were() {
    assert!(turned(FAST, true) && !turned(FAST, false));
    with(FAST | LOOPS, || {
        assert!(!turned(FAST, true) && turned(LOOPS, false) && !turned(PLAIN, false));
        with(0, || assert!(!on(FAST)));
        assert!(on(FAST));
    });
    assert!(!on(FAST));
    assert_eq!([name(FAST), name(0), name(FAST | LOOPS)], ["free math", "as it is", "free math and shaped loops"]);
}
