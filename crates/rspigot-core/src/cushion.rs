use std::num::NonZeroU8;

use rspigot_blocks::{BlockKind, Face};
use rspigot_domain::damage::DamageType;
use rspigot_domain::entity::cushion;
use rspigot_domain::entity::fire::LAVA_DAMAGE;
use rspigot_domain::entity::fluid::lava_height;
use rspigot_domain::entity::physics::{has_tag, mth_floor};
use rspigot_domain::entity::raycast::clip_shape;
use rspigot_domain::entity::save::component_to_tag;
use rspigot_domain::entity::{Aabb, Entity, EntityState, RemovalReason};
use rspigot_domain::game_event::GameEvent;
use rspigot_domain::particle::{Particle, ParticleData};
use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::{BlockPos, BlockStateId, EntityId, Vec3};
use rspigot_entities::{EntityKind as Kind, SoundSource};
use rspigot_items::ItemKind;

use crate::events::{ClientEvent, Direction};
use crate::game_events::GameEventContext;
use crate::health::DamageSource;
use crate::input::is_replaceable;
use crate::interact::Interaction;
use crate::plugins::events::{EntityRemoveCause, HangingBreakRemoveCause};
use crate::plugins::steps::{AfterHurt, Breaking, Struck};
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

const CUSTOM_NAME: &str = "minecraft:custom_name";
const BREAK_SOUND: &str = "minecraft:entity.cushion.break";
const PLACE_SOUND: &str = "minecraft:entity.cushion.place";
const SIT_SOUND: &str = "minecraft:entity.cushion.sit";
const GET_UP_SOUND: &str = "minecraft:entity.cushion.get_up";
const COLOR_COMPONENT: &str = "minecraft:cushion/color";
const COLLISION_SHAPE_TAG: &str = "minecraft:cushion_uses_collision_shape";
const FIRE_TAG: &str = "minecraft:fire";
const FIRE_DEFLATE: f64 = 1.0e-7;
const BREAK_PARTICLE: &str = "minecraft:block";
const PARTICLE_COUNT: i32 = 10;
const PARTICLE_SPEED: f64 = 0.05;
const PARTICLE_HEIGHT_FACTOR: f64 = 0.6666666666666666;
const PARTICLE_RANGE: f64 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CushionCause {
    Nothing,
    Player(PlayerId),
    Lightning,
}

fn cardinal_yaw(yaw: f32) -> f32 {
    let index = ((f64::from(yaw) / 90.0 + 0.5).floor() as i32).rem_euclid(4);
    index as f32 * 90.0
}

impl<L: ClientLink> Server<L> {
    fn recalculated_hit(
        &self,
        id: PlayerId,
        pos: BlockPos,
        face: Direction,
        cursor: Vec3,
        clicked: BlockStateId,
    ) -> (BlockPos, Direction, f64) {
        let click_y = f64::from(pos.y) + cursor.y;
        let unchanged = (pos, face, click_y);
        if !has_tag(clicked, COLLISION_SHAPE_TAG) {
            return unchanged;
        }
        let Some(player) = self.players.get(&id) else {
            return unchanged;
        };
        let eye = player.eye_position();
        let click = Vec3::new(
            f64::from(pos.x) + cursor.x,
            click_y,
            f64::from(pos.z) + cursor.z,
        );
        let to = click
            + (click - eye)
                .normalize()
                .scale(cushion::PLACE_RAYCAST_EPSILON);
        let Some(hit) = clip_shape(clicked.collision_shape(), pos, eye, to) else {
            return unchanged;
        };
        let face = match hit.face {
            Face::Down => Direction::Down,
            Face::Up => Direction::Up,
            Face::North => Direction::North,
            Face::South => Direction::South,
            Face::West => Direction::West,
            Face::East => Direction::East,
        };
        (hit.pos, face, hit.location.y)
    }

