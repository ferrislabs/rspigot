use rspigot_blocks::{BlockKind, Face};
use rspigot_domain::chunk::{BlockEntity, BlockMeta, ChunkColumn};
use rspigot_domain::{BlockPos, BlockStateId, ChunkPos, Identifier};
use rspigot_nbt::{Compound, Tag};
use rustc_hash::FxHashMap;

use super::face_code;
use super::piston::Moving;
use crate::ports::ClientLink;
use crate::server::Server;

const ENTITY: &str = "minecraft:piston";
const STATE_KEY: &str = "blockState";
const FACING_KEY: &str = "facing";
const PROGRESS_KEY: &str = "progress";
const EXTENDING_KEY: &str = "extending";
const SOURCE_KEY: &str = "source";
const NAME_KEY: &str = "Name";
const PROPERTIES_KEY: &str = "Properties";
const SECTION_SIZE: usize = 16;
const ORPHAN_DELAY: u64 = 1;

fn state_to_nbt(state: BlockStateId) -> Compound {
    let name = state.kind().map_or("minecraft:air", BlockKind::name);
    let mut out = Compound::new().with(NAME_KEY, name);
    let properties: Compound = state
        .properties()
        .map(|(key, value)| (key.to_owned(), Tag::String(value.to_owned())))
        .collect();
    if !properties.is_empty() {
        out.insert(PROPERTIES_KEY, properties);
    }
    out
}

fn state_from_nbt(data: &Compound) -> BlockStateId {
    let Some(kind) = data.get_str(NAME_KEY).and_then(BlockKind::from_name) else {
        return BlockStateId::AIR;
    };
    let mut state = kind.default_state();
    if let Some(properties) = data.get_compound(PROPERTIES_KEY) {
        for (name, value) in properties.iter() {
            if let Some(next) = value
                .as_str()
                .and_then(|value| state.with_property(name, value))
            {
                state = next;
            }
        }
    }
    state
}

fn face_from_code(code: i32) -> Face {
    Face::ALL
        .into_iter()
        .find(|face| i32::from(face_code(*face)) == code)
        .unwrap_or(Face::Down)
}

pub(super) fn encode(moving: &Moving) -> Compound {
    Compound::new()
        .with(STATE_KEY, state_to_nbt(moving.state))
        .with(FACING_KEY, Tag::Byte(face_code(moving.direction) as i8))
        .with(PROGRESS_KEY, Tag::Float(moving.progress))
        .with(EXTENDING_KEY, moving.extending)
        .with(SOURCE_KEY, moving.source)
}

pub(super) fn decode(data: &Compound, created: u64) -> Moving {
    Moving {
        state: data
            .get_compound(STATE_KEY)
            .map_or(BlockStateId::AIR, state_from_nbt),
        direction: face_from_code(data.get_i32(FACING_KEY).unwrap_or(0)),
        extending: data.get_bool(EXTENDING_KEY).unwrap_or(false),
        source: data.get_bool(SOURCE_KEY).unwrap_or(false),
        created,
        progress: data.get_f64(PROGRESS_KEY).unwrap_or(0.0) as f32,
        meta: BlockMeta::default(),
    }
}

fn moving_piston_blocks(chunk: &ChunkColumn) -> Vec<BlockPos> {
    let min_y = chunk.height().min_y;
    let mut found = Vec::new();
    for (index, section) in chunk.sections().iter().enumerate() {
        let holds = section
            .blocks()
            .palette()
            .iter()
            .any(|state| state.kind() == Some(BlockKind::MovingPiston));
        if !holds {
            continue;
        }
        for y in 0..SECTION_SIZE {
            for z in 0..SECTION_SIZE {
                for x in 0..SECTION_SIZE {
                    if section.block(x, y, z).kind() != Some(BlockKind::MovingPiston) {
                        continue;
                    }
                    found.push(BlockPos::new(
                        chunk.pos().min_block_x() + x as i32,
                        min_y + (index * SECTION_SIZE + y) as i32,
                        chunk.pos().min_block_z() + z as i32,
                    ));
                }
            }
        }
    }
    found
}

