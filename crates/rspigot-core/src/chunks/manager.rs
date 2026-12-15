use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rspigot_domain::chunk::{BlockMeta, ChunkColumn, ChunkLight};
use rspigot_domain::meta::{MetaError, MetaValue};
use rspigot_domain::poi::{PoiChunkData, PoiManager};
use rspigot_domain::world::Dimension;
use rspigot_domain::{BlockPos, BlockStateId, ChunkPos, Identifier};
use rspigot_nbt::Compound;
use rustc_hash::{FxHashMap, FxHashSet};

use super::block_entity_index::BlockEntityIndex;
use super::queue::Priority;
use super::workers::{ChunkJob, ChunkResult, ChunkSource, ChunkWorkers, HeldSaves, SaveGeneration};
use crate::lighting::Touched;
use crate::structure_spawns::SpawnStructures;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkManagerConfig {
    pub unload_delay_ticks: u64,
    pub autosave_interval_ticks: u64,
}

impl Default for ChunkManagerConfig {
    fn default() -> Self {
        Self {
            unload_delay_ticks: 300,
            autosave_interval_ticks: 6000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ChunkManagerStats {
    pub loaded: usize,
    pub pending: usize,
    pub loaded_from_disk: u64,
    pub generated: u64,
    pub saved: u64,
    pub unloaded: u64,
    pub cancelled: u64,
    pub copies: u64,
    pub stitch_queued: usize,
    pub total_load_time: Duration,
}

impl ChunkManagerStats {
    pub fn average_load_time(&self) -> Duration {
        let count = self.loaded_from_disk + self.generated;
        if count == 0 {
            Duration::ZERO
        } else {
            self.total_load_time / count as u32
        }
    }
}

struct Loaded {
    chunk: Arc<ChunkColumn>,
    spawns: SpawnStructures,
    tickets: u32,
    unload_at: Option<u64>,
    dirty: bool,
    read_only: bool,
    inhabited_delta: i64,
}

impl Loaded {
    fn chunk_mut(&mut self, copies: &mut u64) -> &mut ChunkColumn {
        if Arc::strong_count(&self.chunk) > 1 {
            *copies += 1;
        }
        let chunk = Arc::make_mut(&mut self.chunk);
        chunk.inhabited_time += std::mem::take(&mut self.inhabited_delta);
        chunk
    }

    fn snapshot(&mut self, copies: &mut u64) -> Arc<ChunkColumn> {
        if self.inhabited_delta != 0 {
            self.chunk_mut(copies);
        }
        Arc::clone(&self.chunk)
    }

    fn inhabited_time(&self) -> i64 {
        self.chunk.inhabited_time + self.inhabited_delta
    }
}

struct Pending {
    tickets: u32,
    priority: Priority,
    cancel: Arc<AtomicBool>,
}

#[derive(Debug, Default)]
pub struct ChunkEvents {
    pub loaded: Vec<(ChunkPos, bool)>,
    pub entity_loads: Vec<(ChunkPos, Vec<Compound>)>,
    pub entities_saved: Vec<(ChunkPos, u64)>,
    pub unloaded: Vec<ChunkPos>,
    pub autosaved: bool,
}

pub struct ChunkManager {
    dimension: Arc<Dimension>,
    config: ChunkManagerConfig,
    loaded: FxHashMap<ChunkPos, Loaded>,
    pending: FxHashMap<ChunkPos, Pending>,
    now: u64,
    ticket_now: u64,
    stats: ChunkManagerStats,
    events: ChunkEvents,
    light_edits: FxHashMap<BlockPos, BlockStateId>,
    stitch: VecDeque<ChunkPos>,
    stitch_queued: FxHashSet<ChunkPos>,
    stitch_budget: Duration,
    mob_generation: Option<super::MobGeneration>,
    poi: PoiManager,
    held_chunks: FxHashMap<ChunkPos, (SaveGeneration, Arc<ChunkColumn>)>,
    held_pois: FxHashMap<ChunkPos, (SaveGeneration, Arc<PoiChunkData>)>,
    forced: std::collections::BTreeSet<ChunkPos>,
    timed: std::collections::BTreeMap<ChunkPos, TimedTicket>,
    simulated: std::collections::BTreeSet<ChunkPos>,
    neighbours: FxHashMap<ChunkPos, u8>,
    block_entities: BlockEntityIndex,
}

#[derive(Debug, Clone, Copy)]
struct TimedTicket {
    expires: u64,
    simulates: bool,
}

impl ChunkManager {
    pub fn new(dimension: Arc<Dimension>, config: ChunkManagerConfig) -> Self {
        let poi = PoiManager::new(dimension.height);
        Self {
            dimension,
            config,
            loaded: FxHashMap::default(),
            pending: FxHashMap::default(),
            now: 0,
            ticket_now: 0,
            stats: ChunkManagerStats::default(),
            events: ChunkEvents::default(),
            light_edits: FxHashMap::default(),
            stitch: VecDeque::new(),
            stitch_queued: FxHashSet::default(),
            stitch_budget: STITCH_BUDGET,
            mob_generation: None,
            poi,
            held_chunks: FxHashMap::default(),
            held_pois: FxHashMap::default(),
            forced: std::collections::BTreeSet::new(),
            timed: std::collections::BTreeMap::new(),
            simulated: std::collections::BTreeSet::new(),
            neighbours: FxHashMap::default(),
            block_entities: BlockEntityIndex::default(),
        }
    }

    pub fn poi(&self) -> &PoiManager {
        &self.poi
    }

    pub fn poi_mut(&mut self) -> &mut PoiManager {
        &mut self.poi
    }

    pub fn set_mob_generation(&mut self, generation: Option<super::MobGeneration>) {
        self.mob_generation = generation;
    }

    pub fn take_events(&mut self) -> ChunkEvents {
        std::mem::take(&mut self.events)
    }

    pub fn dimension(&self) -> &Arc<Dimension> {
        &self.dimension
    }

    pub fn add_ticket(&mut self, pos: ChunkPos, priority: Priority, workers: &ChunkWorkers) {
        if let Some(loaded) = self.loaded.get_mut(&pos) {
            loaded.tickets += 1;
            loaded.unload_at = None;
            return;
        }
        if let Some(pending) = self.pending.get_mut(&pos) {
            pending.tickets += 1;
            self.reprioritize(pos, priority, workers);
            return;
        }
        let cancel = workers.submit(priority, self.load_job(pos));
        self.pending.insert(
            pos,
            Pending {
                tickets: 1,
                priority,
                cancel,
            },
        );
    }

    pub fn reprioritize(&mut self, pos: ChunkPos, priority: Priority, workers: &ChunkWorkers) {
        let Some(current) = self.pending.get(&pos).map(|pending| pending.priority) else {
            return;
        };
        if priority >= current {
            return;
        }
        let job = self.load_job(pos);
        if let Some(pending) = self.pending.get_mut(&pos) {
            pending.cancel.store(true, Ordering::Release);
            pending.cancel = workers.submit(priority, job);
            pending.priority = priority;
        }
    }

    pub fn regenerate(&mut self, pos: ChunkPos, workers: &ChunkWorkers) -> bool {
        if self.pending.contains_key(&pos) {
            return false;
        }
        let tickets = self.loaded.remove(&pos).map_or(0, |loaded| {
            self.count_neighbours(pos, false);
            self.block_entities.forget(pos);
            self.stitch_queued.remove(&pos);
            self.poi.unload_chunk(pos);
            loaded.tickets
        });
        let cancel = workers.submit(
            Priority::URGENT,
            ChunkJob::Generate {
                dimension: Arc::clone(&self.dimension),
                pos,
                mobs: self.mob_generation,
            },
        );
        self.pending.insert(
            pos,
            Pending {
                tickets: tickets + 1,
                priority: Priority::URGENT,
                cancel,
            },
        );
        true
    }

    pub fn set_forced(&mut self, pos: ChunkPos, forced: bool, workers: &ChunkWorkers) -> bool {
        if forced == self.forced.contains(&pos) {
            return false;
        }
        if forced {
            self.forced.insert(pos);
            self.simulated.insert(pos);
            self.add_ticket(pos, Priority::URGENT, workers);
        } else {
            self.forced.remove(&pos);
            if !self.timed.get(&pos).is_some_and(|ticket| ticket.simulates) {
                self.simulated.remove(&pos);
            }
            self.remove_ticket(pos);
        }
        true
    }

    pub fn simulates(&self, pos: ChunkPos) -> bool {
        self.simulated.contains(&pos) && self.loaded.contains_key(&pos)
    }

    pub fn simulated_chunks(&self) -> Vec<ChunkPos> {
        self.simulated
            .iter()
            .copied()
            .filter(|pos| self.loaded.contains_key(pos))
            .collect()
    }

    pub fn neighbours_loaded(&self, pos: ChunkPos) -> bool {
        self.neighbours.get(&pos).copied() == Some(9)
    }

    fn count_neighbours(&mut self, pos: ChunkPos, loaded: bool) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                let around = ChunkPos::new(pos.x + dx, pos.z + dz);
                if loaded {
                    *self.neighbours.entry(around).or_default() += 1;
                } else if let Some(count) = self.neighbours.get_mut(&around) {
                    *count -= 1;
                    if *count == 0 {
                        self.neighbours.remove(&around);
                    }
                }
            }
        }
    }

    pub fn hold_timed(
        &mut self,
        pos: ChunkPos,
        ticks: u64,
        simulates: bool,
        workers: &ChunkWorkers,
    ) {
        let expires = self.ticket_now + ticks;
        if simulates {
            self.simulated.insert(pos);
        }
        if let Some(ticket) = self.timed.get_mut(&pos) {
            ticket.expires = ticket.expires.max(expires);
            ticket.simulates |= simulates;
            return;
        }
        self.timed.insert(pos, TimedTicket { expires, simulates });
        self.add_ticket(pos, Priority::URGENT, workers);
    }

    pub fn is_held(&self, pos: ChunkPos) -> bool {
        self.timed.contains_key(&pos)
    }

    pub fn is_forced(&self, pos: ChunkPos) -> bool {
        self.forced.contains(&pos)
    }

    pub fn forced_chunks(&self) -> Vec<ChunkPos> {
        let mut found: Vec<ChunkPos> = self.forced.iter().copied().collect();
        found.sort_by_key(|pos| (i64::from(pos.z) << 32) | i64::from(pos.x as u32));
        found
    }

