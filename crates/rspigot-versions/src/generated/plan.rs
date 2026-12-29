use crate::plan::{
    ConfigPlan, ExtraTag, ExtraTags, RegistryGaps, SyncedData, SyncedEntries, TagEntries,
};
use rspigot_protocol::Protocol;

static NO_GAPS: RegistryGaps = RegistryGaps {
    skipped_registries: &[],
    entries_with_data: &[],
};

static V26_1_GAPS: RegistryGaps = RegistryGaps {
    skipped_registries: &[
        "minecraft:decorated_pot_pattern",
        "minecraft:block_transformer",
        "minecraft:worldgen/block_state_provider",
        "minecraft:sulfur_cube_archetype",
    ],
    entries_with_data: &[
        SyncedData {
            registry: "minecraft:worldgen/biome",
            entry: "minecraft:dappled_forest",
            json: "{\"attributes\":{\"minecraft:audio/background_music\":{\"default\":{\"max_delay\":24000,\"min_delay\":12000,\"sound\":\"minecraft:music.overworld.forest\"}},\"minecraft:visual/fog_color\":\"#ccd8e2\",\"minecraft:visual/sky_color\":\"#7ca3ff\",\"minecraft:visual/water_fog_color\":\"#375154\"},\"downfall\":0.6,\"effects\":{\"dry_foliage_color\":\"#8c3a04\",\"foliage_color\":\"#e68e30\",\"grass_color\":\"#df6827\",\"water_color\":\"#375154\"},\"has_precipitation\":true,\"temperature\":0.6}",
        },
        SyncedData {
            registry: "minecraft:worldgen/biome",
            entry: "minecraft:sulfur_caves",
            json: "{\"attributes\":{\"minecraft:audio/background_music\":{\"default\":{\"max_delay\":24000,\"min_delay\":12000,\"sound\":{\"sound_id\":\"minecraft:music.overworld.sulfur_caves\"}}},\"minecraft:visual/fog_color\":\"#8cb831\",\"minecraft:visual/sky_color\":\"#78a7ff\",\"minecraft:visual/water_fog_color\":\"#17543c\"},\"downfall\":0.4,\"effects\":{\"grass_color\":\"#aba64f\",\"water_color\":\"#34bf89\"},\"has_precipitation\":true,\"temperature\":0.8}",
        },
        SyncedData {
            registry: "minecraft:damage_type",
            entry: "minecraft:sulfur_cube_hot",
            json: "{\"effects\":\"burning\",\"exhaustion\":0.1,\"message_id\":\"sulfurCubeHot\",\"scaling\":\"when_caused_by_living_non_player\"}",
        },
        SyncedData {
            registry: "minecraft:jukebox_song",
            entry: "minecraft:bounce",
            json: "{\"comparator_output\":8,\"description\":{\"translate\":\"jukebox_song.minecraft.bounce\"},\"length_in_seconds\":234.0,\"sound_event\":{\"sound_id\":\"minecraft:music_disc.bounce\"}}",
        },
    ],
};

