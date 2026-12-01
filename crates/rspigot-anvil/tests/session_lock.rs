mod common;

use common::*;
use rspigot_anvil::{AnvilStore, DimensionLayout};
use rspigot_core::ports::{ChunkStore, EntityStore, StoreError};
use rspigot_domain::{ChunkPos, Identifier};

const SNOWMAN: [u8; 3] = [0xE2, 0x98, 0x83];

fn arena() -> Identifier {
    Identifier::parse("rspigot:arena").unwrap()
}

fn lock_of(folder: &std::path::Path) -> std::path::PathBuf {
    folder.join("session.lock")
}

fn locked_path(result: Result<AnvilStore, StoreError>) -> std::path::PathBuf {
    match result {
        Err(StoreError::WorldLocked { path }) => path,
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("the world opened twice"),
    }
}

#[test]
fn opening_a_world_writes_the_snowman_session_lock() {
    let dir = TempDir::new("lock-bytes");
    let _store = AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap();
    assert_eq!(std::fs::read(lock_of(&dir.world())).unwrap(), SNOWMAN);
}

#[test]
fn a_second_open_of_a_live_world_is_refused_with_the_lock_path() {
    for layout in [DimensionLayout::Spigot, DimensionLayout::Vanilla] {
        let dir = TempDir::new("lock-twice");
        let _first = AnvilStore::open(&dir.world(), layout).unwrap();
        let path = locked_path(AnvilStore::open(&dir.world(), layout));
        assert_eq!(path, lock_of(&dir.world()), "{layout:?}");
    }
}

#[test]
fn a_world_can_be_reopened_after_the_first_store_is_dropped() {
    let dir = TempDir::new("lock-drop");
    drop(AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap());
    assert!(AnvilStore::open(&dir.world(), DimensionLayout::Spigot).is_ok());
}

#[test]
fn spigot_locks_the_nether_and_end_folders_too() {
    let dir = TempDir::new("lock-spigot");
    let _store = AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap();
    for folder in ["world", "world_nether", "world_the_end"] {
        assert_eq!(
            std::fs::read(lock_of(&dir.path().join(folder))).unwrap(),
            SNOWMAN,
            "{folder}"
        );
    }
}

#[test]
fn a_busy_sibling_world_fails_the_open_and_releases_the_locks_taken_on_the_way() {
    let dir = TempDir::new("lock-sibling");
    let nether = dir.path().join("world_nether");
    let held = AnvilStore::open(&nether, DimensionLayout::Vanilla).unwrap();
    let path = locked_path(AnvilStore::open(&dir.world(), DimensionLayout::Spigot));
    assert_eq!(path, lock_of(&nether));
    assert!(AnvilStore::open(&dir.world(), DimensionLayout::Vanilla).is_ok());
    drop(held);
}

#[test]
fn vanilla_creates_only_the_root_lock() {
    let dir = TempDir::new("lock-vanilla");
    let _store = AnvilStore::open(&dir.world(), DimensionLayout::Vanilla).unwrap();
    assert!(lock_of(&dir.world()).is_file());
    assert!(!dir.path().join("world_nether").exists());
    assert!(!dir.path().join("world_the_end").exists());
}

#[test]
fn lock_dimension_locks_the_custom_world_folder_once_and_refuses_a_rival() {
    let dir = TempDir::new("lock-dimension");
    let store = AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap();
    store.lock_dimension(&arena()).unwrap();
    let custom = dir.path().join("world_rspigot_arena");
    assert_eq!(std::fs::read(lock_of(&custom)).unwrap(), SNOWMAN);
    store.lock_dimension(&arena()).unwrap();
    let other = AnvilStore::open(&custom, DimensionLayout::Vanilla);
    assert_eq!(locked_path(other), lock_of(&custom));
}

#[test]
fn lock_dimension_is_refused_while_another_store_holds_the_folder() {
    let dir = TempDir::new("lock-dimension-two");
    let custom = dir.path().join("world_rspigot_arena");
    let _first = AnvilStore::open(&custom, DimensionLayout::Vanilla).unwrap();
    let second = AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap();
    match second.lock_dimension(&arena()) {
        Err(StoreError::WorldLocked { path }) => assert_eq!(path, lock_of(&custom)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn saving_into_a_custom_dimension_locks_its_folder_first() {
    let dir = TempDir::new("lock-first-write");
    let store = AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap();
    let custom = dir.path().join("world_rspigot_arena");
    assert!(!custom.exists());
    store
        .save(&arena(), &simple_column(ChunkPos::new(0, 0), 1))
        .unwrap();
    assert_eq!(std::fs::read(lock_of(&custom)).unwrap(), SNOWMAN);
}

#[test]
fn saving_into_a_dimension_locked_elsewhere_creates_no_region_file() {
    let dir = TempDir::new("lock-foreign");
    let store = AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap();
    let custom = dir.path().join("world_rspigot_arena");
    let _foreign = AnvilStore::open(&custom, DimensionLayout::Vanilla).unwrap();
    let result = store.save(&arena(), &simple_column(ChunkPos::new(0, 0), 1));
    assert!(matches!(result, Err(StoreError::WorldLocked { .. })));
    let region = DimensionLayout::Spigot
        .region_dir(&dir.world(), &arena())
        .unwrap();
    assert!(!region.exists());
}

#[test]
fn erasing_a_custom_dimension_releases_and_removes_its_world_folder() {
    let dir = TempDir::new("lock-erase");
    let store = AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap();
    store
        .save(&arena(), &simple_column(ChunkPos::new(0, 0), 1))
        .unwrap();
    store.erase_dimension(&arena()).unwrap();
    let custom = dir.path().join("world_rspigot_arena");
    assert!(!custom.exists());
    let other = AnvilStore::open(&custom, DimensionLayout::Vanilla).unwrap();
    drop(other);
}

#[test]
fn erasing_the_overworld_keeps_the_root_lock() {
    let dir = TempDir::new("lock-erase-base");
    let store = AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap();
    store.erase_dimension(&overworld()).unwrap();
    assert!(lock_of(&dir.world()).is_file());
    assert!(AnvilStore::open(&dir.world(), DimensionLayout::Spigot).is_err());
}

#[test]
fn the_locked_error_names_the_path_and_the_reason() {
    let error = StoreError::WorldLocked {
        path: "/srv/world/session.lock".into(),
    };
    let text = error.to_string();
    assert!(text.contains("/srv/world/session.lock"));
    assert!(text.contains("already locked (possibly by other Minecraft instance?)"));
}

#[test]
fn empty_entity_and_poi_saves_into_a_foreign_dimension_are_refused() {
    let dir = TempDir::new("lock-foreign-empty");
    let store = AnvilStore::open(&dir.world(), DimensionLayout::Spigot).unwrap();
    let custom = dir.path().join("world_rspigot_arena");
    let _foreign = AnvilStore::open(&custom, DimensionLayout::Vanilla).unwrap();
    let pos = ChunkPos::new(0, 0);
    let entities = store.save_entities(&arena(), pos, &[]);
    assert!(matches!(entities, Err(StoreError::WorldLocked { .. })));
    let poi = store.save_poi(&arena(), pos, &rspigot_domain::poi::PoiChunkData::default());
    assert!(matches!(poi, Err(StoreError::WorldLocked { .. })));
}

#[test]
fn a_rejected_world_root_leaves_no_lock_file_behind() {
    let existed = std::path::Path::new("/session.lock").exists();
    let result = AnvilStore::open(std::path::Path::new("/"), DimensionLayout::Spigot);
    assert!(result.is_err());
    assert_eq!(std::path::Path::new("/session.lock").exists(), existed);
}
