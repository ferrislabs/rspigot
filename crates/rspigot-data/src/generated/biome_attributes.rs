static INCREASED_FIRE_BURNOUT: [&str; 8] = [
    "minecraft:bamboo_jungle",
    "minecraft:frozen_peaks",
    "minecraft:jagged_peaks",
    "minecraft:jungle",
    "minecraft:mangrove_swamp",
    "minecraft:mushroom_fields",
    "minecraft:snowy_slopes",
    "minecraft:swamp",
];

pub fn increased_fire_burnout(biome: &str) -> bool {
    INCREASED_FIRE_BURNOUT.binary_search(&biome).is_ok()
}