static V26_1: ConfigPlan = ConfigPlan {
    core_pack_versions: &["26.1", "26.1.1", "26.1.2"],
    extra_registries: &[],
    extra_entries: &[],
    extra_tags: &[
        ExtraTags {
            registry: "minecraft:block",
            tags: &[
                ExtraTag {
                    name: "minecraft:concrete_powder",
                    entries: TagEntries::Ids(&[
                        726, 727, 728, 729, 730, 731, 732, 733, 734, 735, 736, 737, 738, 739, 740,
                        741,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:convertable_to_mud",
                    entries: TagEntries::Ids(&[9, 10, 1121]),
                },
                ExtraTag {
                    name: "minecraft:nether_carver_replaceables",
                    entries: TagEntries::Ids(&[
                        1, 2, 4, 6, 984, 1123, 285, 288, 924, 9, 10, 1121, 1122, 59, 1116, 1160, 8,
                        11, 373, 875, 866, 672, 868, 286, 287,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:overworld_carver_replaceables",
                    entries: TagEntries::Ids(&[
                        1, 2, 4, 6, 984, 1123, 9, 10, 1121, 1122, 59, 1116, 1160, 8, 11, 373, 37,
                        39, 38, 554, 484, 485, 486, 487, 488, 489, 490, 491, 492, 493, 494, 495,
                        496, 497, 498, 499, 44, 45, 1011, 1012, 276, 278, 1000, 35, 40, 41, 106,
                        595, 998, 556, 1145, 1146,
                    ]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:item",
            tags: &[ExtraTag {
                name: "minecraft:brewing_fuel",
                entries: TagEntries::Ids(&[1125]),
            }],
        },
    ],
};

static V26_2_GAPS: RegistryGaps = RegistryGaps {
    skipped_registries: &[
        "minecraft:decorated_pot_pattern",
        "minecraft:block_transformer",
        "minecraft:worldgen/block_state_provider",
    ],
    entries_with_data: &[SyncedData {
        registry: "minecraft:worldgen/biome",
        entry: "minecraft:dappled_forest",
        json: "{\"attributes\":{\"minecraft:audio/background_music\":{\"default\":{\"max_delay\":24000,\"min_delay\":12000,\"sound\":\"minecraft:music.overworld.forest\"}},\"minecraft:visual/fog_color\":\"#ccd8e2\",\"minecraft:visual/sky_color\":\"#7ca3ff\",\"minecraft:visual/water_fog_color\":\"#375154\"},\"downfall\":0.6,\"effects\":{\"dry_foliage_color\":\"#8c3a04\",\"foliage_color\":\"#e68e30\",\"grass_color\":\"#df6827\",\"water_color\":\"#375154\"},\"has_precipitation\":true,\"temperature\":0.6}",
    }],
};

static V26_2: ConfigPlan = ConfigPlan {
    core_pack_versions: &["26.2"],
    extra_registries: &[],
    extra_entries: &[],
    extra_tags: &[
        ExtraTags {
            registry: "minecraft:block",
            tags: &[
                ExtraTag {
                    name: "minecraft:convertable_to_mud",
                    entries: TagEntries::Ids(&[9, 10, 1149]),
                },
                ExtraTag {
                    name: "minecraft:nether_carver_replaceables",
                    entries: TagEntries::Ids(&[
                        1, 2, 4, 6, 984, 1151, 285, 288, 924, 9, 10, 1149, 1150, 59, 1144, 1188, 8,
                        11, 373, 875, 866, 672, 868, 286, 287,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:overworld_carver_replaceables",
                    entries: TagEntries::Ids(&[
                        1, 2, 4, 6, 984, 1151, 9, 10, 1149, 1150, 59, 1144, 1188, 8, 11, 373, 37,
                        39, 38, 554, 484, 485, 486, 487, 488, 489, 490, 491, 492, 493, 494, 495,
                        496, 497, 498, 499, 44, 45, 1042, 1043, 276, 278, 1027, 35, 40, 41, 106,
                        595, 1025, 556, 1173, 1174, 1012, 998, 999,
                    ]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:item",
            tags: &[ExtraTag {
                name: "minecraft:brewing_fuel",
                entries: TagEntries::Ids(&[1153]),
            }],
        },
    ],
};

static V26_3: ConfigPlan = ConfigPlan {
    core_pack_versions: &["26.3"],
    extra_registries: &[],
    extra_entries: &[],
    extra_tags: &[],
};

static V26_4: ConfigPlan = ConfigPlan {
    core_pack_versions: &["26.4"],
    extra_registries: &[
        SyncedEntries {
            registry: "minecraft:block_sound_set",
            entries: &[
                "minecraft:amethyst_block",
                "minecraft:amethyst_cluster",
                "minecraft:ancient_debris",
                "minecraft:anvil",
                "minecraft:azalea",
                "minecraft:azalea_leaves",
                "minecraft:bamboo",
                "minecraft:bamboo_sapling",
                "minecraft:bamboo_wood",
                "minecraft:bamboo_wood_hanging_sign",
                "minecraft:basalt",
                "minecraft:big_dripleaf",
                "minecraft:blue_ice",
                "minecraft:bone_block",
                "minecraft:brittle_ice",
                "minecraft:cactus_flower",
                "minecraft:calcite",
                "minecraft:candle",
                "minecraft:cave_vines",
                "minecraft:chain",
                "minecraft:cherry_leaves",
                "minecraft:cherry_sapling",
                "minecraft:cherry_wood",
                "minecraft:cherry_wood_hanging_sign",
                "minecraft:chiseled_bookshelf",
                "minecraft:chiseled_soulshale",
                "minecraft:cinnabar",
                "minecraft:cobweb",
                "minecraft:copper",
                "minecraft:copper_bulb",
                "minecraft:copper_golem_statue",
                "minecraft:copper_grate",
                "minecraft:coral_block",
                "minecraft:creaking_heart",
                "minecraft:crop",
                "minecraft:decorated_pot",
                "minecraft:decorated_pot_cracked",
                "minecraft:deepslate",
                "minecraft:deepslate_bricks",
                "minecraft:deepslate_tiles",
                "minecraft:dried_ghast",
                "minecraft:dripstone_block",
                "minecraft:fire",
                "minecraft:flowering_azalea",
                "minecraft:froglight",
                "minecraft:frogspawn",
                "minecraft:frosted_ice",
                "minecraft:fungus",
                "minecraft:gilded_blackstone",
                "minecraft:glass",
                "minecraft:glow_lichen",
                "minecraft:grass",
                "minecraft:gravel",
                "minecraft:hanging_roots",
                "minecraft:hanging_sign",
                "minecraft:hard_crop",
                "minecraft:heavy_core",
                "minecraft:honey_block",
                "minecraft:ice",
                "minecraft:ice_crystal",
                "minecraft:icicle",
                "minecraft:iron",
                "minecraft:ladder",
                "minecraft:lantern",
                "minecraft:large_amethyst_bud",
                "minecraft:leaf_litter",
                "minecraft:lily_pad",
                "minecraft:lodestone",
                "minecraft:mangrove_roots",
                "minecraft:medium_amethyst_bud",
                "minecraft:metal",
                "minecraft:moss",
                "minecraft:moss_carpet",
                "minecraft:mud",
                "minecraft:mud_bricks",
                "minecraft:muddy_mangrove_roots",
                "minecraft:nether_bricks",
                "minecraft:nether_gold_ore",
                "minecraft:nether_ore",
                "minecraft:nether_sprouts",
                "minecraft:nether_wart",
                "minecraft:nether_wood",
                "minecraft:nether_wood_hanging_sign",
                "minecraft:netherite_block",
                "minecraft:netherrack",
                "minecraft:nylium",
                "minecraft:packed_ice",
                "minecraft:packed_mud",
                "minecraft:pink_petals",
                "minecraft:pointed_dripstone",
                "minecraft:polished_deepslate",
                "minecraft:polished_tuff",
                "minecraft:poplar_leaves",
                "minecraft:potent_sulfur",
                "minecraft:powder_snow",
                "minecraft:red_shrub",
                "minecraft:resin",
                "minecraft:resin_bricks",
                "minecraft:rooted_dirt",
                "minecraft:roots",
                "minecraft:sand",
                "minecraft:scaffolding",
                "minecraft:sculk",
                "minecraft:sculk_catalyst",
                "minecraft:sculk_sensor",
                "minecraft:sculk_shrieker",
                "minecraft:sculk_vein",
                "minecraft:shelf",
                "minecraft:shelf_mushroom",
                "minecraft:shroomlight",
                "minecraft:slime_block",
                "minecraft:small_amethyst_bud",
                "minecraft:small_dripleaf",
                "minecraft:snow",
                "minecraft:soul_sand",
                "minecraft:soul_soil",
                "minecraft:spawner",
                "minecraft:sponge",
                "minecraft:spore_blossom",
                "minecraft:stem",
                "minecraft:stone",
                "minecraft:straw_bed",
                "minecraft:sulfur",
                "minecraft:sulfur_spike",
                "minecraft:suspicious_gravel",
                "minecraft:suspicious_sand",
                "minecraft:sweet_berry_bush",
                "minecraft:trial_spawner",
                "minecraft:tuff",
                "minecraft:tuff_bricks",
                "minecraft:vault",
                "minecraft:vine",
                "minecraft:wart_block",
                "minecraft:weeping_vines",
                "minecraft:wet_grass",
                "minecraft:wet_sponge",
                "minecraft:wood",
                "minecraft:wool",
            ],
        },
        SyncedEntries {
            registry: "minecraft:dispense_behavior",
            entries: &[
                "minecraft:armor_stand",
                "minecraft:boat",
                "minecraft:bone_meal",
                "minecraft:brush",
                "minecraft:carved_pumpkin",
                "minecraft:chest",
                "minecraft:default",
                "minecraft:default_projectile",
                "minecraft:dropper",
                "minecraft:empty_bucket",
                "minecraft:equipment",
                "minecraft:filled_bucket",
                "minecraft:fire_charge",
                "minecraft:firework_rocket",
                "minecraft:flint_and_steel",
                "minecraft:glass_bottle",
                "minecraft:glowstone",
                "minecraft:honeycomb",
                "minecraft:minecart",
                "minecraft:potion",
                "minecraft:shears",
                "minecraft:shulker_box",
                "minecraft:spawn_egg",
                "minecraft:thrown_potion",
                "minecraft:tnt",
                "minecraft:wind_charge",
                "minecraft:wither_skeleton_skull",
            ],
        },
    ],
    extra_entries: &[
        SyncedEntries {
            registry: "minecraft:worldgen/biome",
            entries: &["minecraft:ice_caves"],
        },
        SyncedEntries {
            registry: "minecraft:sulfur_cube_archetype",
            entries: &["minecraft:cold"],
        },
        SyncedEntries {
            registry: "minecraft:jukebox_song",
            entries: &["minecraft:flurry"],
        },
        SyncedEntries {
            registry: "minecraft:block_transformer",
            entries: &["minecraft:honeycomb"],
        },
    ],
    extra_tags: &[
        ExtraTags {
            registry: "minecraft:block",
            tags: &[
                ExtraTag {
                    name: "minecraft:face_occluding_ice_blocks",
                    entries: TagEntries::Ids(&[326, 738, 737]),
                },
                ExtraTag {
                    name: "minecraft:ice_cave_ore_replaceables",
                    entries: TagEntries::Ids(&[1126, 614]),
                },
                ExtraTag {
                    name: "minecraft:ice_crevasse_replaceables",
                    entries: TagEntries::Ids(&[1, 2, 4, 6, 1266, 1085, 1126, 614]),
                },
                ExtraTag {
                    name: "minecraft:jukebox_containers",
                    entries: TagEntries::Ids(&[
                        245, 527, 1222, 1223, 1224, 1225, 1226, 1227, 1228, 1229,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:large_icicle_replaceable",
                    entries: TagEntries::Ids(&[1126, 1, 1266, 614]),
                },
                ExtraTag {
                    name: "minecraft:melts_icicle_above",
                    entries: TagEntries::Ids(&[739]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/avoid_in_air",
                    entries: TagEntries::Ids(&[450]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/damage_cautious",
                    entries: TagEntries::Ids(&[213, 1247, 1248, 1249]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/damaging",
                    entries: TagEntries::Ids(&[332, 961]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/drop_down",
                    entries: TagEntries::Ids(&[
                        373, 371, 375, 376, 372, 369, 370, 991, 992, 377, 379, 374, 378, 584, 1198,
                        1199, 1200, 1201, 1202, 1203, 1204, 1205, 428, 1260,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/leaves",
                    entries: TagEntries::Ids(&[
                        97, 94, 95, 101, 100, 98, 96, 106, 107, 102, 99, 103, 104, 105,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/open",
                    entries: TagEntries::Ids(&[0, 894, 895]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/powder_snow",
                    entries: TagEntries::Ids(&[1140]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/rails",
                    entries: TagEntries::Ids(&[267, 136, 137, 539]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/sticky",
                    entries: TagEntries::Ids(&[1013]),
                },
                ExtraTag {
                    name: "minecraft:triggers_ambient_ice_block_sounds",
                    entries: TagEntries::Ids(&[326]),
                },
                ExtraTag {
                    name: "minecraft:triggers_ambient_ice_crystal_sounds",
                    entries: TagEntries::Ids(&[614]),
                },
                ExtraTag {
                    name: "minecraft:wall_side_shape_override",
                    entries: TagEntries::Ids(&[1013]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:block_sound_set",
            tags: &[ExtraTag {
                name: "minecraft:sounds_wooden",
                entries: TagEntries::Names(&[
                    "minecraft:wood",
                    "minecraft:nether_wood",
                    "minecraft:stem",
                    "minecraft:cherry_wood",
                    "minecraft:bamboo_wood",
                ]),
            }],
        },
        ExtraTags {
            registry: "minecraft:damage_type",
            tags: &[
                ExtraTag {
                    name: "minecraft:cannot_hurt_perching_ender_dragon",
                    entries: TagEntries::Names(&[
                        "minecraft:arrow",
                        "minecraft:thrown",
                        "minecraft:trident",
                        "minecraft:wind_charge",
                    ]),
                },
                ExtraTag {
                    name: "minecraft:no_hurt_sound",
                    entries: TagEntries::Names(&[]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:entity_type",
            tags: &[
                ExtraTag {
                    name: "minecraft:does_not_break_brittle_ice",
                    entries: TagEntries::Ids(&[57, 133]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_freezing",
                    entries: TagEntries::Ids(&[
                        107, 126, 120, 133, 152, 121, 16, 100, 157, 20, 156, 159, 160, 155, 39, 69,
                        158, 57, 151, 102,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_poison",
                    entries: TagEntries::Ids(&[
                        120, 133, 152, 121, 16, 100, 157, 20, 156, 159, 160, 155, 39, 69, 158, 57,
                        151, 102, 91, 129, 22,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_regeneration",
                    entries: TagEntries::Ids(&[
                        120, 133, 152, 121, 16, 100, 157, 20, 156, 159, 160, 155, 39, 69, 158, 57,
                        151, 102,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_weakness",
                    entries: TagEntries::Ids(&[100]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_wither",
                    entries: TagEntries::Ids(&[151, 152]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:fluid",
            tags: &[ExtraTag {
                name: "minecraft:swimmable",
                entries: TagEntries::Ids(&[1]),
            }],
        },
        ExtraTags {
            registry: "minecraft:item",
            tags: &[
                ExtraTag {
                    name: "minecraft:frostbite_preferred_weapons",
                    entries: TagEntries::Ids(&[1156]),
                },
                ExtraTag {
                    name: "minecraft:jukebox_containers",
                    entries: TagEntries::Ids(&[
                        416, 875, 1665, 1666, 1667, 1668, 1669, 1670, 1671, 1672,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:knocks_back_players_even_with_zero_damage",
                    entries: TagEntries::Ids(&[1155]),
                },
                ExtraTag {
                    name: "minecraft:sheep_wool_dyes",
                    entries: TagEntries::Ids(&[
                        1223, 1224, 1225, 1226, 1227, 1228, 1229, 1230, 1231, 1232, 1233, 1234,
                        1235, 1236, 1237, 1238,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:sulfur_cube_archetype/cold",
                    entries: TagEntries::Ids(&[808]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:worldgen/biome",
            tags: &[
                ExtraTag {
                    name: "minecraft:generated_in_below_zero_retrogen",
                    entries: TagEntries::Names(&[
                        "minecraft:lush_caves",
                        "minecraft:deep_dark",
                        "minecraft:dripstone_caves",
                        "minecraft:sulfur_caves",
                        "minecraft:ice_caves",
                    ]),
                },
                ExtraTag {
                    name: "minecraft:is_cave",
                    entries: TagEntries::Names(&[
                        "minecraft:lush_caves",
                        "minecraft:deep_dark",
                        "minecraft:dripstone_caves",
                        "minecraft:sulfur_caves",
                        "minecraft:ice_caves",
                    ]),
                },
                ExtraTag {
                    name: "minecraft:spawns_cold_variants_underground",
                    entries: TagEntries::Names(&["minecraft:ice_caves"]),
                },
            ],
        },
    ],
};

static V26_4_1: ConfigPlan = ConfigPlan {
    core_pack_versions: &["26.4.1"],
    extra_registries: &[
        SyncedEntries {
            registry: "minecraft:block_sound_set",
            entries: &[
                "minecraft:amethyst_block",
                "minecraft:amethyst_cluster",
                "minecraft:ancient_debris",
                "minecraft:anvil",
                "minecraft:azalea",
                "minecraft:azalea_leaves",
                "minecraft:bamboo",
                "minecraft:bamboo_sapling",
                "minecraft:bamboo_wood",
                "minecraft:bamboo_wood_hanging_sign",
                "minecraft:basalt",
                "minecraft:big_dripleaf",
                "minecraft:blue_ice",
                "minecraft:bone_block",
                "minecraft:brittle_ice",
                "minecraft:cactus_flower",
                "minecraft:calcite",
                "minecraft:candle",
                "minecraft:cave_vines",
                "minecraft:chain",
                "minecraft:cherry_leaves",
                "minecraft:cherry_sapling",
                "minecraft:cherry_wood",
                "minecraft:cherry_wood_hanging_sign",
                "minecraft:chiseled_bookshelf",
                "minecraft:chiseled_soulshale",
                "minecraft:cinnabar",
                "minecraft:cobweb",
                "minecraft:copper",
                "minecraft:copper_bulb",
                "minecraft:copper_golem_statue",
                "minecraft:copper_grate",
                "minecraft:coral_block",
                "minecraft:creaking_heart",
                "minecraft:crop",
                "minecraft:decorated_pot",
                "minecraft:decorated_pot_cracked",
                "minecraft:deepslate",
                "minecraft:deepslate_bricks",
                "minecraft:deepslate_tiles",
                "minecraft:dried_ghast",
                "minecraft:dripstone_block",
                "minecraft:fire",
                "minecraft:flowering_azalea",
                "minecraft:froglight",
                "minecraft:frogspawn",
                "minecraft:frosted_ice",
                "minecraft:fungus",
                "minecraft:gilded_blackstone",
                "minecraft:glass",
                "minecraft:glow_lichen",
                "minecraft:grass",
                "minecraft:gravel",
                "minecraft:hanging_roots",
                "minecraft:hanging_sign",
                "minecraft:hard_crop",
                "minecraft:heavy_core",
                "minecraft:honey_block",
                "minecraft:ice",
                "minecraft:ice_crystal",
                "minecraft:icicle",
                "minecraft:iron",
                "minecraft:ladder",
                "minecraft:lantern",
                "minecraft:large_amethyst_bud",
                "minecraft:leaf_litter",
                "minecraft:lily_pad",
                "minecraft:lodestone",
                "minecraft:mangrove_roots",
                "minecraft:medium_amethyst_bud",
                "minecraft:metal",
                "minecraft:moss",
                "minecraft:moss_carpet",
                "minecraft:mud",
                "minecraft:mud_bricks",
                "minecraft:muddy_mangrove_roots",
                "minecraft:nether_bricks",
                "minecraft:nether_gold_ore",
                "minecraft:nether_ore",
                "minecraft:nether_sprouts",
                "minecraft:nether_wart",
                "minecraft:nether_wood",
                "minecraft:nether_wood_hanging_sign",
                "minecraft:netherite_block",
                "minecraft:netherrack",
                "minecraft:nylium",
                "minecraft:packed_ice",
                "minecraft:packed_mud",
                "minecraft:pink_petals",
                "minecraft:pointed_dripstone",
                "minecraft:polished_deepslate",
                "minecraft:polished_tuff",
                "minecraft:poplar_leaves",
                "minecraft:potent_sulfur",
                "minecraft:powder_snow",
                "minecraft:red_shrub",
                "minecraft:resin",
                "minecraft:resin_bricks",
                "minecraft:rooted_dirt",
                "minecraft:roots",
                "minecraft:sand",
                "minecraft:scaffolding",
                "minecraft:sculk",
                "minecraft:sculk_catalyst",
                "minecraft:sculk_sensor",
                "minecraft:sculk_shrieker",
                "minecraft:sculk_vein",
                "minecraft:shelf",
                "minecraft:shelf_mushroom",
                "minecraft:shroomlight",
                "minecraft:slime_block",
                "minecraft:small_amethyst_bud",
                "minecraft:small_dripleaf",
                "minecraft:snow",
                "minecraft:soul_sand",
                "minecraft:soul_soil",
                "minecraft:spawner",
                "minecraft:sponge",
                "minecraft:spore_blossom",
                "minecraft:stem",
                "minecraft:stone",
                "minecraft:straw_bed",
                "minecraft:sulfur",
                "minecraft:sulfur_spike",
                "minecraft:suspicious_gravel",
                "minecraft:suspicious_sand",
                "minecraft:sweet_berry_bush",
                "minecraft:trial_spawner",
                "minecraft:tuff",
                "minecraft:tuff_bricks",
                "minecraft:vault",
                "minecraft:vine",
                "minecraft:wart_block",
                "minecraft:weeping_vines",
                "minecraft:wet_grass",
                "minecraft:wet_sponge",
                "minecraft:wood",
                "minecraft:wool",
            ],
        },
        SyncedEntries {
            registry: "minecraft:dispense_behavior",
            entries: &[
                "minecraft:armor_stand",
                "minecraft:boat",
                "minecraft:bone_meal",
                "minecraft:brush",
                "minecraft:carved_pumpkin",
                "minecraft:chest",
                "minecraft:default",
                "minecraft:default_projectile",
                "minecraft:dropper",
                "minecraft:empty_bucket",
                "minecraft:equipment",
                "minecraft:filled_bucket",
                "minecraft:fire_charge",
                "minecraft:firework_rocket",
                "minecraft:flint_and_steel",
                "minecraft:glass_bottle",
                "minecraft:glowstone",
                "minecraft:honeycomb",
                "minecraft:minecart",
                "minecraft:potion",
                "minecraft:shears",
                "minecraft:shulker_box",
                "minecraft:spawn_egg",
                "minecraft:thrown_potion",
                "minecraft:tnt",
                "minecraft:wind_charge",
                "minecraft:wither_skeleton_skull",
            ],
        },
    ],
    extra_entries: &[
        SyncedEntries {
            registry: "minecraft:worldgen/biome",
            entries: &["minecraft:ice_caves"],
        },
        SyncedEntries {
            registry: "minecraft:sulfur_cube_archetype",
            entries: &["minecraft:cold"],
        },
        SyncedEntries {
            registry: "minecraft:jukebox_song",
            entries: &["minecraft:flurry"],
        },
        SyncedEntries {
            registry: "minecraft:block_transformer",
            entries: &["minecraft:honeycomb"],
        },
    ],
    extra_tags: &[
        ExtraTags {
            registry: "minecraft:block",
            tags: &[
                ExtraTag {
                    name: "minecraft:face_occluding_ice_blocks",
                    entries: TagEntries::Ids(&[326, 738, 737]),
                },
                ExtraTag {
                    name: "minecraft:ice_cave_ore_replaceables",
                    entries: TagEntries::Ids(&[1126, 614]),
                },
                ExtraTag {
                    name: "minecraft:ice_crevasse_replaceables",
                    entries: TagEntries::Ids(&[1, 2, 4, 6, 1266, 1085, 1126, 614]),
                },
                ExtraTag {
                    name: "minecraft:jukebox_containers",
                    entries: TagEntries::Ids(&[
                        245, 527, 1222, 1223, 1224, 1225, 1226, 1227, 1228, 1229,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:large_icicle_replaceable",
                    entries: TagEntries::Ids(&[1126, 1, 1266, 614]),
                },
                ExtraTag {
                    name: "minecraft:melts_icicle_above",
                    entries: TagEntries::Ids(&[739]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/avoid_in_air",
                    entries: TagEntries::Ids(&[450]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/damage_cautious",
                    entries: TagEntries::Ids(&[213, 1247, 1248, 1249]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/damaging",
                    entries: TagEntries::Ids(&[332, 961]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/drop_down",
                    entries: TagEntries::Ids(&[
                        373, 371, 375, 376, 372, 369, 370, 991, 992, 377, 379, 374, 378, 584, 1198,
                        1199, 1200, 1201, 1202, 1203, 1204, 1205, 428, 1260,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/leaves",
                    entries: TagEntries::Ids(&[
                        97, 94, 95, 101, 100, 98, 96, 106, 107, 102, 99, 103, 104, 105,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/open",
                    entries: TagEntries::Ids(&[0, 894, 895]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/powder_snow",
                    entries: TagEntries::Ids(&[1140]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/rails",
                    entries: TagEntries::Ids(&[267, 136, 137, 539]),
                },
                ExtraTag {
                    name: "minecraft:pathfinding/sticky",
                    entries: TagEntries::Ids(&[1013]),
                },
                ExtraTag {
                    name: "minecraft:triggers_ambient_ice_block_sounds",
                    entries: TagEntries::Ids(&[326]),
                },
                ExtraTag {
                    name: "minecraft:triggers_ambient_ice_crystal_sounds",
                    entries: TagEntries::Ids(&[614]),
                },
                ExtraTag {
                    name: "minecraft:wall_side_shape_override",
                    entries: TagEntries::Ids(&[1013]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:block_sound_set",
            tags: &[ExtraTag {
                name: "minecraft:sounds_wooden",
                entries: TagEntries::Names(&[
                    "minecraft:wood",
                    "minecraft:nether_wood",
                    "minecraft:stem",
                    "minecraft:cherry_wood",
                    "minecraft:bamboo_wood",
                ]),
            }],
        },
        ExtraTags {
            registry: "minecraft:damage_type",
            tags: &[
                ExtraTag {
                    name: "minecraft:cannot_hurt_perching_ender_dragon",
                    entries: TagEntries::Names(&[
                        "minecraft:arrow",
                        "minecraft:thrown",
                        "minecraft:trident",
                        "minecraft:wind_charge",
                    ]),
                },
                ExtraTag {
                    name: "minecraft:no_hurt_sound",
                    entries: TagEntries::Names(&[]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:entity_type",
            tags: &[
                ExtraTag {
                    name: "minecraft:does_not_break_brittle_ice",
                    entries: TagEntries::Ids(&[57, 133]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_freezing",
                    entries: TagEntries::Ids(&[
                        107, 126, 120, 133, 152, 121, 16, 100, 157, 20, 156, 159, 160, 155, 39, 69,
                        158, 57, 151, 102,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_poison",
                    entries: TagEntries::Ids(&[
                        120, 133, 152, 121, 16, 100, 157, 20, 156, 159, 160, 155, 39, 69, 158, 57,
                        151, 102, 91, 129, 22,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_regeneration",
                    entries: TagEntries::Ids(&[
                        120, 133, 152, 121, 16, 100, 157, 20, 156, 159, 160, 155, 39, 69, 158, 57,
                        151, 102,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_weakness",
                    entries: TagEntries::Ids(&[100]),
                },
                ExtraTag {
                    name: "minecraft:immune_to_wither",
                    entries: TagEntries::Ids(&[151, 152]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:fluid",
            tags: &[ExtraTag {
                name: "minecraft:swimmable",
                entries: TagEntries::Ids(&[1]),
            }],
        },
        ExtraTags {
            registry: "minecraft:item",
            tags: &[
                ExtraTag {
                    name: "minecraft:frostbite_preferred_weapons",
                    entries: TagEntries::Ids(&[1156]),
                },
                ExtraTag {
                    name: "minecraft:jukebox_containers",
                    entries: TagEntries::Ids(&[
                        416, 875, 1665, 1666, 1667, 1668, 1669, 1670, 1671, 1672,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:knocks_back_players_even_with_zero_damage",
                    entries: TagEntries::Ids(&[1155]),
                },
                ExtraTag {
                    name: "minecraft:sheep_wool_dyes",
                    entries: TagEntries::Ids(&[
                        1223, 1224, 1225, 1226, 1227, 1228, 1229, 1230, 1231, 1232, 1233, 1234,
                        1235, 1236, 1237, 1238,
                    ]),
                },
                ExtraTag {
                    name: "minecraft:sulfur_cube_archetype/cold",
                    entries: TagEntries::Ids(&[808]),
                },
            ],
        },
        ExtraTags {
            registry: "minecraft:worldgen/biome",
            tags: &[
                ExtraTag {
                    name: "minecraft:generated_in_below_zero_retrogen",
                    entries: TagEntries::Names(&[
                        "minecraft:lush_caves",
                        "minecraft:deep_dark",
                        "minecraft:dripstone_caves",
                        "minecraft:sulfur_caves",
                        "minecraft:ice_caves",
                    ]),
                },
                ExtraTag {
                    name: "minecraft:is_cave",
                    entries: TagEntries::Names(&[
                        "minecraft:lush_caves",
                        "minecraft:deep_dark",
                        "minecraft:dripstone_caves",
                        "minecraft:sulfur_caves",
                        "minecraft:ice_caves",
                    ]),
                },
                ExtraTag {
                    name: "minecraft:spawns_cold_variants_underground",
                    entries: TagEntries::Names(&["minecraft:ice_caves"]),
                },
            ],
        },
    ],
};

pub(crate) fn gaps(protocol: Protocol) -> &'static RegistryGaps {
    match protocol {
        Protocol::V26_1 => &V26_1_GAPS,
        Protocol::V26_2 => &V26_2_GAPS,
        _ => &NO_GAPS,
    }
}

pub(crate) fn plan(protocol: Protocol) -> &'static ConfigPlan {
    match protocol {
        Protocol::V26_1 => &V26_1,
        Protocol::V26_2 => &V26_2,
        Protocol::V26_3 => &V26_3,
        Protocol::V26_4 => &V26_4,
        Protocol::V26_4_1 => &V26_4_1,
    }
}
