use std::sync::Arc;

use rspigot_domain::ChunkPos;
use rustc_hash::FxHashSet;

use crate::chunks::{ChunkManager, ChunkWorkers, Priority};
use crate::events::ClientEvent;
use crate::ports::ClientLink;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamConfig {
    pub initial_chunks_per_tick: f32,
    pub max_chunks_per_tick: f32,
    pub max_unacknowledged_batches: u32,
    pub prefetch_margin: i32,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            initial_chunks_per_tick: 9.0,
            max_chunks_per_tick: 64.0,
            max_unacknowledged_batches: 10,
            prefetch_margin: 1,
        }
    }
}

pub fn is_within_view(
    center: ChunkPos,
    view_distance: i32,
    pos: ChunkPos,
    include_outer: bool,
) -> bool {
    let dx = i64::from(((pos.x - center.x).abs() - 1).max(0));
    let dz = i64::from(((pos.z - center.z).abs() - 1).max(0));
    let far = (dx.max(dz) - i64::from(include_outer)).max(0);
    let near = dx.min(dz);
    near * near + far * far < i64::from(view_distance) * i64::from(view_distance)
}

fn priority(center: ChunkPos, pos: ChunkPos, view_distance: i32) -> Priority {
    let distance = center.squared_distance(pos) as u32;
    if is_within_view(center, view_distance, pos, true) {
        Priority(distance)
    } else {
        Priority(distance + (1 << 20))
    }
}

pub const FRESH_CAPACITY: usize = 64;

pub struct ChunkStreamer {
    config: StreamConfig,
    center: ChunkPos,
    view_distance: i32,
    tickets: FxHashSet<ChunkPos>,
    sent: FxHashSet<ChunkPos>,
    chunks_per_tick: f32,
    batch_quota: f32,
    unacknowledged_batches: u32,
    skipped: bool,
    fresh: Vec<ChunkPos>,
    fresh_overflow: bool,
    dropped: u64,
}

impl ChunkStreamer {
    pub fn new(config: StreamConfig, center: ChunkPos, view_distance: u8) -> Self {
        Self {
            config,
            center,
            view_distance: i32::from(view_distance.max(2)),
            tickets: FxHashSet::default(),
            sent: FxHashSet::default(),
            chunks_per_tick: config.initial_chunks_per_tick,
            batch_quota: 0.0,
            unacknowledged_batches: 0,
            skipped: false,
            fresh: Vec::with_capacity(FRESH_CAPACITY),
            fresh_overflow: false,
            dropped: 0,
        }
    }

    pub fn is_skipped(&self) -> bool {
        self.skipped
    }

    pub fn set_skipped(
        &mut self,
        skipped: bool,
        manager: &mut ChunkManager,
        workers: &ChunkWorkers,
        link: &impl ClientLink,
    ) {
        if self.skipped == skipped {
            return;
        }
        self.skipped = skipped;
        self.refresh(manager, workers, link);
    }

    pub fn center(&self) -> ChunkPos {
        self.center
    }

    pub fn view_distance(&self) -> i32 {
        self.view_distance
    }

    pub fn has_sent(&self, pos: ChunkPos) -> bool {
        self.sent.contains(&pos)
    }

    pub fn resend(&mut self, pos: ChunkPos) -> bool {
        let removed = self.sent.remove(&pos);
        if removed {
            self.dropped += 1;
        }
        removed
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn take_fresh(&mut self, out: &mut Vec<ChunkPos>) -> bool {
        out.clear();
        out.append(&mut self.fresh);
        std::mem::take(&mut self.fresh_overflow)
    }

    pub fn clear_fresh(&mut self) {
        self.fresh.clear();
        self.fresh_overflow = false;
    }

    fn record_sent(&mut self, pos: ChunkPos) {
        self.sent.insert(pos);
        if self.fresh.len() < FRESH_CAPACITY {
            self.fresh.push(pos);
        } else {
            self.fresh_overflow = true;
        }
    }

    #[cfg(test)]
    pub(crate) fn mark_sent(&mut self, pos: ChunkPos) {
        self.record_sent(pos);
    }

    pub fn sent_count(&self) -> usize {
        self.sent.len()
    }

    fn ticket_radius(&self) -> i32 {
        self.view_distance + 1 + self.config.prefetch_margin
    }

    fn wanted(&self, center: ChunkPos) -> impl Iterator<Item = ChunkPos> + '_ {
        let radius = if self.skipped {
            -1
        } else {
            self.ticket_radius()
        };
        let ticket_view = self.view_distance + self.config.prefetch_margin;
        (-radius..=radius).flat_map(move |dx| {
            (-radius..=radius).filter_map(move |dz| {
                let pos = ChunkPos::new(center.x + dx, center.z + dz);
                is_within_view(center, ticket_view, pos, true).then_some(pos)
            })
        })
    }

