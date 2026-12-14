use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use rspigot_anvil::{AnvilStore, DimensionLayout};
use rspigot_blocks::BlockKind;
use rspigot_core::chunks::{ChunkJob, ChunkManager, ChunkManagerConfig, ChunkWorkers, Priority};
use rspigot_core::ports::{ChunkGenerator, ChunkStore, EntityStore, StoreError};
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::poi::PoiChunkData;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, Identifier, Vec3};
use rspigot_nbt::Compound;

const GATE_X: i32 = -99;
const WAIT: Duration = Duration::from_secs(10);
const SPOT: BlockPos = BlockPos::new(1, 64, 1);

struct EmptyGenerator;

impl ChunkGenerator for EmptyGenerator {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        ChunkColumn::empty(pos, dimension.height, BiomeId(0))
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::ZERO
    }
}

struct GatedStore {
    inner: Arc<AnvilStore>,
    gate: Receiver<()>,
    started: Sender<()>,
}

impl ChunkStore for GatedStore {
    fn load(&self, key: &Identifier, pos: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
        self.inner.load(key, pos)
    }

    fn save(&self, key: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
        if chunk.pos().x == GATE_X {
            let _ = self.started.send(());
            let _ = self.gate.recv_timeout(WAIT);
            return Ok(());
        }
        self.inner.save(key, chunk)
    }

    fn flush(&self) -> Result<(), StoreError> {
        self.inner.flush()
    }
}

impl EntityStore for GatedStore {
    fn load_entities(
        &self,
        key: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<Vec<Compound>>, StoreError> {
        self.inner.load_entities(key, pos)
    }

    fn save_entities(
        &self,
        key: &Identifier,
        pos: ChunkPos,
        entities: &[Compound],
    ) -> Result<(), StoreError> {
        self.inner.save_entities(key, pos, entities)
    }

    fn load_poi(
        &self,
        key: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<PoiChunkData>, StoreError> {
        self.inner.load_poi(key, pos)
    }

    fn save_poi(
        &self,
        key: &Identifier,
        pos: ChunkPos,
        data: &PoiChunkData,
    ) -> Result<(), StoreError> {
        self.inner.save_poi(key, pos, data)
    }
}

struct ScratchDir(std::path::PathBuf);

impl ScratchDir {
    fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "rspigot-reload-before-save-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create scratch dir");
        Self(path)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn config() -> ChunkManagerConfig {
    ChunkManagerConfig {
        unload_delay_ticks: 3,
        autosave_interval_ticks: 0,
    }
}

fn accept_until_loaded(manager: &mut ChunkManager, workers: &ChunkWorkers, pos: ChunkPos) {
    let deadline = Instant::now() + WAIT;
    while !manager.is_loaded(pos) && Instant::now() < deadline {
        if let Ok(result) = workers.results().recv_timeout(Duration::from_millis(50)) {
            manager.accept(result);
        }
    }
    assert!(manager.is_loaded(pos));
}

#[test]
fn a_block_set_before_an_unload_survives_a_reload_before_the_save_and_a_restart() {
    let scratch = ScratchDir::new();
    let world = scratch.0.join("world");
    let pos = SPOT.chunk();
    let stone = BlockKind::Stone.default_state();
    let anvil = Arc::new(AnvilStore::open(&world, DimensionLayout::Spigot).expect("open"));
    let (release, gate) = bounded(1);
    let (started, seen) = unbounded();
    let store = Arc::new(GatedStore {
        inner: Arc::clone(&anvil),
        gate,
        started,
    });
    let workers = ChunkWorkers::spawn(1, store, Arc::new(EmptyGenerator));
    let dimension = Arc::new(Dimension::overworld());
    let mut manager = ChunkManager::new(Arc::clone(&dimension), config());

    manager.add_ticket(pos, Priority(1), &workers);
    accept_until_loaded(&mut manager, &workers, pos);
    manager.set_block(SPOT, stone);

    workers.submit(
        Priority::URGENT,
        ChunkJob::Save {
            chunk: Arc::new(ChunkColumn::empty(
                ChunkPos::new(GATE_X, 0),
                dimension.height,
                BiomeId(0),
            )),
            dimension: Arc::clone(&dimension),
            generation: workers.next_save_generation(),
        },
    );
    seen.recv_timeout(WAIT).expect("worker held");

    manager.remove_ticket(pos);
    (0..3).for_each(|_| {
        manager.tick(true);
    });
    assert!(manager.unload(pos, true, &workers));
    assert!(!manager.is_loaded(pos));
    manager.add_ticket(pos, Priority(1), &workers);
    release.send(()).expect("release");
    accept_until_loaded(&mut manager, &workers, pos);
    assert_eq!(manager.block(SPOT), Some(stone));

    assert!(workers.flush_blocking(WAIT));
    while let Ok(result) = workers.results().try_recv() {
        manager.accept(result);
    }
    workers.shutdown();
    anvil.flush().expect("flush");
    drop(anvil);

    let reopened = AnvilStore::open(&world, DimensionLayout::Spigot).expect("reopen");
    let stored = reopened
        .load(&dimension.key, pos)
        .expect("readable")
        .expect("written");
    assert_eq!(stored.block(SPOT), Some(stone));
}