    pub(crate) fn use_cushion_item(
        &mut self,
        id: PlayerId,
        slot: usize,
        pos: BlockPos,
        face: Direction,
        cursor: Vec3,
        clicked: BlockStateId,
    ) -> bool {
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        let Some(held) = player.inventory.get(slot) else {
            return false;
        };
        let Some(item) = held.item.kind() else {
            return false;
        };
        let Some(item_color) = cushion::color_of_item(item.name()) else {
            return false;
        };
        let color = held
            .components
            .get_str(COLOR_COMPONENT)
            .and_then(cushion::DyeColor::from_name)
            .unwrap_or(item_color);
        let name = held
            .components
            .get(CUSTOM_NAME)
            .and_then(rspigot_domain::entity::save::component_from_tag);
        let yaw = cardinal_yaw(player.rotation.yaw);
        if matches!(player.game_mode, GameMode::Adventure | GameMode::Spectator) {
            return true;
        }
        let (hit_pos, hit_face, click_y) = self.recalculated_hit(id, pos, face, cursor, clicked);
        if hit_face != Direction::Up {
            return true;
        }
        let hit_state = if hit_pos == pos {
            clicked
        } else {
            self.world
                .chunks
                .block(hit_pos)
                .unwrap_or(BlockStateId::AIR)
        };
        let target = if is_replaceable(hit_state) {
            hit_pos
        } else {
            hit_pos.offset(0, 1, 0)
        };
        let point = Vec3::new(
            f64::from(target.x) + 0.5,
            click_y,
            f64::from(target.z) + 0.5,
        );
        let area = cushion::spawn_box(point);
        if !self.world.dimension.height.contains(target.y)
            || !self.within_reach(id, target)
            || self.is_protected(id, target)
            || !cushion::can_be_placed_at(&self.world.chunks, &area)
            || !self.cushions_in(&area).is_empty()
        {
            return true;
        }
        let mut base = self.new_entity_base(Kind::Cushion);
        let mut state = cushion::define(&mut base);
        cushion::set_color(&mut base, color);
        if let Some(name) = name {
            base.set_custom_name(Some(name));
        }
        base.snap_to(point, yaw, 0.0);
        cushion::place(&mut base, &mut state, point);
        let entity = Entity::new(base, EntityState::Cushion(state));
        let placed = entity.base.id;
        self.add_entity(entity, crate::plugins::events::CreatureSpawnReason::Default);
        self.cushion_fluid_and_fire(placed, false);
        self.play_sound(None, point, PLACE_SOUND, SoundSource::Blocks, 0.75, 0.8);
        let placer = self.players.get(&id).map(|p| p.entity_id);
        self.game_event(GameEvent::EntityPlace, point, GameEventContext::of(placer));
        self.consume_placed(id, slot);
        true
    }

    pub(crate) fn cushion_interact(
        &mut self,
        id: PlayerId,
        target: EntityId,
    ) -> Option<Interaction> {
        if !self.is_cushion(target) {
            return None;
        }
        let rider = self.players.get(&id)?.entity_id;
        if self.is_shifting(rider) || !self.entities.rides.passengers_of(target).is_empty() {
            return Some(Interaction::Pass);
        }
        if !self.start_riding(rider, target, false, true) {
            return Some(Interaction::Consume);
        }
        let at = self.entities.store.get(target)?.base.position;
        self.play_sound(None, at, SIT_SOUND, SoundSource::Neutral, 1.0, 1.0);
        Some(Interaction::ServerOnly)
    }

    pub(crate) fn cushion_got_up(&mut self, vehicle: EntityId) {
        let Some(entity) = self.entities.store.get(vehicle) else {
            return;
        };
        if entity.base.is_removed() || !matches!(entity.state, EntityState::Cushion(_)) {
            return;
        }
        let at = entity.base.position;
        self.play_sound(None, at, GET_UP_SOUND, SoundSource::Neutral, 1.0, 1.0);
    }

    pub(crate) fn tick_cushion(&mut self, id: EntityId) {
        let Some(Entity {
            base,
            state: EntityState::Cushion(state),
            ..
        }) = self.entities.store.get_mut(id)
        else {
            return;
        };
        base.tick_count = base.tick_count.wrapping_add(1);
        let due = state.ticks_since_check >= rspigot_domain::entity::hanging::CHECK_INTERVAL;
        state.ticks_since_check = if due { 0 } else { state.ticks_since_check + 1 };
        if !due {
            return;
        }
        self.cushion_fluid_and_fire(id, true);
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        if entity.base.is_removed() {
            return;
        }
        let area = entity.base.bounding_box();
        if cushion::would_survive_at(&self.world.chunks, &area) {
            return;
        }
        let air = self
            .world
            .chunks
            .block(entity.base.position.block())
            .is_some_and(|state| state.is_air());
        let cause = if air {
            HangingBreakRemoveCause::Physics
        } else {
            HangingBreakRemoveCause::Obstruction
        };
        self.ask_hanging_break(id, Breaking::Survival, cause, None);
    }

    pub(crate) fn cushion_fluid_and_fire(&mut self, id: EntityId, fluid: bool) {
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        let area = entity.base.bounding_box();
        let here = entity.base.position.block();
        if fluid
            && lava_height(&self.world.chunks, here)
                .is_some_and(|height| f64::from(here.y) + height > area.min_y)
        {
            let state = self.world.chunks.block(here).unwrap_or(BlockStateId::AIR);
            let source = DamageSource::from_block(DamageType::Lava, Some((here, state)));
            self.strike(
                None,
                Struck::Hanging(id),
                &source,
                LAVA_DAMAGE,
                AfterHurt::Nothing,
            );
        }
        if self
            .entities
            .store
            .get(id)
            .is_none_or(|entity| entity.base.is_removed())
        {
            return;
        }
        if self.fire_touches(&area) {
            let source = DamageSource::new(DamageType::InFire);
            self.strike(None, Struck::Hanging(id), &source, 1.0, AfterHurt::Nothing);
        }
    }