    pub fn start(
        &mut self,
        manager: &mut ChunkManager,
        workers: &ChunkWorkers,
        link: &impl ClientLink,
    ) {
        link.send(ClientEvent::CenterChunk(self.center));
        let wanted: Vec<ChunkPos> = self.wanted(self.center).collect();
        for pos in wanted {
            self.acquire(pos, manager, workers);
        }
    }

    fn acquire(&mut self, pos: ChunkPos, manager: &mut ChunkManager, workers: &ChunkWorkers) {
        if self.tickets.insert(pos) {
            manager.add_ticket(pos, priority(self.center, pos, self.view_distance), workers);
        }
    }

    pub fn move_to(
        &mut self,
        center: ChunkPos,
        manager: &mut ChunkManager,
        workers: &ChunkWorkers,
        link: &impl ClientLink,
    ) {
        if center == self.center {
            return;
        }
        self.center = center;
        link.send(ClientEvent::CenterChunk(center));
        self.refresh(manager, workers, link);
    }

    pub fn set_view_distance(
        &mut self,
        view_distance: u8,
        manager: &mut ChunkManager,
        workers: &ChunkWorkers,
        link: &impl ClientLink,
    ) {
        let view_distance = i32::from(view_distance.max(2));
        if view_distance == self.view_distance {
            return;
        }
        self.view_distance = view_distance;
        self.refresh(manager, workers, link);
    }

    fn refresh(
        &mut self,
        manager: &mut ChunkManager,
        workers: &ChunkWorkers,
        link: &impl ClientLink,
    ) {
        let wanted: FxHashSet<ChunkPos> = self.wanted(self.center).collect();
        let released: Vec<ChunkPos> = self
            .tickets
            .iter()
            .filter(|p| !wanted.contains(p))
            .copied()
            .collect();
        for pos in released {
            self.tickets.remove(&pos);
            manager.remove_ticket(pos);
        }
        let forgotten: Vec<ChunkPos> = self
            .sent
            .iter()
            .filter(|p| !is_within_view(self.center, self.view_distance, **p, true))
            .copied()
            .collect();
        for pos in forgotten {
            self.sent.remove(&pos);
            self.dropped += 1;
            link.send(ClientEvent::ForgetChunk(pos));
        }
        for pos in wanted {
            if self.tickets.contains(&pos) {
                manager.reprioritize(pos, priority(self.center, pos, self.view_distance), workers);
            } else {
                self.acquire(pos, manager, workers);
            }
        }
    }

    pub fn on_batch_received(&mut self, chunks_per_tick: f32) {
        self.unacknowledged_batches = self.unacknowledged_batches.saturating_sub(1);
        self.chunks_per_tick = if chunks_per_tick.is_nan() {
            0.01
        } else {
            chunks_per_tick.clamp(0.01, self.config.max_chunks_per_tick)
        };
        if self.unacknowledged_batches == 0 {
            self.batch_quota = 1.0;
        }
    }

