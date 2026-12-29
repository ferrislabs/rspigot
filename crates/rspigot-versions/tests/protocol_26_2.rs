use rspigot_data::registries::static_entries;
use rspigot_protocol::Protocol;
use rspigot_protocol::ids::{configuration, play};
use rspigot_versions::{Ids, StaticRegistry};

const REFERENCE_STATE_COUNT: u32 = 35723;
const STATE_COUNT_26_2: u32 = 32366;

const POPLAR_PLANKS_STATE: u32 = 27;
const PALE_OAK_PLANKS_STATE_26_2: u32 = 25;
const SHELF_MUSHROOM_YOUNG_NORTH: u32 = 11227;
const SHELF_MUSHROOM_YOUNG_SOUTH: u32 = 11228;
const COCOA_AGE_1_SOUTH_26_2: u32 = 9486;
const COCOA_AGE_1_NORTH_26_2: u32 = 9485;

const CUSHION: i32 = 33;
const ENDERMAN: i32 = 42;
const PIG: i32 = 101;
const POPLAR_BOAT: i32 = 106;
const POPLAR_CHEST_BOAT: i32 = 107;
const INTERACTION_26_2: i32 = 69;

fn ids() -> Ids {
    Ids::of(Protocol::V26_2)
}

fn reference_index(registry: &str, name: &str) -> i32 {
    static_entries(registry)
        .and_then(|entries| entries.iter().position(|entry| *entry == name))
        .and_then(|index| i32::try_from(index).ok())
        .unwrap_or_else(|| panic!("{name} is not in {registry}"))
}

#[test]
fn the_packets_of_776_are_renumbered() {
    let protocol = Protocol::V26_2;
    assert_eq!(protocol.number(), 776);
    assert_eq!(
        configuration::clientbound::UPDATE_TAGS.id(protocol),
        Some(13)
    );
    assert_eq!(
        play::clientbound::LEVEL_CHUNK_WITH_LIGHT.id(protocol),
        Some(45)
    );
    assert!(play::serverbound::SWING.id(protocol).is_some());
    assert!(play::serverbound::SWING.id(Protocol::V26_1).is_some());
    for &other in Protocol::ALL
        .iter()
        .filter(|other| **other >= Protocol::V26_3)
    {
        assert_eq!(play::serverbound::SWING.id(other), None);
    }
}

#[test]
fn every_reference_block_state_has_a_26_2_image() {
    let ids = ids();
    assert_eq!(ids.block_state_count(), STATE_COUNT_26_2);
    for state in 1..REFERENCE_STATE_COUNT {
        let image = ids.block_state(state);
        assert!(image != 0 && image < STATE_COUNT_26_2, "{state} -> {image}");
    }
}

#[test]
fn an_absent_block_takes_the_state_of_its_substitute() {
    let ids = ids();
    assert_eq!(
        ids.block_state(POPLAR_PLANKS_STATE),
        PALE_OAK_PLANKS_STATE_26_2
    );
    assert_eq!(
        ids.block_state(SHELF_MUSHROOM_YOUNG_NORTH),
        COCOA_AGE_1_SOUTH_26_2
    );
    assert_eq!(
        ids.block_state(SHELF_MUSHROOM_YOUNG_SOUTH),
        COCOA_AGE_1_NORTH_26_2
    );
}

#[test]
fn every_block_and_item_has_a_26_2_image() {
    for registry in [StaticRegistry::Block, StaticRegistry::Item] {
        let count = static_entries(registry.name()).unwrap_or_default().len();
        assert!(count > 0);
        for reference in 0..i32::try_from(count).unwrap_or_default() {
            assert!(
                ids().to_client(registry, reference).is_some(),
                "{registry:?} {reference}"
            );
        }
    }
}

#[test]
fn a_cushion_is_shown_as_an_interaction_entity() {
    assert_eq!(
        reference_index("minecraft:entity_type", "minecraft:cushion"),
        CUSHION
    );
    assert_eq!(
        ids().to_client(StaticRegistry::EntityType, CUSHION),
        Some(INTERACTION_26_2)
    );
}

#[test]
fn a_substitute_is_not_a_native_image() {
    let ids = ids();
    for (registry, name) in [
        (StaticRegistry::Block, "minecraft:poplar_planks"),
        (StaticRegistry::Item, "minecraft:poplar_planks"),
        (StaticRegistry::EntityType, "minecraft:cushion"),
    ] {
        let reference = reference_index(registry.name(), name);
        assert!(ids.to_client(registry, reference).is_some());
        assert_eq!(ids.native_image(registry, reference), None);
    }
    let planks = reference_index("minecraft:block", "minecraft:pale_oak_planks");
    assert_eq!(
        ids.native_image(StaticRegistry::Block, planks),
        ids.to_client(StaticRegistry::Block, planks)
    );
}

#[test]
fn the_renamed_swing_component_keeps_its_image() {
    let ids = ids();
    let attack = reference_index(
        "minecraft:data_component_type",
        "minecraft:attack_animation",
    );
    let interact = reference_index(
        "minecraft:data_component_type",
        "minecraft:interact_animation",
    );
    assert_eq!(
        ids.native_image(StaticRegistry::DataComponentType, attack),
        Some(40)
    );
    assert_eq!(
        ids.to_client(StaticRegistry::DataComponentType, interact),
        None
    );
}

#[test]
fn an_enderman_keeps_its_own_indexes() {
    for index in 0..=18 {
        assert_eq!(ids().metadata_index(ENDERMAN, index), Some(index));
    }
}

#[test]
fn a_substituted_type_takes_the_metadata_layout_of_its_substitute() {
    for entity_type in [POPLAR_BOAT, POPLAR_CHEST_BOAT] {
        for index in [0, 8] {
            assert_eq!(ids().metadata_index(entity_type, index), Some(index));
        }
    }
    assert_eq!(ids().metadata_index(CUSHION, 0), Some(0));
    assert_eq!(ids().metadata_index(CUSHION, 8), None);
    assert_eq!(ids().metadata_index(PIG, 8), Some(8));
}

#[test]
fn the_three_registries_26_2_lacks_are_skipped() {
    let gaps = ids().registry_gaps();
    assert_eq!(
        gaps.skipped_registries,
        [
            "minecraft:decorated_pot_pattern",
            "minecraft:block_transformer",
            "minecraft:worldgen/block_state_provider",
        ]
    );
    let plan = ids().config_plan();
    for tags in plan.extra_tags {
        assert!(!gaps.skipped_registries.contains(&tags.registry));
    }
}

#[test]
fn dappled_forest_is_sent_with_the_data_26_2_knows() {
    let entries = ids().registry_gaps().entries_with_data;
    let [forest] = entries else {
        panic!("{entries:?}");
    };
    assert_eq!(forest.registry, "minecraft:worldgen/biome");
    assert_eq!(forest.entry, "minecraft:dappled_forest");
    assert!(forest.json.contains("minecraft:visual/sky_color"));
    assert!(forest.json.contains("grass_color"));
    for absent in ["natural_mob_spawns", "carvers", "features"] {
        assert!(!forest.json.contains(absent), "{absent}");
    }
}

#[test]
fn the_other_protocols_lack_no_registry() {
    for protocol in [Protocol::V26_3, Protocol::V26_4, Protocol::V26_4_1] {
        let gaps = Ids::of(protocol).registry_gaps();
        assert!(gaps.skipped_registries.is_empty());
        assert!(gaps.entries_with_data.is_empty());
    }
}
