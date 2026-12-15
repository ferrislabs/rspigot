use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;

use crossbeam_channel::{Sender, unbounded};

use super::queue::JobQueue;
use super::workers::{
    ChunkJob, ChunkResult, ChunkSource, ChunkWorkers, SaveGenerations, WriteOrder, execute,
};
use rspigot_domain::chunk::ChunkColumn;

use crate::ports::{ChunkGenerator, ChunkStore, EntityStore};

pub(super) struct PoolShared {
    pub(super) queue: JobQueue<PoolJob>,
    live: AtomicUsize,
    threads: usize,
    pub(super) generations: SaveGenerations,
}

pub(super) struct PoolJob {
    pub(super) lane: Arc<Lane>,
    job: ChunkJob,
}

impl PoolJob {
    pub(super) fn new(lane: Arc<Lane>, job: ChunkJob) -> Self {
        Self { lane, job }
    }
}

pub(super) struct Lane {
    io: Box<dyn LaneIo>,
    pub(super) order: WriteOrder,
    pub(super) results: Sender<ChunkResult>,
    pub(super) persist: bool,
    pub(super) closed: AtomicBool,
    pub(super) retired: parking_lot::Mutex<Option<Sender<()>>>,
}

trait LaneIo: Send + Sync {
    fn execute(&self, job: ChunkJob, order: &WriteOrder) -> ChunkResult;
}

struct Io<S, G> {
    store: Arc<S>,
    generator: Arc<G>,
    persist: bool,
}

fn is_never_saved(generated: &ChunkColumn) -> bool {
    crate::plugins::generation::is_failed_column(generated)
}

impl<S: ChunkStore + EntityStore + 'static, G: ChunkGenerator + 'static> LaneIo for Io<S, G> {
    fn execute(&self, job: ChunkJob, order: &WriteOrder) -> ChunkResult {
        let mut result = execute(job, &*self.store, &*self.generator, order, self.persist);
        if let ChunkResult::Loaded {
            chunk,
            source: ChunkSource::Generated,
            read_only,
            ..
        } = &mut result
            && is_never_saved(chunk)
        {
            *read_only = true;
        }
        result
    }
}

impl PoolShared {
    #[cfg(test)]
    pub(super) fn live_threads(&self) -> usize {
        self.live.load(Ordering::SeqCst)
    }

    pub(super) fn threads(&self) -> usize {
        self.threads
    }
}

struct LiveGuard(Arc<PoolShared>);

