use rspigot_domain::entity::BlockView;
use rspigot_domain::entity::knot;
use rspigot_domain::entity::leash::{self, Body};
use rspigot_domain::entity::living;
use rspigot_domain::entity::physics;
use rspigot_domain::entity::save::{read_uuid, uuid_tag};
use rspigot_domain::entity::species::{equine, sulfur_cube};
use rspigot_domain::item::ItemStack;
use rspigot_domain::player::PlayerId;
use rspigot_domain::{BlockPos, EntityId, Vec3};
use rspigot_entities::SoundSource;
use rspigot_items::ItemKind;
use rspigot_nbt::{Compound, Tag};
use uuid::Uuid;

use crate::bucket::slot_of;
use crate::events::{ClientEvent, Hand};
use crate::interact::Interaction;
use crate::plugins::events::{
    EntityUnleash, EntityUnleashReason, PlayerLeashEntity, PlayerUnleashEntity,
};
use crate::plugins::steps::LeashStep;
use crate::plugins::{Continuation, EventKind, EventPayload, Lane};
use crate::ports::ClientLink;
use crate::server::{Audience, Server};
use crate::spawning::LEASH;

const LEAD_TIED_SOUND: &str = "minecraft:item.lead.tied";
const LEAD_UNTIED_SOUND: &str = "minecraft:item.lead.untied";
const LEAD_BREAK_SOUND: &str = "minecraft:item.lead.break";
const PLAYER_WIDTH: f32 = 0.6;
const FALL_DISTANCE_CAP: f64 = 1.0;
const FALL_MOVEMENT_FLOOR: f64 = -0.5;

struct Holder {
    id: EntityId,
    center: Vec3,
    position: Vec3,
    yaw: f32,
    width: f32,
    height: f32,
    movement: Vec3,
    alive: bool,
    kind: rspigot_entities::EntityKind,
}

impl Holder {
    fn body(&self) -> Body {
        Body {
            position: self.position,
            yaw: self.yaw,
            width: self.width,
            height: self.height,
        }
    }
}

pub(crate) fn holder_uuid(extra: &Compound) -> Option<Uuid> {
    match extra.get(LEASH)? {
        Tag::Compound(holder) => read_uuid(holder.get("UUID")?),
        _ => None,
    }
}

