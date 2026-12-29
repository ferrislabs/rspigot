use rspigot_protocol::Protocol;
use rspigot_versions::{Ids, REFERENCE, StaticRegistry};

const PIG: i32 = 101;
const ZOMBIE: i32 = 154;
const ZOMBIE_VILLAGER: i32 = 157;
const OTHERS: [Protocol; 2] = [Protocol::V26_4, Protocol::V26_4_1];

#[test]
fn mv_18_a_zombie_villager_field_moves_by_one() {
    for protocol in OTHERS {
        let ids = Ids::of(protocol);
        for index in 0..=18 {
            assert_eq!(ids.metadata_index(ZOMBIE_VILLAGER, index), Some(index));
        }
        for (reference, client) in [(19, 20), (20, 21), (21, 22)] {
            assert_eq!(ids.metadata_index(ZOMBIE_VILLAGER, reference), Some(client));
        }
    }
    for index in 0..=21 {
        assert_eq!(
            Ids::of(REFERENCE).metadata_index(ZOMBIE_VILLAGER, index),
            Some(index)
        );
    }
}

#[test]
fn a_zombie_keeps_its_indexes() {
    let ids = Ids::of(Protocol::V26_4);
    for index in 0..=18 {
        assert_eq!(ids.metadata_index(ZOMBIE, index), Some(index));
    }
}

#[test]
fn an_unlisted_type_is_the_identity() {
    let outside = (0..)
        .find(|id| {
            Ids::of(REFERENCE)
                .to_client(StaticRegistry::EntityType, *id)
                .is_none()
        })
        .unwrap_or_default();
    for protocol in OTHERS {
        let ids = Ids::of(protocol);
        for entity_type in [PIG, outside, -1, i32::MAX] {
            for index in [0, 8, 19, u8::MAX] {
                assert_eq!(ids.metadata_index(entity_type, index), Some(index));
            }
        }
    }
}