    pub fn remove_ticket(&mut self, pos: ChunkPos) {
        if let Some(loaded) = self.loaded.get_mut(&pos) {
            loaded.tickets = loaded.tickets.saturating_sub(1);
            if loaded.tickets == 0 {
                loaded.unload_at = Some(self.now + self.config.unload_delay_ticks);
            }
            return;
        }
        if let Some(pending) = self.pending.get_mut(&pos) {
            pending.tickets = pending.tickets.saturating_sub(1);
            if pending.tickets == 0 {
                pending.cancel.store(true, Ordering::Release);
                self.pending.remove(&pos);
                self.stats.cancelled += 1;
            }
        }
    }

    fn load_job(&self, pos: ChunkPos) -> ChunkJob {
        ChunkJob::Load {
            dimension: Arc::clone(&self.dimension),
            pos,
            mobs: self.mob_generation,
            held: HeldSaves {
                chunk: self
                    .held_chunks
                    .get(&pos)
                    .map(|(_, chunk)| Arc::clone(chunk)),
                poi: self.held_pois.get(&pos).map(|(_, data)| Arc::clone(data)),
            },
        }
    }

    pub fn accept(&mut self, result: ChunkResult) -> Option<ChunkPos> {
        match result {
            ChunkResult::Loaded {
                pos,
                chunk,
                source,
                elapsed,
                entities,
                poi,
                relit,
                read_only,
                restored,
                ..
            } => {
                let pending = self.pending.remove(&pos)?;
                self.events
                    .loaded
                    .push((pos, source == ChunkSource::Generated));
                self.events
                    .entity_loads
                    .push((pos, entities.unwrap_or_default()));
                match source {
                    ChunkSource::Disk => self.stats.loaded_from_disk += 1,
                    ChunkSource::Generated => self.stats.generated += 1,
                }
                self.stats.total_load_time += elapsed;
                self.poi.import_chunk(&chunk, poi.as_ref());
                let mut chunk = chunk;
                chunk.block_meta.drop_volatile();
                if self.stitch_queued.insert(pos) {
                    self.stitch.push_back(pos);
                }
                self.block_entities.refresh(pos, &chunk);
                self.count_neighbours(pos, true);
                self.loaded.insert(
                    pos,
                    Loaded {
                        spawns: SpawnStructures::of(&chunk),
                        chunk: Arc::new(*chunk),
                        tickets: pending.tickets,
                        unload_at: None,
                        dirty: !read_only
                            && (source == ChunkSource::Generated || relit || restored),
                        read_only,
                        inhabited_delta: 0,
                    },
                );
                Some(pos)
            }
            ChunkResult::Saved { pos, generation } => {
                self.stats.saved += 1;
                if self
                    .held_chunks
                    .get(&pos)
                    .is_some_and(|(held, _)| *held == generation)
                {
                    self.held_chunks.remove(&pos);
                }
                None
            }
            ChunkResult::PoiSaved { pos, generation } => {
                if self
                    .held_pois
                    .get(&pos)
                    .is_some_and(|(held, _)| *held == generation)
                {
                    self.held_pois.remove(&pos);
                }
                None
            }
            ChunkResult::EntitiesSaved { pos, generation } => {
                self.events.entities_saved.push((pos, generation));
                None
            }
            ChunkResult::Failed { pos, error } => {
                tracing::error!(?pos, %error, "chunk job failed");
                None
            }
            ChunkResult::DataSaved | ChunkResult::Flushed => None,
        }
    }

    pub fn tick(&mut self, purge: bool) -> Vec<ChunkPos> {
        self.now += 1;
        let now = self.now;
        if purge {
            self.ticket_now += 1;
            let ticket_now = self.ticket_now;
            let lapsed: Vec<ChunkPos> = self
                .timed
                .iter()
                .filter(|(_, ticket)| ticket.expires <= ticket_now)
                .map(|(pos, _)| *pos)
                .collect();
            for pos in lapsed {
                self.timed.remove(&pos);
                if !self.forced.contains(&pos) {
                    self.simulated.remove(&pos);
                }
                self.remove_ticket(pos);
            }
        }
        let mut expired: Vec<ChunkPos> = self
            .loaded
            .iter()
            .filter(|(_, l)| l.tickets == 0 && l.unload_at.is_some_and(|at| at <= now))
            .map(|(pos, _)| *pos)
            .collect();
        expired.sort_unstable();
        if self.config.autosave_interval_ticks > 0
            && now.is_multiple_of(self.config.autosave_interval_ticks)
        {
            self.events.autosaved = true;
        }
        expired
    }

    pub fn unload_due(&self, pos: ChunkPos) -> bool {
        self.loaded
            .get(&pos)
            .is_some_and(|l| l.tickets == 0 && l.unload_at.is_some_and(|at| at <= self.now))
    }

    pub fn unload(&mut self, pos: ChunkPos, save: bool, workers: &ChunkWorkers) -> bool {
        if !self.unload_due(pos) {
            return false;
        }
        let Some(mut loaded) = self.loaded.remove(&pos) else {
            return false;
        };
        self.count_neighbours(pos, false);
        self.block_entities.forget(pos);
        self.stitch_queued.remove(&pos);
        if save && loaded.dirty && !loaded.read_only {
            let chunk = loaded.snapshot(&mut self.stats.copies);
            self.submit_save(chunk, workers);
        }
        if save && !loaded.read_only && self.poi.is_dirty(pos) {
            self.submit_poi_save(pos, workers);
        }
        self.poi.unload_chunk(pos);
        self.events.unloaded.push(pos);
        self.stats.unloaded += 1;
        true
    }

    fn submit_save(&mut self, chunk: Arc<ChunkColumn>, workers: &ChunkWorkers) {
        let generation = workers.next_save_generation();
        self.held_chunks
            .insert(chunk.pos(), (generation, Arc::clone(&chunk)));
        workers.submit(
            Priority::BACKGROUND,
            ChunkJob::Save {
                dimension: Arc::clone(&self.dimension),
                chunk,
                generation,
            },
        );
    }

    fn submit_poi_save(&mut self, pos: ChunkPos, workers: &ChunkWorkers) {
        let generation = workers.next_save_generation();
        let data = Arc::new(self.poi.export_chunk(pos));
        self.held_pois.insert(pos, (generation, Arc::clone(&data)));
        workers.submit(
            Priority::BACKGROUND,
            ChunkJob::SavePoi {
                dimension: Arc::clone(&self.dimension),
                pos,
                data,
                generation,
            },
        );
    }

    pub fn save_dirty(&mut self, workers: &ChunkWorkers) -> usize {
        self.save_dirty_except(workers, |_| false)
    }

    pub fn save_dirty_except(
        &mut self,
        workers: &ChunkWorkers,
        skipped: impl Fn(ChunkPos) -> bool,
    ) -> usize {
        for pos in self.poi.dirty_chunks() {
            if self.loaded.get(&pos).is_some_and(|l| !l.read_only) && !skipped(pos) {
                self.submit_poi_save(pos, workers);
                self.poi.clear_dirty(pos);
            }
        }
        let due: Vec<ChunkPos> = self
            .loaded
            .iter()
            .filter(|(pos, loaded)| loaded.dirty && !loaded.read_only && !skipped(**pos))
            .map(|(pos, _)| *pos)
            .collect();
        for pos in &due {
            if let Some(loaded) = self.loaded.get_mut(pos) {
                loaded.dirty = false;
                let chunk = loaded.snapshot(&mut self.stats.copies);
                self.submit_save(chunk, workers);
            }
        }
        due.len()
    }

    pub fn get(&self, pos: ChunkPos) -> Option<&Arc<ChunkColumn>> {
        self.loaded.get(&pos).map(|l| &l.chunk)
    }

    pub(crate) fn spawn_structures(&self, pos: ChunkPos) -> Option<&SpawnStructures> {
        self.loaded.get(&pos).map(|l| &l.spawns)
    }

    pub fn is_loaded(&self, pos: ChunkPos) -> bool {
        self.loaded.contains_key(&pos)
    }

    pub fn add_inhabited_time(&mut self, pos: ChunkPos, ticks: i64) {
        if let Some(loaded) = self.loaded.get_mut(&pos) {
            loaded.inhabited_delta += ticks;
        }
    }

    pub fn inhabited_time(&self, pos: ChunkPos) -> Option<i64> {
        self.loaded.get(&pos).map(Loaded::inhabited_time)
    }

    pub fn load_unhandled(&self, pos: ChunkPos) -> bool {
        self.events.loaded.iter().any(|(loaded, _)| *loaded == pos)
    }

    pub fn is_pending(&self, pos: ChunkPos) -> bool {
        self.pending.contains_key(&pos)
    }

    pub fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut ChunkColumn> {
        let loaded = self.loaded.get_mut(&pos)?;
        loaded.dirty = !loaded.read_only;
        self.block_entities.mark(pos);
        Some(loaded.chunk_mut(&mut self.stats.copies))
    }

    pub fn chunks_with_block_entities(
        &mut self,
        matches: impl Fn(&Identifier) -> bool,
    ) -> Vec<ChunkPos> {
        for pos in self.block_entities.take_dirty() {
            match self.loaded.get(&pos) {
                Some(loaded) => self.block_entities.refresh(pos, &loaded.chunk),
                None => self.block_entities.forget(pos),
            }
        }
        self.block_entities.chunks_matching(matches)
    }

