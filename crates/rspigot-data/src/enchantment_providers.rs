use crate::generated::enchantment_providers::PROVIDERS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enchantments {
    Tag(&'static str),
    List(&'static [&'static str]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Constant(i32),
    Uniform { min: i32, max: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Single {
        enchantment: &'static str,
        level: Level,
    },
    ByCost {
        enchantments: Enchantments,
        cost: Level,
    },
    ByCostWithDifficulty {
        enchantments: Enchantments,
        min_cost: i32,
        max_cost_span: i32,
    },
}

pub fn get(id: &str) -> Option<&'static Provider> {
    PROVIDERS
        .binary_search_by(|(name, _)| (*name).cmp(id))
        .ok()
        .map(|index| &PROVIDERS[index].1)
}

pub fn all() -> &'static [(&'static str, Provider)] {
    &PROVIDERS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mob_spawn_equipment_is_by_cost_with_difficulty() {
        assert_eq!(
            get("minecraft:mob_spawn_equipment"),
            Some(&Provider::ByCostWithDifficulty {
                enchantments: Enchantments::Tag("minecraft:on_mob_spawn_equipment"),
                min_cost: 5,
                max_cost_span: 17,
            })
        );
    }

    #[test]
    fn single_providers_carry_their_enchantment_and_level() {
        let single = |id: &str, enchantment, level| {
            assert_eq!(
                get(id),
                Some(&Provider::Single {
                    enchantment,
                    level: Level::Constant(level)
                })
            );
        };
        single("minecraft:pillager_spawn_crossbow", "minecraft:piercing", 1);
        single("minecraft:enderman_loot_drop", "minecraft:silk_touch", 1);
        single(
            "minecraft:raid/pillager_post_wave_3",
            "minecraft:quick_charge",
            1,
        );
        single(
            "minecraft:raid/pillager_post_wave_5",
            "minecraft:quick_charge",
            2,
        );
        single("minecraft:raid/vindicator", "minecraft:sharpness", 1);
        single(
            "minecraft:raid/vindicator_post_wave_5",
            "minecraft:sharpness",
            2,
        );
    }

    #[test]
    fn the_seven_vanilla_providers_are_present_and_unknown_ids_are_none() {
        assert_eq!(all().len(), 7);
        assert!(get("minecraft:nope").is_none());
        assert!(get("mob_spawn_equipment").is_none());
    }
}
