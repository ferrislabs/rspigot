use rspigot_domain::effect::{EffectDuration, EffectId, EffectInstance};
use rspigot_domain::entity::fluid;
use rspigot_domain::player::PlayerId;
use rspigot_items::ItemKind;

use crate::health::HEAD_SLOT;
use crate::plugins::events::EntityPotionEffectCause;
use crate::ports::ClientLink;
use crate::server::Server;

const WATER_BREATHING: &str = "minecraft:water_breathing";
const HELMET_EFFECT_TICKS: u32 = 200;

impl<L: ClientLink> Server<L> {
    pub(crate) fn tick_turtle_helmet(&mut self, id: PlayerId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        if player.vitals.is_dead() || player.dim != self.world.dimension.key {
            return;
        }
        let worn = player
            .inventory
            .get(HEAD_SLOT)
            .is_some_and(|stack| stack.item == ItemKind::TurtleHelmet.id());
        if !worn {
            return;
        }
        let eye = player.eye_position();
        if fluid::eye_in_water(&self.world.chunks, eye.x, eye.y, eye.z) {
            return;
        }
        let Some(effect) = EffectId::from_name(WATER_BREATHING) else {
            return;
        };
        let instance = EffectInstance {
            show_icon: true,
            ..EffectInstance::new(effect, EffectDuration::Ticks(HELMET_EFFECT_TICKS), 0, false)
        };
        self.apply_effect(id, instance, Some(EntityPotionEffectCause::TurtleHelmet));
    }
}