    pub fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
        self.get(pos.chunk())?.block(pos)
    }

    pub fn any_block_meta(&self) -> bool {
        self.loaded
            .values()
            .any(|loaded| loaded.chunk.block_meta.has_any())
    }

    fn meta_chunk_mut(&mut self, pos: BlockPos, volatile: bool) -> Option<&mut ChunkColumn> {
        if volatile {
            let loaded = self.loaded.get_mut(&pos.chunk())?;
            self.block_entities.mark(pos.chunk());
            Some(loaded.chunk_mut(&mut self.stats.copies))
        } else {
            self.chunk_mut(pos.chunk())
        }
    }

    pub fn block_meta(&self, pos: BlockPos) -> Option<BlockMeta> {
        let chunk = self.get(pos.chunk())?;
        let meta = &chunk.block_meta;
        if !meta.has_any() {
            return None;
        }
        let held = BlockMeta {
            persistent: meta.persistent(pos).cloned().unwrap_or_default(),
            volatile: meta.volatile(pos).cloned().unwrap_or_default(),
        };
        (!held.is_empty()).then_some(held)
    }

    pub fn set_block_meta(
        &mut self,
        pos: BlockPos,
        key: &str,
        value: MetaValue,
        volatile: bool,
    ) -> Option<Result<(), MetaError>> {
        let chunk = self.meta_chunk_mut(pos, volatile)?;
        Some(chunk.set_block_meta(pos, key, value, volatile))
    }

    pub fn remove_block_meta(&mut self, pos: BlockPos, key: &str, volatile: bool) -> bool {
        if self.block_meta(pos).is_none() {
            return false;
        }
        self.meta_chunk_mut(pos, volatile)
            .is_some_and(|chunk| chunk.remove_block_meta(pos, key, volatile))
    }

    pub fn clear_block_meta(&mut self, pos: BlockPos, volatile: bool) -> bool {
        if self.block_meta(pos).is_none() {
            return false;
        }
        self.meta_chunk_mut(pos, volatile)
            .is_some_and(|chunk| chunk.clear_block_meta(pos, volatile))
    }

    pub fn take_block_meta(&mut self, pos: BlockPos) -> BlockMeta {
        if self.block_meta(pos).is_none() {
            return BlockMeta::default();
        }
        self.chunk_mut(pos.chunk())
            .map(|chunk| chunk.take_block_meta(pos))
            .unwrap_or_default()
    }

    pub fn restore_block_meta(&mut self, pos: BlockPos, meta: BlockMeta) {
        if meta.is_empty() {
            return;
        }
        if let Some(chunk) = self.chunk_mut(pos.chunk()) {
            chunk.restore_block_meta(pos, meta);
        }
    }

    pub fn blocks_with_meta(
        &self,
        key: &str,
        value: Option<&MetaValue>,
        volatile: bool,
        limit: usize,
    ) -> Vec<BlockPos> {
        let mut found = Vec::new();
        let mut chunks: Vec<ChunkPos> = self.loaded.keys().copied().collect();
        chunks.sort();
        for chunk_pos in chunks {
            let Some(chunk) = self.get(chunk_pos) else {
                continue;
            };
            let mut positions: Vec<BlockPos> = chunk.block_meta.positions().collect();
            positions.sort();
            positions.dedup();
            for pos in positions {
                let holder = chunk.block_meta.holder(pos, volatile);
                let matched = holder
                    .and_then(|holder| holder.get(key))
                    .is_some_and(|held| value.is_none_or(|wanted| *wanted == held));
                if matched {
                    found.push(pos);
                    if found.len() >= limit {
                        return found;
                    }
                }
            }
        }
        found
    }

    pub fn set_block(&mut self, pos: BlockPos, state: BlockStateId) -> Option<BlockStateId> {
        let current = self.block(pos)?;
        if current == state {
            return Some(current);
        }
        let chunk = self.chunk_mut(pos.chunk())?;
        let old = chunk.set_block(pos, state);
        if state.is_air() {
            chunk.remove_block_entity(pos);
        }
        self.poi.on_block_change(pos, current, state);
        if crate::lighting::affects_light(current, state) {
            self.light_edits.entry(pos).or_insert(current);
        }
        old
    }

    pub fn relight(&mut self) -> usize {
        self.relight_chunks().len()
    }

    pub fn relight_chunks(&mut self) -> Touched {
        let has_skylight = self.dimension.has_skylight;
        let edits = std::mem::take(&mut self.light_edits);
        let mut stitch = Vec::new();
        let mut before = Vec::new();
        let mut touched = if edits.len() > FULL_RELIGHT_EDITS {
            self.recompute(&edits, &mut stitch, &mut before)
        } else {
            crate::lighting::relight(self, &edits, has_skylight)
        };
        stitch.sort_unstable();
        stitch.dedup();
        for pos in &stitch {
            if self.loaded.contains_key(pos) {
                touched.merge(crate::lighting::stitch(self, *pos, has_skylight));
            }
        }
        self.stitch_queue(&stitch, &mut touched);
        for (pos, light) in before {
            if let Some(loaded) = self.loaded.get(&pos)
                && loaded.chunk.light != light
            {
                touched.mark_all(pos, &loaded.chunk.light);
            }
        }
        touched
    }

    fn stitch_queue(&mut self, done: &[ChunkPos], touched: &mut Touched) {
        let has_skylight = self.dimension.has_skylight;
        let started = Instant::now();
        let mut count = 0;
        while count < STITCH_PER_TICK {
            let Some(pos) = self.stitch.pop_front() else {
                break;
            };
            if !self.stitch_queued.remove(&pos) {
                continue;
            }
            count += 1;
            if self.loaded.contains_key(&pos) && !done.contains(&pos) {
                touched.merge(crate::lighting::stitch(self, pos, has_skylight));
            }
            if started.elapsed() >= self.stitch_budget {
                break;
            }
        }
    }

    fn recompute(
        &mut self,
        edits: &FxHashMap<BlockPos, BlockStateId>,
        stitch: &mut Vec<ChunkPos>,
        before: &mut Vec<(ChunkPos, ChunkLight)>,
    ) -> Touched {
        let has_skylight = self.dimension.has_skylight;
        let mut masks: FxHashMap<ChunkPos, u8> = FxHashMap::default();
        for pos in edits.keys() {
            *masks.entry(pos.chunk()).or_default() |= reach_mask(*pos);
        }
        let mut recompute: Vec<ChunkPos> = masks.keys().copied().collect();
        for (pos, mask) in &masks {
            for (bit, (dx, dz)) in NEIGHBOURS.iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    recompute.push(ChunkPos::new(pos.x + dx, pos.z + dz));
                }
            }
        }
        recompute.sort_unstable();
        recompute.dedup();
        recompute.retain(|pos| self.loaded.contains_key(pos));
        before.extend(
            recompute
                .iter()
                .filter(|pos| !masks.contains_key(pos))
                .filter_map(|pos| Some((*pos, self.loaded.get(pos)?.chunk.light.clone()))),
        );
        let mut touched = Touched::default();
        for pos in &recompute {
            if let Some(chunk) = self.chunk_mut(*pos) {
                crate::lighting::compute(chunk, has_skylight);
                if masks.contains_key(pos) {
                    touched.mark_all(*pos, &chunk.light);
                }
            }
        }
        stitch.extend(recompute);
        touched
    }

    pub fn stats(&self) -> ChunkManagerStats {
        ChunkManagerStats {
            loaded: self.loaded.len(),
            pending: self.pending.len(),
            stitch_queued: self.stitch_queued.len(),
            ..self.stats
        }
    }

    pub fn loaded_positions(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.loaded.keys().copied()
    }
}

impl crate::lighting::LightWorld for ChunkManager {
    fn light_chunk(&self, pos: ChunkPos) -> Option<&ChunkColumn> {
        self.loaded.get(&pos).map(|loaded| &*loaded.chunk)
    }

    fn light_chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut ChunkColumn> {
        self.chunk_mut(pos)
    }
}

const NEIGHBOURS: [(i32, i32); 8] = [
    (-1, 0),
    (1, 0),
    (0, -1),
    (0, 1),
    (-1, -1),
    (1, -1),
    (-1, 1),
    (1, 1),
];

const LIGHT_REACH: i32 = 14;
const STITCH_PER_TICK: usize = 32;
const STITCH_BUDGET: Duration = Duration::from_millis(4);
const FULL_RELIGHT_EDITS: usize = 4096;

fn reach_mask(pos: BlockPos) -> u8 {
    let (x, z) = (pos.x & 15, pos.z & 15);
    let (west, east, north, south) = (x + 1, 16 - x, z + 1, 16 - z);
    let reaches = [
        west,
        east,
        north,
        south,
        west + north,
        east + north,
        west + south,
        east + south,
    ];
    reaches
        .iter()
        .enumerate()
        .filter(|(_, distance)| **distance <= LIGHT_REACH)
        .fold(0, |mask, (bit, _)| mask | (1 << bit))
}

impl rspigot_domain::entity::BlockView for ChunkManager {
    fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
        ChunkManager::block(self, pos)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use rspigot_blocks::Block;
    use rspigot_domain::chunk::BlockEntity;
    use rspigot_domain::chunk::ChunkColumn;
    use rspigot_domain::{BiomeId, Vec3};

    use super::*;
    use crate::ports::{ChunkGenerator, ChunkStore, StoreError};

    #[derive(Default)]
    struct MemoryStore {
        saved: Mutex<Vec<ChunkPos>>,
        inhabited: Mutex<Vec<(ChunkPos, i64)>>,
    }

    impl ChunkStore for MemoryStore {
        fn load(&self, _: &Identifier, _: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            Ok(None)
        }

        fn save(&self, _: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
            if let Ok(mut saved) = self.saved.lock() {
                saved.push(chunk.pos());
            }
            if let Ok(mut inhabited) = self.inhabited.lock() {
                inhabited.push((chunk.pos(), chunk.inhabited_time));
            }
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl crate::ports::EntityStore for MemoryStore {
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

    fn drain(manager: &mut ChunkManager, workers: &ChunkWorkers, expected: usize) -> Vec<ChunkPos> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut loaded = Vec::new();
        while loaded.len() < expected && Instant::now() < deadline {
            if let Ok(result) = workers.results().recv_timeout(Duration::from_millis(50))
                && let Some(pos) = manager.accept(result)
            {
                loaded.push(pos);
            }
        }
        loaded
    }

    struct Reference(FxHashMap<ChunkPos, ChunkColumn>);

    impl crate::lighting::LightWorld for Reference {
        fn light_chunk(&self, pos: ChunkPos) -> Option<&ChunkColumn> {
            self.0.get(&pos)
        }

        fn light_chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut ChunkColumn> {
            self.0.get_mut(&pos)
        }
    }

    fn assert_light_matches_a_fresh_recompute(manager: &ChunkManager) {
        let mut world = Reference(
            manager
                .loaded
                .iter()
                .map(|(pos, loaded)| {
                    let mut chunk = (*loaded.chunk).clone();
                    crate::lighting::compute(&mut chunk, true);
                    (*pos, chunk)
                })
                .collect(),
        );
        let positions: Vec<ChunkPos> = world.0.keys().copied().collect();
        while positions.iter().fold(false, |moved, pos| {
            !crate::lighting::stitch(&mut world, *pos, true).is_empty() | moved
        }) {}
        let height = manager.dimension.height;
        for (pos, expected) in &world.0 {
            let actual = manager.get(*pos).expect("loaded");
            for x in 0..16 {
                for z in 0..16 {
                    for y in height.min_y..height.min_y + height.height as i32 {
                        let at = BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z);
                        for sky in [false, true] {
                            assert_eq!(
                                crate::lighting::light_level(actual, at, sky),
                                crate::lighting::light_level(expected, at, sky),
                                "{at:?} sky={sky}"
                            );
                        }
                    }
                }
            }
        }
    }

