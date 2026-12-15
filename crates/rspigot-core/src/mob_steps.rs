use rspigot_domain::entity::physics::{self, has_tag};
use rspigot_domain::entity::species::bat;
use rspigot_domain::entity::step;
use rspigot_domain::entity::{Entity, Pose};
use rspigot_domain::game_event::GameEvent;
use rspigot_domain::{BlockStateId, EntityId, Vec3};
use rspigot_entities::EntityKind;

use crate::game_events::GameEventContext;
use crate::ports::ClientLink;
use crate::server::Server;

const CLIMBABLE: &str = "minecraft:climbable";
const RAILS: &str = "minecraft:rails";

struct Sample {
    movement: Vec3,
    on_ground: bool,
    crouching: bool,
    swimming: bool,
    on_rails: bool,
    in_water: bool,
    flapping: bool,
    state: BlockStateId,
    position: Vec3,
    kind: EntityKind,
}

impl<L: ClientLink> Server<L> {
    fn sample_movement(&self, entity: &Entity) -> Sample {
        let base = &entity.base;
        let below = physics::ground_pos(base, &self.world.chunks);
        let pose = base.pose();
        Sample {
            movement: base.position - base.old_position,
            on_ground: base.on_ground,
            crouching: pose == Pose::Crouching,
            swimming: pose == Pose::Swimming,
            on_rails: has_tag(self.block_or_air(base.position.block()), RAILS),
            in_water: base.fluid.in_water,
            flapping: base.kind == EntityKind::Bat && bat::is_flapping(base),
            state: self.block_or_air(below),
            position: base.position,
            kind: base.kind,
        }
    }

    pub(crate) fn mob_movement_emission(&mut self, id: EntityId) {
        if self.is_passenger(id) {
            return;
        }
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        let emission = step::emission_of(entity.base.kind);
        if !emission.emits_anything() {
            return;
        }
        let sample = self.sample_movement(entity);
        let climbing = has_tag(sample.state, CLIMBABLE);
        let Some(entity) = self.entities.store.get_mut(id) else {
            return;
        };
        let due = entity.base.step.advance(sample.movement, climbing);
        if !due || sample.state.is_air() {
            if sample.state.is_air() && sample.flapping && emission.emits_events() {
                self.game_event(
                    GameEvent::Flap,
                    sample.position,
                    GameEventContext::of(Some(id)),
                );
            }
            return;
        }
        let grounded = sample.on_ground
            || climbing
            || (sample.crouching && sample.movement.y == 0.0)
            || sample.on_rails;
        let stepped = grounded && !sample.swimming;
        if stepped {
            if let Some(entity) = self.entities.store.get_mut(id) {
                entity.base.step.schedule(sample.kind);
            }
            if emission.emits_events() {
                self.game_event(
                    GameEvent::Step,
                    sample.position,
                    GameEventContext::entity_in(Some(id), sample.state),
                );
            }
        } else if sample.in_water {
            if let Some(entity) = self.entities.store.get_mut(id) {
                entity.base.step.schedule(sample.kind);
            }
            if emission.emits_events() {
                self.game_event(
                    GameEvent::Swim,
                    sample.position,
                    GameEventContext::of(Some(id)),
                );
            }
        }
    }
}
