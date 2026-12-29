use std::collections::BTreeSet;

use rspigot_data::registries::static_entries;
use rspigot_protocol::Protocol;
use rspigot_versions::{Ids, StaticRegistry};

const NEW: [Protocol; 2] = [Protocol::V26_4, Protocol::V26_4_1];
const REFERENCE_STATE_COUNT: u32 = 35723;
const STATE_COUNT_26_4: u32 = 37840;

const JUKEBOX_WITH_RECORD: u32 = 8633;
const JUKEBOX_WITHOUT_RECORD: u32 = 8634;
const JUKEBOX_WITH_RECORD_26_4: u32 = 9045;
const JUKEBOX_WITHOUT_RECORD_26_4: u32 = 9047;

const FLOWING_WATER: i32 = 1;
const WATER: i32 = 2;
const FLOWING_LAVA: i32 = 3;
const LAVA: i32 = 4;
const WATER_26_4: i32 = 1;
const LAVA_26_4: i32 = 2;
const ITEM_SNOWBALL: i32 = 64;

const EVERY_ENTRY_HAS_AN_IMAGE: [StaticRegistry; 4] = [
    StaticRegistry::Block,
    StaticRegistry::Item,
    StaticRegistry::EntityType,
    StaticRegistry::Menu,
];
const WITHOUT_AN_IMAGE: [(&str, i32); 4] = [
    ("minecraft:fluid", 1),
    ("minecraft:fluid", 3),
    ("minecraft:particle_type", 64),
    ("minecraft:sound_event", 1119),
];
const WITHOUT_A_TABLE: [&str; 7] = [
    "minecraft:block_predicate_type",
    "minecraft:chunk_status",
    "minecraft:command_argument_type",
    "minecraft:context_key_set",
    "minecraft:environment_attribute",
    "minecraft:rule_test",
    "minecraft:ticket_type",
];
const WORLDGEN: &str = "minecraft:worldgen/";
const MOVED: [(StaticRegistry, &str, i32); 8] = [
    (StaticRegistry::Block, "minecraft:bell", 948),
    (StaticRegistry::Item, "minecraft:diamond", 1035),
    (StaticRegistry::EntityType, "minecraft:zombie", 156),
    (StaticRegistry::Menu, "minecraft:crafting", 13),
    (
        StaticRegistry::SoundEvent,
        "minecraft:entity.creeper.primed",
        341,
    ),
    (
        StaticRegistry::DataComponentType,
        "minecraft:stored_enchantments",
        46,
    ),
    (StaticRegistry::ParticleType, "minecraft:gust", 32),
    (StaticRegistry::ParticleType, "minecraft:item_cobweb", 64),
];
const ADDED_IN_26_4: [(StaticRegistry, i32); 4] = [
    (StaticRegistry::DataComponentType, 45),
    (StaticRegistry::ParticleType, 31),
    (StaticRegistry::Menu, 8),
    (StaticRegistry::EntityType, 57),
];

fn reference_ids(registry: StaticRegistry) -> std::ops::Range<i32> {
    let entries = static_entries(registry.name()).expect("registry in the data");
    0..i32::try_from(entries.len()).expect("small registry")
}

fn reference_id(registry: StaticRegistry, name: &str) -> i32 {
    let entries = static_entries(registry.name()).expect("registry in the data");
    let index = entries
        .iter()
        .position(|&entry| entry == name)
        .expect("entry in the registry");
    i32::try_from(index).expect("small registry")
}

#[test]
fn mv_16_jukebox_states_take_the_default_of_the_added_property() {
    let reference = Ids::of(Protocol::V26_3);
    assert_eq!(
        reference.block_state(JUKEBOX_WITHOUT_RECORD),
        JUKEBOX_WITHOUT_RECORD
    );
    assert_eq!(reference.block_state_count(), REFERENCE_STATE_COUNT);
    for protocol in NEW {
        let ids = Ids::of(protocol);
        assert_eq!(
            ids.block_state(JUKEBOX_WITHOUT_RECORD),
            JUKEBOX_WITHOUT_RECORD_26_4
        );
        assert_eq!(
            ids.block_state(JUKEBOX_WITH_RECORD),
            JUKEBOX_WITH_RECORD_26_4
        );
        assert_eq!(ids.block_state_count(), STATE_COUNT_26_4);
    }
}

#[test]
fn every_reference_block_state_has_its_own_image() {
    for protocol in NEW {
        let ids = Ids::of(protocol);
        let images: BTreeSet<u32> = (0..REFERENCE_STATE_COUNT)
            .map(|state| ids.block_state(state))
            .collect();
        assert_eq!(images.len(), REFERENCE_STATE_COUNT as usize);
        assert!(images.iter().all(|&image| image < STATE_COUNT_26_4));
    }
}

