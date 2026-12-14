use rand::Rng;
use rspigot_blocks::BlockKind;
use rspigot_domain::damage::DamageType;
use rspigot_domain::entity::air::{self, Breath, Respiration};
use rspigot_domain::entity::{MAX_AIR_SUPPLY, fluid};
use rspigot_domain::player::PlayerId;

use crate::events::{ClientEvent, EntityStatus};
use crate::health::{DamageSource, attributes};
use crate::plugins::events::EntityAirChange;
use crate::plugins::steps::AirStep;
use crate::plugins::{Continuation, EventKind, EventPayload};
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

const WATER_BREATHING: &str = "minecraft:water_breathing";
const CONDUIT_POWER: &str = "minecraft:conduit_power";
const BREATH_OF_THE_NAUTILUS: &str = "minecraft:breath_of_the_nautilus";
const OXYGEN_BONUS: &str = "minecraft:oxygen_bonus";

impl<L: ClientLink> Server<L> {
    pub(crate) fn tick_player_air(&mut self, id: PlayerId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        if player.vitals.is_dead() || player.dim != self.world.dimension.key {
            return;
        }
        let eye = player.eye_position();
        let eye_in_water = fluid::eye_in_water(&self.world.chunks, eye.x, eye.y, eye.z);
        let bubble = self.block_or_air(eye.block()).kind() == Some(BlockKind::BubbleColumn);
        let rider = player.entity_id;
        self.dismount_if_underwater(rider, eye_in_water, bubble);
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let effects = &player.effects;
        let nautilus = effects.has(BREATH_OF_THE_NAUTILUS);
        let water = effects.has(WATER_BREATHING);
        let conduit = effects.has(CONDUIT_POWER);
        let breath = Breath {
            eye_in_water,
            eye_in_bubble_column: bubble,
            breathes_underwater: false,
            water_breathing: water || conduit || nautilus,
            refill_effects: !nautilus || water || conduit,
            invulnerable: player.abilities().invulnerable,
            oxygen_bonus: attributes(player).get(OXYGEN_BONUS),
            respiration: Respiration::Standard,
        };
        let current = player.vitals.air;
        let entity = player.entity_id;
        let roll = if breath.oxygen_bonus > 0.0 && eye_in_water {
            self.rng.random::<f64>()
        } else {
            0.0
        };
        let tick = air::breathe(current, MAX_AIR_SUPPLY, &breath, roll);
        if tick.air == current && !tick.drown {
            return;
        }
        if !self.listened(EventKind::EntityAirChange) {
            self.apply_player_air(id, tick.air, tick.drown);
            return;
        }
        let step = AirStep {
            entity,
            amount: tick.air,
            drown: tick.drown,
        };
        let lane = self.lane_for(None, entity);
        self.fire(lane, Continuation::Air(step), move |server| {
            let entity = server.subject_view(entity)?;
            Some(EventPayload::EntityAirChange(EntityAirChange {
                amount: tick.air,
                entity_type: entity.kind.clone(),
                entity,
            }))
        });
    }

    pub(crate) fn apply_player_air(&mut self, id: PlayerId, amount: i32, drown: bool) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        player.vitals.air = amount;
        let entity = player.entity_id;
        if !drown {
            return;
        }
        let status = EntityStatus::Event(air::DROWN_ENTITY_EVENT);
        self.push(
            Audience::One(id),
            ClientEvent::EntityStatus { entity, status },
        );
        self.push(
            Audience::Trackers(entity),
            ClientEvent::EntityStatus { entity, status },
        );
        self.hurt(id, &DamageSource::new(DamageType::Drown), air::DROWN_DAMAGE);
    }
}