    pub fn tick(&mut self, manager: &ChunkManager, link: &impl ClientLink) -> usize {
        if self.unacknowledged_batches >= self.config.max_unacknowledged_batches {
            return 0;
        }
        self.batch_quota =
            (self.batch_quota + self.chunks_per_tick).min(self.chunks_per_tick.max(1.0));
        let budget = self.batch_quota.floor() as usize;
        if budget == 0 {
            return 0;
        }
        let mut ready: Vec<(i64, ChunkPos)> = self
            .tickets
            .iter()
            .filter(|p| {
                !self.sent.contains(p)
                    && is_within_view(self.center, self.view_distance, **p, true)
                    && manager.is_loaded(**p)
            })
            .map(|p| (self.center.squared_distance(*p), *p))
            .collect();
        if ready.is_empty() {
            return 0;
        }
        if ready.len() > budget {
            ready.select_nth_unstable(budget - 1);
            ready.truncate(budget);
        }
        ready.sort_unstable();
        link.send(ClientEvent::ChunkBatchStart);
        let dimension = manager.dimension().key.clone();
        let mut count = 0u32;
        for (_, pos) in &ready {
            if let Some(chunk) = manager.get(*pos) {
                link.send(ClientEvent::Chunk {
                    dimension: dimension.clone(),
                    chunk: Arc::clone(chunk),
                });
                self.record_sent(*pos);
                count += 1;
            }
        }
        link.send(ClientEvent::ChunkBatchFinished { count });
        self.unacknowledged_batches += 1;
        self.batch_quota -= count as f32;
        count as usize
    }

