use rspigot_data::registries::{SYNCED, synced_entries};
use rspigot_protocol::Protocol;
use rspigot_versions::{ConfigPlan, Ids};

const NEW: [Protocol; 2] = [Protocol::V26_4, Protocol::V26_4_1];

fn plan(protocol: Protocol) -> &'static ConfigPlan {
    Ids::of(protocol).config_plan()
}

#[test]
fn mv_15_core_pack_versions_follow_the_protocol() {
    assert_eq!(plan(Protocol::V26_3).core_pack_versions, ["26.3"]);
    assert_eq!(plan(Protocol::V26_4).core_pack_versions, ["26.4"]);
    assert_eq!(plan(Protocol::V26_4_1).core_pack_versions, ["26.4.1"]);
}

#[test]
fn mv_15_the_two_registries_of_26_4_come_with_all_their_entries() {
    for protocol in NEW {
        let extra = plan(protocol).extra_registries;
        let shape: Vec<(&str, usize)> = extra
            .iter()
            .map(|added| (added.registry, added.entries.len()))
            .collect();
        assert_eq!(
            shape,
            [
                ("minecraft:block_sound_set", 138),
                ("minecraft:dispense_behavior", 27),
            ]
        );
        for added in extra {
            assert!(added.entries.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }
}

#[test]
fn mv_15_extra_entries_are_unknown_to_the_reference() {
    for protocol in NEW {
        let extra = plan(protocol).extra_entries;
        for added in extra {
            assert!(SYNCED.iter().any(|known| known.id == added.registry));
            let reference = synced_entries(added.registry).expect("synchronized registry");
            for entry in added.entries {
                assert!(!reference.contains(entry), "{entry}");
            }
        }
        assert!(extra.iter().any(|added| {
            added.registry == "minecraft:jukebox_song"
                && added.entries.contains(&"minecraft:flurry")
        }));
    }
}

#[test]
fn the_reference_plan_adds_nothing() {
    let reference = plan(Protocol::V26_3);
    assert!(reference.extra_registries.is_empty());
    assert!(reference.extra_entries.is_empty());
}