impl<L: ClientLink> Server<L> {
    fn write_moving_blocks(&mut self, pos: ChunkPos, moving: &FxHashMap<BlockPos, Moving>) {
        let Some(column) = self.world.chunks.get(pos) else {
            return;
        };
        let changed: Vec<(BlockPos, Compound)> = moving
            .iter()
            .filter(|(at, _)| at.chunk() == pos)
            .map(|(at, entry)| (*at, encode(entry)))
            .filter(|(at, data)| {
                column
                    .block_entity(*at)
                    .is_none_or(|existing| existing.data != *data)
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        let Some(column) = self.world.chunks.chunk_mut(pos) else {
            return;
        };
        for (at, data) in changed {
            column.set_block_entity(BlockEntity {
                pos: at,
                kind: Identifier::minecraft("piston"),
                data,
            });
        }
    }

    pub(crate) fn store_moving_blocks(&mut self) {
        if self.falls.redstone.moving.is_empty() {
            return;
        }
        let mut chunks: Vec<ChunkPos> = self
            .falls
            .redstone
            .moving
            .keys()
            .map(|at| at.chunk())
            .collect();
        chunks.sort();
        chunks.dedup();
        let moving = std::mem::take(&mut self.falls.redstone.moving);
        for pos in chunks {
            if self.world.chunks.is_loaded(pos) && !self.world.chunks.load_unhandled(pos) {
                self.write_moving_blocks(pos, &moving);
            }
        }
        self.falls.redstone.moving = moving;
    }

    pub(crate) fn unload_moving_blocks(&mut self, pos: ChunkPos) {
        let mut leaving = FxHashMap::default();
        self.falls.redstone.moving.retain(|at, entry| {
            if at.chunk() != pos {
                return true;
            }
            leaving.insert(*at, entry.clone());
            false
        });
        if !leaving.is_empty() {
            self.write_moving_blocks(pos, &leaving);
        }
    }

    pub(crate) fn restore_moving_blocks(&mut self, pos: ChunkPos) {
        let Some(column) = self.world.chunks.get(pos) else {
            return;
        };
        let now = self.current_tick();
        let saved: Vec<(BlockPos, Moving)> = column
            .block_entities
            .iter()
            .filter(|entity| entity.kind.as_str() == ENTITY)
            .map(|entity| (entity.pos, decode(&entity.data, now)))
            .collect();
        let orphans: Vec<BlockPos> = moving_piston_blocks(column)
            .into_iter()
            .filter(|at| saved.iter().all(|(known, _)| known != at))
            .collect();
        if !saved.is_empty()
            && let Some(column) = self.world.chunks.chunk_mut(pos)
        {
            for (at, _) in &saved {
                column.remove_block_entity(*at);
            }
        }
        for (at, entry) in saved {
            if self.block_or_air(at).kind() == Some(BlockKind::MovingPiston) {
                self.falls.redstone.moving.insert(at, entry);
                self.schedule_moving(at);
            }
        }
        for at in orphans {
            if !self.falls.redstone.moving.contains_key(&at) {
                self.schedule_moving(at);
            }
        }
    }

    fn schedule_moving(&mut self, at: BlockPos) {
        if !self.has_scheduled(at, BlockKind::MovingPiston) {
            self.schedule(at, BlockKind::MovingPiston, ORPHAN_DELAY);
        }
    }

    pub(crate) fn forget_moving_entity(&mut self, at: BlockPos) {
        let present = self
            .world
            .chunks
            .get(at.chunk())
            .is_some_and(|column| column.block_entity(at).is_some_and(is_piston));
        if present && let Some(column) = self.world.chunks.chunk_mut(at.chunk()) {
            column.remove_block_entity(at);
        }
    }
}

fn is_piston(entity: &BlockEntity) -> bool {
    entity.kind.as_str() == ENTITY
}