    fn fire_touches(&self, area: &Aabb) -> bool {
        let area = area.deflate(FIRE_DEFLATE);
        for x in mth_floor(area.min_x)..=(area.max_x.ceil() as i32 - 1) {
            for y in mth_floor(area.min_y)..=(area.max_y.ceil() as i32 - 1) {
                for z in mth_floor(area.min_z)..=(area.max_z.ceil() as i32 - 1) {
                    let state = self
                        .world
                        .chunks
                        .block(BlockPos::new(x, y, z))
                        .unwrap_or(BlockStateId::AIR);
                    if has_tag(state, FIRE_TAG) {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub(crate) fn drop_cushion(&mut self, entity: &Entity, caused_by: CushionCause) {
        let at = entity.base.position;
        self.play_sound(None, at, BREAK_SOUND, SoundSource::Neutral, 1.0, 1.0);
        let color = cushion::color(&entity.base);
        let wool = BlockKind::from_name(&cushion::wool_name(color))
            .unwrap_or(BlockKind::WhiteWool)
            .default_state();
        let bounds = entity.base.bounding_box();
        let width = bounds.max_x - bounds.min_x;
        let height = bounds.max_y - bounds.min_y;
        let center = Vec3::new(at.x, at.y + height * PARTICLE_HEIGHT_FACTOR, at.z);
        self.push(
            Audience::Nearby {
                position: center,
                range: PARTICLE_RANGE,
                except: None,
            },
            ClientEvent::Particle(Particle {
                data: ParticleData::Block(wool),
                count: PARTICLE_COUNT,
                spread: Vec3::new(width / 4.0, height / 4.0, width / 4.0),
                speed: PARTICLE_SPEED,
                ..Particle::single(BREAK_PARTICLE, center)
            }),
        );
        let creative = matches!(
            caused_by,
            CushionCause::Player(player) if self.infinite_materials(player)
        );
        if !self.config.rules.entity_drops || creative {
            return;
        }
        let Some(item) = ItemKind::from_name(&cushion::cushion_item_name(color)) else {
            return;
        };
        let mut stack = rspigot_domain::item::ItemStack::new(item.id(), NonZeroU8::MIN);
        if let Some(name) = entity.base.custom_name() {
            stack.components.insert(CUSTOM_NAME, component_to_tag(name));
        }
        let mut dropped = self.item_at_location(at, 0.0, stack);
        if caused_by == CushionCause::Lightning {
            dropped.base.invulnerable_time = cushion::LIGHTNING_DROP_INVULNERABLE_TICKS;
        }
        self.add_entity(
            dropped,
            crate::plugins::events::CreatureSpawnReason::Default,
        );
    }

    pub(crate) fn is_cushion(&self, id: EntityId) -> bool {
        self.entities
            .store
            .get(id)
            .is_some_and(|entity| matches!(entity.state, EntityState::Cushion(_)))
    }

    pub(crate) fn cushions_in(&self, area: &Aabb) -> Vec<EntityId> {
        self.entities
            .store
            .iter()
            .filter(|entity| {
                matches!(entity.state, EntityState::Cushion(_))
                    && !entity.base.is_removed()
                    && entity.base.bounding_box().intersects(area)
            })
            .map(|entity| entity.base.id)
            .collect()
    }

    pub(crate) fn cushion_thunder_hit(&mut self, bolt: EntityId, id: EntityId) {
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        if entity.base.is_removed() || !matches!(entity.state, EntityState::Cushion(_)) {
            return;
        }
        let Some(entity) =
            self.remove_entity(id, RemovalReason::Killed, Some(EntityRemoveCause::Death))
        else {
            return;
        };
        self.game_event(
            GameEvent::EntityDie,
            entity.base.position,
            GameEventContext::of(Some(bolt)),
        );
        self.drop_cushion(&entity, CushionCause::Lightning);
    }

    pub(crate) fn cushion_pushed(&mut self, id: EntityId) {
        self.ask_hanging_break(
            id,
            Breaking::Hurt {
                remover: None,
                player: None,
            },
            HangingBreakRemoveCause::Physics,
            None,
        );
    }

    pub(crate) fn ask_hurt_cushion(&self, id: EntityId, source: &DamageSource) -> bool {
        let Some(Entity {
            base,
            state: EntityState::Cushion(state),
            ..
        }) = self.entities.store.get(id)
        else {
            return false;
        };
        if base.is_removed() {
            return false;
        }
        if let Some(player) = source.attacker() {
            let may_build = self.players.get(&player).is_some_and(|p| {
                !matches!(
                    p.game_mode,
                    rspigot_domain::player::GameMode::Adventure
                        | rspigot_domain::player::GameMode::Spectator
                )
            });
            if !may_build || self.is_protected(player, state.pos) {
                return false;
            }
        }
        !base.invulnerable
            || source
                .kind
                .is(rspigot_domain::damage::DamageTag::BypassesInvulnerability)
    }
}
