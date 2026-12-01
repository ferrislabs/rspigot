mod common;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use common::*;
use flate2::write::ZlibEncoder;
use rspigot_anvil::{AnvilStore, DimensionLayout};
use rspigot_core::ports::{ChunkStore, EntityStore, StoreError};
use rspigot_domain::poi::{PoiChunkData, PoiRecord, PoiSectionData, PoiType};
use rspigot_domain::{BlockPos, ChunkPos};
use rspigot_nbt::{Compound, write_named};

fn zlib(raw: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(raw).unwrap();
    encoder.finish().unwrap()
}

fn record(nbt: &Compound) -> Vec<u8> {
    let mut raw = Vec::new();
    write_named(&mut raw, "", nbt);
    stream_record(&zlib(&raw))
}

fn stream_record(stream: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(stream.len() as u32 + 1).to_be_bytes());
    out.push(2);
    out.extend_from_slice(stream);
    out
}

fn region_of(pos: ChunkPos, record: &[u8], sectors: u32, pad: bool) -> Vec<u8> {
    let mut bytes = vec![0u8; 8192];
    let index = (pos.x & 31) as usize + (pos.z & 31) as usize * 32;
    bytes[index * 4..index * 4 + 4].copy_from_slice(&((2u32 << 8) | sectors).to_be_bytes());
    bytes.extend_from_slice(record);
    if pad {
        bytes.resize(8192 + sectors as usize * 4096, 0);
    }
    bytes
}

fn install(world: &Path, bytes: &[u8]) -> PathBuf {
    let dir = DimensionLayout::Spigot
        .region_dir(world, &overworld())
        .unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("r.0.0.mca");
    std::fs::write(&path, bytes).unwrap();
    path
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(path, bytes);
            }
        }
    }
    out
}

fn quarantine_dir(world: &Path) -> PathBuf {
    DimensionLayout::Spigot
        .region_dir(world, &overworld())
        .unwrap()
        .join("corrupted")
}

fn version_nbt(version: i32) -> Compound {
    Compound::new().with("DataVersion", version)
}

#[test]
fn newer_older_and_legacy_chunks_are_unsupported_versions() {
    let cases = [
        (version_nbt(1_000_000), "1000000"),
        (version_nbt(2000), "2000"),
        (version_nbt(2860).with("Level", Compound::new()), "pre-1.18"),
    ];
    for (nbt, expected) in cases {
        let dir = TempDir::new("unsupported");
        let world = dir.world();
        let pos = ChunkPos::new(3, 4);
        let bytes = record(&nbt);
        install(&world, &region_of(pos, &bytes, 1, true));
        let store = AnvilStore::open(&world, DimensionLayout::Spigot).unwrap();
        match store.load(&overworld(), pos) {
            Err(StoreError::UnsupportedVersion { pos: at, reason }) => {
                assert_eq!(at, pos);
                assert!(reason.contains(expected), "{reason}");
            }
            other => panic!("{other:?}"),
        }
        assert!(!quarantine_dir(&world).exists());
    }
}

#[test]
fn a_frozen_position_is_never_written_in_any_storage() {
    let dir = TempDir::new("frozen");
    let world = dir.world();
    let pos = ChunkPos::new(3, 4);
    let neighbour = ChunkPos::new(30, 4);
    let bytes = region_of(pos, &record(&version_nbt(1_000_000)), 1, true);
    install(&world, &bytes);
    let store = AnvilStore::open(&world, DimensionLayout::Spigot).unwrap();
    let before = snapshot(dir.path());
    assert!(matches!(
        store.load(&overworld(), pos),
        Err(StoreError::UnsupportedVersion { .. })
    ));
    store.save(&overworld(), &simple_column(pos, 3)).unwrap();
    let entity = Compound::new().with("id", "minecraft:pig");
    store.save_entities(&overworld(), pos, &[entity]).unwrap();
    store.save_entities(&overworld(), pos, &[]).unwrap();
    let poi = PoiChunkData {
        sections: vec![PoiSectionData {
            section_y: 1,
            valid: true,
            records: vec![PoiRecord::new(BlockPos::new(50, 20, 70), PoiType::Meeting)],
        }],
    };
    store.save_poi(&overworld(), pos, &poi).unwrap();
    store
        .save_poi(&overworld(), pos, &PoiChunkData::default())
        .unwrap();
    store.flush().unwrap();
    assert_eq!(snapshot(dir.path()), before);
    store
        .save(&overworld(), &simple_column(neighbour, 3))
        .unwrap();
    store.flush().unwrap();
    assert_ne!(snapshot(dir.path()), before);
}

#[test]
fn a_corrupt_stream_is_copied_whole_to_the_quarantine() {
    let dir = TempDir::new("quarantine-stream");
    let world = dir.world();
    let pos = ChunkPos::new(1, 2);
    let stream = vec![0x13u8; 300];
    let stored = stream_record(&stream);
    let region = region_of(pos, &stored, 1, true);
    install(&world, &region);
    let store = AnvilStore::open(&world, DimensionLayout::Spigot).unwrap();
    assert!(matches!(
        store.load(&overworld(), pos),
        Err(StoreError::Corrupt { .. })
    ));
    let copy = std::fs::read(quarantine_dir(&world).join("c.1.2.0.bin")).unwrap();
    assert_eq!(&copy[..4], &(stream.len() as u32 + 1).to_be_bytes());
    assert_eq!(copy[4], 2);
    assert_eq!(&copy[5..], stream.as_slice());
    assert_eq!(copy, region[8192..8192 + stored.len()]);
}

#[test]
fn a_truncated_stream_copies_the_allocated_sectors_up_to_the_end_of_the_file() {
    let dir = TempDir::new("quarantine-truncated");
    let world = dir.world();
    let pos = ChunkPos::new(1, 2);
    let mut stored = Vec::new();
    stored.extend_from_slice(&9000u32.to_be_bytes());
    stored.push(2);
    stored.extend_from_slice(&[7u8; 100]);
    let region = region_of(pos, &stored, 2, false);
    install(&world, &region);
    let store = AnvilStore::open(&world, DimensionLayout::Spigot).unwrap();
    assert!(matches!(
        store.load(&overworld(), pos),
        Err(StoreError::Corrupt { .. })
    ));
    let copy = std::fs::read(quarantine_dir(&world).join("c.1.2.0.bin")).unwrap();
    assert_eq!(copy, region[8192..]);
    assert_eq!(copy.len(), 105);
}

#[test]
fn quarantine_never_overwrites_and_is_copied_once_per_instance() {
    let dir = TempDir::new("quarantine-counter");
    let world = dir.world();
    let pos = ChunkPos::new(1, 2);
    let region = region_of(pos, &stream_record(&[0x13u8; 64]), 1, true);
    install(&world, &region);
    let target = quarantine_dir(&world);
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("c.1.2.0.bin"), b"older copy").unwrap();
    {
        let store = AnvilStore::open(&world, DimensionLayout::Spigot).unwrap();
        assert!(store.load(&overworld(), pos).is_err());
        assert!(store.load(&overworld(), pos).is_err());
    }
    assert_eq!(
        std::fs::read(target.join("c.1.2.0.bin")).unwrap(),
        b"older copy"
    );
    assert_eq!(
        std::fs::read(target.join("c.1.2.1.bin")).unwrap(),
        region[8192..8192 + 5 + 64]
    );
    assert!(!target.join("c.1.2.2.bin").exists());
    let store = AnvilStore::open(&world, DimensionLayout::Spigot).unwrap();
    assert!(store.load(&overworld(), pos).is_err());
    assert!(target.join("c.1.2.2.bin").exists());
}