    pub fn release_all(&mut self, manager: &mut ChunkManager) {
        for pos in self.tickets.drain() {
            manager.remove_ticket(pos);
        }
        if !self.sent.is_empty() {
            self.dropped += 1;
        }
        self.sent.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use rspigot_domain::chunk::ChunkColumn;
    use rspigot_domain::text::Component;
    use rspigot_domain::world::Dimension;
    use rspigot_domain::{BiomeId, Identifier, Vec3};

    use super::*;
    use crate::chunks::ChunkManagerConfig;
    use crate::ports::{ChunkGenerator, ChunkStore, StoreError};

    #[derive(Default)]
    struct RecordingLink {
        events: Mutex<Vec<ClientEvent>>,
    }

    impl RecordingLink {
        fn take(&self) -> Vec<ClientEvent> {
            self.events
                .lock()
                .map(|mut e| std::mem::take(&mut *e))
                .unwrap_or_default()
        }
    }

    impl ClientLink for RecordingLink {
        fn send(&self, event: ClientEvent) {
            if let Ok(mut events) = self.events.lock() {
                events.push(event);
            }
        }

        fn disconnect(&self, _: Component) {}

        fn is_connected(&self) -> bool {
            true
        }
    }

    struct NoStore;

    impl ChunkStore for NoStore {
        fn load(&self, _: &Identifier, _: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            Ok(None)
        }

        fn save(&self, _: &Identifier, _: &ChunkColumn) -> Result<(), StoreError> {
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl crate::ports::EntityStore for NoStore {
        fn load_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
        ) -> Result<Option<Vec<rspigot_nbt::Compound>>, StoreError> {
            Ok(None)
        }

        fn save_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
            _: &[rspigot_nbt::Compound],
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

    fn load_all(manager: &mut ChunkManager, workers: &ChunkWorkers) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while manager.stats().pending > 0 && Instant::now() < deadline {
            if let Ok(result) = workers.results().recv_timeout(Duration::from_millis(20)) {
                manager.accept(result);
            }
        }
    }

    fn sent_chunks(events: &[ClientEvent]) -> Vec<ChunkPos> {
        events
            .iter()
            .filter_map(|e| match e {
                ClientEvent::Chunk { chunk, .. } => Some(chunk.pos()),
                _ => None,
            })
            .collect()
    }

    fn setup() -> (ChunkManager, ChunkWorkers) {
        let workers = ChunkWorkers::spawn(4, Arc::new(NoStore), Arc::new(EmptyGenerator));
        let manager = ChunkManager::new(
            Arc::new(Dimension::overworld()),
            ChunkManagerConfig::default(),
        );
        (manager, workers)
    }

    #[test]
    fn view_check_matches_vanilla_cylinder() {
        let center = ChunkPos::new(0, 0);
        assert!(is_within_view(center, 2, ChunkPos::new(2, 0), false));
        assert!(!is_within_view(center, 2, ChunkPos::new(3, 0), false));
        assert!(is_within_view(center, 2, ChunkPos::new(3, 0), true));
        assert!(!is_within_view(center, 2, ChunkPos::new(3, 3), true));
    }

    #[test]
    fn sends_nearest_first_in_batches_without_duplicates() {
        let (mut manager, workers) = setup();
        let link = RecordingLink::default();
        let mut streamer = ChunkStreamer::new(StreamConfig::default(), ChunkPos::new(0, 0), 4);
        streamer.start(&mut manager, &workers, &link);
        load_all(&mut manager, &workers);
        link.take();
        streamer.tick(&manager, &link);
        let first = link.take();
        assert!(matches!(first.first(), Some(ClientEvent::ChunkBatchStart)));
        assert!(matches!(
            first.last(),
            Some(ClientEvent::ChunkBatchFinished { count: 9 })
        ));
        let chunks = sent_chunks(&first);
        assert_eq!(chunks[0], ChunkPos::new(0, 0));
        let mut all = chunks.clone();
        for _ in 0..20 {
            streamer.on_batch_received(32.0);
            streamer.tick(&manager, &link);
            all.extend(sent_chunks(&link.take()));
        }
        let unique: FxHashSet<ChunkPos> = all.iter().copied().collect();
        assert_eq!(unique.len(), all.len());
        assert!(
            all.iter()
                .all(|p| is_within_view(ChunkPos::new(0, 0), 4, *p, true))
        );
        assert_eq!(all.len(), streamer.sent_count());
        workers.shutdown();
    }

    #[test]
    fn stops_when_too_many_batches_unacknowledged() {
        let (mut manager, workers) = setup();
        let link = RecordingLink::default();
        let config = StreamConfig {
            initial_chunks_per_tick: 2.0,
            max_unacknowledged_batches: 2,
            ..StreamConfig::default()
        };
        let mut streamer = ChunkStreamer::new(config, ChunkPos::new(0, 0), 4);
        streamer.start(&mut manager, &workers, &link);
        load_all(&mut manager, &workers);
        assert_eq!(streamer.tick(&manager, &link), 2);
        assert_eq!(streamer.tick(&manager, &link), 2);
        assert_eq!(streamer.tick(&manager, &link), 0);
        streamer.on_batch_received(2.0);
        assert_eq!(streamer.tick(&manager, &link), 2);
        assert_eq!(streamer.tick(&manager, &link), 0);
        workers.shutdown();
    }

    #[test]
    fn moving_forgets_far_chunks_and_releases_tickets() {
        let (mut manager, workers) = setup();
        let link = RecordingLink::default();
        let mut streamer = ChunkStreamer::new(StreamConfig::default(), ChunkPos::new(0, 0), 2);
        streamer.start(&mut manager, &workers, &link);
        load_all(&mut manager, &workers);
        for _ in 0..5 {
            streamer.tick(&manager, &link);
            streamer.on_batch_received(64.0);
        }
        link.take();
        streamer.move_to(ChunkPos::new(10, 0), &mut manager, &workers, &link);
        let events = link.take();
        assert!(
            matches!(events.first(), Some(ClientEvent::CenterChunk(p)) if *p == ChunkPos::new(10, 0))
        );
        let forgotten = events
            .iter()
            .filter(|e| matches!(e, ClientEvent::ForgetChunk(_)))
            .count();
        assert!(forgotten > 0);
        assert_eq!(streamer.sent_count(), 0);
        workers.shutdown();
    }

    fn started(view: u8) -> (ChunkManager, ChunkWorkers, RecordingLink, ChunkStreamer) {
        let (mut manager, workers) = setup();
        let link = RecordingLink::default();
        let mut streamer = ChunkStreamer::new(StreamConfig::default(), ChunkPos::new(0, 0), view);
        streamer.start(&mut manager, &workers, &link);
        load_all(&mut manager, &workers);
        (manager, workers, link, streamer)
    }

    const VANILLA_START_CHUNKS_PER_TICK: usize = 9;
    const VANILLA_MAX_UNACKNOWLEDGED_BATCHES: usize = 10;

    #[test]
    fn the_first_batch_holds_the_vanilla_nine_chunks() {
        let (manager, workers, link, mut streamer) = started(6);
        assert_eq!(
            streamer.tick(&manager, &link),
            VANILLA_START_CHUNKS_PER_TICK
        );
        workers.shutdown();
    }

    #[test]
    fn ten_batches_may_wait_for_an_acknowledgement_and_not_an_eleventh() {
        let (manager, workers, link, mut streamer) = started(8);
        let mut sent_batches = 0;
        for _ in 0..VANILLA_MAX_UNACKNOWLEDGED_BATCHES + 2 {
            if streamer.tick(&manager, &link) > 0 {
                sent_batches += 1;
            }
        }
        assert_eq!(sent_batches, VANILLA_MAX_UNACKNOWLEDGED_BATCHES);
        workers.shutdown();
    }

    #[test]
    fn the_client_rate_replaces_the_starting_size_and_is_clamped_to_vanilla_bounds() {
        let (manager, workers, link, mut streamer) = started(8);
        streamer.tick(&manager, &link);
        streamer.on_batch_received(500.0);
        assert_eq!(streamer.tick(&manager, &link), 64);
        streamer.on_batch_received(f32::NAN);
        assert_eq!(streamer.tick(&manager, &link), 1);
        workers.shutdown();
    }

    #[test]
    fn take_fresh_returns_sent_chunks_once() {
        let (manager, workers, link, mut streamer) = started(2);
        let sent = streamer.tick(&manager, &link);
        assert!(sent > 0);
        let mut out = Vec::new();
        assert!(!streamer.take_fresh(&mut out));
        assert_eq!(out.len(), sent);
        assert!(out.iter().all(|p| streamer.has_sent(*p)));
        let mut again = Vec::new();
        assert!(!streamer.take_fresh(&mut again));
        assert!(again.is_empty());
        workers.shutdown();
    }

    #[test]
    fn dropped_grows_when_chunks_are_forgotten_by_move_and_view_change() {
        let (mut manager, workers, link, mut streamer) = started(4);
        for _ in 0..5 {
            streamer.tick(&manager, &link);
            streamer.on_batch_received(64.0);
        }
        assert_eq!(streamer.dropped(), 0);
        streamer.set_view_distance(2, &mut manager, &workers, &link);
        let after_view = streamer.dropped();
        assert!(after_view > 0);
        streamer.move_to(ChunkPos::new(10, 0), &mut manager, &workers, &link);
        assert!(streamer.dropped() > after_view);
        workers.shutdown();
    }

    #[test]
    fn dropped_grows_when_resend_removes_and_release_all_clears() {
        let (mut manager, workers, link, mut streamer) = started(2);
        streamer.tick(&manager, &link);
        assert!(streamer.resend(ChunkPos::new(0, 0)));
        assert_eq!(streamer.dropped(), 1);
        assert!(!streamer.resend(ChunkPos::new(0, 0)));
        assert_eq!(streamer.dropped(), 1);
        streamer.release_all(&mut manager);
        assert_eq!(streamer.dropped(), 2);
        streamer.release_all(&mut manager);
        assert_eq!(streamer.dropped(), 2);
        workers.shutdown();
    }

    #[test]
    fn take_fresh_signals_overflow_past_capacity_then_resets() {
        let (_manager, workers, _link, mut streamer) = started(2);
        for x in 0..=FRESH_CAPACITY as i32 {
            streamer.mark_sent(ChunkPos::new(x, 100));
        }
        let mut out = Vec::new();
        assert!(streamer.take_fresh(&mut out));
        assert_eq!(out.len(), FRESH_CAPACITY);
        assert!(!streamer.take_fresh(&mut out));
        workers.shutdown();
    }

    #[test]
    fn clear_fresh_discards_pending_chunks_and_overflow() {
        let (_manager, workers, _link, mut streamer) = started(2);
        for x in 0..=FRESH_CAPACITY as i32 {
            streamer.mark_sent(ChunkPos::new(x, 100));
        }
        streamer.clear_fresh();
        let mut out = Vec::new();
        assert!(!streamer.take_fresh(&mut out));
        assert!(out.is_empty());
        workers.shutdown();
    }
}
