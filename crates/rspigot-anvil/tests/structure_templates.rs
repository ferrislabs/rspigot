mod common;

use common::*;
use rspigot_anvil::{AnvilStore, Compression, DimensionLayout};
use rspigot_core::ports::PlayerStore;
use rspigot_nbt::{Compound, Tag, read_named};

fn template() -> Compound {
    Compound::new()
        .with(
            "size",
            Tag::List(vec![Tag::Int(2), Tag::Int(2), Tag::Int(2)]),
        )
        .with("palette", Tag::List(Vec::new()))
        .with("blocks", Tag::List(Vec::new()))
        .with("entities", Tag::List(Vec::new()))
}

fn open(dir: &TempDir) -> AnvilStore {
    AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap()
}

#[test]
fn a_saved_structure_is_a_gzip_nbt_under_generated_with_a_data_version() {
    let dir = TempDir::new("structure-save");
    let store = open(&dir);
    assert!(store.save_structure("ns:dir/name", &template()).unwrap());
    let file = store
        .world_root()
        .join("generated/ns/structure/dir/name.nbt");
    let bytes = std::fs::read(&file).unwrap();
    assert!(bytes.starts_with(&[0x1f, 0x8b]));
    let raw = Compression::Gzip.decompress(&bytes).unwrap();
    let mut input = raw.as_slice();
    let (_, root) = read_named(&mut input).unwrap();
    assert!(root.get_i32("DataVersion").is_some());
    assert!(root.get_list("size").is_some());
}

#[test]
fn a_saved_structure_loads_back_identical_without_its_data_version() {
    let dir = TempDir::new("structure-load");
    let store = open(&dir);
    store.save_structure("house", &template()).unwrap();
    assert!(
        store
            .world_root()
            .join("generated/minecraft/structure/house.nbt")
            .exists()
    );
    let loaded = store.load_structure("minecraft:house").unwrap().unwrap();
    assert_eq!(loaded, template());
}

#[test]
fn an_unknown_structure_loads_as_none() {
    let dir = TempDir::new("structure-missing");
    let store = open(&dir);
    assert_eq!(store.load_structure("ns:absent").unwrap(), None);
}

#[test]
fn structure_ids_that_climb_out_of_the_folder_are_refused() {
    let dir = TempDir::new("structure-escape");
    let store = open(&dir);
    for id in ["ns:../evil", "ns:a//b", "ns:/a", "ns:a/", "ns:"] {
        assert!(
            !store.save_structure(id, &template()).unwrap_or(false),
            "{id}"
        );
        assert_eq!(store.load_structure(id).unwrap_or(None), None, "{id}");
    }
    assert!(!store.world_root().join("generated").exists());
}
