use rspigot_domain::BlockPos;
use rspigot_domain::player::PlayerId;

use crate::plugins::events::{Action, EventResult, Face, PlayerInteract};
use crate::plugins::steps::{Continuation, Physical, PhysicalStep};
use crate::plugins::{EventPatch, EventPayload};
use crate::ports::ClientLink;
use crate::server::Server;

impl<L: ClientLink> Server<L> {
    pub(crate) fn ask_physical(&mut self, player: PlayerId, pos: BlockPos, then: Physical) {
        let step = PhysicalStep { player, pos, then };
        self.fire(player, Continuation::Physical(step), move |server| {
            Some(EventPayload::PlayerInteract(PlayerInteract {
                action: Action::Physical,
                block: true,
                block_face: Face::Itself,
                block_in_hand: false,
                clicked_block: Some(pos),
                clicked_position: None,
                hand: None,
                has_item: false,
                item: None,
                material: "minecraft:air".to_owned(),
                player: server.snapshot_of(player)?,
                use_interacted_block: EventResult::Default,
                use_item_in_hand: EventResult::Default,
            }))
        });
    }

    pub(crate) fn finish_physical(
        &mut self,
        step: PhysicalStep,
        cancelled: bool,
        patch: Option<EventPatch>,
    ) {
        let denied = matches!(
            patch,
            Some(EventPatch::PlayerInteract(patch))
                if patch.use_interacted_block == Some(EventResult::Deny)
        );
        if cancelled || denied {
            return;
        }
        match step.then {
            Physical::Farmland => self.resume_player_trample(step.player, step.pos),
            Physical::Egg => self.finish_egg_trample(step.pos),
            Physical::Ore => self.resume_ore_step(step.player, step.pos),
        }
    }
}