    fn furnace(pos: BlockPos) -> BlockEntity {
        BlockEntity {
            pos,
            kind: Identifier::minecraft("furnace"),
            data: Compound::default(),
        }
    }

    fn furnace_chunks(manager: &mut ChunkManager) -> Vec<ChunkPos> {
        manager.chunks_with_block_entities(|kind| kind.as_str() == "minecraft:furnace")
    }

    fn load(manager: &mut ChunkManager, workers: &ChunkWorkers, positions: &[ChunkPos]) {
        for pos in positions {
            manager.add_ticket(*pos, Priority(1), workers);
        }
        drain(manager, workers, positions.len());
    }

    #[test]
    fn the_index_returns_exactly_the_chunks_a_full_scan_returns() {
        let (mut manager, workers, _) = setup();
        let positions = [
            ChunkPos::new(2, 0),
            ChunkPos::new(0, 0),
            ChunkPos::new(1, 0),
        ];
        load(&mut manager, &workers, &positions);
        for pos in [ChunkPos::new(0, 0), ChunkPos::new(2, 0)] {
            let at = BlockPos::new(pos.min_block_x(), 64, pos.min_block_z());
            manager
                .chunk_mut(pos)
                .expect("loaded")
                .set_block_entity(furnace(at));
        }
        let mut scanned: Vec<ChunkPos> = manager
            .loaded
            .iter()
            .filter(|(_, loaded)| {
                loaded
                    .chunk
                    .block_entities
                    .iter()
                    .any(|e| e.kind.as_str() == "minecraft:furnace")
            })
            .map(|(pos, _)| *pos)
            .collect();
        scanned.sort_unstable();
        assert_eq!(furnace_chunks(&mut manager), scanned);
        assert_eq!(scanned, vec![ChunkPos::new(0, 0), ChunkPos::new(2, 0)]);
        workers.shutdown();
    }

    #[test]
    fn index_follows_a_mutation_through_chunk_mut() {
        let (mut manager, workers, _) = setup();
        let pos = ChunkPos::new(0, 0);
        load(&mut manager, &workers, &[pos]);
        assert!(furnace_chunks(&mut manager).is_empty());
        let at = BlockPos::new(1, 64, 1);
        manager
            .chunk_mut(pos)
            .expect("loaded")
            .set_block_entity(furnace(at));
        assert_eq!(furnace_chunks(&mut manager), vec![pos]);
        manager
            .chunk_mut(pos)
            .expect("loaded")
            .remove_block_entity(at);
        assert!(furnace_chunks(&mut manager).is_empty());
        workers.shutdown();
    }

    #[test]
    fn index_forgets_an_unloaded_chunk() {
        let (mut manager, workers, _) = setup();
        let pos = ChunkPos::new(0, 0);
        load(&mut manager, &workers, &[pos]);
        manager
            .chunk_mut(pos)
            .expect("loaded")
            .set_block_entity(furnace(BlockPos::new(1, 64, 1)));
        assert_eq!(furnace_chunks(&mut manager), vec![pos]);
        manager.remove_ticket(pos);
        for _ in 0..8 {
            manager.tick(true);
            manager.unload(pos, false, &workers);
        }
        assert!(!manager.is_loaded(pos));
        assert!(furnace_chunks(&mut manager).is_empty());
        workers.shutdown();
    }

    #[test]
    fn inhabited_time_grows_without_copying_a_shared_chunk() {
        let (mut manager, workers, _) = setup();
        let pos = ChunkPos::new(0, 0);
        load(&mut manager, &workers, &[pos]);
        let shared = Arc::clone(manager.get(pos).expect("loaded"));
        manager.add_inhabited_time(pos, 5);
        assert!(Arc::ptr_eq(&shared, manager.get(pos).expect("loaded")));
        assert_eq!(manager.inhabited_time(pos), Some(5));
        assert_eq!(manager.stats().copies, 0);
        workers.shutdown();
    }

    #[test]
    fn a_save_carries_the_pending_inhabited_time() {
        let (mut manager, workers, store) = setup();
        let pos = ChunkPos::new(0, 0);
        load(&mut manager, &workers, &[pos]);
        manager.chunk_mut(pos).expect("loaded").touch();
        manager.add_inhabited_time(pos, 5);
        assert_eq!(manager.save_dirty(&workers), 1);
        workers.shutdown();
        let saved = store
            .inhabited
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        assert_eq!(saved, vec![(pos, 5)]);
        assert_eq!(manager.inhabited_time(pos), Some(5));
    }

    #[test]
    fn a_write_to_a_shared_chunk_counts_as_a_copy() {
        let (mut manager, workers, _) = setup();
        let pos = ChunkPos::new(0, 0);
        load(&mut manager, &workers, &[pos]);
        let shared = Arc::clone(manager.get(pos).expect("loaded"));
        manager.chunk_mut(pos).expect("loaded").touch();
        assert!(!Arc::ptr_eq(&shared, manager.get(pos).expect("loaded")));
        assert_eq!(manager.stats().copies, 1);
        workers.shutdown();
    }

    #[test]
    fn fresh_chunks_are_stitched_at_most_thirty_two_per_relight() {
        let (mut manager, workers, _) = setup();
        let positions: Vec<ChunkPos> = (0..7)
            .flat_map(|x| (0..5).map(move |z| ChunkPos::new(x, z)))
            .collect();
        load(&mut manager, &workers, &positions);
        manager.stitch_budget = Duration::MAX;
        assert_eq!(manager.stats().stitch_queued, 35);
        manager.relight();
        assert_eq!(manager.stats().stitch_queued, 3);
        manager.relight();
        assert_eq!(manager.stats().stitch_queued, 0);
        workers.shutdown();
    }

    #[test]
    fn a_zero_time_budget_still_stitches_one_chunk_per_relight() {
        let (mut manager, workers, _) = setup();
        let positions: Vec<ChunkPos> = (0..7)
            .flat_map(|x| (0..5).map(move |z| ChunkPos::new(x, z)))
            .collect();
        load(&mut manager, &workers, &positions);
        manager.stitch_budget = Duration::ZERO;
        assert_eq!(manager.stats().stitch_queued, 35);
        manager.relight();
        assert_eq!(manager.stats().stitch_queued, 34);
        manager.relight();
        assert_eq!(manager.stats().stitch_queued, 33);
        manager.stitch_budget = Duration::MAX;
        manager.relight();
        assert_eq!(manager.stats().stitch_queued, 1);
        manager.relight();
        assert_eq!(manager.stats().stitch_queued, 0);
        workers.shutdown();
    }

    fn manager_with_world(edits: &[(i32, i32, i32, i32, u8)], order: &[usize]) -> ChunkManager {
        let dimension = Dimension {
            height: crate::lighting::reference::HEIGHT,
            ..Dimension::overworld()
        };
        let mut manager = ChunkManager::new(
            Arc::new(dimension),
            ChunkManagerConfig {
                unload_delay_ticks: 3,
                autosave_interval_ticks: 0,
            },
        );
        let chunks = crate::lighting::reference::build_lit(edits);
        for chunk in chunks {
            let pos = chunk.pos();
            manager.loaded.insert(
                pos,
                Loaded {
                    spawns: SpawnStructures::of(&chunk),
                    chunk: Arc::new(chunk),
                    tickets: 1,
                    unload_at: None,
                    dirty: false,
                    read_only: false,
                    inhabited_delta: 0,
                },
            );
        }
        for index in order {
            let pos = ChunkPos::new(*index as i32 % 3, *index as i32 / 3);
            manager.stitch.push_back(pos);
            manager.stitch_queued.insert(pos);
        }
        manager
    }

    fn reference_light(edits: &[(i32, i32, i32, i32, u8)], order: &[usize]) -> Reference {
        let mut world = Reference(
            crate::lighting::reference::build_lit(edits)
                .into_iter()
                .map(|chunk| (chunk.pos(), chunk))
                .collect(),
        );
        let mut queue: VecDeque<ChunkPos> = order
            .iter()
            .map(|index| ChunkPos::new(*index as i32 % 3, *index as i32 / 3))
            .collect();
        while !queue.is_empty() {
            let take = queue.len().min(STITCH_PER_TICK);
            let mut batch: Vec<ChunkPos> = queue.drain(..take).collect();
            batch.sort_unstable();
            batch.dedup();
            for pos in batch {
                crate::lighting::reference::stitch_reference(&mut world, pos, true);
            }
        }
        world
    }

    fn assert_same_light(manager: &ChunkManager, expected: &Reference) {
        let height = manager.dimension.height;
        for (pos, want) in &expected.0 {
            let actual = manager.get(*pos).expect("loaded");
            for x in 0..16 {
                for z in 0..16 {
                    for y in height.min_y..height.min_y + height.height as i32 {
                        let at = BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z);
                        for sky in [false, true] {
                            assert_eq!(
                                crate::lighting::light_level(actual, at, sky),
                                crate::lighting::light_level(want, at, sky),
                                "{at:?} sky={sky}"
                            );
                        }
                    }
                }
            }
        }
    }

