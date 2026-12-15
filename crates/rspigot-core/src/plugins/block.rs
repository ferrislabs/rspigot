use rspigot_blocks::BlockKind;
use rspigot_domain::{BlockPos, BlockStateId};

use crate::plugins::resolve::{block_kind, within};
use crate::plugins::{BlockOrder, BlockPlacement, BlockSnapshot, BlockState};
use crate::ports::ClientLink;
use crate::server::Server;

impl<L: ClientLink> Server<L> {
    pub(super) fn apply_block_order(&mut self, connection: u64, pos: BlockPos, order: BlockOrder) {
        let name = order.name();
        if let Err(reason) = self.block_order(pos, order) {
            self.warn_plugin(connection, name, reason);
        }
    }

    fn block_order(&mut self, pos: BlockPos, order: BlockOrder) -> Result<(), String> {
        let height = self.world.dimension.height;
        within("y", pos.y, height.min_y..=height.max_y())?;
        if self.world.chunks.block(pos).is_none() {
            return Err("the chunk is not loaded".to_owned());
        }
        match order {
            BlockOrder::Set(key) => {
                let state = block_kind(&key)?.default_state();
                self.set_block(pos, state);
            }
            BlockOrder::SetWith { kind, properties } => {
                let state = state_with(&kind, &properties)?;
                self.set_block(pos, state);
            }
            BlockOrder::BreakNaturally => {
                self.break_block_naturally(pos);
            }
            BlockOrder::Meta(order) => {
                self.block_meta_change(pos, order).map_err(|e| e.reason)?;
            }
            BlockOrder::SetData(properties) => {
                let current = self.world.chunks.block(pos).unwrap_or_default();
                let state = merged_state(current, &properties)?;
                if state != current {
                    self.set_block(pos, state);
                }
            }
            BlockOrder::Tile(edit) => self.apply_tile(pos, edit)?,
            BlockOrder::SetLootTable { table, seed } => {
                self.set_block_loot_table(pos, table, seed)?;
            }
            BlockOrder::SetBiome(biome) => self.set_block_biome(pos, &biome)?,
            BlockOrder::Pdc(change) => self
                .pdc_change(crate::plugins::PdcHolder::Block(pos), change)
                .map_err(|error| error.reason)?,
        }
        Ok(())
    }

    pub(super) fn apply_placements(&mut self, placements: &[BlockPlacement]) -> Result<(), String> {
        let height = self.world.dimension.height;
        let mut failed = 0usize;
        let mut first = String::new();
        let mut last: Option<(&BlockPlacement, BlockStateId)> = None;
        for placement in placements {
            let outcome =
                within("y", placement.pos.y, height.min_y..=height.max_y()).and_then(|()| {
                    if self.world.chunks.block(placement.pos).is_none() {
                        return Err("the chunk is not loaded".to_owned());
                    }
                    match last {
                        Some((known, state))
                            if known.kind == placement.kind
                                && known.properties == placement.properties =>
                        {
                            Ok(state)
                        }
                        _ => state_with(&placement.kind, &placement.properties),
                    }
                });
            match outcome {
                Ok(state) => {
                    last = Some((placement, state));
                    self.set_block(placement.pos, state);
                }
                Err(reason) => {
                    if failed == 0 {
                        first = reason;
                    }
                    failed += 1;
                }
            }
        }
        match failed {
            0 => Ok(()),
            1 => Err(first),
            _ => Err(format!("{failed} blocks were refused, the first: {first}")),
        }
    }

    pub(super) fn block_state(&self, pos: BlockPos) -> Option<BlockState> {
        let state = self.world.chunks.block(pos)?;
        state.kind()?;
        Some(data_of(state))
    }
}

pub(crate) fn data_of(state: BlockStateId) -> BlockState {
    BlockState {
        kind: material_of(state).to_owned(),
        properties: state
            .properties()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
    }
}

pub(crate) fn block_state_of(data: &BlockState) -> Option<BlockStateId> {
    state_with(&data.kind, &data.properties).ok()
}

pub(crate) fn material_of(state: BlockStateId) -> &'static str {
    state.kind().map_or("minecraft:air", BlockKind::name)
}

pub(crate) fn snapshot_of(pos: BlockPos, state: BlockStateId) -> BlockSnapshot {
    BlockSnapshot {
        pos,
        state: data_of(state),
    }
}

pub(super) fn state_with(
    key: &str,
    properties: &[(String, String)],
) -> Result<BlockStateId, String> {
    let kind = block_kind(key)?;
    let pairs: Vec<(&str, &str)> = properties
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    kind.state_with(&pairs).ok_or_else(|| {
        let asked: Vec<String> = properties
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        format!("{} does not take {}", kind.name(), asked.join(","))
    })
}

fn merged_state(
    current: BlockStateId,
    properties: &[(String, String)],
) -> Result<BlockStateId, String> {
    let kind = current.kind().map_or("minecraft:air", BlockKind::name);
    let mut state = current;
    for (name, value) in properties {
        state = state
            .with_property(name, value)
            .ok_or_else(|| format!("{kind} does not take {name}={value}"))?;
    }
    Ok(state)
}
