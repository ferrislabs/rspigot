use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded, unbounded};
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::poi::PoiChunkData;
use rspigot_domain::world::Dimension;
use rspigot_domain::{ChunkPos, Vec3};
use rustc_hash::FxHashMap;

use super::pool::{ChunkPool, Lane, PoolJob, PoolShared};
use super::queue::Priority;
use crate::lighting;
use rspigot_nbt::Compound;

use crate::ports::{
    ChunkGenerator, ChunkStore, EntityStore, PlaceFailure, PlaceRequest, PlacedBlock,
};

#[derive(Debug, Clone, PartialEq)]
pub enum WorldQuery {
    Structures(Vec<String>),
    Biomes(Vec<String>),
    Place(PlaceRequest),
    Templates,
    TemplateInfo(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum QueryAnswer {
    Located(Option<(String, Vec3)>),
    Placed(Result<Vec<PlacedBlock>, PlaceFailure>),
    Templates(Vec<String>),
    TemplateInfo(Option<crate::ports::TemplateInfo>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SaveGeneration(u64);

#[derive(Default)]
pub(super) struct SaveGenerations(AtomicU64);

impl SaveGenerations {
    pub(super) fn next(&self) -> SaveGeneration {
        SaveGeneration(self.0.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

const WRITE_SHARDS: usize = 64;
const SHARD_MIX_X: u64 = 0x9E37_79B9_7F4A_7C15;
const SHARD_MIX_Z: u64 = 0xC2B2_AE3D_27D4_EB4F;
const SHARD_SHIFT: u32 = 32;

#[derive(Default)]
struct Slot {
    newest: Option<SaveGeneration>,
    in_flight: u32,
    writing: bool,
}

#[derive(Default)]
struct Shard {
    slots: parking_lot::Mutex<FxHashMap<ChunkPos, Slot>>,
    released: parking_lot::Condvar,
}

type WriteTable = [Shard; WRITE_SHARDS];

struct WriteGuard<'a> {
    shard: &'a Shard,
    pos: ChunkPos,
    generation: SaveGeneration,
    written: bool,
}

impl Drop for WriteGuard<'_> {
    fn drop(&mut self) {
        let mut slots = self.shard.slots.lock();
        if let Some(slot) = slots.get_mut(&self.pos) {
            slot.writing = false;
            if self.written {
                slot.newest = Some(
                    slot.newest
                        .map_or(self.generation, |n| n.max(self.generation)),
                );
            }
            slot.in_flight = slot.in_flight.saturating_sub(1);
            if slot.in_flight == 0 {
                slots.remove(&self.pos);
            }
        }
        self.shard.released.notify_all();
    }
}

#[derive(Clone, Copy)]
pub(super) enum SaveKind {
    Chunk,
    Poi,
}

pub(super) struct WriteOrder {
    chunks: WriteTable,
    pois: WriteTable,
}

impl Default for WriteOrder {
    fn default() -> Self {
        Self {
            chunks: std::array::from_fn(|_| Shard::default()),
            pois: std::array::from_fn(|_| Shard::default()),
        }
    }
}

fn shard_of(pos: ChunkPos) -> usize {
    let mixed = u64::from(pos.x as u32).wrapping_mul(SHARD_MIX_X)
        ^ u64::from(pos.z as u32).wrapping_mul(SHARD_MIX_Z);
    ((mixed >> SHARD_SHIFT) as usize) % WRITE_SHARDS
}

fn save_target(job: &ChunkJob) -> Option<(SaveKind, ChunkPos)> {
    match job {
        ChunkJob::Save { chunk, .. } => Some((SaveKind::Chunk, chunk.pos())),
        ChunkJob::SavePoi { pos, .. } => Some((SaveKind::Poi, *pos)),
        _ => None,
    }
}

impl WriteOrder {
    fn table(&self, kind: SaveKind) -> &WriteTable {
        match kind {
            SaveKind::Chunk => &self.chunks,
            SaveKind::Poi => &self.pois,
        }
    }

    pub(super) fn enqueue<R>(
        &self,
        target: Option<(SaveKind, ChunkPos)>,
        push: impl FnOnce() -> (R, bool),
    ) -> R {
        let Some((kind, pos)) = target else {
            return push().0;
        };
        let mut slots = self.table(kind)[shard_of(pos)].slots.lock();
        let (result, queued) = push();
        if queued {
            slots.entry(pos).or_default().in_flight += 1;
        }
        result
    }

    fn run<E>(
        &self,
        kind: SaveKind,
        pos: ChunkPos,
        generation: SaveGeneration,
        write: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E> {
        let shard = &self.table(kind)[shard_of(pos)];
        let mut slots = shard.slots.lock();
        while slots.get(&pos).is_some_and(|slot| slot.writing) {
            shard.released.wait(&mut slots);
        }
        let slot = slots.entry(pos).or_default();
        if slot.newest.is_some_and(|newest| generation < newest) {
            slot.in_flight = slot.in_flight.saturating_sub(1);
            if slot.in_flight == 0 {
                slots.remove(&pos);
            }
            return Ok(());
        }
        slot.writing = true;
        drop(slots);
        let mut guard = WriteGuard {
            shard,
            pos,
            generation,
            written: false,
        };
        let outcome = write();
        guard.written = outcome.is_ok();
        outcome
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.chunks
            .iter()
            .chain(self.pois.iter())
            .all(|shard| shard.slots.lock().is_empty())
    }
}

#[derive(Default)]
pub struct HeldSaves {
    pub chunk: Option<Arc<ChunkColumn>>,
    pub poi: Option<Arc<PoiChunkData>>,
}

pub enum ChunkJob {
    Load {
        dimension: Arc<Dimension>,
        pos: ChunkPos,
        mobs: Option<super::MobGeneration>,
        held: HeldSaves,
    },
    Generate {
        dimension: Arc<Dimension>,
        pos: ChunkPos,
        mobs: Option<super::MobGeneration>,
    },
    Save {
        dimension: Arc<Dimension>,
        chunk: Arc<ChunkColumn>,
        generation: SaveGeneration,
    },
    SaveEntities {
        dimension: Arc<Dimension>,
        pos: ChunkPos,
        entities: Arc<Vec<Compound>>,
        merge: bool,
        generation: u64,
    },
    SavePoi {
        dimension: Arc<Dimension>,
        pos: ChunkPos,
        data: Arc<PoiChunkData>,
        generation: SaveGeneration,
    },
    SaveData {
        dimension: Arc<Dimension>,
        name: &'static str,
        data: Arc<Compound>,
    },
    Flush,
    Sync(Sender<()>),
    NearestStronghold {
        dimension: Arc<Dimension>,
        from: Vec3,
        reply: Sender<Option<Vec3>>,
    },
    Query {
        dimension: Arc<Dimension>,
        from: Vec3,
        query: WorldQuery,
        reply: Sender<QueryAnswer>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkSource {
    Disk,
    Generated,
}

pub enum ChunkResult {
    Loaded {
        dimension: Arc<Dimension>,
        pos: ChunkPos,
        chunk: Box<ChunkColumn>,
        source: ChunkSource,
        elapsed: Duration,
        entities: Option<Vec<Compound>>,
        poi: Option<PoiChunkData>,
        relit: bool,
        read_only: bool,
        restored: bool,
    },
    Saved {
        pos: ChunkPos,
        generation: SaveGeneration,
    },
    EntitiesSaved {
        pos: ChunkPos,
        generation: u64,
    },
    Failed {
        pos: ChunkPos,
        error: String,
    },
    PoiSaved {
        pos: ChunkPos,
        generation: SaveGeneration,
    },
    DataSaved,
    Flushed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retirement {
    Drain,
    Discard,
}

#[derive(Debug, Clone)]
pub struct WorkersRetired(Receiver<()>);

impl WorkersRetired {
    pub fn channel() -> (Sender<()>, Self) {
        let (guard, receiver) = bounded(0);
        (guard, Self(receiver))
    }

    pub fn wait(&self) {
        let _ = self.0.recv();
    }

    pub fn is_done(&self) -> bool {
        matches!(self.0.try_recv(), Err(TryRecvError::Disconnected))
    }
}

pub struct ChunkWorkers {
    pool: Arc<PoolShared>,
    lane: Arc<Lane>,
    results: Receiver<ChunkResult>,
    owned: Option<ChunkPool>,
}

fn unsaved_answer(job: &ChunkJob) -> Option<ChunkResult> {
    match job {
        ChunkJob::Save {
            chunk, generation, ..
        } => Some(ChunkResult::Saved {
            pos: chunk.pos(),
            generation: *generation,
        }),
        ChunkJob::SavePoi {
            pos, generation, ..
        } => Some(ChunkResult::PoiSaved {
            pos: *pos,
            generation: *generation,
        }),
        ChunkJob::SaveEntities {
            pos, generation, ..
        } => Some(ChunkResult::EntitiesSaved {
            pos: *pos,
            generation: *generation,
        }),
        ChunkJob::SaveData { .. } => Some(ChunkResult::DataSaved),
        _ => None,
    }
}

fn submit_on(
    pool: &PoolShared,
    lane: &Arc<Lane>,
    priority: Priority,
    job: ChunkJob,
) -> Arc<AtomicBool> {
    if lane.closed.load(Ordering::Acquire) {
        return Arc::new(AtomicBool::new(true));
    }
    if !lane.persist
        && let Some(answer) = unsaved_answer(&job)
    {
        let _ = lane.results.send(answer);
        return Arc::new(AtomicBool::new(true));
    }
    let target = save_target(&job);
    lane.order.enqueue(target, || {
        let token = pool
            .queue
            .push(priority, PoolJob::new(Arc::clone(lane), job));
        let queued = !token.load(Ordering::Acquire);
        (token, queued)
    })
}

impl ChunkWorkers {
    pub fn spawn<S: ChunkStore + EntityStore + 'static, G: ChunkGenerator + 'static>(
        threads: usize,
        store: Arc<S>,
        generator: Arc<G>,
    ) -> Self {
        let pool = ChunkPool::new(threads);
        let mut workers = pool.attach(store, generator);
        workers.owned = Some(pool);
        workers
    }

    pub(super) fn attached(
        pool: Arc<PoolShared>,
        lane: Arc<Lane>,
        results: Receiver<ChunkResult>,
    ) -> Self {
        Self {
            pool,
            lane,
            results,
            owned: None,
        }
    }

    pub fn persists(&self) -> bool {
        self.lane.persist
    }

    pub fn shares_pool(&self, pool: &ChunkPool) -> bool {
        pool.shares(&self.pool)
    }

    #[cfg(test)]
    pub(super) fn write_tables_empty(&self) -> bool {
        self.lane.order.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn pool_live_threads(&self) -> usize {
        self.pool.live_threads()
    }

    pub fn submit(&self, priority: Priority, job: ChunkJob) -> Arc<AtomicBool> {
        submit_on(&self.pool, &self.lane, priority, job)
    }

    pub fn next_save_generation(&self) -> SaveGeneration {
        self.pool.generations.next()
    }

    pub fn results(&self) -> &Receiver<ChunkResult> {
        &self.results
    }

    pub fn flush_blocking(&self, timeout: Duration) -> bool {
        let (done, wait) = unbounded();
        self.submit(Priority::BACKGROUND, ChunkJob::Sync(done));
        wait.recv_timeout(timeout).is_ok()
    }

    pub fn request_stronghold(
        &self,
        dimension: &Arc<Dimension>,
        from: Vec3,
    ) -> Receiver<Option<Vec3>> {
        let (reply, answer) = unbounded();
        self.submit(
            Priority::URGENT,
            ChunkJob::NearestStronghold {
                dimension: Arc::clone(dimension),
                from,
                reply,
            },
        );
        answer
    }

    pub fn request_query(
        &self,
        dimension: &Arc<Dimension>,
        from: Vec3,
        query: WorldQuery,
    ) -> Receiver<QueryAnswer> {
        let (reply, answer) = unbounded();
        self.submit(
            Priority::URGENT,
            ChunkJob::Query {
                dimension: Arc::clone(dimension),
                from,
                query,
                reply,
            },
        );
        answer
    }

    pub fn backlog(&self) -> usize {
        self.pool
            .queue
            .count_where(|job| Arc::ptr_eq(&job.lane, &self.lane))
    }

    pub fn thread_count(&self) -> usize {
        self.pool.threads()
    }

    pub fn retire(self, mode: Retirement) -> WorkersRetired {
        self.lane.closed.store(true, Ordering::Release);
        let (guard, retired) = WorkersRetired::channel();
        *self.lane.retired.lock() = Some(guard);
        if mode == Retirement::Discard {
            self.pool
                .queue
                .discard_where(|job| Arc::ptr_eq(&job.lane, &self.lane));
        }
        self.pool.queue.push(
            Priority::URGENT,
            PoolJob::new(Arc::clone(&self.lane), ChunkJob::Flush),
        );
        retired
    }

    pub fn shutdown(self) {
        self.retire(Retirement::Drain).wait();
    }
}

pub(super) fn execute<S: ChunkStore + EntityStore, G: ChunkGenerator>(
    job: ChunkJob,
    store: &S,
    generator: &G,
    order: &WriteOrder,
    persist: bool,
) -> ChunkResult {
    match job {
        ChunkJob::Load {
            dimension,
            pos,
            mobs,
            held,
        } => load(dimension, pos, mobs, held, false, store, generator),
        ChunkJob::Generate {
            dimension,
            pos,
            mobs,
        } => load(
            dimension,
            pos,
            mobs,
            HeldSaves::default(),
            true,
            store,
            generator,
        ),
        ChunkJob::Save {
            dimension,
            chunk,
            generation,
        } => match order.run(SaveKind::Chunk, chunk.pos(), generation, || {
            store.save(&dimension.key, &chunk)
        }) {
            Ok(()) => ChunkResult::Saved {
                pos: chunk.pos(),
                generation,
            },
            Err(error) => ChunkResult::Failed {
                pos: chunk.pos(),
                error: error.to_string(),
            },
        },
        ChunkJob::SaveEntities {
            dimension,
            pos,
            entities,
            merge,
            generation,
        } => match save_entities(&dimension, pos, &entities, merge, store) {
            Ok(()) => ChunkResult::EntitiesSaved { pos, generation },
            Err(error) => ChunkResult::Failed {
                pos,
                error: error.to_string(),
            },
        },
        ChunkJob::SavePoi {
            dimension,
            pos,
            data,
            generation,
        } => match order.run(SaveKind::Poi, pos, generation, || {
            store.save_poi(&dimension.key, pos, &data)
        }) {
            Ok(()) => ChunkResult::PoiSaved { pos, generation },
            Err(error) => ChunkResult::Failed {
                pos,
                error: error.to_string(),
            },
        },
        ChunkJob::SaveData {
            dimension,
            name,
            data,
        } => {
            if let Err(error) = store.save_world_data(&dimension.key, name, &data) {
                tracing::error!(%error, name, "world data save failed");
            }
            ChunkResult::DataSaved
        }
        ChunkJob::Sync(done) => {
            if persist && let Err(error) = store.flush() {
                tracing::error!(%error, "chunk store flush failed");
            }
            let _ = done.send(());
            ChunkResult::Flushed
        }
        ChunkJob::NearestStronghold {
            dimension,
            from,
            reply,
        } => {
            let _ = reply.send(generator.nearest_stronghold(&dimension, from));
            ChunkResult::Flushed
        }
        ChunkJob::Query {
            dimension,
            from,
            query,
            reply,
        } => {
            let answer = match query {
                WorldQuery::Structures(ids) => {
                    QueryAnswer::Located(generator.nearest_structures(&dimension, from, &ids))
                }
                WorldQuery::Biomes(ids) => {
                    QueryAnswer::Located(generator.nearest_biome(&dimension, from, &ids))
                }
                WorldQuery::Place(request) => {
                    QueryAnswer::Placed(generator.place(&dimension, &request))
                }
                WorldQuery::Templates => QueryAnswer::Templates(generator.template_names()),
                WorldQuery::TemplateInfo(id) => {
                    QueryAnswer::TemplateInfo(generator.template_info(&id))
                }
            };
            let _ = reply.send(answer);
            ChunkResult::Flushed
        }
        ChunkJob::Flush => {
            if persist && let Err(error) = store.flush() {
                tracing::error!(%error, "chunk store flush failed");
            }
            ChunkResult::Flushed
        }
    }
}

fn load<S: ChunkStore + EntityStore, G: ChunkGenerator>(
    dimension: Arc<Dimension>,
    pos: ChunkPos,
    mobs: Option<super::MobGeneration>,
    held: HeldSaves,
    fresh: bool,
    store: &S,
    generator: &G,
) -> ChunkResult {
    let started = Instant::now();
    let mut read_only = false;
    let mut restored = false;
    let (mut chunk, source) = if fresh {
        (generator.generate(&dimension, pos), ChunkSource::Generated)
    } else if let Some(held) = &held.chunk {
        restored = true;
        (ChunkColumn::clone(held), ChunkSource::Disk)
    } else {
        match store.load(&dimension.key, pos) {
            Ok(Some(chunk)) => (chunk, ChunkSource::Disk),
            Ok(None) => (generator.generate(&dimension, pos), ChunkSource::Generated),
            Err(error @ crate::ports::StoreError::UnsupportedVersion { .. }) => {
                tracing::warn!(
                    ?pos,
                    %error,
                    "chunk from an unsupported version, serving generated terrain that is never saved"
                );
                read_only = true;
                (generator.generate(&dimension, pos), ChunkSource::Generated)
            }
            Err(error) => {
                tracing::warn!(?pos, %error, "chunk load failed, regenerating");
                (generator.generate(&dimension, pos), ChunkSource::Generated)
            }
        }
    };
    let mut entities = if fresh || read_only {
        None
    } else {
        match store.load_entities(&dimension.key, pos) {
            Ok(entities) => entities,
            Err(error) => {
                tracing::error!(?pos, %error, "Failed to load entities");
                None
            }
        }
    };
    let poi = match source {
        ChunkSource::Disk => match &held.poi {
            Some(held) => Some(PoiChunkData::clone(held)),
            None => store
                .load_poi(&dimension.key, pos)
                .map_err(|error| tracing::error!(?pos, %error, "Failed to load points of interest"))
                .unwrap_or(None),
        },
        ChunkSource::Generated => None,
    };
    if source == ChunkSource::Disk && dimension.has_skylight && lighting::has_light(&chunk) {
        lighting::inherit_missing_sky(&mut chunk);
    }
    let stale = source == ChunkSource::Disk
        && dimension.has_skylight
        && lighting::has_light(&chunk)
        && !lighting::sky_is_consistent(&chunk);
    if stale || !lighting::has_light(&chunk) {
        lighting::compute(&mut chunk, dimension.has_skylight);
    }
    if source == ChunkSource::Generated && entities.is_none() {
        let mut generated = generator.structure_entities(&dimension, pos);
        let mobs_spawn = generator.spawns_original_mobs(&dimension);
        if mobs_spawn && let Some(mobs) = mobs {
            generated.extend(crate::spawning::original_mobs(&chunk, &dimension, mobs));
        }
        if mobs_spawn && mobs.is_some() || !generated.is_empty() {
            entities = Some(generated);
        }
    }
    ChunkResult::Loaded {
        dimension,
        pos,
        chunk: Box::new(chunk),
        source,
        elapsed: started.elapsed(),
        entities,
        poi,
        relit: stale,
        read_only,
        restored,
    }
}

fn entity_uuid(entity: &Compound) -> Option<&[i32]> {
    entity.get_int_array("UUID")
}

fn save_entities<S: EntityStore>(
    dimension: &Dimension,
    pos: ChunkPos,
    entities: &[Compound],
    merge: bool,
    store: &S,
) -> Result<(), crate::ports::StoreError> {
    if !merge {
        return store.save_entities(&dimension.key, pos, entities);
    }
    let mut merged: Vec<Compound> = store
        .load_entities(&dimension.key, pos)?
        .unwrap_or_default()
        .into_iter()
        .filter(|existing| {
            entity_uuid(existing).is_none_or(|uuid| {
                !entities
                    .iter()
                    .any(|entity| entity_uuid(entity) == Some(uuid))
            })
        })
        .collect();
    merged.extend(entities.iter().cloned());
    store.save_entities(&dimension.key, pos, &merged)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use rspigot_domain::{BiomeId, Identifier};

    use super::*;
    use crate::ports::StoreError;

    struct SlowStore {
        saved: Arc<AtomicUsize>,
    }

    impl ChunkStore for SlowStore {
        fn load(&self, _: &Identifier, _: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            Ok(None)
        }

        fn save(&self, _: &Identifier, _: &ChunkColumn) -> Result<(), StoreError> {
            std::thread::sleep(Duration::from_millis(200));
            self.saved.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl EntityStore for SlowStore {
        fn load_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
        ) -> Result<Option<Vec<Compound>>, StoreError> {
            Ok(None)
        }

        fn save_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
            _: &[Compound],
        ) -> Result<(), StoreError> {
            Ok(())
        }
    }

    struct EmptyGenerator;

    impl ChunkGenerator for EmptyGenerator {
        fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
            ChunkColumn::empty(pos, dimension.height, BiomeId(0))
        }

        fn spawn_point(&self, _: &Dimension) -> Vec3 {
            Vec3::ZERO
        }
    }

    fn loaded_pool(saves: i32) -> (ChunkWorkers, Arc<AtomicUsize>) {
        let saved = Arc::new(AtomicUsize::new(0));
        let workers = ChunkWorkers::spawn(
            2,
            Arc::new(SlowStore {
                saved: Arc::clone(&saved),
            }),
            Arc::new(EmptyGenerator),
        );
        let dimension = Arc::new(Dimension::overworld());
        for x in 0..saves {
            let chunk = Arc::new(ChunkColumn::empty(
                ChunkPos::new(x, 0),
                dimension.height,
                BiomeId(0),
            ));
            workers.submit(
                Priority(1),
                ChunkJob::Save {
                    dimension: Arc::clone(&dimension),
                    chunk,
                    generation: workers.next_save_generation(),
                },
            );
        }
        (workers, saved)
    }

    #[test]
    fn closed_lane_refuses_new_submissions_and_returns_a_cancelled_token() {
        let pool = ChunkPool::new(1);
        let workers = pool.attach(
            Arc::new(SlowStore {
                saved: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(EmptyGenerator),
        );
        assert!(workers.shares_pool(&pool));
        assert_eq!(workers.pool_live_threads(), 1);
        let lane = Arc::clone(&workers.lane);
        let shared = Arc::clone(&workers.pool);
        let retired = workers.retire(Retirement::Drain);
        let token = submit_on(&shared, &lane, Priority(1), ChunkJob::Flush);
        assert!(token.load(Ordering::Acquire));
        drop(lane);
        retired.wait();
        assert_eq!(shared.queue.len(), 0);
    }

    #[test]
    fn retire_drain_returns_without_waiting_for_queued_saves() {
        let (workers, _saved) = loaded_pool(20);
        let started = Instant::now();
        let retired = workers.retire(Retirement::Drain);
        assert!(started.elapsed() < Duration::from_millis(50));
        assert!(!retired.is_done());
    }

    #[test]
    fn retire_drain_runs_every_queued_save_before_done() {
        let (workers, saved) = loaded_pool(20);
        let retired = workers.retire(Retirement::Drain);
        retired.wait();
        assert_eq!(saved.load(Ordering::SeqCst), 20);
        assert!(retired.is_done());
    }

    #[test]
    fn retire_discard_runs_only_in_flight_saves() {
        let (workers, saved) = loaded_pool(20);
        std::thread::sleep(Duration::from_millis(50));
        let retired = workers.retire(Retirement::Discard);
        retired.wait();
        let after_wait = saved.load(Ordering::SeqCst);
        assert!(after_wait <= 2);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(saved.load(Ordering::SeqCst), after_wait);
    }

    struct WriteCounter {
        writes: AtomicUsize,
        reads: AtomicUsize,
    }

    impl ChunkStore for WriteCounter {
        fn load(&self, _: &Identifier, _: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }

        fn save(&self, _: &Identifier, _: &ChunkColumn) -> Result<(), StoreError> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    impl EntityStore for WriteCounter {
        fn load_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
        ) -> Result<Option<Vec<Compound>>, StoreError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }

        fn save_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
            _: &[Compound],
        ) -> Result<(), StoreError> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn save_poi(
            &self,
            _: &Identifier,
            _: ChunkPos,
            _: &PoiChunkData,
        ) -> Result<(), StoreError> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn save_world_data(&self, _: &Identifier, _: &str, _: &Compound) -> Result<(), StoreError> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    fn counted_lane(persist: bool) -> (ChunkWorkers, Arc<WriteCounter>, ChunkPool) {
        let store = Arc::new(WriteCounter {
            writes: AtomicUsize::new(0),
            reads: AtomicUsize::new(0),
        });
        let pool = ChunkPool::new(1);
        let workers = pool.attach_with(Arc::clone(&store), Arc::new(EmptyGenerator), persist);
        (workers, store, pool)
    }

    fn every_save(workers: &ChunkWorkers) -> (SaveGeneration, SaveGeneration) {
        let dimension = Arc::new(Dimension::overworld());
        let pos = ChunkPos::new(2, 3);
        let chunk_generation = workers.next_save_generation();
        let poi_generation = workers.next_save_generation();
        workers.submit(
            Priority(1),
            ChunkJob::Save {
                dimension: Arc::clone(&dimension),
                chunk: Arc::new(ChunkColumn::empty(pos, dimension.height, BiomeId(0))),
                generation: chunk_generation,
            },
        );
        workers.submit(
            Priority(1),
            ChunkJob::SavePoi {
                dimension: Arc::clone(&dimension),
                pos,
                data: Arc::new(PoiChunkData::default()),
                generation: poi_generation,
            },
        );
        workers.submit(
            Priority(1),
            ChunkJob::SaveEntities {
                dimension: Arc::clone(&dimension),
                pos,
                entities: Arc::new(Vec::new()),
                merge: true,
                generation: 7,
            },
        );
        workers.submit(
            Priority(1),
            ChunkJob::SaveData {
                dimension,
                name: "raids",
                data: Arc::new(Compound::new()),
            },
        );
        workers.submit(Priority(1), ChunkJob::Flush);
        (chunk_generation, poi_generation)
    }

    fn answers(workers: &ChunkWorkers, count: usize) -> Vec<ChunkResult> {
        (0..count)
            .map(|_| {
                workers
                    .results()
                    .recv_timeout(Duration::from_secs(5))
                    .expect("an answer")
            })
            .collect()
    }

    #[test]
    fn a_lane_that_does_not_persist_answers_every_save_and_writes_nothing() {
        let (workers, store, _pool) = counted_lane(false);
        let (chunk_generation, poi_generation) = every_save(&workers);
        let results = answers(&workers, 5);
        let (done, waiting) = unbounded();
        workers.submit(Priority(1), ChunkJob::Sync(done));
        waiting
            .recv_timeout(Duration::from_secs(5))
            .expect("the lane still synchronises");
        assert_eq!(store.writes.load(Ordering::SeqCst), 0);
        assert!(results.iter().any(|result| matches!(
            result,
            ChunkResult::Saved { generation, .. } if *generation == chunk_generation
        )));
        assert!(results.iter().any(|result| matches!(
            result,
            ChunkResult::PoiSaved { generation, .. } if *generation == poi_generation
        )));
        assert!(
            results
                .iter()
                .any(|result| matches!(result, ChunkResult::EntitiesSaved { generation: 7, .. }))
        );
        assert!(
            results
                .iter()
                .any(|result| matches!(result, ChunkResult::DataSaved))
        );
        assert!(workers.write_tables_empty());
    }

    #[test]
    fn a_lane_that_persists_writes_every_save() {
        let (workers, store, _pool) = counted_lane(true);
        every_save(&workers);
        answers(&workers, 5);
        assert_eq!(store.writes.load(Ordering::SeqCst), 5);
    }

    #[test]
    fn a_lane_that_does_not_persist_still_reads() {
        let (workers, store, _pool) = counted_lane(false);
        workers.submit(
            Priority(1),
            ChunkJob::Load {
                dimension: Arc::new(Dimension::overworld()),
                pos: ChunkPos::new(0, 0),
                mobs: None,
                held: HeldSaves::default(),
            },
        );
        answers(&workers, 1);
        assert!(store.reads.load(Ordering::SeqCst) > 0);
        assert_eq!(store.writes.load(Ordering::SeqCst), 0);
    }

    use std::sync::atomic::AtomicU32;

    use parking_lot::Mutex;

    const WAIT: Duration = Duration::from_secs(10);

    struct ProbeStore {
        blocked: ChunkPos,
        gate: Receiver<()>,
        started: Sender<()>,
        active: Mutex<Vec<ChunkPos>>,
        overlapped: AtomicBool,
        written: Mutex<Vec<(ChunkPos, i64)>>,
        inside: AtomicU32,
        met: AtomicBool,
        rendezvous: bool,
        fail: AtomicBool,
        panic: AtomicBool,
    }

    struct ProbeGate {
        release: Sender<()>,
        started: Receiver<()>,
    }

    impl ProbeStore {
        fn new(blocked: ChunkPos, rendezvous: bool) -> (Arc<Self>, ProbeGate) {
            let (release, gate) = bounded(1);
            let (started, seen) = unbounded();
            let store = Arc::new(Self {
                blocked,
                gate,
                started,
                active: Mutex::new(Vec::new()),
                overlapped: AtomicBool::new(false),
                written: Mutex::new(Vec::new()),
                inside: AtomicU32::new(0),
                met: AtomicBool::new(false),
                rendezvous,
                fail: AtomicBool::new(false),
                panic: AtomicBool::new(false),
            });
            (
                store,
                ProbeGate {
                    release,
                    started: seen,
                },
            )
        }
    }

    impl ChunkStore for ProbeStore {
        fn load(&self, _: &Identifier, _: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            Ok(None)
        }

        fn save(&self, _: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
            let pos = chunk.pos();
            {
                let mut active = self.active.lock();
                if active.contains(&pos) {
                    self.overlapped.store(true, Ordering::SeqCst);
                }
                active.push(pos);
            }
            if self.panic.load(Ordering::SeqCst) {
                self.active.lock().retain(|p| *p != pos);
                panic!("probe");
            }
            if self.rendezvous {
                self.inside.fetch_add(1, Ordering::SeqCst);
                let deadline = Instant::now() + WAIT;
                while self.inside.load(Ordering::SeqCst) < 2 && Instant::now() < deadline {
                    std::thread::yield_now();
                }
                if self.inside.load(Ordering::SeqCst) >= 2 {
                    self.met.store(true, Ordering::SeqCst);
                }
            }
            if pos == self.blocked {
                let _ = self.started.send(());
                let _ = self.gate.recv_timeout(WAIT);
            }
            let failing = self.fail.load(Ordering::SeqCst);
            if !failing {
                self.written.lock().push((pos, chunk.inhabited_time));
            }
            self.active.lock().retain(|p| *p != pos);
            if failing {
                return Err(StoreError::Corrupt {
                    pos,
                    reason: "probe".to_owned(),
                });
            }
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl EntityStore for ProbeStore {
        fn load_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
        ) -> Result<Option<Vec<Compound>>, StoreError> {
            Ok(None)
        }

        fn save_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
            _: &[Compound],
        ) -> Result<(), StoreError> {
            Ok(())
        }
    }

    fn timed_save(
        dimension: &Arc<Dimension>,
        pos: ChunkPos,
        time: i64,
        generation: SaveGeneration,
    ) -> ChunkJob {
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(0));
        chunk.inhabited_time = time;
        ChunkJob::Save {
            dimension: Arc::clone(dimension),
            chunk: Arc::new(chunk),
            generation,
        }
    }

    fn same_shard_as(pos: ChunkPos) -> ChunkPos {
        (1..)
            .map(|x| ChunkPos::new(pos.x + x, pos.z))
            .find(|other| shard_of(*other) == shard_of(pos))
            .expect("a position of the same shard")
    }

    fn within<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> {
        std::thread::scope(|scope| {
            let (done, result) = bounded(1);
            scope.spawn(move || {
                let _ = done.send(work());
            });
            result.recv_timeout(Duration::from_secs(5)).ok()
        })
    }

    #[test]
    fn a_blocked_write_never_blocks_a_submit_to_its_shard() {
        let p = ChunkPos::new(0, 0);
        let q = same_shard_as(p);
        let (store, gate) = ProbeStore::new(p, false);
        let workers = ChunkWorkers::spawn(2, Arc::clone(&store), Arc::new(EmptyGenerator));
        let dimension = Arc::new(Dimension::overworld());
        workers.submit(
            Priority(1),
            timed_save(&dimension, p, 1, workers.next_save_generation()),
        );
        gate.started.recv_timeout(WAIT).expect("write blocked");
        let submitted = within(|| {
            workers.submit(
                Priority(1),
                timed_save(&dimension, q, 1, workers.next_save_generation()),
            );
            workers.submit(
                Priority(1),
                timed_save(&dimension, p, 2, workers.next_save_generation()),
            );
        });
        gate.release.send(()).expect("release");
        gate.release.send(()).expect("release");
        assert!(submitted.is_some());
        workers.shutdown();
    }

    #[test]
    fn two_saves_of_one_position_never_overlap_and_the_newest_wins() {
        let p = ChunkPos::new(0, 0);
        let (store, gate) = ProbeStore::new(p, false);
        let workers = ChunkWorkers::spawn(2, Arc::clone(&store), Arc::new(EmptyGenerator));
        let dimension = Arc::new(Dimension::overworld());
        let older = workers.next_save_generation();
        let newer = workers.next_save_generation();
        workers.submit(Priority(1), timed_save(&dimension, p, 2, newer));
        gate.started.recv_timeout(WAIT).expect("write blocked");
        workers.submit(Priority(1), timed_save(&dimension, p, 1, older));
        gate.release.send(()).expect("release");
        workers.shutdown();
        assert!(!store.overlapped.load(Ordering::SeqCst));
        assert_eq!(store.written.lock().as_slice(), &[(p, 2)]);
    }

    #[test]
    fn saves_of_two_positions_of_one_shard_write_at_the_same_time() {
        let p = ChunkPos::new(0, 0);
        let q = same_shard_as(p);
        let (store, _gate) = ProbeStore::new(ChunkPos::new(i32::MAX, i32::MAX), true);
        let workers = ChunkWorkers::spawn(2, Arc::clone(&store), Arc::new(EmptyGenerator));
        let dimension = Arc::new(Dimension::overworld());
        for pos in [p, q] {
            workers.submit(
                Priority(1),
                timed_save(&dimension, pos, 1, workers.next_save_generation()),
            );
        }
        workers.shutdown();
        assert!(store.met.load(Ordering::SeqCst));
    }

    #[test]
    fn a_failed_or_panicking_save_clears_its_marker_and_its_count() {
        let p = ChunkPos::new(0, 0);
        let (store, _gate) = ProbeStore::new(ChunkPos::new(i32::MAX, i32::MAX), false);
        let order = WriteOrder::default();
        let dimension = Arc::new(Dimension::overworld());
        let generations = SaveGenerations::default();
        let run = |time: i64| {
            let job = timed_save(&dimension, p, time, generations.next());
            order.enqueue(save_target(&job), || ((), true));
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                execute(job, &*store, &EmptyGenerator, &order, true)
            }))
        };
        assert!(matches!(run(1), Ok(ChunkResult::Saved { .. })));
        assert!(order.is_empty());
        store.fail.store(true, Ordering::SeqCst);
        assert!(matches!(run(2), Ok(ChunkResult::Failed { .. })));
        assert!(order.is_empty());
        store.fail.store(false, Ordering::SeqCst);
        store.panic.store(true, Ordering::SeqCst);
        assert!(run(3).is_err());
        assert!(order.is_empty());
        store.panic.store(false, Ordering::SeqCst);
        assert!(matches!(run(4), Ok(ChunkResult::Saved { .. })));
        assert!(order.is_empty());
        assert_eq!(store.written.lock().as_slice(), &[(p, 1), (p, 4)]);
    }
}