pub(crate) fn holder_block(extra: &Compound) -> Option<BlockPos> {
    knot::holder_pos(extra.get(LEASH)?)
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn leash_holder_of(
        &self,
        entity: &rspigot_domain::entity::Entity,
    ) -> Option<EntityId> {
        let Some(uuid) = holder_uuid(&entity.extra) else {
            return self.knot_at(holder_block(&entity.extra)?);
        };
        self.entities.store.by_uuid(uuid).or_else(|| {
            self.players
                .get(&PlayerId(uuid))
                .map(|player| player.entity_id)
        })
    }

    fn resolve_knot(&self, knot_id: EntityId) -> Option<Holder> {
        let entity = self.entities.store.get(knot_id)?;
        Some(Holder {
            id: knot_id,
            center: entity.base.bounding_box().center(),
            position: entity.base.position,
            yaw: entity.base.yaw,
            width: entity.base.dimensions.width,
            height: entity.base.dimensions.height,
            movement: Vec3::ZERO,
            alive: !entity.base.is_removed(),
            kind: entity.base.kind,
        })
    }

    fn resolve_holder(&self, uuid: Uuid) -> Option<Holder> {
        if let Some(id) = self.entities.store.by_uuid(uuid) {
            let other = self.entities.store.get(id)?;
            let alive = other
                .living()
                .is_none_or(|state| !living::is_dead_or_dying(&other.base, state));
            let movement = if other
                .living()
                .is_some_and(|_| living::is_no_ai(&other.base))
            {
                Vec3::ZERO
            } else {
                other.base.velocity
            };
            return Some(Holder {
                id,
                center: other.base.bounding_box().center(),
                position: other.base.position,
                yaw: other.base.yaw,
                width: other.base.dimensions.width,
                height: other.base.dimensions.height,
                movement,
                alive,
                kind: other.base.kind,
            });
        }
        let player = self.players.get(&PlayerId(uuid))?;
        let height = player.height();
        Some(Holder {
            id: player.entity_id,
            center: Vec3::new(
                player.position.x,
                player.position.y + height / 2.0,
                player.position.z,
            ),
            position: player.position,
            yaw: player.rotation.yaw,
            width: PLAYER_WIDTH,
            height: height as f32,
            movement: player.known_movement,
            alive: !player.vitals.is_dead(),
            kind: rspigot_entities::EntityKind::Player,
        })
    }

    pub(crate) fn leashed_to_block(&self, entity: &rspigot_domain::entity::Entity) -> bool {
        matches!(entity.extra.get(LEASH), Some(Tag::IntArray(pos)) if pos.len() == 3)
    }

    pub(crate) fn remove_leash(&mut self, id: EntityId) {
        let mut released = None;
        if let Some(entity) = self.entities.store.get_mut(id) {
            released = holder_block(&entity.extra);
            entity.extra.remove(LEASH);
        }
        self.entities.leash_spin.remove(&id);
        if self.entities.leash_links.remove(&id).is_some() {
            self.push(
                Audience::Trackers(id),
                ClientEvent::EntityLink {
                    entity: id,
                    holder: None,
                },
            );
        }
        if let Some(pos) = released {
            self.discard_empty_knot(pos);
        }
    }

    pub(crate) fn announce_leash(&mut self, id: EntityId, holder: EntityId) {
        if self.entities.leash_links.get(&id) == Some(&holder) {
            return;
        }
        self.entities.leash_links.insert(id, holder);
        self.push(
            Audience::Trackers(id),
            ClientEvent::EntityLink {
                entity: id,
                holder: Some(holder),
            },
        );
    }

    fn notify_unleash(&mut self, id: EntityId, reason: EntityUnleashReason) {
        let lane = self.lane_for(None, id);
        self.fire(
            lane,
            Continuation::Notice(EventKind::EntityUnleash),
            move |server: &Self| {
                let entity = server.subject_view(id)?;
                Some(EventPayload::EntityUnleash(EntityUnleash {
                    entity_type: entity.kind.clone(),
                    entity,
                    reason,
                }))
            },
        );
    }

    pub(crate) fn drop_leash(&mut self, id: EntityId, reason: EntityUnleashReason) {
        self.notify_unleash(id, reason);
        self.release_leash(id);
    }

    fn release_leash(&mut self, id: EntityId) {
        let leashed = self
            .entities
            .store
            .get(id)
            .is_some_and(|entity| entity.extra.contains_key(LEASH));
        self.remove_leash(id);
        if leashed && self.config.rules.mob_drops {
            let height = self
                .entities
                .store
                .get(id)
                .map_or(0.0, |entity| f64::from(entity.base.dimensions.height));
            self.drop_at_location(
                id,
                height,
                ItemStack::new(ItemKind::Lead.id(), std::num::NonZeroU8::MIN),
                Vec3::ZERO,
            );
        }
    }

    pub(crate) fn tick_leash(&mut self, id: EntityId) {
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        let (uuid, block) = (holder_uuid(&entity.extra), holder_block(&entity.extra));
        let loose = entity.base.tick_count > leash::LOOSE_TICKS;
        let alive = entity
            .living()
            .is_some_and(|state| !living::is_dead_or_dying(&entity.base, state));
        let holder = match (uuid, block) {
            (Some(uuid), _) => match self.resolve_holder(uuid) {
                Some(holder) => holder,
                None => {
                    if loose {
                        self.drop_leash(id, EntityUnleashReason::HolderGone);
                    }
                    return;
                }
            },
            (None, Some(pos)) => {
                let Some(knot_id) = self.live_knot_for(id, pos) else {
                    return;
                };
                let Some(holder) = self.resolve_knot(knot_id) else {
                    return;
                };
                holder
            }
            (None, None) => return,
        };
        if !alive || !holder.alive {
            self.drop_leash(id, EntityUnleashReason::HolderGone);
            return;
        }
        self.announce_leash(id, holder.id);
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        let distance = leash::center_distance(entity.base.bounding_box().center(), holder.center);
        let entity_width = entity.base.dimensions.width;
        let (elastic, snap) = leash::distances(entity.base.kind);
        if leash::snaps_at(snap, distance) {
            self.play_sound(
                None,
                holder.position,
                LEAD_BREAK_SOUND,
                SoundSource::Neutral,
                1.0,
                1.0,
            );
            self.drop_leash(id, EntityUnleashReason::Distance);
            return;
        }
        let kind = entity.base.kind;
        if leash::must_pull_at(elastic, distance, entity_width, holder.width) {
            self.pull_on_leash(id, &holder);
            if kind.extends("Camel") {
                self.camel_on_leash_pull(id);
            }
            if kind == rspigot_entities::EntityKind::HappyGhast {
                self.happy_ghast_on_leash_pull(id);
            }
        }
        if kind == rspigot_entities::EntityKind::HappyGhast
            && holder.kind == rspigot_entities::EntityKind::HappyGhast
        {
            self.happy_ghast_notify_leash_holder(holder.id);
        }
        self.spin_on_leash(id);
    }

    fn pull_on_leash(&mut self, id: EntityId, holder: &Holder) {
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        let own = Body {
            position: entity.base.position,
            yaw: entity.base.yaw,
            width: entity.base.dimensions.width,
            height: entity.base.dimensions.height,
        };
        let movement = entity.base.velocity;
        let elastic = leash::distances(entity.base.kind).0;
        let Some(pull) = leash::elastic_pull_at(elastic, &own, &holder.body(), movement) else {
            return;
        };
        let push = leash::impulse(&pull, holder.movement, movement);
        if let Some(entity) = self.entities.store.get_mut(id) {
            entity.base.velocity = entity.base.velocity + push;
            entity.base.needs_sync = true;
            if entity.base.velocity.y > FALL_MOVEMENT_FLOOR
                && entity.base.fall_distance > FALL_DISTANCE_CAP
            {
                entity.base.fall_distance = FALL_DISTANCE_CAP;
            }
        }
        *self.entities.leash_spin.entry(id).or_insert(0.0) += leash::TORQUE_FACTOR * pull.torque;
    }

    fn spin_on_leash(&mut self, id: EntityId) {
        let spin = self.entities.leash_spin.get(&id).copied().unwrap_or(0.0);
        let Some(entity) = self.entities.store.get(id) else {
            return;
        };
        let below = physics::movement_affecting_pos(&entity.base, &self.world.chunks);
        let friction = physics::friction(self.world.chunks.block_or_air(below));
        let friction = leash::angular_friction(
            entity.base.on_ground,
            friction,
            entity.base.fluid.in_liquid(),
        );
        if let Some(entity) = self.entities.store.get_mut(id) {
            let yaw = (f64::from(entity.base.yaw) - spin) as f32;
            entity.base.set_yaw(yaw);
        }
        self.entities
            .leash_spin
            .insert(id, spin * f64::from(friction));
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Leashing {
    pub(crate) angry: bool,
    pub(crate) aggravated: bool,
    pub(crate) mob_controlled: bool,
    pub(crate) tamed: bool,
    pub(crate) body_item: bool,
}

fn is_enemy(kind: rspigot_entities::EntityKind) -> bool {
    [
        "Monster",
        "AbstractCubeMob",
        "Ghast",
        "Phantom",
        "Shulker",
        "EnderDragon",
    ]
    .iter()
    .any(|class| kind.extends(class))
}

pub(crate) fn can_be_leashed(kind: rspigot_entities::EntityKind, facts: &Leashing) -> bool {
    if kind.extends("SulfurCube") {
        return facts.body_item;
    }
    if kind.extends("Hoglin") || kind.extends("Zoglin") {
        return true;
    }
    if kind.extends("Wolf") {
        return !facts.angry;
    }
    if kind.extends("ZombieNautilus") {
        return !facts.aggravated && !facts.mob_controlled;
    }
    if kind.extends("Nautilus") {
        return !facts.aggravated;
    }
    if kind.extends("ZombieHorse") {
        return facts.tamed || !facts.mob_controlled;
    }
    if kind.extends("CamelHusk") {
        return !facts.mob_controlled;
    }
    if ["Axolotl", "Dolphin", "Squid"]
        .iter()
        .any(|class| kind.extends(class))
    {
        return true;
    }
    if [
        "Panda",
        "Turtle",
        "AbstractVillager",
        "AmbientCreature",
        "AgeableWaterCreature",
        "WaterAnimal",
    ]
    .iter()
    .any(|class| kind.extends(class))
    {
        return false;
    }
    kind.extends("TamableAnimal") || !is_enemy(kind)
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn leash_target_alive(&self, target: EntityId) -> bool {
        self.entities.store.get(target).is_some_and(|entity| {
            !entity.base.is_removed()
                && entity.living().is_some_and(|state| {
                    state.is_mob() && !living::is_dead_or_dying(&entity.base, state)
                })
        })
    }

    pub(crate) fn can_have_leash_attached_to(
        &self,
        target: EntityId,
        holder: EntityId,
        holder_center: Vec3,
    ) -> bool {
        if target == holder {
            return false;
        }
        let Some(entity) = self.entities.store.get(target) else {
            return false;
        };
        let distance = leash::center_distance(entity.base.bounding_box().center(), holder_center);
        !leash::snaps_at(leash::distances(entity.base.kind).1, distance)
            && can_be_leashed(entity.base.kind, &self.leashing_of(entity))
    }

    fn leashing_of(&self, entity: &rspigot_domain::entity::Entity) -> Leashing {
        let game_time = self.world.level.game_time;
        let living = entity.living();
        let angry = living
            .and_then(|state| state.mob.as_ref())
            .and_then(|mob| mob.neutral)
            .is_some_and(|neutral| neutral.is_angry(game_time));
        let mob_controlled = self
            .entities
            .rides
            .first_passenger(entity.base.id)
            .and_then(|rider| self.kind_of(rider))
            .is_some_and(|kind| kind.extends("Mob"));
        Leashing {
            angry,
            aggravated: angry || living.is_some_and(|state| state.has_target),
            mob_controlled,
            tamed: equine::is_tamed(&entity.base),
            body_item: living.is_some_and(|state| sulfur_cube::has_body_item(&entity.base, state)),
        }
    }

    fn can_attach_leash(&self, target: EntityId, player: PlayerId) -> bool {
        let Some(owner) = self.players.get(&player) else {
            return false;
        };
        let height = owner.height();
        let center = Vec3::new(
            owner.position.x,
            owner.position.y + height / 2.0,
            owner.position.z,
        );
        self.can_have_leash_attached_to(target, owner.entity_id, center)
    }

    pub(crate) fn resend_link(&mut self, player: PlayerId, target: EntityId) {
        let holder = self
            .entities
            .store
            .get(target)
            .and_then(|entity| self.leash_holder_of(entity));
        self.push(
            Audience::One(player),
            ClientEvent::EntityLink {
                entity: target,
                holder,
            },
        );
    }

    pub(crate) fn leash_interact(
        &mut self,
        player: PlayerId,
        target: EntityId,
        hand: Hand,
        held: Option<&ItemStack>,
    ) -> Option<Interaction> {
        if let Some(result) = self.knot_interact(player, target, hand) {
            return Some(result);
        }
        if !self.leash_target_alive(target) {
            return None;
        }
        let entity = self.entities.store.get(target)?;
        let holder = holder_uuid(&entity.extra);
        if holder == Some(player.0) {
            return Some(self.ask_unleash(player, target, hand, held.cloned()));
        }
        let stack = held?;
        if stack.item != ItemKind::Lead.id() {
            return None;
        }
        let held_by_player = holder.is_some_and(|uuid| self.players.contains_key(&PlayerId(uuid)));
        if held_by_player || !self.can_attach_leash(target, player) {
            return None;
        }
        Some(self.ask_leash(player, target, hand, stack.clone()))
    }

    fn ask_unleash(
        &mut self,
        player: PlayerId,
        target: EntityId,
        hand: Hand,
        stack: Option<ItemStack>,
    ) -> Interaction {
        let mut then = Continuation::Unleash(Box::new(LeashStep {
            player,
            target,
            hand,
            stack,
            parked: false,
        }));
        let parked = self.parks(Lane::Player(player), &then);
        if let Continuation::Unleash(step) = &mut then {
            step.parked = parked;
        }
        self.fire(player, then, move |server| {
            let entity = server.entity_view(target)?;
            Some(EventPayload::PlayerUnleashEntity(PlayerUnleashEntity {
                entity_type: entity.kind.clone(),
                entity,
                hand: slot_of(hand),
                player: server.snapshot_of(player)?,
                reason: EntityUnleashReason::PlayerUnleash,
            }))
        });
        if parked {
            Interaction::Consume
        } else {
            Interaction::Predicted
        }
    }

    fn ask_leash(
        &mut self,
        player: PlayerId,
        target: EntityId,
        hand: Hand,
        stack: ItemStack,
    ) -> Interaction {
        let holder = self.players.get(&player).map(|owner| owner.entity_id);
        let mut then = Continuation::Leash(Box::new(LeashStep {
            player,
            target,
            hand,
            stack: Some(stack),
            parked: false,
        }));
        let parked = self.parks(Lane::Player(player), &then);
        if let Continuation::Leash(step) = &mut then {
            step.parked = parked;
        }
        self.fire(player, then, move |server| {
            Some(EventPayload::PlayerLeashEntity(PlayerLeashEntity {
                entity: server.entity_view(target)?,
                hand: slot_of(hand),
                leash_holder: server.subject_view(holder?)?,
                player: server.snapshot_of(player)?,
            }))
        });
        if parked {
            Interaction::Consume
        } else {
            Interaction::ServerOnly
        }
    }

    pub(crate) fn finish_unleash(&mut self, step: LeashStep, cancelled: bool) {
        let LeashStep {
            player,
            target,
            hand,
            parked,
            ..
        } = step;
        if cancelled {
            self.resend_link(player, target);
            return;
        }
        if self
            .entities
            .store
            .get(target)
            .is_some_and(|entity| holder_block(&entity.extra).is_some())
        {
            self.finish_knot_unleash(player, target, hand);
            return;
        }
        let still = self
            .entities
            .store
            .get(target)
            .is_some_and(|entity| holder_uuid(&entity.extra) == Some(player.0));
        if !still || !self.leash_target_alive(target) {
            return;
        }
        if self.infinite_materials(player) {
            self.remove_leash(target);
        } else {
            self.release_leash(target);
        }
        self.entity_sound(target, LEAD_UNTIED_SOUND, 1.0, 1.0);
        if parked {
            self.player_swing(player, hand, false);
            self.refresh_hands(player);
        }
    }

    pub(crate) fn finish_leash(&mut self, step: LeashStep, cancelled: bool) {
        if step.stack.is_none() {
            self.finish_knot_leash(step, cancelled);
            return;
        }
        let LeashStep {
            player,
            target,
            hand,
            stack,
            parked,
        } = step;
        if cancelled {
            self.send_inventory(player);
            self.resend_link(player, target);
            return;
        }
        let Some(holder) = self.players.get(&player).map(|owner| owner.entity_id) else {
            return;
        };
        if !self.leash_target_alive(target) || self.held(player, hand) != stack {
            return;
        }
        if self
            .entities
            .store
            .get(target)
            .is_some_and(|entity| entity.extra.contains_key(LEASH))
        {
            self.release_leash(target);
        }
        if let Some(entity) = self.entities.store.get_mut(target) {
            let mut link = Compound::new();
            link.insert("UUID", uuid_tag(player.0));
            entity.extra.insert(LEASH, link);
        }
        self.announce_leash(target, holder);
        self.entity_sound(target, LEAD_TIED_SOUND, 1.0, 1.0);
        self.consume_held(player, hand, 1);
        if parked {
            self.player_swing(player, hand, true);
            self.refresh_hands(player);
        }
    }
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn tie_leash(&mut self, id: EntityId, holder: EntityId) -> Result<(), String> {
        if id == holder {
            return Err("an entity cannot hold its own leash".to_owned());
        }
        if !self.leash_target_alive(id) {
            return Err("only a living mob can be leashed".to_owned());
        }
        let uuid = self
            .entities
            .store
            .get(holder)
            .map(|entity| entity.base.uuid)
            .or_else(|| self.player_by_entity(holder).map(|player| player.id.0))
            .ok_or_else(|| "the leash holder is gone".to_owned())?;
        self.remove_leash(id);
        if let Some(entity) = self.entities.store.get_mut(id) {
            let mut link = Compound::new();
            link.insert("UUID", uuid_tag(uuid));
            entity.extra.insert(LEASH, link);
        }
        self.announce_leash(id, holder);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rspigot_entities::EntityKind as Kind;

    use super::*;

    fn plain() -> Leashing {
        Leashing::default()
    }

    #[test]
    fn a_sulfur_cube_needs_a_body_item() {
        assert!(!can_be_leashed(Kind::SulfurCube, &plain()));
        let holding = Leashing {
            body_item: true,
            ..plain()
        };
        assert!(can_be_leashed(Kind::SulfurCube, &holding));
    }

    #[test]
    fn an_angry_wolf_cannot_be_leashed_but_a_calm_one_can() {
        let angry = Leashing {
            angry: true,
            ..plain()
        };
        assert!(!can_be_leashed(Kind::Wolf, &angry));
        assert!(can_be_leashed(Kind::Wolf, &plain()));
    }

    #[test]
    fn nautilus_follow_their_aggravation_and_their_rider() {
        let aggravated = Leashing {
            aggravated: true,
            ..plain()
        };
        let ridden = Leashing {
            mob_controlled: true,
            ..plain()
        };
        assert!(!can_be_leashed(Kind::Nautilus, &aggravated));
        assert!(can_be_leashed(Kind::Nautilus, &ridden));
        assert!(can_be_leashed(Kind::ZombieNautilus, &plain()));
        assert!(!can_be_leashed(Kind::ZombieNautilus, &aggravated));
        assert!(!can_be_leashed(Kind::ZombieNautilus, &ridden));
    }

    #[test]
    fn a_zombie_horse_ridden_by_a_mob_needs_to_be_tamed() {
        let ridden = Leashing {
            mob_controlled: true,
            ..plain()
        };
        let tamed = Leashing {
            tamed: true,
            ..ridden
        };
        assert!(!can_be_leashed(Kind::ZombieHorse, &ridden));
        assert!(can_be_leashed(Kind::ZombieHorse, &tamed));
        assert!(can_be_leashed(Kind::ZombieHorse, &plain()));
    }

    #[test]
    fn a_camel_husk_ridden_by_a_mob_cannot_be_leashed() {
        let ridden = Leashing {
            mob_controlled: true,
            ..plain()
        };
        assert!(!can_be_leashed(Kind::CamelHusk, &ridden));
        assert!(can_be_leashed(Kind::CamelHusk, &plain()));
    }

    #[test]
    fn the_overrides_of_the_vanilla_classes_decide_before_the_enemy_rule() {
        for kind in [
            Kind::Hoglin,
            Kind::Zoglin,
            Kind::Dolphin,
            Kind::Axolotl,
            Kind::GlowSquid,
            Kind::Cat,
            Kind::Parrot,
        ] {
            assert!(can_be_leashed(kind, &plain()), "{kind:?}");
        }
        for kind in [
            Kind::Villager,
            Kind::WanderingTrader,
            Kind::Turtle,
            Kind::Panda,
            Kind::Bat,
            Kind::Cod,
            Kind::Tadpole,
            Kind::Zombie,
            Kind::Slime,
            Kind::MagmaCube,
            Kind::Ghast,
            Kind::Phantom,
            Kind::Shulker,
            Kind::EnderDragon,
            Kind::Creeper,
        ] {
            assert!(!can_be_leashed(kind, &plain()), "{kind:?}");
        }
    }
}
