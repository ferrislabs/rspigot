use rspigot_domain::{BlockPos, BlockStateId};

use crate::loot::{self, LootContext};
use crate::plugins::events::{
    BlockBurn, BlockFade, BlockForm, BlockIgnite, BlockIgniteCause, BlockSpread, LeavesDecay,
    MoistureChange,
};
use crate::plugins::steps::{Aftermath, Nature, NatureStep};
use crate::plugins::{Continuation, EventPayload, Lane, snapshot_of};
use crate::ports::ClientLink;
use crate::server::Server;

fn payload_of(step: NatureStep) -> EventPayload {
    let NatureStep {
        nature,
        pos,
        state,
        source,
        ..
    } = step;
    match nature {
        Nature::Fade => EventPayload::BlockFade(BlockFade {
            block: pos,
            new_state: snapshot_of(pos, state),
        }),
        Nature::Burn => EventPayload::BlockBurn(BlockBurn {
            block: pos,
            igniting_block: Some(source),
        }),
        Nature::Ignite => EventPayload::BlockIgnite(BlockIgnite {
            block: pos,
            cause: BlockIgniteCause::Spread,
            igniting_block: Some(source),
            igniting_entity: None,
            player: None,
        }),
        Nature::Spread => EventPayload::BlockSpread(BlockSpread {
            block: pos,
            new_state: snapshot_of(pos, state),
            source,
        }),
        Nature::Form => EventPayload::BlockForm(BlockForm {
            block: pos,
            new_state: snapshot_of(pos, state),
        }),
        Nature::Moisture => EventPayload::MoistureChange(MoistureChange {
            block: pos,
            new_state: snapshot_of(pos, state),
        }),
        Nature::Leaves => EventPayload::LeavesDecay(LeavesDecay { block: pos }),
    }
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn nature_event(&mut self, step: NatureStep) {
        self.fire(
            Lane::Block(step.pos),
            Continuation::Nature(step),
            move |_| Some(payload_of(step)),
        );
    }

    pub(crate) fn nature_change(
        &mut self,
        nature: Nature,
        pos: BlockPos,
        state: BlockStateId,
        source: BlockPos,
    ) {
        self.nature_step(nature, pos, state, source, false, Aftermath::Nothing);
    }

    pub(crate) fn nature_change_then(
        &mut self,
        nature: Nature,
        pos: BlockPos,
        state: BlockStateId,
        after: Aftermath,
    ) {
        self.nature_step(nature, pos, state, pos, false, after);
    }

    pub(crate) fn nature_break(&mut self, nature: Nature, pos: BlockPos) {
        self.nature_step(
            nature,
            pos,
            BlockStateId::AIR,
            pos,
            true,
            Aftermath::Nothing,
        );
    }

    fn nature_step(
        &mut self,
        nature: Nature,
        pos: BlockPos,
        state: BlockStateId,
        source: BlockPos,
        drops: bool,
        after: Aftermath,
    ) {
        let expected = self.world.chunks.block(pos).unwrap_or_default();
        self.nature_event(NatureStep {
            nature,
            pos,
            expected,
            state,
            source,
            drops,
            after,
        });
    }

    pub(crate) fn finish_nature(&mut self, step: NatureStep, cancelled: bool) {
        if cancelled {
            return;
        }
        if step.nature == Nature::Ignite {
            self.nature_event(NatureStep {
                nature: Nature::Spread,
                ..step
            });
            return;
        }
        if self.world.chunks.block(step.pos) != Some(step.expected) {
            return;
        }
        if step.after == Aftermath::Hatch {
            self.turtle_egg_hatches(step.pos, step.expected);
            return;
        }
        if step.drops {
            self.drop_block_resources(step.pos, step.expected);
        }
        self.set_block(step.pos, step.state);
        if step.after == Aftermath::Fizz {
            self.fizz(step.pos);
        }
        if step.nature == Nature::Burn
            && step.expected.kind() == Some(rspigot_blocks::BlockKind::Tnt)
        {
            self.prime_tnt(
                crate::tnt::TntPrimeStep {
                    remove: false,
                    ..crate::tnt::TntPrimeStep::of(
                        step.pos,
                        crate::plugins::events::TNTPrimeCause::Fire,
                    )
                }
                .by_block(step.source),
            );
        }
    }

    fn drop_block_resources(&mut self, pos: BlockPos, state: BlockStateId) {
        if self.config.rules.block_drops {
            let context = LootContext::block(state, None, None);
            for stack in loot::block_drops(&context, &mut self.rng) {
                self.spawn_item(pos, stack);
            }
        }
    }
}
