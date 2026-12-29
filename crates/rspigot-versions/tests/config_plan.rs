use rspigot_data::registries::{SYNCED, synced_entries};
use rspigot_protocol::Protocol;
use rspigot_versions::{ConfigPlan, Ids, StaticRegistry, TagEntries};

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
    assert!(reference.extra_tags.is_empty());
}

#[test]
fn the_client_only_entries_of_the_new_protocols_are_pinned() {
    for protocol in NEW {
        let extra = plan(protocol).extra_entries;
        for (registry, entry) in [
            ("minecraft:worldgen/biome", "minecraft:ice_caves"),
            ("minecraft:sulfur_cube_archetype", "minecraft:cold"),
            ("minecraft:jukebox_song", "minecraft:flurry"),
            ("minecraft:block_transformer", "minecraft:honeycomb"),
        ] {
            assert!(
                extra
                    .iter()
                    .any(|added| added.registry == registry && added.entries.contains(&entry)),
                "{entry}"
            );
        }
    }
}

#[test]
fn the_new_protocols_add_the_tags_the_client_names() {
    for protocol in NEW {
        let extra = plan(protocol).extra_tags;
        let count: usize = extra.iter().map(|added| added.tags.len()).sum();
        assert_eq!(count, 36);
        for (registry, tag, table, name) in [
            (
                "minecraft:item",
                "minecraft:sulfur_cube_archetype/cold",
                StaticRegistry::Item,
                "minecraft:blue_ice",
            ),
            (
                "minecraft:fluid",
                "minecraft:swimmable",
                StaticRegistry::Fluid,
                "minecraft:water",
            ),
        ] {
            let reference = rspigot_data::registries::static_index(registry, name).unwrap();
            let expected = Ids::of(protocol)
                .to_client(table, reference as i32)
                .unwrap();
            let found = extra
                .iter()
                .filter(|added| added.registry == registry)
                .flat_map(|added| added.tags)
                .find(|added| added.name == tag)
                .unwrap();
            assert!(
                matches!(found.entries, TagEntries::Ids(ids) if ids == [expected]),
                "{tag}"
            );
        }
    }
}
