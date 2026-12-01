use crate::enchantment_providers::{Enchantments, Level, Provider};

pub(crate) static PROVIDERS: [(&str, Provider); 7] = [
    (
        "minecraft:enderman_loot_drop",
        Provider::Single { enchantment: "minecraft:silk_touch", level: Level::Constant(1) },
    ),
    (
        "minecraft:mob_spawn_equipment",
        Provider::ByCostWithDifficulty {
            enchantments: Enchantments::Tag("minecraft:on_mob_spawn_equipment"),
            min_cost: 5,
            max_cost_span: 17,
        },
    ),
    (
        "minecraft:pillager_spawn_crossbow",
        Provider::Single { enchantment: "minecraft:piercing", level: Level::Constant(1) },
    ),
    (
        "minecraft:raid/pillager_post_wave_3",
        Provider::Single { enchantment: "minecraft:quick_charge", level: Level::Constant(1) },
    ),
    (
        "minecraft:raid/pillager_post_wave_5",
        Provider::Single { enchantment: "minecraft:quick_charge", level: Level::Constant(2) },
    ),
    (
        "minecraft:raid/vindicator",
        Provider::Single { enchantment: "minecraft:sharpness", level: Level::Constant(1) },
    ),
    (
        "minecraft:raid/vindicator_post_wave_5",
        Provider::Single { enchantment: "minecraft:sharpness", level: Level::Constant(2) },
    ),
];
