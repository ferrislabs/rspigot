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

fn reference_ids(registry: StaticRegistry) -> std::ops::Range<i32> {
    let entries = static_entries(registry.name()).expect("registry in the data");
    0..i32::try_from(entries.len()).expect("small registry")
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