#[test]
fn registry_ids_round_trip() {
    for protocol in NEW {
        let ids = Ids::of(protocol);
        for &registry in StaticRegistry::ALL {
            for reference in reference_ids(registry) {
                if let Some(client) = ids.to_client(registry, reference) {
                    assert_eq!(
                        ids.to_reference(registry, client),
                        Some(reference),
                        "{} {reference}",
                        registry.name()
                    );
                }
            }
        }
    }
}

#[test]
fn mv_16_every_block_item_entity_type_and_menu_has_its_own_image() {
    for protocol in NEW {
        let ids = Ids::of(protocol);
        for registry in EVERY_ENTRY_HAS_AN_IMAGE {
            let all = reference_ids(registry);
            assert!(!all.is_empty(), "{}", registry.name());
            let images: BTreeSet<i32> = all
                .clone()
                .filter_map(|id| ids.to_client(registry, id))
                .collect();
            assert_eq!(images.len(), all.len(), "{}", registry.name());
        }
    }
}

#[test]
fn mv_16_the_entries_without_an_image_are_the_listed_ones() {
    let worldgen_count = StaticRegistry::ALL
        .iter()
        .filter(|registry| registry.name().starts_with(WORLDGEN))
        .count();
    for protocol in NEW {
        let ids = Ids::of(protocol);
        let mut without_a_table = BTreeSet::new();
        let mut without_an_image = BTreeSet::new();
        for &registry in StaticRegistry::ALL {
            let all = reference_ids(registry);
            let missing: Vec<i32> = all
                .clone()
                .filter(|&id| ids.to_client(registry, id).is_none())
                .collect();
            if missing.len() == all.len() {
                without_a_table.insert(registry.name());
            } else {
                without_an_image.extend(missing.into_iter().map(|id| (registry.name(), id)));
            }
        }
        assert_eq!(without_an_image, BTreeSet::from(WITHOUT_AN_IMAGE));
        let (worldgen, others): (BTreeSet<&str>, BTreeSet<&str>) = without_a_table
            .into_iter()
            .partition(|name| name.starts_with(WORLDGEN));
        assert_eq!(worldgen.len(), worldgen_count);
        assert_eq!(others, BTreeSet::from(WITHOUT_A_TABLE));
    }
}

#[test]
fn mv_16_moved_entries_are_found_by_their_name() {
    for protocol in NEW {
        let ids = Ids::of(protocol);
        for (registry, name, client) in MOVED {
            let reference = reference_id(registry, name);
            assert_ne!(reference, client, "{name}");
            assert_eq!(ids.to_client(registry, reference), Some(client), "{name}");
            assert_eq!(
                ids.to_reference(registry, client),
                Some(reference),
                "{name}"
            );
        }
        for (registry, client) in ADDED_IN_26_4 {
            assert_eq!(
                ids.to_reference(registry, client),
                None,
                "{} {client}",
                registry.name()
            );
        }
    }
}

#[test]
fn removed_entries_have_no_image() {
    for protocol in NEW {
        let ids = Ids::of(protocol);
        assert_eq!(ids.to_client(StaticRegistry::Fluid, FLOWING_WATER), None);
        assert_eq!(ids.to_client(StaticRegistry::Fluid, FLOWING_LAVA), None);
        assert_eq!(
            ids.to_client(StaticRegistry::ParticleType, ITEM_SNOWBALL),
            None
        );
        assert_eq!(
            ids.to_client(StaticRegistry::Fluid, WATER),
            Some(WATER_26_4)
        );
        assert_eq!(ids.to_client(StaticRegistry::Fluid, LAVA), Some(LAVA_26_4));
    }
}

#[test]
fn beacon_effect_ids_need_no_conversion() {
    for protocol in NEW {
        let ids = Ids::of(protocol);
        for effect in reference_ids(StaticRegistry::MobEffect) {
            assert_eq!(
                ids.to_client(StaticRegistry::MobEffect, effect),
                Some(effect)
            );
        }
    }
}

#[test]
fn command_argument_types_are_left_to_the_codec() {
    for protocol in NEW {
        let ids = Ids::of(protocol);
        let types = reference_ids(StaticRegistry::CommandArgumentType);
        assert!(!types.is_empty());
        for reference in types {
            assert_eq!(
                ids.to_client(StaticRegistry::CommandArgumentType, reference),
                None
            );
        }
    }
}

#[test]
fn the_tables_of_778_and_779_are_equal() {
    let first = Ids::of(Protocol::V26_4);
    let second = Ids::of(Protocol::V26_4_1);
    assert_eq!(first.block_state_count(), second.block_state_count());
    for state in 0..REFERENCE_STATE_COUNT {
        assert_eq!(first.block_state(state), second.block_state(state));
    }
    for &registry in StaticRegistry::ALL {
        for id in reference_ids(registry) {
            assert_eq!(
                first.to_client(registry, id),
                second.to_client(registry, id)
            );
        }
        for id in 0..reference_ids(registry).end * 2 {
            assert_eq!(
                first.to_reference(registry, id),
                second.to_reference(registry, id)
            );
        }
    }
}
