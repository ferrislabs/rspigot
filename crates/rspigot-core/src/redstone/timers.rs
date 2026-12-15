use rspigot_blocks::BlockKind;
use rspigot_domain::chunk::BlockEntity;
use rspigot_domain::{BlockPos, ChunkPos, Identifier};
use rspigot_nbt::Compound;
use rustc_hash::FxHashMap;

use super::hopper::Clock;
use crate::ports::ClientLink;
use crate::server::Server;
use crate::signal::flag;

const HOPPER_ENTITY: &str = "hopper";
const HOPPER_KEY: &str = "TransferCooldown";
const HOPPER_IDLE: i32 = -1;
const CRAFTER_ENTITY: &str = "crafter";
const CRAFTER_KEY: &str = "crafting_ticks_remaining";
const CRAFTER_IDLE: i32 = 0;

fn hopper_value(clock: &Clock) -> i32 {
    if clock.cooldown > 0 {
        clock.cooldown
    } else {
        HOPPER_IDLE
    }
}

impl<L: ClientLink> Server<L> {
    fn write_timer(
        &mut self,
        at: BlockPos,
        entity: &'static str,
        key: &'static str,
        value: i32,
        idle: i32,
    ) {
        let Some(column) = self.world.chunks.get(at.chunk()) else {
            return;
        };
        let existing = column.block_entity(at);
        let current = existing
            .and_then(|found| found.data.get_i32(key))
            .unwrap_or(idle);
        if current == value {
            return;
        }
        let mut data = existing.map_or_else(Compound::new, |found| found.data.clone());
        data.insert(key, value);
        if let Some(column) = self.world.chunks.chunk_mut(at.chunk()) {
            column.set_block_entity(BlockEntity {
                pos: at,
                kind: Identifier::minecraft(entity),
                data,
            });
        }
    }

    fn pending_crafting(&self) -> FxHashMap<BlockPos, i32> {
        let now = self.current_tick();
        self.falls
            .entries()
            .filter(|(_, _, _, kind)| *kind == BlockKind::Crafter)
            .filter(|(_, _, pos, _)| flag(self.block_or_air(*pos), "crafting"))
            .map(|(due, _, pos, _)| {
                let left = i32::try_from(due.saturating_sub(now)).unwrap_or(i32::MAX);
                (pos, left)
            })
            .collect()
    }

    fn stale_crafting(
        &self,
        chunks: &[ChunkPos],
        pending: &FxHashMap<BlockPos, i32>,
    ) -> Vec<BlockPos> {
        chunks
            .iter()
            .filter_map(|pos| self.world.chunks.get(*pos))
            .flat_map(|column| column.block_entities.iter())
            .filter(|entity| entity.kind.path() == CRAFTER_ENTITY)
            .filter(|entity| {
                entity.data.get_i32(CRAFTER_KEY).unwrap_or(CRAFTER_IDLE) != CRAFTER_IDLE
            })
            .filter(|entity| !pending.contains_key(&entity.pos))
            .map(|entity| entity.pos)
            .collect()
    }

    fn write_hopper_timers(&mut self, clocks: Vec<(BlockPos, i32)>) {
        for (at, value) in clocks {
            if self.block_or_air(at).kind() == Some(BlockKind::Hopper) {
                self.write_timer(at, HOPPER_ENTITY, HOPPER_KEY, value, HOPPER_IDLE);
            }
        }
    }

    fn write_crafter_timers(&mut self, remaining: Vec<(BlockPos, i32)>) {
        for (at, value) in remaining {
            if self.block_or_air(at).kind() == Some(BlockKind::Crafter) {
                self.write_timer(at, CRAFTER_ENTITY, CRAFTER_KEY, value, CRAFTER_IDLE);
            }
        }
    }

    pub(crate) fn store_block_timers(&mut self) {
        let clocks: Vec<(BlockPos, i32)> = self
            .falls
            .redstone
            .hoppers
            .iter()
            .filter(|(at, _)| self.chunk_ready(at.chunk()))
            .map(|(at, clock)| (*at, hopper_value(clock)))
            .collect();
        self.write_hopper_timers(clocks);
        let pending = self.pending_crafting();
        let chunks: Vec<ChunkPos> = self
            .world
            .chunks
            .chunks_with_block_entities(|kind| kind.path() == CRAFTER_ENTITY)
            .into_iter()
            .filter(|pos| self.chunk_ready(*pos))
            .collect();
        let mut remaining: Vec<(BlockPos, i32)> = pending
            .iter()
            .filter(|(at, _)| self.chunk_ready(at.chunk()))
            .map(|(at, left)| (*at, *left))
            .collect();
        remaining.extend(
            self.stale_crafting(&chunks, &pending)
                .into_iter()
                .map(|at| (at, CRAFTER_IDLE)),
        );
        self.write_crafter_timers(remaining);
    }

    fn chunk_ready(&self, pos: ChunkPos) -> bool {
        self.world.chunks.is_loaded(pos) && !self.world.chunks.load_unhandled(pos)
    }

    pub(crate) fn unload_block_timers(&mut self, pos: ChunkPos) {
        let mut leaving = Vec::new();
        self.falls.redstone.hoppers.retain(|at, clock| {
            if at.chunk() != pos {
                return true;
            }
            leaving.push((*at, hopper_value(clock)));
            false
        });
        self.write_hopper_timers(leaving);
        let pending = self.pending_crafting();
        let mut remaining: Vec<(BlockPos, i32)> = pending
            .iter()
            .filter(|(at, _)| at.chunk() == pos)
            .map(|(at, left)| (*at, *left))
            .collect();
        remaining.extend(
            self.stale_crafting(&[pos], &pending)
                .into_iter()
                .map(|at| (at, CRAFTER_IDLE)),
        );
        self.write_crafter_timers(remaining);
    }

    pub(crate) fn restore_block_timers(&mut self, pos: ChunkPos) {
        let Some(column) = self.world.chunks.get(pos) else {
            return;
        };
        let mut hoppers = Vec::new();
        let mut crafters = Vec::new();
        for entity in &column.block_entities {
            match entity.kind.path() {
                HOPPER_ENTITY => {
                    let cooldown = entity.data.get_i32(HOPPER_KEY).unwrap_or(HOPPER_IDLE);
                    if cooldown > 0 {
                        hoppers.push((entity.pos, cooldown));
                    }
                }
                CRAFTER_ENTITY => {
                    let left = entity.data.get_i32(CRAFTER_KEY).unwrap_or(CRAFTER_IDLE);
                    if left > 0 {
                        crafters.push((entity.pos, left));
                    }
                }
                _ => {}
            }
        }
        for (at, cooldown) in hoppers {
            if self.block_or_air(at).kind() == Some(BlockKind::Hopper) {
                self.falls.redstone.hoppers.insert(
                    at,
                    Clock {
                        cooldown,
                        ..Clock::default()
                    },
                );
            }
        }
        for (at, left) in crafters {
            let state = self.block_or_air(at);
            if state.kind() == Some(BlockKind::Crafter)
                && flag(state, "crafting")
                && !self.has_scheduled(at, BlockKind::Crafter)
            {
                self.schedule(at, BlockKind::Crafter, u64::try_from(left).unwrap_or(0));
            }
        }
    }
}
