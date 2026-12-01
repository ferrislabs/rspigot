use rspigot_data::enchantment_providers::{self, Enchantments, Level, Provider};
use rspigot_data::registries;

use crate::difficulty::DifficultyInstance;
use crate::entity::trade_gen::{definition, enchant, option_ids, select_enchantments};
use crate::item::ItemStack;
use crate::random::RandomSource;

const ENCHANTMENT_REGISTRY: &str = "minecraft:enchantment";

fn option_indexes(enchantments: &Enchantments) -> Vec<usize> {
    match enchantments {
        Enchantments::Tag(tag) => option_ids(tag),
        Enchantments::List(names) => names
            .iter()
            .filter_map(|name| registries::synced_index(ENCHANTMENT_REGISTRY, name))
            .map(|index| index as usize)
            .collect(),
    }
}

fn sample(level: &Level, random: &mut impl RandomSource) -> i32 {
    match *level {
        Level::Constant(value) => value,
        Level::Uniform { min, max } => random.next_int(max - min + 1) + min,
    }
}

fn apply_picks(
    stack: &mut ItemStack,
    cost: i32,
    options: &[usize],
    random: &mut impl RandomSource,
) {
    for pick in select_enchantments(random, stack, cost, options) {
        if let Some(name) = rspigot_data::trading::enchantment_name(pick.enchantment) {
            enchant(stack, name, pick.level);
        }
    }
}

pub fn enchant_from_provider(
    stack: &mut ItemStack,
    id: &str,
    difficulty: &DifficultyInstance,
    random: &mut impl RandomSource,
) {
    let Some(provider) = enchantment_providers::get(id) else {
        return;
    };
    match provider {
        Provider::Single { enchantment, level } => {
            let level = sample(level, random);
            let Some(index) = registries::synced_index(ENCHANTMENT_REGISTRY, enchantment) else {
                return;
            };
            let max = definition(index as usize).map_or(1, |definition| definition.max_level);
            enchant(stack, enchantment, level.clamp(1, max));
        }
        Provider::ByCost { enchantments, cost } => {
            let cost = sample(cost, random);
            apply_picks(stack, cost, &option_indexes(enchantments), random);
        }
        Provider::ByCostWithDifficulty {
            enchantments,
            min_cost,
            max_cost_span,
        } => {
            let special = difficulty.special_multiplier();
            let max = min_cost + (special * *max_cost_span as f32) as i32;
            let cost = random.next_int(max - min_cost + 1) + min_cost;
            apply_picks(stack, cost, &option_indexes(enchantments), random);
        }
    }
}

#[cfg(test)]
mod tests {
    use rspigot_items::ItemKind;

    use super::*;
    use crate::difficulty::DifficultyInstance;
    use crate::item::ItemStack;
    use crate::random::LegacyRandom;
    use crate::world::Difficulty;

    fn stack(item: ItemKind) -> ItemStack {
        ItemStack::new(item.id(), std::num::NonZeroU8::MIN)
    }

    fn full() -> DifficultyInstance {
        DifficultyInstance::new(Difficulty::Hard, 2_000_000, 4_000_000, 1.0)
    }

    struct Recording {
        inner: LegacyRandom,
        bounds: Vec<i32>,
    }

    impl crate::random::RandomSource for Recording {
        fn next_float(&mut self) -> f32 {
            self.inner.next_float()
        }
        fn next_int(&mut self, bound: i32) -> i32 {
            self.bounds.push(bound);
            self.inner.next_int(bound)
        }
        fn next_double(&mut self) -> f64 {
            self.inner.next_double()
        }
        fn next_boolean(&mut self) -> bool {
            self.inner.next_boolean()
        }
        fn next_gaussian(&mut self) -> f64 {
            self.inner.next_gaussian()
        }
    }

    #[test]
    fn unknown_provider_leaves_the_stack_unchanged() {
        let mut sword = stack(ItemKind::IronSword);
        enchant_from_provider(
            &mut sword,
            "minecraft:nope",
            &full(),
            &mut LegacyRandom::new(1),
        );
        assert_eq!(sword, stack(ItemKind::IronSword));
    }

    #[test]
    fn single_provider_applies_its_enchantment_at_its_level() {
        let mut crossbow = stack(ItemKind::Crossbow);
        enchant_from_provider(
            &mut crossbow,
            "minecraft:raid/pillager_post_wave_5",
            &full(),
            &mut LegacyRandom::new(1),
        );
        assert_eq!(
            crossbow.enchantments(),
            vec![("minecraft:quick_charge".to_owned(), 2)]
        );
    }

    #[test]
    fn single_provider_upgrades_but_never_downgrades() {
        let mut crossbow = stack(ItemKind::Crossbow);
        crossbow.set_enchantments(&[("minecraft:quick_charge".to_owned(), 3)]);
        enchant_from_provider(
            &mut crossbow,
            "minecraft:raid/pillager_post_wave_3",
            &full(),
            &mut LegacyRandom::new(1),
        );
        assert_eq!(
            crossbow.enchantments(),
            vec![("minecraft:quick_charge".to_owned(), 3)]
        );
    }

    #[test]
    fn mob_spawn_equipment_draws_its_cost_in_five_to_five_plus_floor_special_times_seventeen() {
        let tag =
            rspigot_data::tags::tag("minecraft:enchantment", "minecraft:on_mob_spawn_equipment")
                .unwrap();
        let mut enchanted = 0;
        for seed in 0..200 {
            let mut random = Recording {
                inner: LegacyRandom::new(seed),
                bounds: Vec::new(),
            };
            let mut sword = stack(ItemKind::IronSword);
            enchant_from_provider(
                &mut sword,
                "minecraft:mob_spawn_equipment",
                &full(),
                &mut random,
            );
            assert_eq!(random.bounds[0], 18);
            for (name, level) in sword.enchantments() {
                let index =
                    rspigot_data::registries::synced_index("minecraft:enchantment", &name).unwrap();
                assert!(tag.contains(&index));
                assert!(level >= 1);
                enchanted += 1;
            }
        }
        assert!(enchanted > 0);
    }

    #[test]
    fn mob_spawn_equipment_cost_span_scales_with_the_special_multiplier() {
        let mut random = Recording {
            inner: LegacyRandom::new(3),
            bounds: Vec::new(),
        };
        let mut sword = stack(ItemKind::IronSword);
        enchant_from_provider(
            &mut sword,
            "minecraft:mob_spawn_equipment",
            &DifficultyInstance::new(Difficulty::Hard, 0, 0, 1.0),
            &mut random,
        );
        assert_eq!(random.bounds[0], 1 + (0.125_f32 * 17.0) as i32);
    }

    #[test]
    fn enderman_loot_drop_gives_silk_touch() {
        let mut axe = stack(ItemKind::DiamondAxe);
        enchant_from_provider(
            &mut axe,
            "minecraft:enderman_loot_drop",
            &full(),
            &mut LegacyRandom::new(1),
        );
        assert_eq!(
            axe.enchantments(),
            vec![("minecraft:silk_touch".to_owned(), 1)]
        );
    }
}
