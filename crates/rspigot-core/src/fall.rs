use rand::Rng;
use rspigot_blocks::{BlockKind, Face, StateFlags};
use rspigot_domain::attribute::{FALL_DAMAGE_MULTIPLIER, SAFE_FALL_DISTANCE};
use rspigot_domain::damage::{self, DamageType};
use rspigot_domain::entity::step_sound;
use rspigot_domain::game_event::GameEvent;
use rspigot_domain::meta::MetaValue;
use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::{BlockPos, BlockStateId, Vec3};
use rspigot_entities::EntityKind;

use crate::game_events::GameEventContext;
use crate::health::{DamageSource, attributes};
use crate::ports::ClientLink;
use crate::server::Server;

const SUPPORT_OFFSET: f64 = 0.2;
const PLAYER_HALF_WIDTH: f64 = 0.3;
const SOFT_LANDING: f32 = 0.2;
const BED_REDUCTION: f64 = 0.5;
const STALAGMITE_BONUS: f64 = 2.5;
const STALAGMITE_MULTIPLIER: f32 = 2.0;
const BEDS_TAG: &str = "minecraft:beds";
const BIG_FALL: i32 = 4;
const IMPULSE_GRACE_TICKS: u32 = 40;
const EXPLOSION_KEY: &str = "rspigot:explosion_impact";
const FALLING_KEY: &str = "rspigot:falling_started";
const WATER_KEY: &str = "rspigot:touching_water";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FallImpact {
    pub distance: f64,
    pub multiplier: f32,
    pub kind: DamageType,
}

impl FallImpact {
    pub(crate) fn source(&self, below: (BlockPos, BlockStateId)) -> DamageSource {
        DamageSource::from_block(
            self.kind,
            (self.kind == DamageType::Stalagmite).then_some(below),
        )
    }
}

fn is_bed(kind: BlockKind) -> bool {
    rspigot_data::tags::tag("minecraft:block", BEDS_TAG)
        .is_some_and(|beds| beds.binary_search(&u32::from(kind.id().0)).is_ok())
}

pub fn fall_impact(
    below: BlockStateId,
    distance: f64,
    suppress_bounce: bool,
) -> Option<FallImpact> {
    let impact = |distance: f64, multiplier: f32, kind: DamageType| {
        Some(FallImpact {
            distance,
            multiplier,
            kind,
        })
    };
    match below.kind() {
        Some(BlockKind::HayBlock | BlockKind::HoneyBlock) => {
            impact(distance, SOFT_LANDING, DamageType::Fall)
        }
        Some(BlockKind::SlimeBlock) if suppress_bounce => None,
        Some(BlockKind::SlimeBlock) => impact(distance, 0.0, DamageType::Fall),
        Some(BlockKind::PowderSnow) => None,
        Some(BlockKind::PointedDripstone)
            if below.is_speleothem_toward(Face::Up)
                && below.property("thickness") == Some("tip") =>
        {
            impact(
                distance + STALAGMITE_BONUS,
                STALAGMITE_MULTIPLIER,
                DamageType::Stalagmite,
            )
        }
        Some(kind) if kind == BlockKind::ShelfMushroom || is_bed(kind) => {
            impact(distance * (1.0 - BED_REDUCTION), 1.0, DamageType::Fall)
        }
        _ => impact(distance, 1.0, DamageType::Fall),
    }
}

impl<L: ClientLink> Server<L> {
    fn supporting_block(&self, position: Vec3) -> (BlockPos, BlockStateId) {
        let y = (position.y - SUPPORT_OFFSET).floor() as i32;
        let center = BlockPos::new(position.x.floor() as i32, y, position.z.floor() as i32);
        let state = |pos: BlockPos| self.world.chunks.block(pos).unwrap_or(BlockStateId::AIR);
        let solid = |pos: BlockPos| state(pos).flags().contains(StateFlags::HAS_COLLISION);
        if solid(center) {
            return (center, state(center));
        }
        let min_x = (position.x - PLAYER_HALF_WIDTH).floor() as i32;
        let max_x = (position.x + PLAYER_HALF_WIDTH).floor() as i32;
        let min_z = (position.z - PLAYER_HALF_WIDTH).floor() as i32;
        let max_z = (position.z + PLAYER_HALF_WIDTH).floor() as i32;
        (min_x..=max_x)
            .flat_map(|x| (min_z..=max_z).map(move |z| BlockPos::new(x, y, z)))
            .filter(|&pos| solid(pos))
            .min_by(|a, b| {
                let distance = |pos: BlockPos| {
                    pos.center()
                        .distance_squared(Vec3::new(position.x, f64::from(y), position.z))
                };
                distance(*a).total_cmp(&distance(*b))
            })
            .map_or((center, state(center)), |pos| (pos, state(pos)))
    }

