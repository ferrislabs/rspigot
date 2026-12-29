use rspigot_data::registries::static_entries;
use rspigot_protocol::Protocol;
use rspigot_versions::{Ids, StaticRegistry, TagEntries};

const REFERENCE_STATE_COUNT: u32 = 35723;
const STATE_COUNT_26_1: u32 = 29873;

const SULFUR_STATE: u32 = 28044;
const YELLOW_CONCRETE_STATE_26_1: u32 = 15034;
const POTENT_SULFUR_STATE: u32 = 28045;
const RAW_GOLD_BLOCK_STATE_26_1: u32 = 29579;
const STRAW_BED_STATES: std::ops::Range<u32> = 2286..2302;

const YELLOW_BED_FIRST_26_1: u32 = 1995;
const YELLOW_BED_LAST_26_1: u32 = 2010;

const SLIME: i32 = 120;
const MAGMA_CUBE: i32 = 81;
const SULFUR_CUBE: i32 = 133;
const SLIME_26_1: i32 = 117;
const CUBE_SIZE: u8 = 18;
const CUBE_SIZE_26_1: u8 = 16;

const BED_BLOCK_ENTITY_26_1: i32 = 25;

fn ids() -> Ids {
    Ids::of(Protocol::V26_1)
}

fn reference_index(registry: &str, name: &str) -> i32 {
    static_entries(registry)
        .and_then(|entries| entries.iter().position(|entry| *entry == name))
        .and_then(|index| i32::try_from(index).ok())
        .unwrap_or_else(|| panic!("{name} is not in {registry}"))
}

fn client_yellow_bed_states() -> std::ops::RangeInclusive<u32> {
    YELLOW_BED_FIRST_26_1..=YELLOW_BED_LAST_26_1
}

#[test]
fn every_reference_block_state_has_a_26_1_image() {
    let ids = ids();
    assert_eq!(ids.block_state_count(), STATE_COUNT_26_1);
    for state in 1..REFERENCE_STATE_COUNT {
        let image = ids.block_state(state);
        assert!(image != 0 && image < STATE_COUNT_26_1, "{state} -> {image}");
    }
}

#[test]
fn every_block_and_item_has_a_26_1_image() {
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
fn sulfur_blocks_and_the_straw_bed_take_their_substitutes() {
    let ids = ids();
    assert_eq!(ids.block_state(SULFUR_STATE), YELLOW_CONCRETE_STATE_26_1);
    assert_eq!(
        ids.block_state(POTENT_SULFUR_STATE),
        RAW_GOLD_BLOCK_STATE_26_1
    );
    for state in STRAW_BED_STATES {
        let image = ids.block_state(state);
        assert!(
            client_yellow_bed_states().contains(&image),
            "{state} -> {image}"
        );
    }
}

#[test]
fn a_sulfur_cube_is_shown_as_a_slime() {
    assert_eq!(
        reference_index("minecraft:entity_type", "minecraft:sulfur_cube"),
        SULFUR_CUBE
    );
    assert_eq!(
        ids().to_client(StaticRegistry::EntityType, SULFUR_CUBE),
        Some(SLIME_26_1)
    );
}

#[test]
fn a_cube_mob_keeps_its_size() {
    assert_eq!(
        reference_index("minecraft:entity_type", "minecraft:slime"),
        SLIME
    );
    for entity_type in [SLIME, MAGMA_CUBE, SULFUR_CUBE] {
        assert_eq!(
            ids().metadata_index(entity_type, CUBE_SIZE),
            Some(CUBE_SIZE_26_1)
        );
        assert_eq!(ids().metadata_index(entity_type, 16), None);
        assert_eq!(ids().metadata_index(entity_type, 17), None);
    }
}

#[test]
fn only_26_1_has_a_bed_block_entity() {
    for &protocol in Protocol::ALL {
        let expected = (protocol == Protocol::V26_1).then_some(BED_BLOCK_ENTITY_26_1);
        assert_eq!(Ids::of(protocol).bed_block_entity_type(), expected);
    }
}

#[test]
fn the_four_registries_26_1_lacks_are_skipped() {
    let gaps = ids().registry_gaps();
    assert_eq!(
        gaps.skipped_registries,
        [
            "minecraft:decorated_pot_pattern",
            "minecraft:block_transformer",
            "minecraft:worldgen/block_state_provider",
            "minecraft:sulfur_cube_archetype",
        ]
    );
    let plan = ids().config_plan();
    assert_eq!(plan.core_pack_versions, ["26.1", "26.1.1", "26.1.2"]);
    for tags in plan.extra_tags {
        assert!(!gaps.skipped_registries.contains(&tags.registry));
    }
}

#[test]
fn the_entries_26_1_lacks_are_sent_with_data() {
    let entries = ids().registry_gaps().entries_with_data;
    let mut names: Vec<&str> = entries.iter().map(|entry| entry.entry).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "minecraft:bounce",
            "minecraft:dappled_forest",
            "minecraft:sulfur_caves",
            "minecraft:sulfur_cube_hot",
        ]
    );
    for (name, sound) in [
        ("minecraft:bounce", "minecraft:music_disc.bounce"),
        (
            "minecraft:sulfur_caves",
            "minecraft:music.overworld.sulfur_caves",
        ),
    ] {
        let data = entries.iter().find(|entry| entry.entry == name);
        let json = data.map(|entry| entry.json).unwrap_or_default();
        let direct = format!("{{\"sound_id\":\"{sound}\"}}");
        assert!(json.contains(&direct), "{name}: {json}");
        assert_eq!(json.matches(sound).count(), 1, "{name}: {json}");
    }
}

#[test]
fn a_substituted_entry_is_in_no_tag_of_26_1() {
    let ids = ids();
    for (registry, name) in [
        (StaticRegistry::Block, "minecraft:sulfur"),
        (StaticRegistry::Item, "minecraft:sulfur"),
        (StaticRegistry::EntityType, "minecraft:sulfur_cube"),
    ] {
        let reference = reference_index(registry.name(), name);
        assert!(ids.to_client(registry, reference).is_some());
        assert_eq!(ids.native_image(registry, reference), None);
    }
}

#[test]
fn the_concrete_powder_tag_26_1_expects_is_sent() {
    let tags = ids()
        .config_plan()
        .extra_tags
        .iter()
        .find(|tags| tags.registry == "minecraft:block")
        .map(|tags| tags.tags)
        .unwrap_or_default();
    let tag = tags
        .iter()
        .find(|tag| tag.name == "minecraft:concrete_powder")
        .map(|tag| tag.entries);
    let Some(TagEntries::Ids(entries)) = tag else {
        panic!("{tags:?}");
    };
    assert_eq!(entries.len(), 16);
    for &entry in entries {
        assert!(ids().to_reference(StaticRegistry::Block, entry).is_some());
    }
}
