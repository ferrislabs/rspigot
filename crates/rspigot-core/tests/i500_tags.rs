use rspigot_core::pack_data::{PackData, Registries, tag_directories};
use rspigot_core::ports::{
    PackContents, PackExtras, PackFile, PackMeta, PackRegistryFile, PackTag,
};
use rspigot_data::registries;
use rspigot_domain::Identifier;

fn file(id: &str, text: &str) -> PackFile {
    PackFile {
        id: Identifier::parse(id).expect("id"),
        text: text.to_owned(),
    }
}

fn contents(tags: &[(&str, &str, &str)]) -> PackContents {
    PackContents {
        name: "main".to_owned(),
        meta: PackMeta::default(),
        tags: tags
            .iter()
            .map(|(registry, id, text)| PackTag {
                registry: (*registry).to_owned(),
                file: file(id, text),
            })
            .collect(),
        ..PackContents::default()
    }
}

fn extras(registries: &[(&str, &str, &str)]) -> PackExtras {
    PackExtras {
        name: "main".to_owned(),
        registries: registries
            .iter()
            .map(|(registry, id, text)| PackRegistryFile {
                registry: (*registry).to_owned(),
                file: file(id, text),
            })
            .collect(),
        ..PackExtras::default()
    }
}

#[test]
fn a_damage_type_tag_resolves_to_the_synced_id_of_its_entry() {
    let pack = contents(&[("damage_type", "ns:x", r#"{"values":["minecraft:fall"]}"#)]);
    let data = PackData::build(&[&pack]).with_registries(Registries::build(&[&extras(&[])]));
    let ids = data.tags().get("minecraft:damage_type", "ns:x").unwrap();
    let fall = registries::synced_index("minecraft:damage_type", "minecraft:fall").unwrap();
    assert_eq!(ids, [fall]);
}

#[test]
fn a_banner_pattern_tag_puts_added_entries_after_the_vanilla_ones() {
    let pack = contents(&[(
        "banner_pattern",
        "ns:t",
        r#"{"values":["ns:p","minecraft:creeper"]}"#,
    )]);
    let extras = extras(&[("banner_pattern", "ns:p", "{}")]);
    let data = PackData::build(&[&pack]).with_registries(Registries::build(&[&extras]));
    let vanilla = registries::synced_entries("minecraft:banner_pattern").unwrap();
    let creeper =
        registries::synced_index("minecraft:banner_pattern", "minecraft:creeper").unwrap();
    let mut expected = vec![u32::try_from(vanilla.len()).unwrap(), creeper];
    expected.sort_unstable();
    let ids = data.tags().get("minecraft:banner_pattern", "ns:t").unwrap();
    assert_eq!(ids, expected.as_slice());
}

#[test]
fn a_tag_naming_an_added_entry_is_empty_of_it_before_registries_are_loaded() {
    let pack = contents(&[(
        "banner_pattern",
        "ns:t",
        r#"{"values":["ns:p","minecraft:creeper"]}"#,
    )]);
    let data = PackData::build(&[&pack]);
    assert!(
        data.tags()
            .get("minecraft:banner_pattern", "ns:t")
            .is_none()
    );
}

#[test]
fn tag_directories_cover_static_and_synced_registries_once() {
    let directories: Vec<&str> = tag_directories().collect();
    for wanted in [
        "potion",
        "instrument",
        "dialog",
        "timeline",
        "damage_type",
        "banner_pattern",
        "block",
        "worldgen/biome",
    ] {
        assert_eq!(
            directories.iter().filter(|name| **name == wanted).count(),
            1,
            "{wanted}"
        );
    }
    assert!(
        directories
            .iter()
            .all(|name| !name.starts_with("minecraft:"))
    );
}

#[test]
fn potion_instrument_dialog_and_timeline_tags_reach_the_overlay() {
    let pack = contents(&[
        ("potion", "ns:a", r#"{"values":["minecraft:water"]}"#),
        (
            "instrument",
            "ns:b",
            r#"{"values":["minecraft:ponder_goat_horn"]}"#,
        ),
        ("dialog", "ns:c", r#"{"values":["ns:d"]}"#),
        ("timeline", "ns:e", r#"{"values":["minecraft:day"]}"#),
    ]);
    let extras = extras(&[("dialog", "ns:d", "{}")]);
    let data = PackData::build(&[&pack]).with_registries(Registries::build(&[&extras]));
    for (registry, name) in [
        ("minecraft:potion", "ns:a"),
        ("minecraft:instrument", "ns:b"),
        ("minecraft:dialog", "ns:c"),
        ("minecraft:timeline", "ns:e"),
    ] {
        let ids = data.tags().get(registry, name);
        assert!(ids.is_some_and(|ids| !ids.is_empty()), "{registry} {name}");
    }
}