    pub(crate) fn begin_impulse(&mut self, id: PlayerId, at: Vec3) {
        self.begin_impulse_from(id, at, None);
    }

    pub(crate) fn begin_impulse_from(
        &mut self,
        id: PlayerId,
        at: Vec3,
        cause: Option<&'static str>,
    ) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let mut remembered = std::collections::BTreeMap::from([
            ("x".to_owned(), MetaValue::Double(at.x)),
            ("y".to_owned(), MetaValue::Double(at.y)),
            ("z".to_owned(), MetaValue::Double(at.z)),
        ]);
        if let Some(cause) = cause {
            remembered.insert("cause".to_owned(), MetaValue::Text(cause.to_owned()));
        }
        player
            .volatile_meta
            .set(EXPLOSION_KEY, MetaValue::Map(remembered))
            .ok();
        let kept = player
            .vitals
            .impulse
            .map(|(impact, _)| impact)
            .filter(|impact| impact.y <= at.y)
            .unwrap_or(at);
        player.vitals.impulse = Some((kept, player.vitals.tick_count));
    }

    fn player_splash_sound(&mut self, id: PlayerId, dy: f64, at: Vec3) {
        if self
            .players
            .get(&id)
            .is_none_or(|player| player.game_mode == GameMode::Spectator)
        {
            return;
        }
        let (first, second) = (self.rng.random::<f32>(), self.rng.random::<f32>());
        let cue = step_sound::splash_cue(
            EntityKind::Player,
            Vec3::new(0.0, dy, 0.0),
            false,
            first,
            second,
        );
        self.play_player_cue(id, at, cue);
    }

    pub(crate) fn check_fall(&mut self, id: PlayerId, dy: f64, on_ground: bool) {
        let in_water = self.feet_in_water(id);
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if player.vitals.is_dead() {
            return;
        }
        let splashed = match player.volatile_meta.get(WATER_KEY) {
            Some(MetaValue::Bool(was)) => in_water && !was,
            _ => false,
        };
        player
            .volatile_meta
            .set(WATER_KEY, MetaValue::Bool(in_water))
            .ok();
        let (entity, position) = (player.entity_id, player.position);
        let vitals = &mut player.vitals;
        if in_water {
            vitals.fall_distance = 0.0;
            vitals.impulse = None;
        } else if dy < 0.0 {
            vitals.fall_distance -= f64::from(dy as f32);
        }
        let started = vitals.fall_distance > 0.0;
        if let Some((impact, _)) = vitals.impulse {
            vitals.fall_distance = vitals
                .fall_distance
                .min((impact.y - player.position.y).max(0.0));
        }
        if started {
            self.track_start_falling(id);
        }
        if splashed {
            self.player_splash_sound(id, dy, position);
            self.game_event(
                GameEvent::Splash,
                position,
                GameEventContext::of(Some(entity)),
            );
        }
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let vitals = &mut player.vitals;
        if player.fall_flying && dy > -0.5 && vitals.fall_distance > 1.0 {
            vitals.fall_distance = 1.0;
        }
        if on_ground {
            let distance = vitals.fall_distance;
            let sneaking = player.sneaking;
            let position = player.position;
            let entity = player.entity_id;
            let (pos, below) = self.supporting_block(position);
            if below.kind() == Some(BlockKind::TurtleEgg) {
                if !sneaking {
                    self.egg_stepped_on(entity, true, pos);
                }
                if distance > 0.0 {
                    self.egg_fallen_on(entity, true, pos);
                }
            }
            if distance > 0.0
                && let Some(impact) = fall_impact(below, distance, sneaking)
            {
                self.cause_player_fall_damage(id, impact, (pos, below));
            }
            if distance > 0.0 {
                self.game_event(
                    GameEvent::HitGround,
                    position,
                    GameEventContext::entity_in(Some(entity), below),
                );
            }
            self.trigger_fall_from_height(id, distance, position);
            if let Some(player) = self.players.get_mut(&id) {
                player.volatile_meta.remove(FALLING_KEY);
                player.vitals.fall_distance = 0.0;
                if let Some((_, since)) = player.vitals.impulse
                    && player.vitals.tick_count.saturating_sub(since) >= IMPULSE_GRACE_TICKS
                {
                    player.vitals.impulse = None;
                }
            }
        }
        if dy > 0.0
            && let Some(player) = self.players.get_mut(&id)
        {
            player.vitals.fall_distance = 0.0;
        }
        self.tick_honey_slide(id, dy, on_ground);
    }

    fn track_start_falling(&mut self, id: PlayerId) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if player.volatile_meta.contains(FALLING_KEY) {
            return;
        }
        player
            .volatile_meta
            .set(FALLING_KEY, MetaValue::Bool(true))
            .ok();
        let here = player.position;
        let Some(MetaValue::Map(remembered)) = player.volatile_meta.get(EXPLOSION_KEY) else {
            return;
        };
        player.volatile_meta.remove(EXPLOSION_KEY);
        let coordinate = |axis: &str| match remembered.get(axis) {
            Some(MetaValue::Double(value)) => Some(*value),
            _ => None,
        };
        let (Some(x), Some(y), Some(z)) = (coordinate("x"), coordinate("y"), coordinate("z"))
        else {
            return;
        };
        if y > here.y {
            return;
        }
        let cause = match remembered.get("cause") {
            Some(MetaValue::Text(name)) => Some(name.clone()),
            _ => None,
        };
        self.trigger_fall_after_explosion(id, Vec3::new(x, y, z), cause.as_deref());
    }

    fn cause_player_fall_damage(
        &mut self,
        id: PlayerId,
        impact: FallImpact,
        below: (BlockPos, BlockStateId),
    ) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        if player.abilities().may_fly {
            return;
        }
        let stats = attributes(player);
        let amount = damage::fall_damage(
            impact.distance,
            impact.multiplier,
            stats.get(SAFE_FALL_DISTANCE),
            stats.get(FALL_DAMAGE_MULTIPLIER),
        );
        if amount > 0 {
            if let Some(sounds) = rspigot_entities::EntityKind::Player.sounds() {
                let sound = if amount > BIG_FALL {
                    sounds.big_fall
                } else {
                    sounds.small_fall
                };
                let position = player.position;
                self.play_sound(Some(id), position, sound, sounds.source, 1.0, 1.0);
            }
            self.hurt(id, &impact.source(below), amount as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(kind: BlockKind, properties: &[(&str, &str)]) -> BlockStateId {
        kind.state_with(properties).unwrap_or_default()
    }

    #[test]
    fn plain_blocks_take_the_whole_fall() {
        let stone = BlockKind::Stone.default_state();
        assert_eq!(
            fall_impact(stone, 20.0, false),
            Some(FallImpact {
                distance: 20.0,
                multiplier: 1.0,
                kind: DamageType::Fall
            })
        );
    }

    #[test]
    fn hay_and_honey_cut_damage_to_a_fifth() {
        for kind in [BlockKind::HayBlock, BlockKind::HoneyBlock] {
            let impact = fall_impact(kind.default_state(), 20.0, false).unwrap();
            assert_eq!(impact.multiplier, 0.2);
            assert_eq!(
                damage::fall_damage(impact.distance, impact.multiplier, 3.0, 1.0),
                3
            );
        }
    }

    #[test]
    fn slime_cancels_and_sneaking_on_it_skips_damage_entirely() {
        let slime = BlockKind::SlimeBlock.default_state();
        assert_eq!(
            fall_impact(slime, 30.0, false).map(|i| i.multiplier),
            Some(0.0)
        );
        assert_eq!(fall_impact(slime, 30.0, true), None);
        assert_eq!(
            fall_impact(BlockKind::PowderSnow.default_state(), 30.0, false),
            None
        );
    }

    #[test]
    fn beds_halve_the_distance() {
        let bed = BlockKind::RedBed.default_state();
        let impact = fall_impact(bed, 10.0, false).unwrap();
        assert_eq!(impact.distance, 5.0);
        assert_eq!(
            damage::fall_damage(impact.distance, impact.multiplier, 3.0, 1.0),
            2
        );
        let shelf = fall_impact(BlockKind::ShelfMushroom.default_state(), 10.0, false).unwrap();
        assert_eq!(shelf.distance, 5.0);
    }

    #[test]
    fn stalagmite_tips_add_distance_and_double_damage() {
        let tip = state(
            BlockKind::PointedDripstone,
            &[
                ("thickness", "tip"),
                ("vertical_direction", "up"),
                ("waterlogged", "false"),
            ],
        );
        let impact = fall_impact(tip, 4.0, false).unwrap();
        assert_eq!(impact.kind, DamageType::Stalagmite);
        assert_eq!(
            damage::fall_damage(impact.distance, impact.multiplier, 3.0, 1.0),
            7
        );
        let base = state(
            BlockKind::PointedDripstone,
            &[
                ("thickness", "base"),
                ("vertical_direction", "up"),
                ("waterlogged", "false"),
            ],
        );
        assert_eq!(
            fall_impact(base, 4.0, false).map(|i| i.kind),
            Some(DamageType::Fall)
        );
    }
}
