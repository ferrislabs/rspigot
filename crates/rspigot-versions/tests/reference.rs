use std::collections::BTreeSet;

use rspigot_data::registries::{static_entries, static_registry_ids};
use rspigot_protocol::Protocol;
use rspigot_versions::{Ids, REFERENCE, StaticRegistry};

const STATE_COUNT: u32 = 35723;

#[test]
fn mv_5_reference_ids_are_identity() {
    let ids = Ids::of(Protocol::V26_3);
    assert_eq!(ids.protocol(), Protocol::V26_3);
    for &registry in StaticRegistry::ALL {
        let entries = static_entries(registry.name()).expect("registry in the data");
        let end = i32::try_from(entries.len()).expect("small registry");
        for index in 0..end {
            assert_eq!(ids.to_client(registry, index), Some(index));
            assert_eq!(ids.to_reference(registry, index), Some(index));
        }
        for outside in [end, -1, i32::MIN, i32::MAX] {
            assert_eq!(ids.to_client(registry, outside), None);
            assert_eq!(ids.to_reference(registry, outside), None);
        }
    }
    for state in (0..STATE_COUNT).chain([u32::MAX]) {
        assert_eq!(ids.block_state(state), state);
    }
    assert_eq!(ids.block_state_count(), STATE_COUNT);
}

#[test]
fn the_reference_protocol_is_the_data_protocol() {
    assert_eq!(REFERENCE.number(), rspigot_data::PROTOCOL_VERSION);
}

#[test]
fn static_registry_names_roundtrip() {
    for &registry in StaticRegistry::ALL {
        assert_eq!(StaticRegistry::from_name(registry.name()), Some(registry));
    }
    assert_eq!(StaticRegistry::from_name("minecraft:nope"), None);
    assert_eq!(StaticRegistry::from_name("block"), None);
    assert_eq!(StaticRegistry::ALL.len(), 95);
    let names: BTreeSet<&str> = StaticRegistry::ALL
        .iter()
        .map(|registry| registry.name())
        .collect();
    assert_eq!(names, static_registry_ids().collect());
}
