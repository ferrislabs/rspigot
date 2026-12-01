use std::sync::Arc;
use std::time::{Duration, Instant};

use rspigot_anvil::{AnvilStore, DimensionLayout};
use rspigot_core::chunks::{ChunkManager, ChunkManagerConfig, ChunkWorkers, Priority};
use rspigot_core::ports::{ChunkGenerator, ChunkStore};
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, ChunkPos, Identifier, Vec3};
use rspigot_nbt::Compound;

struct EmptyGenerator;

impl ChunkGenerator for EmptyGenerator {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        ChunkColumn::empty(pos, dimension.height, BiomeId(0))
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::ZERO
    }
}

struct ScratchDir(std::path::PathBuf);

impl ScratchDir {
    fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("rspigot-i489-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create scratch dir");
        Self(path)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_newer_chunk_file_is_byte_identical_after_load_edit_save_and_flush() {
    let scratch = ScratchDir::new();
    let pos = ChunkPos::new(0, 0);
    let mut nbt = Vec::new();
    rspigot_nbt::write_named(
        &mut nbt,
        "",
        &Compound::new().with("DataVersion", 1_000_000),
    );
    let mut region = vec![0u8; 8192];
    region[0..4].copy_from_slice(&((2u32 << 8) | 1).to_be_bytes());
    region.extend_from_slice(&(nbt.len() as u32 + 1).to_be_bytes());
    region.push(3);
    region.extend_from_slice(&nbt);
    region.resize(8192 + 4096, 0);
    let dir = DimensionLayout::Spigot
        .region_dir(
            &scratch.0.join("world"),
            &Identifier::minecraft("overworld"),
        )
        .expect("region dir");
    std::fs::create_dir_all(&dir).expect("create region dir");
    let file = dir.join("r.0.0.mca");
    std::fs::write(&file, &region).expect("write region");

    let store = Arc::new(
        AnvilStore::open(&scratch.0.join("world"), DimensionLayout::Spigot).expect("open"),
    );
    let workers = ChunkWorkers::spawn(2, Arc::clone(&store), Arc::new(EmptyGenerator));
    let mut manager = ChunkManager::new(
        Arc::new(Dimension::overworld()),
        ChunkManagerConfig {
            unload_delay_ticks: 3,
            autosave_interval_ticks: 0,
        },
    );
    manager.add_ticket(pos, Priority(1), &workers);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !manager.is_loaded(pos) && Instant::now() < deadline {
        if let Ok(result) = workers.results().recv_timeout(Duration::from_millis(50)) {
            manager.accept(result);
        }
    }
    assert!(manager.is_loaded(pos));
    manager.chunk_mut(pos).expect("loaded").touch();
    assert_eq!(manager.save_dirty(&workers), 0);
    assert!(workers.flush_blocking(Duration::from_secs(10)));
    store.flush().expect("flush");
    workers.shutdown();
    assert_eq!(std::fs::read(&file).expect("read region"), region);
}