    fn permutation() -> impl proptest::strategy::Strategy<Value = Vec<usize>> {
        use proptest::strategy::Strategy;
        proptest::strategy::Just((0..9).collect::<Vec<usize>>()).prop_shuffle()
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(48))]

        #[test]
        fn draining_the_queue_gives_the_reference_light_whatever_the_budget(
            edits in crate::lighting::reference::edits(),
            order in permutation(),
        ) {
            let expected = reference_light(&edits, &order);
            for budget in [Duration::ZERO, Duration::MAX] {
                let mut manager = manager_with_world(&edits, &order);
                manager.stitch_budget = budget;
                let mut guard = 0;
                while manager.stats().stitch_queued > 0 {
                    manager.relight_chunks();
                    guard += 1;
                    proptest::prop_assert!(guard < 64);
                }
                assert_same_light(&manager, &expected);
            }
        }
    }

    #[test]
    fn an_unloaded_chunk_leaves_the_stitch_queue() {
        let (mut manager, workers, _) = setup();
        let pos = ChunkPos::new(0, 0);
        load(&mut manager, &workers, &[pos]);
        assert_eq!(manager.stats().stitch_queued, 1);
        manager.remove_ticket(pos);
        for _ in 0..8 {
            manager.tick(true);
            manager.unload(pos, false, &workers);
        }
        assert!(!manager.is_loaded(pos));
        assert_eq!(manager.stats().stitch_queued, 0);
        assert_eq!(manager.relight(), 0);
        workers.shutdown();
    }

    #[test]
    fn a_chunk_has_its_neighbours_loaded_only_when_all_nine_are() {
        let (mut manager, workers, _) = setup();
        let around: Vec<ChunkPos> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |z| ChunkPos::new(x, z)))
            .collect();
        load(&mut manager, &workers, &around);
        let center = ChunkPos::new(0, 0);
        assert!(manager.neighbours_loaded(center));
        assert!(!manager.neighbours_loaded(ChunkPos::new(1, 1)));
        let corner = ChunkPos::new(1, 1);
        manager.remove_ticket(corner);
        for _ in 0..8 {
            manager.tick(true);
            manager.unload(corner, false, &workers);
        }
        assert!(!manager.is_loaded(corner));
        assert!(!manager.neighbours_loaded(center));
        assert!(!manager.neighbours_loaded(ChunkPos::new(-1, -1)));
        workers.shutdown();
    }

    #[test]
    fn simulated_chunks_follow_forced_and_timed_tickets() {
        let (mut manager, workers, _) = setup();
        let (a, b) = (ChunkPos::new(0, 0), ChunkPos::new(1, 0));
        manager.set_forced(a, true, &workers);
        manager.hold_timed(b, 2, true, &workers);
        drain(&mut manager, &workers, 2);
        assert_eq!(manager.simulated_chunks(), vec![a, b]);
        assert!(manager.simulates(a) && manager.simulates(b));
        manager.set_forced(a, false, &workers);
        for _ in 0..3 {
            manager.tick(true);
        }
        assert!(manager.simulated_chunks().is_empty());
        assert!(!manager.simulates(b));
        workers.shutdown();
    }

    fn two_loaded_chunks() -> (ChunkManager, ChunkWorkers) {
        let (mut manager, workers, _) = setup();
        for x in 0..2 {
            manager.add_ticket(ChunkPos::new(x, 0), Priority(1), &workers);
        }
        drain(&mut manager, &workers, 2);
        manager.relight();
        (manager, workers)
    }

    #[test]
    fn a_few_edits_relight_incrementally_to_the_same_light_as_a_recompute() {
        let (mut manager, workers) = two_loaded_chunks();
        for x in 10..20 {
            manager.set_block(BlockPos::new(x, 70, 8), BlockStateId(1));
        }
        manager.set_block(
            BlockPos::new(15, 69, 8),
            rspigot_blocks::Torch::DEFAULT_STATE,
        );
        manager.set_block(
            BlockPos::new(16, 64, 3),
            rspigot_blocks::BlockKind::Water.default_state(),
        );
        assert!(manager.light_edits.len() <= FULL_RELIGHT_EDITS);
        manager.relight();
        assert_light_matches_a_fresh_recompute(&manager);
        workers.shutdown();
    }

    #[test]
    fn a_mass_edit_falls_back_to_a_full_recompute_with_the_same_light() {
        let (mut manager, workers) = two_loaded_chunks();
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..78 {
                    manager.set_block(BlockPos::new(x, y, z), BlockStateId(1));
                }
            }
        }
        manager.set_block(
            BlockPos::new(15, 78, 8),
            rspigot_blocks::Torch::DEFAULT_STATE,
        );
        assert!(manager.light_edits.len() > FULL_RELIGHT_EDITS);
        manager.relight();
        assert_light_matches_a_fresh_recompute(&manager);
        workers.shutdown();
    }

    #[test]
    fn a_mass_recompute_bumps_the_revision_of_a_recomputed_neighbour_without_block_edits() {
        let (mut manager, workers) = two_loaded_chunks();
        let neighbour = ChunkPos::new(1, 0);
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..78 {
                    manager.set_block(BlockPos::new(x, y, z), BlockStateId(1));
                }
            }
        }
        assert!(manager.light_edits.len() > FULL_RELIGHT_EDITS);
        let before = manager.get(neighbour).expect("loaded").revision();
        manager.relight_chunks();
        assert!(manager.get(neighbour).expect("loaded").revision() > before);
        workers.shutdown();
    }

    fn setup() -> (ChunkManager, ChunkWorkers, Arc<MemoryStore>) {
        let store = Arc::new(MemoryStore::default());
        let workers = ChunkWorkers::spawn(2, Arc::clone(&store), Arc::new(EmptyGenerator));
        let manager = ChunkManager::new(
            Arc::new(Dimension::overworld()),
            ChunkManagerConfig {
                unload_delay_ticks: 3,
                autosave_interval_ticks: 0,
            },
        );
        (manager, workers, store)
    }

    #[derive(Clone, Copy)]
    enum Failure {
        Unsupported,
        Corrupt,
    }

    struct FailingStore {
        failure: Failure,
        saves: Mutex<Vec<ChunkPos>>,
        poi_saves: Mutex<Vec<ChunkPos>>,
        entity_loads: Mutex<u32>,
        poi_loads: Mutex<u32>,
    }

    impl FailingStore {
        fn new(failure: Failure) -> Arc<Self> {
            Arc::new(Self {
                failure,
                saves: Mutex::default(),
                poi_saves: Mutex::default(),
                entity_loads: Mutex::default(),
                poi_loads: Mutex::default(),
            })
        }
    }

    impl ChunkStore for FailingStore {
        fn load(&self, _: &Identifier, pos: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            let reason = "test".to_owned();
            Err(match self.failure {
                Failure::Unsupported => StoreError::UnsupportedVersion { pos, reason },
                Failure::Corrupt => StoreError::Corrupt { pos, reason },
            })
        }

        fn save(&self, _: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
            if let Ok(mut saves) = self.saves.lock() {
                saves.push(chunk.pos());
            }
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl crate::ports::EntityStore for FailingStore {
        fn load_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
        ) -> Result<Option<Vec<Compound>>, StoreError> {
            if let Ok(mut loads) = self.entity_loads.lock() {
                *loads += 1;
            }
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

        fn load_poi(
            &self,
            _: &Identifier,
            _: ChunkPos,
        ) -> Result<Option<rspigot_domain::poi::PoiChunkData>, StoreError> {
            if let Ok(mut loads) = self.poi_loads.lock() {
                *loads += 1;
            }
            Ok(None)
        }

        fn save_poi(
            &self,
            _: &Identifier,
            pos: ChunkPos,
            _: &rspigot_domain::poi::PoiChunkData,
        ) -> Result<(), StoreError> {
            if let Ok(mut saves) = self.poi_saves.lock() {
                saves.push(pos);
            }
            Ok(())
        }
    }

    fn failing_manager(failure: Failure) -> (ChunkManager, ChunkWorkers, Arc<FailingStore>) {
        let store = FailingStore::new(failure);
        let workers = ChunkWorkers::spawn(1, Arc::clone(&store), Arc::new(EmptyGenerator));
        let manager = ChunkManager::new(
            Arc::new(Dimension::overworld()),
            ChunkManagerConfig {
                unload_delay_ticks: 3,
                autosave_interval_ticks: 0,
            },
        );
        (manager, workers, store)
    }

    #[test]
    fn an_unsupported_version_chunk_loads_generated_and_read_only_without_side_loads() {
        let (_, workers, store) = failing_manager(Failure::Unsupported);
        let pos = ChunkPos::new(0, 0);
        workers.submit(
            Priority(1),
            ChunkJob::Load {
                dimension: Arc::new(Dimension::overworld()),
                pos,
                mobs: None,
                held: HeldSaves::default(),
            },
        );
        let result = workers
            .results()
            .recv_timeout(Duration::from_secs(10))
            .expect("result");
        match result {
            ChunkResult::Loaded {
                read_only,
                source,
                poi,
                entities,
                ..
            } => {
                assert!(read_only);
                assert_eq!(source, ChunkSource::Generated);
                assert!(poi.is_none());
                assert!(entities.is_none());
            }
            _ => panic!("expected Loaded"),
        }
        assert_eq!(store.entity_loads.lock().map(|n| *n).unwrap_or(9), 0);
        assert_eq!(store.poi_loads.lock().map(|n| *n).unwrap_or(9), 0);
        workers.shutdown();
    }

    #[test]
    fn a_read_only_chunk_is_never_saved_even_after_chunk_mut() {
        let (mut manager, workers, store) = failing_manager(Failure::Unsupported);
        let bell = BlockPos::new(4, 64, 4);
        let pos = bell.chunk();
        load(&mut manager, &workers, &[pos]);
        manager.chunk_mut(pos).expect("loaded").touch();
        manager.set_block(bell, rspigot_blocks::BlockKind::Bell.default_state());
        assert_eq!(manager.poi().record_count(), 1);
        assert_eq!(manager.save_dirty(&workers), 0);
        manager.remove_ticket(pos);
        (0..3).for_each(|_| {
            manager.tick(true);
        });
        assert!(manager.unload(pos, true, &workers));
        assert!(workers.flush_blocking(Duration::from_secs(10)));
        assert!(store.saves.lock().expect("lock").is_empty());
        assert!(store.poi_saves.lock().expect("lock").is_empty());
        workers.shutdown();
    }

    #[test]
    fn a_corrupt_chunk_is_regenerated_writable_and_saved_once() {
        let (mut manager, workers, store) = failing_manager(Failure::Corrupt);
        let pos = ChunkPos::new(0, 0);
        workers.submit(
            Priority(1),
            ChunkJob::Load {
                dimension: Arc::new(Dimension::overworld()),
                pos,
                mobs: None,
                held: HeldSaves::default(),
            },
        );
        let result = workers
            .results()
            .recv_timeout(Duration::from_secs(10))
            .expect("result");
        assert!(matches!(
            result,
            ChunkResult::Loaded {
                read_only: false,
                source: ChunkSource::Generated,
                ..
            }
        ));
        load(&mut manager, &workers, &[pos]);
        assert_eq!(manager.save_dirty(&workers), 1);
        assert!(workers.flush_blocking(Duration::from_secs(10)));
        assert_eq!(store.saves.lock().expect("lock").as_slice(), &[pos]);
        workers.shutdown();
    }

    struct StaleLightStore {
        daisy: BlockPos,
    }

    impl StaleLightStore {
        fn chunk(&self) -> ChunkColumn {
            let pos = self.daisy.chunk();
            let mut chunk = ChunkColumn::empty(pos, Dimension::overworld().height, BiomeId(0));
            for x in 0..16 {
                for z in 0..16 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, 63, pos.min_block_z() + z),
                        BlockStateId(1),
                    );
                }
            }
            chunk.set_block(self.daisy, rspigot_blocks::OxeyeDaisy::DEFAULT_STATE);
            crate::lighting::compute(&mut chunk, true);
            let index = ((self.daisy.y >> 4) - chunk.height().min_section() + 1) as usize;
            if let Some(layer) = chunk.light.sky[index].as_mut() {
                layer.set(
                    (self.daisy.x & 15) as usize,
                    (self.daisy.y & 15) as usize,
                    (self.daisy.z & 15) as usize,
                    0,
                );
            }
            chunk
        }
    }

    impl ChunkStore for StaleLightStore {
        fn load(&self, _: &Identifier, pos: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            Ok((pos == self.daisy.chunk()).then(|| self.chunk()))
        }

        fn save(&self, _: &Identifier, _: &ChunkColumn) -> Result<(), StoreError> {
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl crate::ports::EntityStore for StaleLightStore {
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

    #[test]
    fn a_stored_chunk_with_a_dark_flower_is_relit_and_saved_again() {
        let daisy = BlockPos::new(4, 64, 4);
        let workers = ChunkWorkers::spawn(
            1,
            Arc::new(StaleLightStore { daisy }),
            Arc::new(EmptyGenerator),
        );
        let mut manager = ChunkManager::new(
            Arc::new(Dimension::overworld()),
            ChunkManagerConfig {
                unload_delay_ticks: 3,
                autosave_interval_ticks: 0,
            },
        );
        manager.add_ticket(daisy.chunk(), Priority(1), &workers);
        assert_eq!(drain(&mut manager, &workers, 1), vec![daisy.chunk()]);

        let chunk = manager.get(daisy.chunk()).expect("loaded");
        assert_eq!(crate::lighting::light_level(chunk, daisy, true), 15);
        assert_eq!(manager.stats().loaded_from_disk, 1);
        assert_eq!(manager.save_dirty(&workers), 1);
        workers.shutdown();
    }

    struct DiskLightStore {
        build: fn(ChunkPos) -> ChunkColumn,
    }

    impl ChunkStore for DiskLightStore {
        fn load(&self, _: &Identifier, pos: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            Ok(Some((self.build)(pos)))
        }

        fn save(&self, _: &Identifier, _: &ChunkColumn) -> Result<(), StoreError> {
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl crate::ports::EntityStore for DiskLightStore {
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

    fn island_under_void(pos: ChunkPos) -> ChunkColumn {
        let mut chunk = ChunkColumn::empty(pos, Dimension::overworld().height, BiomeId(0));
        for index in 0..4 {
            chunk.light.sky[index] = Some(rspigot_domain::chunk::LightArray::filled(15));
        }
        chunk
    }

    fn block_light_only(pos: ChunkPos) -> ChunkColumn {
        let mut chunk = ChunkColumn::empty(pos, Dimension::overworld().height, BiomeId(0));
        chunk.light.block[5] = Some(rspigot_domain::chunk::LightArray::filled(4));
        chunk
    }

    fn load_disk_chunk(
        dimension: Dimension,
        build: fn(ChunkPos) -> ChunkColumn,
    ) -> (ChunkManager, ChunkWorkers) {
        let workers = ChunkWorkers::spawn(
            1,
            Arc::new(DiskLightStore { build }),
            Arc::new(EmptyGenerator),
        );
        let mut manager = ChunkManager::new(
            Arc::new(dimension),
            ChunkManagerConfig {
                unload_delay_ticks: 3,
                autosave_interval_ticks: 0,
            },
        );
        let pos = ChunkPos::new(0, 0);
        manager.add_ticket(pos, Priority(1), &workers);
        assert_eq!(drain(&mut manager, &workers, 1), vec![pos]);
        (manager, workers)
    }

    #[test]
    fn a_disk_island_with_sky_only_in_low_sections_reads_full_sky_above_and_stays_clean() {
        let (manager, workers) = load_disk_chunk(Dimension::overworld(), island_under_void);
        let chunk = manager.get(ChunkPos::new(0, 0)).expect("loaded");
        for y in [-10, 0, 100, 300] {
            assert_eq!(
                crate::lighting::light_level(chunk, BlockPos::new(3, y, 5), true),
                15,
                "y {y}"
            );
        }
        assert!(!chunk.is_dirty());
        workers.shutdown();
    }

    #[test]
    fn a_disk_chunk_without_sky_arrays_is_fully_lit_in_the_overworld_and_dark_without_a_sky() {
        let (manager, workers) = load_disk_chunk(Dimension::overworld(), block_light_only);
        let chunk = manager.get(ChunkPos::new(0, 0)).expect("loaded");
        for y in [-60, 0, 100, 300] {
            assert_eq!(
                crate::lighting::light_level(chunk, BlockPos::new(1, y, 2), true),
                15,
                "y {y}"
            );
        }
        workers.shutdown();
        let (manager, workers) = load_disk_chunk(Dimension::nether(), block_light_only);
        let chunk = manager.get(ChunkPos::new(0, 0)).expect("loaded");
        assert!(chunk.light.sky.iter().all(Option::is_none));
        workers.shutdown();
    }

    #[test]
    fn ticket_loads_chunk_and_release_unloads_after_delay() {
        let (mut manager, workers, store) = setup();
        let pos = ChunkPos::new(1, 2);
        manager.add_ticket(pos, Priority(1), &workers);
        assert!(manager.is_pending(pos));
        assert_eq!(drain(&mut manager, &workers, 1), vec![pos]);
        assert!(manager.is_loaded(pos));
        manager.remove_ticket(pos);
        assert!(manager.tick(true).is_empty());
        assert!(manager.tick(true).is_empty());
        assert!(manager.is_loaded(pos));
        assert_eq!(manager.tick(true), [pos]);
        assert!(manager.is_loaded(pos));
        assert!(manager.unload(pos, true, &workers));
        assert!(!manager.is_loaded(pos));
        assert!(!manager.unload(pos, true, &workers));
        let deadline = Instant::now() + Duration::from_secs(10);
        while store.saved.lock().map(|s| s.is_empty()).unwrap_or(true) && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            store.saved.lock().map(|s| s.clone()).unwrap_or_default(),
            vec![pos]
        );
        workers.shutdown();
    }

    #[test]
    fn a_timed_ticket_simulates_then_lapses_unless_refreshed() {
        let (mut manager, workers, _store) = setup();
        let pos = ChunkPos::new(7, 7);
        manager.hold_timed(pos, 5, true, &workers);
        assert!(manager.is_held(pos));
        assert_eq!(drain(&mut manager, &workers, 1), vec![pos]);
        assert!(manager.simulates(pos));
        assert_eq!(manager.simulated_chunks(), vec![pos]);
        for _ in 0..3 {
            manager.tick(true);
        }
        manager.hold_timed(pos, 5, true, &workers);
        for _ in 0..3 {
            manager.tick(true);
        }
        assert!(manager.is_held(pos));
        for _ in 0..3 {
            manager.tick(true);
        }
        assert!(!manager.is_held(pos));
        assert!(!manager.simulates(pos));
        workers.shutdown();
    }

    #[test]
    fn a_timed_ticket_does_not_expire_while_ticks_skip_the_purge() {
        let (mut manager, workers, _store) = setup();
        let pos = ChunkPos::new(7, 7);
        manager.hold_timed(pos, 5, true, &workers);
        for _ in 0..20 {
            manager.tick(false);
        }
        assert!(manager.is_held(pos));
        for _ in 0..4 {
            manager.tick(true);
        }
        assert!(manager.is_held(pos));
        manager.tick(true);
        assert!(!manager.is_held(pos));
        workers.shutdown();
    }

    #[test]
    fn a_timed_ticket_expires_on_the_fifth_purging_tick() {
        let (mut manager, workers, _store) = setup();
        let pos = ChunkPos::new(7, 7);
        manager.hold_timed(pos, 5, true, &workers);
        for _ in 0..4 {
            manager.tick(true);
        }
        assert!(manager.is_held(pos));
        manager.tick(true);
        assert!(!manager.is_held(pos));
        workers.shutdown();
    }

    #[test]
    fn a_forced_chunk_keeps_its_ticket_until_it_is_released() {
        let (mut manager, workers, _store) = setup();
        let pos = ChunkPos::new(-3, 4);
        assert!(manager.set_forced(pos, true, &workers));
        assert!(!manager.set_forced(pos, true, &workers));
        assert!(manager.is_forced(pos));
        assert_eq!(drain(&mut manager, &workers, 1), vec![pos]);
        for _ in 0..20 {
            assert!(manager.tick(true).is_empty());
        }
        assert!(manager.is_loaded(pos));
        assert!(manager.set_forced(pos, false, &workers));
        assert!(!manager.set_forced(pos, false, &workers));
        assert!(!manager.is_forced(pos));
        workers.shutdown();
    }

    #[test]
    fn forced_chunks_list_in_the_vanilla_long_order() {
        let (mut manager, workers, _store) = setup();
        for (x, z) in [(5, 1), (-1, 1), (0, 0), (2, -1)] {
            manager.set_forced(ChunkPos::new(x, z), true, &workers);
        }
        let listed: Vec<(i32, i32)> = manager
            .forced_chunks()
            .into_iter()
            .map(|pos| (pos.x, pos.z))
            .collect();
        assert_eq!(listed, [(2, -1), (0, 0), (5, 1), (-1, 1)]);
        workers.shutdown();
    }

    struct BellStore {
        bell: BlockPos,
    }

    impl ChunkStore for BellStore {
        fn load(&self, _: &Identifier, pos: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            Ok((pos == self.bell.chunk()).then(|| {
                let mut chunk = ChunkColumn::empty(pos, Dimension::overworld().height, BiomeId(0));
                chunk.set_block(self.bell, rspigot_blocks::BlockKind::Bell.default_state());
                chunk
            }))
        }

        fn save(&self, _: &Identifier, _: &ChunkColumn) -> Result<(), StoreError> {
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl crate::ports::EntityStore for BellStore {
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

    #[test]
    fn points_of_interest_follow_the_loaded_chunks_and_their_block_changes() {
        let bell = BlockPos::new(4, 64, 4);
        let workers =
            ChunkWorkers::spawn(1, Arc::new(BellStore { bell }), Arc::new(EmptyGenerator));
        let mut manager = ChunkManager::new(
            Arc::new(Dimension::overworld()),
            ChunkManagerConfig {
                unload_delay_ticks: 3,
                autosave_interval_ticks: 0,
            },
        );
        assert_eq!(manager.poi().record_count(), 0);
        manager.add_ticket(bell.chunk(), Priority(1), &workers);
        drain(&mut manager, &workers, 1);
        assert_eq!(
            manager.poi().type_at(bell),
            Some(rspigot_domain::poi::PoiType::Meeting)
        );
        let lectern = BlockPos::new(5, 64, 4);
        manager.set_block(lectern, rspigot_blocks::BlockKind::Lectern.default_state());
        assert_eq!(
            manager.poi().type_at(lectern),
            Some(rspigot_domain::poi::PoiType::Librarian)
        );
        manager.set_block(lectern, BlockStateId::AIR);
        assert_eq!(manager.poi().type_at(lectern), None);
        manager.set_block(bell, BlockStateId::AIR);
        assert_eq!(manager.poi().record_count(), 0);
        manager.set_block(bell, rspigot_blocks::BlockKind::Bell.default_state());
        assert_eq!(manager.poi().record_count(), 1);
        manager.remove_ticket(bell.chunk());
        (0..3).for_each(|_| {
            manager.tick(true);
        });
        assert!(manager.unload(bell.chunk(), false, &workers));
        assert_eq!(manager.poi().record_count(), 0);
        workers.shutdown();
    }

    #[test]
    fn re_adding_ticket_before_delay_keeps_chunk() {
        let (mut manager, workers, _) = setup();
        let pos = ChunkPos::new(0, 0);
        manager.add_ticket(pos, Priority(1), &workers);
        drain(&mut manager, &workers, 1);
        manager.remove_ticket(pos);
        manager.tick(true);
        manager.add_ticket(pos, Priority(1), &workers);
        for _ in 0..10 {
            assert!(manager.tick(true).is_empty());
        }
        assert!(!manager.unload_due(pos));
        assert!(!manager.unload(pos, true, &workers));
        assert!(manager.is_loaded(pos));
        workers.shutdown();
    }

    #[test]
    fn an_unload_without_a_save_drops_the_changes_of_its_chunk() {
        let (mut manager, workers, store) = setup();
        let pos = ChunkPos::new(3, 4);
        manager.add_ticket(pos, Priority(1), &workers);
        drain(&mut manager, &workers, 1);
        manager.remove_ticket(pos);
        let due = (0..3).flat_map(|_| manager.tick(true)).collect::<Vec<_>>();
        assert_eq!(due, [pos]);
        assert!(manager.unload(pos, false, &workers));
        assert_eq!(manager.take_events().unloaded, [pos]);
        std::thread::sleep(Duration::from_millis(50));
        assert!(store.saved.lock().map(|s| s.is_empty()).unwrap_or(false));
        workers.shutdown();
    }

    #[test]
    fn released_pending_chunk_is_cancelled() {
        let (mut manager, workers, _) = setup();
        let pos = ChunkPos::new(5, 5);
        manager.add_ticket(pos, Priority(1), &workers);
        manager.remove_ticket(pos);
        assert!(!manager.is_pending(pos));
        assert_eq!(manager.stats().cancelled, 1);
        std::thread::sleep(Duration::from_millis(50));
        while let Ok(result) = workers.results().try_recv() {
            assert_eq!(manager.accept(result), None);
        }
        assert!(!manager.is_loaded(pos));
        workers.shutdown();
    }

    #[test]
    fn light_crosses_chunk_borders_when_a_neighbour_loads_and_when_a_source_goes() {
        let (mut manager, workers, _) = setup();
        let (west, east) = (ChunkPos::new(0, 0), ChunkPos::new(1, 0));
        manager.add_ticket(west, Priority(1), &workers);
        drain(&mut manager, &workers, 1);
        let torch = BlockPos::new(15, 64, 8);
        manager.set_block(torch, rspigot_blocks::Torch::DEFAULT_STATE);
        manager.relight();
        manager.add_ticket(east, Priority(1), &workers);
        drain(&mut manager, &workers, 1);
        let beyond = BlockPos::new(17, 64, 8);
        let level = |manager: &ChunkManager| {
            manager
                .get(east)
                .map(|chunk| crate::lighting::light_level(chunk, beyond, false))
        };
        assert_eq!(level(&manager), Some(0));
        let done = manager.relight_chunks();
        assert!(done.contains(east));
        assert_eq!(level(&manager), Some(12));
        manager.set_block(torch, BlockStateId::AIR);
        let done = manager.relight_chunks();
        assert!(done.contains(east));
        assert_eq!(level(&manager), Some(0));
        workers.shutdown();
    }

    #[test]
    fn block_changes_relight_their_chunk_once_per_call() {
        let (mut manager, workers, _) = setup();
        let pos = ChunkPos::new(0, 0);
        manager.add_ticket(pos, Priority(1), &workers);
        drain(&mut manager, &workers, 1);
        let lit = |manager: &ChunkManager, y| {
            manager
                .get(pos)
                .map(|chunk| crate::lighting::light_level(chunk, BlockPos::new(1, y, 1), true))
        };
        assert_eq!(lit(&manager, 9), Some(15));
        manager.set_block(BlockPos::new(1, 10, 1), BlockStateId(1));
        assert_eq!(manager.relight(), 1);
        assert_eq!(lit(&manager, 9), Some(14));
        assert_eq!(manager.relight(), 0);
        manager.set_block(BlockPos::new(1, 10, 1), BlockStateId(1));
        assert_eq!(manager.relight(), 0);
        workers.shutdown();
    }

    #[test]
    fn set_block_marks_chunk_dirty_and_copies_on_write() {
        let (mut manager, workers, _) = setup();
        let pos = ChunkPos::new(0, 0);
        manager.add_ticket(pos, Priority(1), &workers);
        drain(&mut manager, &workers, 1);
        let snapshot = manager.get(pos).map(Arc::clone);
        manager.set_block(BlockPos::new(1, 10, 1), BlockStateId(1));
        assert_eq!(
            manager.block(BlockPos::new(1, 10, 1)),
            Some(BlockStateId(1))
        );
        assert_eq!(
            snapshot.and_then(|s| s.block(BlockPos::new(1, 10, 1))),
            Some(BlockStateId::AIR)
        );
        workers.shutdown();
    }

    mod reload_before_save {
        use std::sync::atomic::{AtomicBool, AtomicU32};

        use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
        use rspigot_domain::poi::PoiType;

        use super::*;

        const SPOT: BlockPos = BlockPos::new(1, 64, 1);
        const WAIT: Duration = Duration::from_secs(10);

        struct OrderedStore {
            chunks: Mutex<FxHashMap<ChunkPos, ChunkColumn>>,
            pois: Mutex<FxHashMap<ChunkPos, PoiChunkData>>,
            loads: AtomicU32,
            failing: AtomicBool,
            armed: AtomicBool,
            gate: Receiver<()>,
            started: Sender<()>,
        }

        struct Gate {
            release: Sender<()>,
            started: Receiver<()>,
        }

        impl OrderedStore {
            fn new() -> (Arc<Self>, Gate) {
                let (release, gate) = bounded(1);
                let (started, seen) = unbounded();
                let store = Arc::new(Self {
                    chunks: Mutex::default(),
                    pois: Mutex::default(),
                    loads: AtomicU32::new(0),
                    failing: AtomicBool::new(false),
                    armed: AtomicBool::new(false),
                    gate,
                    started,
                });
                (
                    store,
                    Gate {
                        release,
                        started: seen,
                    },
                )
            }

            fn stored_block(&self, pos: ChunkPos, at: BlockPos) -> Option<BlockStateId> {
                self.chunks
                    .lock()
                    .ok()?
                    .get(&pos)
                    .and_then(|chunk| chunk.block(at))
            }
        }

        impl ChunkStore for OrderedStore {
            fn load(
                &self,
                _: &Identifier,
                pos: ChunkPos,
            ) -> Result<Option<ChunkColumn>, StoreError> {
                self.loads.fetch_add(1, Ordering::SeqCst);
                Ok(self.chunks.lock().expect("lock").get(&pos).cloned())
            }

            fn save(&self, _: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
                if self.failing.load(Ordering::SeqCst) {
                    return Err(StoreError::Corrupt {
                        pos: chunk.pos(),
                        reason: "test".to_owned(),
                    });
                }
                self.chunks
                    .lock()
                    .expect("lock")
                    .insert(chunk.pos(), chunk.clone());
                Ok(())
            }

            fn flush(&self) -> Result<(), StoreError> {
                if self.armed.swap(false, Ordering::SeqCst) {
                    let _ = self.started.send(());
                    let _ = self.gate.recv_timeout(WAIT);
                }
                Ok(())
            }
        }

        impl crate::ports::EntityStore for OrderedStore {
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

            fn load_poi(
                &self,
                _: &Identifier,
                pos: ChunkPos,
            ) -> Result<Option<PoiChunkData>, StoreError> {
                Ok(self.pois.lock().expect("lock").get(&pos).cloned())
            }

            fn save_poi(
                &self,
                _: &Identifier,
                pos: ChunkPos,
                data: &PoiChunkData,
            ) -> Result<(), StoreError> {
                self.pois.lock().expect("lock").insert(pos, data.clone());
                Ok(())
            }
        }

        struct CountingGenerator(Arc<AtomicU32>);

        impl ChunkGenerator for CountingGenerator {
            fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
                self.0.fetch_add(1, Ordering::SeqCst);
                ChunkColumn::empty(pos, dimension.height, BiomeId(0))
            }

            fn spawn_point(&self, _: &Dimension) -> Vec3 {
                Vec3::ZERO
            }
        }

        fn hold(workers: &ChunkWorkers, store: &OrderedStore, gate: &Gate) {
            store.armed.store(true, Ordering::SeqCst);
            workers.submit(Priority::URGENT, ChunkJob::Sync(unbounded().0));
            gate.started.recv_timeout(WAIT).expect("worker held");
        }

        struct Fixture {
            manager: ChunkManager,
            workers: ChunkWorkers,
            store: Arc<OrderedStore>,
            gate: Gate,
            generated: Arc<AtomicU32>,
        }

        fn fixture() -> Fixture {
            let (store, gate) = OrderedStore::new();
            let generated = Arc::new(AtomicU32::new(0));
            let workers = ChunkWorkers::spawn(
                1,
                Arc::clone(&store),
                Arc::new(CountingGenerator(Arc::clone(&generated))),
            );
            let manager = ChunkManager::new(
                Arc::new(Dimension::overworld()),
                ChunkManagerConfig {
                    unload_delay_ticks: 3,
                    autosave_interval_ticks: 0,
                },
            );
            Fixture {
                manager,
                workers,
                store,
                gate,
                generated,
            }
        }

        impl Fixture {
            fn hold_worker(&self) {
                hold(&self.workers, &self.store, &self.gate);
            }

            fn release_worker(&self) {
                self.gate.release.send(()).expect("release");
            }

            fn settle(&mut self) {
                assert!(self.workers.flush_blocking(WAIT));
                while let Ok(result) = self.workers.results().try_recv() {
                    self.manager.accept(result);
                }
            }

            fn load(&mut self, pos: ChunkPos) {
                self.manager.add_ticket(pos, Priority(1), &self.workers);
                assert_eq!(drain(&mut self.manager, &self.workers, 1), vec![pos]);
            }

            fn unload(&mut self, pos: ChunkPos) {
                self.manager.remove_ticket(pos);
                (0..3).for_each(|_| {
                    self.manager.tick(true);
                });
                assert!(self.manager.unload(pos, true, &self.workers));
            }

            fn stone(&mut self) -> BlockStateId {
                let stone = rspigot_blocks::BlockKind::Stone.default_state();
                self.manager.set_block(SPOT, stone);
                stone
            }
        }

        #[test]
        fn a_chunk_reloaded_before_its_save_has_the_block_set_before_unloading() {
            let mut f = fixture();
            let pos = SPOT.chunk();
            f.load(pos);
            let stone = f.stone();
            f.hold_worker();
            f.unload(pos);
            f.manager.add_ticket(pos, Priority(1), &f.workers);
            f.release_worker();
            assert_eq!(drain(&mut f.manager, &f.workers, 1), vec![pos]);
            assert_eq!(f.manager.block(SPOT), Some(stone));
            assert_eq!(f.store.loads.load(Ordering::SeqCst), 1);
            f.settle();
            f.workers.shutdown();
        }

        #[test]
        fn a_poi_reloaded_before_its_save_is_still_there() {
            let mut f = fixture();
            let pos = SPOT.chunk();
            f.load(pos);
            assert!(f.manager.poi_mut().add(SPOT, PoiType::Lodestone));
            f.hold_worker();
            f.unload(pos);
            f.manager.add_ticket(pos, Priority(1), &f.workers);
            f.release_worker();
            assert_eq!(drain(&mut f.manager, &f.workers, 1), vec![pos]);
            assert_eq!(f.manager.poi().type_at(SPOT), Some(PoiType::Lodestone));
            f.settle();
            f.workers.shutdown();
        }

        #[test]
        fn a_never_written_chunk_reloaded_before_its_save_is_not_generated_again() {
            let mut f = fixture();
            let pos = SPOT.chunk();
            f.load(pos);
            assert_eq!(f.generated.load(Ordering::SeqCst), 1);
            let stone = f.stone();
            f.hold_worker();
            f.unload(pos);
            f.manager.add_ticket(pos, Priority(1), &f.workers);
            f.release_worker();
            assert_eq!(drain(&mut f.manager, &f.workers, 1), vec![pos]);
            assert_eq!(f.generated.load(Ordering::SeqCst), 1);
            assert_eq!(f.manager.block(SPOT), Some(stone));
            f.settle();
            f.workers.shutdown();
        }

        #[test]
        fn an_autosaved_chunk_unloaded_clean_and_reloaded_before_the_save_is_current() {
            let mut f = fixture();
            let pos = SPOT.chunk();
            f.load(pos);
            f.settle();
            f.manager.save_dirty(&f.workers);
            f.settle();
            let stone = f.stone();
            f.hold_worker();
            assert_eq!(f.manager.save_dirty(&f.workers), 1);
            f.unload(pos);
            f.manager.add_ticket(pos, Priority(1), &f.workers);
            f.release_worker();
            assert_eq!(drain(&mut f.manager, &f.workers, 1), vec![pos]);
            assert_eq!(f.manager.block(SPOT), Some(stone));
            f.settle();
            f.workers.shutdown();
        }

        fn chunk_with_time(time: i64) -> Arc<ChunkColumn> {
            let mut chunk = ChunkColumn::empty(
                ChunkPos::new(2, 2),
                Dimension::overworld().height,
                BiomeId(0),
            );
            chunk.inhabited_time = time;
            Arc::new(chunk)
        }

        fn save_job(dimension: &Arc<Dimension>, time: i64, generation: SaveGeneration) -> ChunkJob {
            ChunkJob::Save {
                dimension: Arc::clone(dimension),
                chunk: chunk_with_time(time),
                generation,
            }
        }

        #[test]
        fn a_chunk_save_never_replaces_a_newer_one_on_disk() {
            let mut f = fixture();
            let dimension = Arc::new(Dimension::overworld());
            let older = f.workers.next_save_generation();
            let newer = f.workers.next_save_generation();
            f.hold_worker();
            f.workers
                .submit(Priority(1), save_job(&dimension, 2, newer));
            f.workers
                .submit(Priority(1), save_job(&dimension, 1, older));
            f.release_worker();
            f.settle();
            let stored = f.store.chunks.lock().expect("lock");
            assert_eq!(
                stored.get(&ChunkPos::new(2, 2)).map(|c| c.inhabited_time),
                Some(2)
            );
            drop(stored);
            f.workers.shutdown();
        }

        #[test]
        fn a_poi_save_never_replaces_a_newer_one_on_disk() {
            let mut f = fixture();
            let dimension = Arc::new(Dimension::overworld());
            let pos = ChunkPos::new(2, 2);
            let mut poi = PoiManager::new(dimension.height);
            poi.add(BlockPos::new(33, 64, 33), PoiType::Lodestone);
            let full = Arc::new(poi.export_chunk(pos));
            let empty = Arc::new(PoiChunkData::default());
            let older = f.workers.next_save_generation();
            let newer = f.workers.next_save_generation();
            f.hold_worker();
            for (data, generation) in [(&full, newer), (&empty, older)] {
                f.workers.submit(
                    Priority(1),
                    ChunkJob::SavePoi {
                        dimension: Arc::clone(&dimension),
                        pos,
                        data: Arc::clone(data),
                        generation,
                    },
                );
            }
            f.release_worker();
            f.settle();
            assert_eq!(f.store.pois.lock().expect("lock").get(&pos), Some(&*full));
            f.workers.shutdown();
        }

        #[test]
        fn the_write_order_tables_are_empty_once_the_saves_have_run() {
            let mut f = fixture();
            let dimension = Arc::new(Dimension::overworld());
            f.hold_worker();
            for x in 0..64 {
                let pos = ChunkPos::new(x, x);
                f.workers.submit(
                    Priority(1),
                    ChunkJob::Save {
                        dimension: Arc::clone(&dimension),
                        chunk: Arc::new(ChunkColumn::empty(pos, dimension.height, BiomeId(0))),
                        generation: f.workers.next_save_generation(),
                    },
                );
                f.workers.submit(
                    Priority(1),
                    ChunkJob::SavePoi {
                        dimension: Arc::clone(&dimension),
                        pos,
                        data: Arc::new(PoiChunkData::default()),
                        generation: f.workers.next_save_generation(),
                    },
                );
            }
            assert!(!f.workers.write_tables_empty());
            f.release_worker();
            f.settle();
            assert!(f.workers.write_tables_empty());
            f.workers.shutdown();
        }

        #[test]
        fn two_lanes_with_the_same_key_and_position_do_not_order_each_other() {
            let (store_a, gate_a) = OrderedStore::new();
            let (store_b, _gate_b) = OrderedStore::new();
            let pool = crate::chunks::ChunkPool::new(1);
            let lane_a = pool.attach(Arc::clone(&store_a), Arc::new(EmptyGenerator));
            let lane_b = pool.attach(Arc::clone(&store_b), Arc::new(EmptyGenerator));
            let dimension = Arc::new(Dimension::overworld());
            hold(&lane_a, &store_a, &gate_a);
            let lower = lane_a.next_save_generation();
            let higher = lane_a.next_save_generation();
            lane_a.submit(Priority(1), save_job(&dimension, 2, higher));
            lane_b.submit(Priority(1), save_job(&dimension, 1, lower));
            gate_a.release.send(()).expect("release");
            assert!(lane_a.flush_blocking(WAIT));
            assert!(lane_b.flush_blocking(WAIT));
            let written = |store: &OrderedStore| {
                store
                    .chunks
                    .lock()
                    .expect("lock")
                    .get(&ChunkPos::new(2, 2))
                    .map(|c| c.inhabited_time)
            };
            assert_eq!(written(&store_a), Some(2));
            assert_eq!(written(&store_b), Some(1));
            lane_a.shutdown();
            lane_b.shutdown();
        }

        #[test]
        fn confirmed_saves_leave_no_held_snapshot() {
            let mut f = fixture();
            let pos = SPOT.chunk();
            f.load(pos);
            f.stone();
            assert!(f.manager.poi_mut().add(SPOT, PoiType::Lodestone));
            f.manager.save_dirty(&f.workers);
            f.unload(pos);
            assert!(!f.manager.held_chunks.is_empty());
            f.settle();
            assert!(f.manager.held_chunks.is_empty());
            assert!(f.manager.held_pois.is_empty());
            f.workers.shutdown();
        }

        #[test]
        fn a_chunk_restored_after_a_failed_save_is_saved_again_on_its_next_unload() {
            let mut f = fixture();
            let pos = SPOT.chunk();
            f.load(pos);
            let stone = f.stone();
            f.store.failing.store(true, Ordering::SeqCst);
            f.unload(pos);
            f.settle();
            assert!(f.store.stored_block(pos, SPOT).is_none());
            f.store.failing.store(false, Ordering::SeqCst);
            f.load(pos);
            assert_eq!(f.manager.block(SPOT), Some(stone));
            assert_eq!(f.store.loads.load(Ordering::SeqCst), 1);
            f.unload(pos);
            f.settle();
            assert_eq!(f.store.stored_block(pos, SPOT), Some(stone));
            assert!(f.manager.held_chunks.is_empty());
            f.workers.shutdown();
        }
    }
}
