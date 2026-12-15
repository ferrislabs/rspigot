use rand::Rng;
use rspigot_domain::entity::physics::{self, has_tag};
use rspigot_domain::entity::species::bat;
use rspigot_domain::entity::step;
use rspigot_domain::entity::step_sound::{self, Cue, StepContext, Voice};
use rspigot_domain::entity::{Entity, Pose};
use rspigot_domain::game_event::GameEvent;
use rspigot_domain::{BlockStateId, EntityId, Vec3};
use rspigot_entities::{EntityKind, SoundSource};

use crate::game_events::GameEventContext;
use crate::ports::ClientLink;
use crate::server::Server;

const CLIMBABLE: &str = "minecraft:climbable";
const RAILS: &str = "minecraft:rails";
const CAMEL_SAND: &str = "minecraft:camel_sand_step_sound_blocks";

struct Sample {
    movement: Vec3,
    on_ground: bool,
    crouching: bool,
    swimming: bool,
    on_rails: bool,
    in_water: bool,
    flapping: bool,
    state: BlockStateId,
    sound_state: BlockStateId,
    above_state: BlockStateId,
    position: Vec3,
    kind: EntityKind,
}

impl<L: ClientLink> Server<L> {
    fn sample_movement(&self, entity: &Entity) -> Sample {
        let base = &entity.base;
        let below = physics::ground_pos(base, &self.world.chunks);
        let sound_pos = physics::on_pos_legacy(base, &self.world.chunks);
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
            sound_state: self.block_or_air(sound_pos),
            above_state: self.block_or_air(sound_pos.offset(0, 1, 0)),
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
            if emission.emits_sounds() {
                self.mob_step_sound(id, &sample);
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
            if emission.emits_sounds() {
                self.mob_swim_sound(id);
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

    fn mob_step_sound(&mut self, id: EntityId, sample: &Sample) {
        if sample.sound_state.is_air() {
            return;
        }
        let Some(entity) = self.entities.store.get_mut(id) else {
            return;
        };
        if entity.base.is_silent() {
            return;
        }
        let baby = entity.is_baby();
        let context = StepContext {
            baby,
            in_lava: entity.base.fluid.in_lava(),
            on_sand: has_tag(sample.sound_state, CAMEL_SAND),
            variant_step: crate::mob_life::variant_sound(entity, |set| set.step).flatten(),
        };
        let cue = match step_sound::voice(sample.kind, &context) {
            Voice::Block => step_sound::step_cue(sample.sound_state),
            Voice::Silent => None,
            Voice::Horse => step_sound::horse_cue(sample.sound_state, sample.above_state, baby),
            Voice::Own { sound, volume } => Some(Cue {
                sound,
                volume,
                pitch: 1.0,
            }),
        };
        let tick = entity.base.tick_count;
        let rng = &mut self.rng;
        let chime = entity
            .base
            .step
            .chime
            .step(tick, sample.sound_state, || rng.random::<f32>());
        let source = voice_source(sample.kind);
        for cue in cue.into_iter().chain(chime) {
            self.play_sound(
                None,
                sample.position,
                cue.sound,
                source,
                cue.volume,
                cue.pitch,
            );
        }
    }

    fn mob_swim_sound(&mut self, id: EntityId) {
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        if entity.base.is_silent() {
            return;
        }
        let ridden = self.controlling_player_of(entity).is_some();
        let (first, second) = (self.rng.random::<f32>(), self.rng.random::<f32>());
        let cue = step_sound::swim_cue(
            entity.base.kind,
            entity.is_baby(),
            entity.base.velocity,
            ridden,
            first,
            second,
        );
        let (position, source) = (entity.base.position, voice_source(entity.base.kind));
        self.play_sound(None, position, cue.sound, source, cue.volume, cue.pitch);
    }

    pub(crate) fn mob_splash_sound(&mut self, id: EntityId) {
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        if entity.base.is_silent() {
            return;
        }
        let ridden = self.controlling_player_of(entity).is_some();
        let (first, second) = (self.rng.random::<f32>(), self.rng.random::<f32>());
        let cue = step_sound::splash_cue(
            entity.base.kind,
            entity.base.velocity,
            ridden,
            first,
            second,
        );
        let (position, source) = (entity.base.position, voice_source(entity.base.kind));
        self.play_sound(None, position, cue.sound, source, cue.volume, cue.pitch);
    }
}

fn voice_source(kind: EntityKind) -> SoundSource {
    kind.sounds()
        .map_or(SoundSource::Neutral, |sounds| sounds.source)
}