impl Drop for LiveGuard {
    fn drop(&mut self) {
        self.0.live.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct ChunkPool {
    shared: Arc<PoolShared>,
    handles: Vec<JoinHandle<()>>,
}

impl ChunkPool {
    pub fn new(threads: usize) -> Self {
        let threads = threads.max(1);
        let shared = Arc::new(PoolShared {
            queue: JobQueue::default(),
            live: AtomicUsize::new(0),
            threads,
            generations: SaveGenerations::default(),
        });
        let handles = (0..threads)
            .filter_map(|index| {
                shared.live.fetch_add(1, Ordering::SeqCst);
                let guard = LiveGuard(Arc::clone(&shared));
                std::thread::Builder::new()
                    .name(format!("chunk-worker-{index}"))
                    .spawn(move || {
                        if let Err(error) = thread_priority::set_current_thread_priority(
                            thread_priority::ThreadPriority::Min,
                        ) {
                            tracing::warn!(
                                "chunk worker {index} keeps its default priority: {error}"
                            );
                        }
                        run_worker(&guard.0);
                    })
                    .ok()
            })
            .collect();
        Self { shared, handles }
    }

    pub fn attach<S: ChunkStore + EntityStore + 'static, G: ChunkGenerator + 'static>(
        &self,
        store: Arc<S>,
        generator: Arc<G>,
    ) -> ChunkWorkers {
        self.attach_with(store, generator, true)
    }

    pub fn attach_with<S: ChunkStore + EntityStore + 'static, G: ChunkGenerator + 'static>(
        &self,
        store: Arc<S>,
        generator: Arc<G>,
        persist: bool,
    ) -> ChunkWorkers {
        let (sender, results) = unbounded();
        let lane = Arc::new(Lane {
            io: Box::new(Io {
                store,
                generator,
                persist,
            }),
            order: WriteOrder::default(),
            persist,
            results: sender,
            closed: AtomicBool::new(false),
            retired: parking_lot::Mutex::new(None),
        });
        ChunkWorkers::attached(Arc::clone(&self.shared), lane, results)
    }

    pub(super) fn shares(&self, other: &Arc<PoolShared>) -> bool {
        Arc::ptr_eq(&self.shared, other)
    }

    pub fn live_threads(&self) -> usize {
        self.shared.live.load(Ordering::SeqCst)
    }

    pub fn thread_count(&self) -> usize {
        self.shared.threads
    }

    pub fn shutdown(&mut self) {
        self.shared.queue.close();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for ChunkPool {
    fn drop(&mut self) {
        self.shared.queue.close();
    }
}

fn run_worker(shared: &PoolShared) {
    while let Some(PoolJob { lane, job }) = shared.queue.pop_blocking() {
        let _ = lane.results.send(lane.io.execute(job, &lane.order));
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crossbeam_channel::{Receiver, bounded};
    use parking_lot::Mutex;
    use rspigot_domain::chunk::ChunkColumn;
    use rspigot_domain::world::Dimension;
    use rspigot_domain::{BiomeId, ChunkPos, Identifier, Vec3};
    use rspigot_nbt::Compound;

    use super::*;
    use crate::chunks::{Priority, Retirement};
    use crate::ports::StoreError;

    const GATE: i32 = -1;

    struct RecStore {
        log: Mutex<Vec<(String, i32, String)>>,
        delay: Duration,
        gate: Receiver<()>,
        started: Sender<()>,
    }

    impl RecStore {
        fn new(delay: Duration) -> (Arc<Self>, Sender<()>, Receiver<()>) {
            let (release, gate) = bounded(1);
            let (started, seen) = unbounded();
            let store = Arc::new(Self {
                log: Mutex::new(Vec::new()),
                delay,
                gate,
                started,
            });
            (store, release, seen)
        }

        fn count(&self, key: &str) -> usize {
            self.log
                .lock()
                .iter()
                .filter(|entry| entry.0 == key)
                .count()
        }

        fn wait_for(&self, total: usize) {
            let deadline = Instant::now() + Duration::from_secs(10);
            while self.log.lock().len() < total && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    impl ChunkStore for RecStore {
        fn load(&self, _: &Identifier, _: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            Ok(None)
        }

        fn save(&self, key: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
            let x = chunk.pos().x;
            if x == GATE {
                let _ = self.started.send(());
                let _ = self.gate.recv_timeout(Duration::from_secs(10));
            } else {
                std::thread::sleep(self.delay);
            }
            let name = std::thread::current().name().unwrap_or("").to_owned();
            self.log.lock().push((key.to_string(), x, name));
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl EntityStore for RecStore {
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

    struct ProbeGenerator(Sender<String>);

    impl ChunkGenerator for ProbeGenerator {
        fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
            ChunkColumn::empty(pos, dimension.height, BiomeId(0))
        }

        fn spawn_point(&self, _: &Dimension) -> Vec3 {
            Vec3::ZERO
        }
    }

    impl Drop for ProbeGenerator {
        fn drop(&mut self) {
            let name = std::thread::current().name().unwrap_or("").to_owned();
            let _ = self.0.send(name);
        }
    }

    fn save(workers: &ChunkWorkers, dimension: &Arc<Dimension>, x: i32, priority: u32) {
        let chunk = Arc::new(ChunkColumn::empty(
            ChunkPos::new(x, 0),
            dimension.height,
            BiomeId(0),
        ));
        workers.submit(
            Priority(priority),
            ChunkJob::Save {
                dimension: Arc::clone(dimension),
                chunk,
                generation: workers.next_save_generation(),
            },
        );
    }

    fn results(workers: &ChunkWorkers, count: usize) -> usize {
        (0..count)
            .filter(|_| {
                matches!(
                    workers.results().recv_timeout(Duration::from_secs(10)),
                    Ok(ChunkResult::Saved { .. })
                )
            })
            .count()
    }

    fn key(dimension: &Dimension) -> String {
        dimension.key.to_string()
    }

    #[test]
    fn three_lanes_share_three_threads_and_each_gets_its_own_results() {
        let pool = ChunkPool::new(3);
        let (store, _release, _seen) = RecStore::new(Duration::from_millis(1));
        let dims = [
            Arc::new(Dimension::overworld()),
            Arc::new(Dimension::nether()),
            Arc::new(Dimension::end()),
        ];
        let lanes: Vec<ChunkWorkers> = dims
            .iter()
            .map(|_| pool.attach(Arc::clone(&store), Arc::new(EmptyGenerator)))
            .collect();
        for x in 0..10 {
            for (lane, dim) in lanes.iter().zip(&dims) {
                save(lane, dim, x, 1);
            }
        }
        assert_eq!(pool.live_threads(), 3);
        for lane in &lanes {
            assert_eq!(results(lane, 10), 10);
            assert!(lane.results().try_recv().is_err());
        }
        let names: std::collections::HashSet<String> = store
            .log
            .lock()
            .iter()
            .map(|entry| entry.2.clone())
            .collect();
        assert!(names.len() <= 3);
        assert_eq!(pool.live_threads(), 3);
        for dim in &dims {
            assert_eq!(store.count(&key(dim)), 10);
        }
    }

    #[test]
    fn global_order_is_lowest_priority_first_then_fifo_across_lanes() {
        let pool = ChunkPool::new(1);
        let (store, release, seen) = RecStore::new(Duration::ZERO);
        let overworld = Arc::new(Dimension::overworld());
        let nether = Arc::new(Dimension::nether());
        let end = Arc::new(Dimension::end());
        let lane_o = pool.attach(Arc::clone(&store), Arc::new(EmptyGenerator));
        let lane_n = pool.attach(Arc::clone(&store), Arc::new(EmptyGenerator));
        let lane_e = pool.attach(Arc::clone(&store), Arc::new(EmptyGenerator));
        save(&lane_o, &overworld, GATE, 0);
        assert!(seen.recv_timeout(Duration::from_secs(10)).is_ok());
        save(&lane_n, &nether, 5, 5);
        save(&lane_e, &end, 1, 1);
        save(&lane_o, &overworld, 3, 3);
        save(&lane_e, &end, 33, 3);
        release.send(()).unwrap();
        store.wait_for(5);
        let order: Vec<(String, i32)> = store
            .log
            .lock()
            .iter()
            .filter(|entry| entry.1 != GATE)
            .map(|entry| (entry.0.clone(), entry.1))
            .collect();
        assert_eq!(
            order,
            vec![
                (key(&end), 1),
                (key(&overworld), 3),
                (key(&end), 33),
                (key(&nether), 5),
            ]
        );
    }

    fn two_lanes() -> (
        ChunkPool,
        Arc<RecStore>,
        ChunkWorkers,
        ChunkWorkers,
        Arc<Dimension>,
        Arc<Dimension>,
    ) {
        let pool = ChunkPool::new(2);
        let (store, _release, _seen) = RecStore::new(Duration::from_millis(200));
        let a_dim = Arc::new(Dimension::overworld());
        let b_dim = Arc::new(Dimension::nether());
        let a = pool.attach(Arc::clone(&store), Arc::new(EmptyGenerator));
        let b = pool.attach(Arc::clone(&store), Arc::new(EmptyGenerator));
        for x in 0..20 {
            save(&a, &a_dim, x, 1);
        }
        for x in 0..5 {
            save(&b, &b_dim, x, 1);
        }
        (pool, store, a, b, a_dim, b_dim)
    }

    #[test]
    fn discarding_a_lane_drops_its_queue_and_leaves_the_others_alone() {
        let (pool, store, a, b, a_dim, b_dim) = two_lanes();
        std::thread::sleep(Duration::from_millis(50));
        let retired = a.retire(Retirement::Discard);
        retired.wait();
        assert_eq!(results(&b, 5), 5);
        save(&b, &b_dim, 99, 1);
        assert_eq!(results(&b, 1), 1);
        assert!(store.count(&key(&a_dim)) <= 2);
        assert_eq!(store.count(&key(&b_dim)), 6);
        assert_eq!(pool.live_threads(), 2);
    }

    #[test]
    fn draining_a_lane_returns_at_once_and_runs_every_queued_job() {
        let (pool, store, a, b, a_dim, b_dim) = two_lanes();
        let started = Instant::now();
        let retired = a.retire(Retirement::Drain);
        assert!(started.elapsed() < Duration::from_millis(50));
        retired.wait();
        assert_eq!(store.count(&key(&a_dim)), 20);
        assert_eq!(results(&b, 5), 5);
        store.wait_for(25);
        assert_eq!(store.count(&key(&b_dim)), 5);
        assert_eq!(pool.live_threads(), 2);
    }

    #[test]
    fn retired_lane_releases_its_store_before_the_signal() {
        let pool = ChunkPool::new(1);
        let (store, _release, _seen) = RecStore::new(Duration::from_millis(50));
        let dim = Arc::new(Dimension::overworld());
        let lane = pool.attach(Arc::clone(&store), Arc::new(EmptyGenerator));
        save(&lane, &dim, 1, 1);
        save(&lane, &dim, 2, 1);
        let retired = lane.retire(Retirement::Drain);
        retired.wait();
        assert_eq!(Arc::strong_count(&store), 1);
    }

    #[test]
    fn idle_lane_is_released_on_a_pool_thread_not_the_caller() {
        let pool = ChunkPool::new(1);
        let (store, _release, _seen) = RecStore::new(Duration::ZERO);
        let (probe, dropped) = unbounded();
        let lane = pool.attach(store, Arc::new(ProbeGenerator(probe)));
        lane.retire(Retirement::Discard).wait();
        let name = dropped.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(name.starts_with("chunk-worker-"), "released on {name:?}");
    }

    #[test]
    fn dropped_lane_receiver_never_stops_a_pool_thread() {
        let pool = ChunkPool::new(2);
        let (store, _release, _seen) = RecStore::new(Duration::from_millis(20));
        let a_dim = Arc::new(Dimension::overworld());
        let b_dim = Arc::new(Dimension::nether());
        let a = pool.attach(Arc::clone(&store), Arc::new(EmptyGenerator));
        let b = pool.attach(Arc::clone(&store), Arc::new(EmptyGenerator));
        for x in 0..6 {
            save(&a, &a_dim, x, 1);
        }
        drop(a);
        save(&b, &b_dim, 1, 1);
        assert_eq!(results(&b, 1), 1);
        store.wait_for(7);
        assert_eq!(store.count(&key(&a_dim)), 6);
        assert_eq!(pool.live_threads(), 2);
    }

    #[test]
    fn shutdown_after_every_lane_retired_leaves_no_live_thread() {
        let mut pool = ChunkPool::new(3);
        let (store, _release, _seen) = RecStore::new(Duration::ZERO);
        let lane = pool.attach(store, Arc::new(EmptyGenerator));
        lane.retire(Retirement::Drain).wait();
        assert_eq!(pool.live_threads(), 3);
        pool.shutdown();
        assert_eq!(pool.live_threads(), 0);
    }

    struct FailingGenerator;

    impl ChunkGenerator for FailingGenerator {
        fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
            crate::plugins::generation::failed_column(dimension, pos)
        }

        fn spawn_point(&self, _: &Dimension) -> Vec3 {
            Vec3::ZERO
        }
    }

    fn load_flags<G: ChunkGenerator>(generator: G) -> (bool, ChunkSource) {
        let pool = ChunkPool::new(1);
        let (store, _release, _seen) = RecStore::new(Duration::ZERO);
        let workers = pool.attach(store, Arc::new(generator));
        workers.submit(
            Priority(1),
            ChunkJob::Load {
                dimension: Arc::new(Dimension::overworld()),
                pos: ChunkPos::new(0, 0),
                mobs: None,
                held: crate::chunks::HeldSaves::default(),
            },
        );
        match workers.results().recv_timeout(Duration::from_secs(10)) {
            Ok(ChunkResult::Loaded {
                read_only, source, ..
            }) => (read_only, source),
            _ => panic!("expected a loaded chunk"),
        }
    }

    #[test]
    fn a_generated_chunk_that_failed_is_served_read_only_and_a_normal_one_is_not() {
        assert_eq!(load_flags(FailingGenerator), (true, ChunkSource::Generated));
        assert_eq!(load_flags(EmptyGenerator), (false, ChunkSource::Generated));
    }
}
