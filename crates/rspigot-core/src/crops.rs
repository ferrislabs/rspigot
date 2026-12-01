use rspigot_domain::crop;
use rspigot_domain::player::PlayerId;
use rspigot_domain::{BlockPos, BlockStateId, EntityId};
use rspigot_items::ItemKind;

use crate::events::Hand;
use crate::mobs::ServerRandom;
use crate::plugins::events::{BlockGrow, BlockSpread};
use crate::plugins::steps::{GrowStep, SpreadEffects, SpreadStep};
use crate::plugins::{Continuation, EventPayload, Lane, snapshot_of};
use crate::ports::ClientLink;
use crate::server::Server;

pub(crate) const BONE_MEAL_EVENT_DATA: i32 = 15;

pub(crate) fn is_bone_meal(item: rspigot_domain::ItemId) -> bool {
    item == ItemKind::BoneMeal.id()
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn grow_crop(
        &mut self,
        lane: Lane,
        fertilizer: Option<PlayerId>,
        pos: BlockPos,
    ) -> bool {
        let Some(state) = self.world.chunks.block(pos) else {
            return false;
        };
        if !crop::is_valid_bonemeal_target(state) {
            return false;
        }
        let mut random = ServerRandom(&mut self.rng);
        if let Some(grown) = crop::bonemealed_state(state, &mut random) {
            self.grow_block_by(lane, fertilizer, pos, grown, Vec::new(), None);
        }
        true
    }

    pub(crate) fn grow_block(&mut self, lane: Lane, pos: BlockPos, state: BlockStateId) {
        self.grow_block_by(lane, None, pos, state, Vec::new(), None);
    }

    pub(crate) fn grow_block_announced(
        &mut self,
        lane: Lane,
        pos: BlockPos,
        state: BlockStateId,
        level_event: i32,
    ) {
        self.grow_block_by(lane, None, pos, state, Vec::new(), Some(level_event));
    }

    pub(crate) fn spread_block(
        &mut self,
        source: BlockPos,
        pos: BlockPos,
        state: BlockStateId,
        companions: Vec<(BlockPos, BlockStateId)>,
        effects: SpreadEffects,
    ) {
        let expected = self.world.chunks.block(pos).unwrap_or_default();
        self.fire(
            Lane::Block(pos),
            Continuation::Spread(SpreadStep {
                pos,
                expected,
                state,
                companions,
                effects,
            }),
            move |_| {
                Some(EventPayload::BlockSpread(BlockSpread {
                    block: pos,
                    new_state: snapshot_of(pos, state),
                    source,
                }))
            },
        );
    }

    pub(crate) fn finish_spread(&mut self, step: SpreadStep, cancelled: bool) {
        if cancelled || self.world.chunks.block(step.pos) != Some(step.expected) {
            return;
        }
        self.set_block(step.pos, step.state);
        for (at, state) in step.companions {
            self.set_block(at, state);
        }
        let effects = step.effects;
        if let Some(name) = effects.block_entity
            && let Some(chunk) = self.world.chunks.chunk_mut(step.pos.chunk())
        {
            chunk.set_block_entity(rspigot_domain::chunk::BlockEntity {
                pos: step.pos,
                kind: rspigot_domain::Identifier::minecraft(name),
                data: rspigot_nbt::Compound::new(),
            });
        }
        if let Some(sound) = effects.sound {
            self.play_sound(
                None,
                step.pos.center(),
                sound,
                rspigot_entities::SoundSource::Blocks,
                1.0,
                1.0,
            );
        }
        if let Some(event) = effects.level_event {
            self.level_event(event, step.pos, 0);
        }
        if effects.shapes {
            self.update_neighbour_shapes(step.pos);
        }
    }

    pub(crate) fn grow_block_with(
        &mut self,
        lane: Lane,
        pos: BlockPos,
        state: BlockStateId,
        companions: Vec<(BlockPos, BlockStateId)>,
    ) {
        self.grow_block_by(lane, None, pos, state, companions, None);
    }

    fn grow_block_by(
        &mut self,
        lane: Lane,
        fertilizer: Option<PlayerId>,
        pos: BlockPos,
        state: BlockStateId,
        companions: Vec<(BlockPos, BlockStateId)>,
        level_event: Option<i32>,
    ) {
        self.fire(
            lane,
            Continuation::Grow(GrowStep {
                pos,
                state,
                fertilizer,
                companions,
                level_event,
            }),
            move |_| {
                Some(EventPayload::BlockGrow(BlockGrow {
                    block: pos,
                    new_state: snapshot_of(pos, state),
                }))
            },
        );
    }

    pub(crate) fn finish_grow(&mut self, step: GrowStep, cancelled: bool) {
        if !cancelled && let Some(player) = step.fertilizer {
            self.fertilize(player, step.pos, vec![(step.pos, step.state)]);
        } else if !cancelled {
            self.set_block(step.pos, step.state);
            for (at, state) in step.companions {
                self.set_block(at, state);
            }
            if step.state.kind() == Some(rspigot_blocks::BlockKind::TurtleEgg) {
                self.finish_turtle_egg_crack(step.pos);
            }
            if let Some(event) = step.level_event {
                self.level_event(event, step.pos, 0);
            }
        }
    }

    pub(crate) fn villager_use_bone_meal(&mut self, id: EntityId, pos: BlockPos) {
        let valid = self
            .world
            .chunks
            .block(pos)
            .is_some_and(crop::is_valid_bonemeal_target);
        if !valid || !self.villager_spend(id, ItemKind::BoneMeal) {
            return;
        }
        let lane = self.lane_for(None, id);
        self.grow_crop(lane, None, pos);
    }

    pub(crate) fn use_bone_meal(
        &mut self,
        id: PlayerId,
        hand: Hand,
        pos: BlockPos,
        sequence: i32,
    ) -> bool {
        let lane = Lane::Player(id);
        if !self.grow_crop(lane, Some(id), pos)
            && !self.bone_meal_apply(Some(id), pos)
            && !self.bone_meal_growth(Some(id), pos)
        {
            return false;
        }
        self.consume_held(id, hand, 1);
        self.level_event(
            rspigot_domain::composter::BONE_MEAL_EVENT,
            pos,
            BONE_MEAL_EVENT_DATA,
        );
        self.player_swing(id, hand, false);
        self.refresh_hands(id);
        self.ack_block(id, sequence);
        true
    }
}
