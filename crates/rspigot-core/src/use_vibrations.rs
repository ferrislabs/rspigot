use rspigot_domain::game_event::GameEvent;
use rspigot_domain::item::ItemStack;
use rspigot_domain::player::PlayerId;

use crate::bow::hand_slot;
use crate::events::Hand;
use crate::game_events::GameEventContext;
use crate::ports::ClientLink;
use crate::server::Server;

const USE_EFFECTS: &str = "minecraft:use_effects";
const INTERACT_VIBRATIONS: &str = "interact_vibrations";
const SPEAR_SUFFIX: &str = "_spear";

fn interact_vibrations(stack: &ItemStack) -> bool {
    stack
        .components
        .get(USE_EFFECTS)
        .and_then(|tag| tag.as_compound())
        .and_then(|effects| effects.get_bool(INTERACT_VIBRATIONS))
        .unwrap_or_else(|| {
            !stack
                .item
                .kind()
                .is_some_and(|kind| kind.name().ends_with(SPEAR_SUFFIX))
        })
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn announce_item_use(&mut self, id: PlayerId, hand: Hand, event: GameEvent) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let vibrates = player
            .inventory
            .get(hand_slot(player, hand))
            .is_some_and(interact_vibrations);
        if vibrates {
            let (at, entity) = (player.position, player.entity_id);
            self.game_event(event, at, GameEventContext::of(Some(entity)));
        }
    }

    pub(crate) fn using_hand(&self, id: PlayerId) -> Option<Hand> {
        self.players
            .get(&id)
            .and_then(|player| player.using_item)
            .map(|using| using.hand)
    }
}
