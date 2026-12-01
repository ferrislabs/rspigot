use rspigot_domain::damage::DamageType;
use rspigot_domain::entity::living::floored;
use rspigot_domain::entity::{EntityState, RemovalReason};
use rspigot_domain::player::PlayerId;
use rspigot_domain::{BlockPos, BlockStateId, EntityId};
use rspigot_entities::EntityKind;

use crate::game_events::GameEventContext;
use crate::health::{DamageFlavor, DamageSource};
use crate::plugins::block::snapshot_of;
use crate::plugins::decisions::{Continuation, Lane};
use crate::plugins::events::{
    EntityDamage, EntityDamageByBlock, EntityDamageByEntity, EntityDamageCause, EntityRemoveCause,
};
use crate::plugins::steps::{AfterHurt, HurtStep, Outcome, Struck};
use crate::plugins::{EventKind, EventPatch, EventPayload};
use crate::ports::ClientLink;
use crate::server::Server;
use rspigot_domain::game_event::GameEvent;

#[derive(Debug, Default)]
pub(crate) struct Impacts {
    pub(crate) last: Option<bool>,
    pub(crate) knocked: Option<Vec<(PlayerId, rspigot_domain::Vec3)>>,
}

enum Blame {
    Block(Option<(BlockPos, BlockStateId)>),
    Entity,
    Nobody,
}

fn is_projectile(kind: EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::Arrow
            | EntityKind::SpectralArrow
            | EntityKind::Trident
            | EntityKind::Snowball
            | EntityKind::Egg
            | EntityKind::EnderPearl
            | EntityKind::ExperienceBottle
            | EntityKind::SplashPotion
            | EntityKind::LingeringPotion
            | EntityKind::Fireball
            | EntityKind::SmallFireball
            | EntityKind::DragonFireball
            | EntityKind::WitherSkull
            | EntityKind::WindCharge
            | EntityKind::BreezeWindCharge
            | EntityKind::LlamaSpit
            | EntityKind::ShulkerBullet
            | EntityKind::FireworkRocket
            | EntityKind::FishingBobber
    )
}

fn is_explosion(kind: DamageType) -> bool {
    matches!(
        kind,
        DamageType::Explosion
            | DamageType::PlayerExplosion
            | DamageType::Fireworks
            | DamageType::BadRespawnPoint
    )
}

fn blame_of(source: &DamageSource) -> (EntityDamageCause, Blame) {
    use EntityDamageCause as Cause;
    let kind = source.kind;
    let author = source.direct.as_ref().or(source.causing.as_ref());
    if is_explosion(kind) {
        return match author {
            None => (Cause::BlockExplosion, Blame::Block(None)),
            Some(_)
                if [source.causing.as_ref(), source.direct.as_ref()]
                    .into_iter()
                    .flatten()
                    .any(|who| who.kind == EntityKind::Tnt) =>
            {
                (Cause::BlockExplosion, Blame::Entity)
            }
            Some(_) => (Cause::EntityExplosion, Blame::Entity),
        };
    }
    if let Some(author) = author {
        let default = Cause::EntityAttack;
        let cause = if is_projectile(author.kind) {
            match author.kind {
                EntityKind::SplashPotion | EntityKind::LingeringPotion => Cause::Magic,
                _ => Cause::Projectile,
            }
        } else {
            match kind {
                DamageType::Thorns => Cause::Thorns,
                DamageType::SonicBoom => Cause::SonicBoom,
                DamageType::FallingStalactite
                | DamageType::FallingBlock
                | DamageType::FallingAnvil => Cause::FallingBlock,
                DamageType::LightningBolt => Cause::Lightning,
                DamageType::Fall => Cause::Fall,
                DamageType::Magic => Cause::Magic,
                _ => default,
            }
        };
        return (cause, Blame::Entity);
    }
    match kind {
        DamageType::OutOfWorld => return (Cause::Void, Blame::Block(source.direct_block)),
        DamageType::Lava => return (Cause::Lava, Blame::Block(source.direct_block)),
        _ => {}
    }
    if source.direct_block.is_some() {
        let cause = match kind {
            DamageType::HotFloor => Cause::HotFloor,
            DamageType::Magic => Cause::Magic,
            DamageType::InFire => Cause::Fire,
            DamageType::Campfire => Cause::Campfire,
            _ => Cause::Contact,
        };
        return (cause, Blame::Block(source.direct_block));
    }
    let cause = match kind {
        DamageType::InFire => Cause::Fire,
        DamageType::Starve => Cause::Starvation,
        DamageType::Wither => Cause::Wither,
        DamageType::InWall => Cause::Suffocation,
        DamageType::Drown => Cause::Drowning,
        DamageType::OnFire => Cause::FireTick,
        DamageType::Magic if source.flavor == DamageFlavor::Poison => Cause::Poison,
        DamageType::Magic => Cause::Magic,
        DamageType::Fall => Cause::Fall,
        DamageType::FlyIntoWall => Cause::FlyIntoWall,
        DamageType::Cramming => Cause::Cramming,
        DamageType::DryOut => Cause::Dryout,
        DamageType::Freeze => Cause::Freeze,
        DamageType::GenericKill => Cause::Kill,
        DamageType::OutsideBorder => Cause::WorldBorder,
        _ => Cause::Custom,
    };
    (cause, Blame::Nobody)
}

fn damage_kind(source: &DamageSource) -> EventKind {
    match blame_of(source).1 {
        Blame::Block(_) => EventKind::EntityDamageByBlock,
        Blame::Entity => EventKind::EntityDamageByEntity,
        Blame::Nobody => EventKind::EntityDamage,
    }
}

pub(crate) fn settled_damage(patch: Option<EventPatch>) -> Option<f64> {
    match patch {
        Some(EventPatch::EntityDamage(patch)) => patch.damage,
        Some(EventPatch::EntityDamageByEntity(patch)) => patch.damage,
        Some(EventPatch::EntityDamageByBlock(patch)) => patch.damage,
        _ => None,
    }
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn struck_entity(&self, victim: Struck) -> Option<EntityId> {
        match victim {
            Struck::Player(id) => self.players.get(&id).map(|player| player.entity_id),
            Struck::Mob(id)
            | Struck::Item(id)
            | Struck::Projectile(id)
            | Struck::Crystal(id)
            | Struck::Hanging(id)
            | Struck::Stand(id)
            | Struck::Npc(id) => Some(id),
        }
    }

    pub(crate) fn struck(&self, id: EntityId) -> Struck {
        if self
            .entities
            .store
            .get(id)
            .is_some_and(|entity| entity.base.kind == rspigot_entities::EntityKind::EndCrystal)
        {
            return Struck::Crystal(id);
        }
        if self.entities.store.get(id).is_some_and(|entity| {
            matches!(
                entity.state,
                EntityState::Hanging(_) | EntityState::Cushion(_)
            )
        }) {
            return Struck::Hanging(id);
        }
        if let Some(stand) = self.stand_struck(id) {
            return stand;
        }
        self.player_of_entity(id)
            .map_or(Struck::Mob(id), Struck::Player)
    }

    pub(crate) fn strike(
        &mut self,
        cause: Option<PlayerId>,
        victim: Struck,
        source: &DamageSource,
        amount: f32,
        then: AfterHurt,
    ) -> bool {
        if let Some(entity) = self.struck_entity(victim)
            && self.is_vehicle_entity(entity)
        {
            return self.strike_vehicle(entity, source, amount, then);
        }
        let asked = match victim {
            Struck::Player(id) => self.ask_hurt_player(id, source, amount),
            Struck::Mob(id) => self.ask_hurt_mob(id, source, amount),
            Struck::Item(id) => self.ask_hurt_item(id, source, amount),
            Struck::Projectile(id) => self.ask_hurt_projectile(id, amount),
            Struck::Crystal(id) => self.ask_hurt_crystal(id, source, amount),
            Struck::Hanging(id) => self.ask_hurt_hanging(id, source).then_some(amount),
            Struck::Stand(id) => self.ask_hurt_stand(id, source).then_some(amount),
            Struck::Npc(id) => self.entities.npcs.get(id).map(|_| amount),
        };
        let (Some(amount), Some(subject)) = (asked, self.struck_entity(victim)) else {
            self.after_hurt(then, Outcome::Missed);
            return false;
        };
        let kind = damage_kind(source);
        if !self.listened(kind) {
            return self.land_hurt(victim, source, amount, then, false);
        }
        self.impacts.last = None;
        let lane = self.lane_for(cause, subject);
        let step = HurtStep {
            kind,
            victim,
            source: source.clone(),
            amount,
            then,
        };
        self.fire(lane, Continuation::Hurt(Box::new(step)), move |server| {
            server.hurt_payload(victim, source, amount)
        });
        self.impacts.last.take().unwrap_or(true)
    }

    pub(crate) fn strike_behind(
        &mut self,
        lane: Lane,
        victim: Struck,
        source: DamageSource,
        amount: f32,
        then: AfterHurt,
    ) {
        let step = HurtStep {
            kind: damage_kind(&source),
            victim,
            source,
            amount,
            then,
        };
        self.fire_deferred(lane, Continuation::Strike(Box::new(step)));
    }

    pub(crate) fn strike_at_head(&mut self, step: HurtStep) {
        let HurtStep {
            victim,
            source,
            amount,
            then,
            ..
        } = step;
        self.strike(None, victim, &source, amount, then);
    }

    fn hurt_payload(
        &self,
        victim: Struck,
        source: &DamageSource,
        amount: f32,
    ) -> Option<EventPayload> {
        let entity = self.subject_view(self.struck_entity(victim)?)?;
        let entity_type = entity.kind.clone();
        let final_damage = f64::from(match victim {
            Struck::Player(id) => self.player_final_damage(id, source, amount),
            Struck::Mob(id) => {
                let self_inflicted = source
                    .causing
                    .as_ref()
                    .is_some_and(|causing| causing.entity == id);
                self.mob_final_damage(id, source, self_inflicted, amount)
            }
            Struck::Item(_)
            | Struck::Projectile(_)
            | Struck::Crystal(_)
            | Struck::Hanging(_)
            | Struck::Stand(_)
            | Struck::Npc(_) => amount,
        });
        let damage = f64::from(amount);
        let damage_source = self.damage_view(source);
        let (cause, blame) = blame_of(source);
        Some(match blame {
            Blame::Block(block) => EventPayload::EntityDamageByBlock(EntityDamageByBlock {
                cause,
                damage,
                damage_source,
                damager: block.map(|(pos, _)| pos),
                damager_block_state: block.map(|(pos, state)| snapshot_of(pos, state)),
                entity,
                entity_type,
                final_damage,
            }),
            Blame::Entity => EventPayload::EntityDamageByEntity(EntityDamageByEntity {
                cause,
                damage,
                damager: damage_source
                    .direct
                    .clone()
                    .or_else(|| damage_source.causing.clone())?,
                damage_source,
                entity,
                entity_type,
                final_damage,
            }),
            Blame::Nobody => EventPayload::EntityDamage(EntityDamage {
                cause,
                damage,
                damage_source,
                entity,
                entity_type,
                final_damage,
            }),
        })
    }

    pub(super) fn finish_hurt(&mut self, step: HurtStep, cancelled: bool, damage: Option<f64>) {
        let HurtStep {
            victim,
            source,
            amount,
            then,
            ..
        } = step;
        let amount = damage.map_or(amount, |damage| floored(damage as f32));
        let hurt = self.land_hurt(victim, &source, amount, then, cancelled);
        self.impacts.last = Some(hurt);
    }

    fn land_hurt(
        &mut self,
        victim: Struck,
        source: &DamageSource,
        amount: f32,
        then: AfterHurt,
        cancelled: bool,
    ) -> bool {
        let outcome = if cancelled {
            Outcome::Cancelled
        } else if self.abandoned(&then) {
            return false;
        } else {
            let hurt = match victim {
                Struck::Player(id) => self.apply_hurt_player(id, source, amount),
                Struck::Mob(id) => self.apply_hurt_mob(id, source, amount),
                Struck::Item(id) => self.apply_hurt_item(id, amount),
                Struck::Projectile(id) => self.apply_hurt_projectile(id, source),
                Struck::Crystal(id) => self.apply_hurt_crystal(id, source),
                Struck::Hanging(id) => self.apply_hurt_hanging(id, source),
                Struck::Stand(id) => self.apply_hurt_stand(id, source),
                Struck::Npc(_) => false,
            };
            if hurt {
                self.emit_damage_event(victim);
                if matches!(victim, Struck::Player(_) | Struck::Mob(_))
                    && let Some(entity) = self.struck_entity(victim)
                {
                    self.run_post_attack(source, entity);
                }
            }
            if hurt { Outcome::Hurt } else { Outcome::Missed }
        };
        if let Struck::Mob(id) = victim {
            self.kind_hurt_settled(id, source);
        }
        self.after_hurt(then, outcome);
        outcome.hurt()
    }

    fn emit_damage_event(&mut self, victim: Struck) {
        let entity = match victim {
            Struck::Player(id) => self.players.get(&id).map(|player| player.entity_id),
            Struck::Mob(id) => Some(id),
            Struck::Item(_)
            | Struck::Projectile(_)
            | Struck::Crystal(_)
            | Struck::Hanging(_)
            | Struck::Stand(_)
            | Struck::Npc(_) => None,
        };
        let Some(entity) = entity else {
            return;
        };
        if let Some(at) = self.sculk_entity_position(entity) {
            self.game_event(
                GameEvent::EntityDamage,
                at,
                GameEventContext::of(Some(entity)),
            );
        }
    }

    fn abandoned(&self, then: &AfterHurt) -> bool {
        let attacker = match then {
            AfterHurt::Attack(follow) => follow.attacker,
            AfterHurt::Sweep(follow) => follow.attacker,
            AfterHurt::MobAttack(follow) => return !self.living_entity_alive(follow.attacker),
            _ => return false,
        };
        self.players
            .get(&attacker)
            .is_none_or(|player| player.vitals.is_dead())
    }

    pub(crate) fn after_hurt(&mut self, then: AfterHurt, outcome: Outcome) {
        match then {
            AfterHurt::Nothing => {}
            AfterHurt::Attack(follow) => self.finish_attack(*follow, outcome.hurt()),
            AfterHurt::Sweep(follow) => self.finish_sweep(follow, outcome.hurt()),
            AfterHurt::MobAttack(follow) => self.finish_mob_attack(follow, outcome.hurt()),
            AfterHurt::Ram(follow) => self.finish_ram(follow),
            AfterHurt::Arrow(follow) => self.finish_arrow_hit(follow, outcome.hurt()),
            AfterHurt::Thrown(follow) => self.finish_thrown_hit(follow),
            AfterHurt::Hurting(follow) => self.finish_hurting_hit(follow, outcome.hurt()),
            AfterHurt::Bullet(follow) => self.finish_bullet_hit(follow, outcome.hurt()),
            AfterHurt::Burn(follow) => {
                if outcome.hurt() {
                    self.burn_sound(follow);
                }
            }
            AfterHurt::Blast(follow) => {
                if outcome != Outcome::Cancelled {
                    self.blast_knockback(follow);
                }
            }
        }
    }

    fn ask_hurt_item(&self, id: EntityId, source: &DamageSource, amount: f32) -> Option<f32> {
        let entity = self.entities.store.get(id)?;
        (matches!(entity.state, EntityState::Item(_))
            && !entity.base.is_removed()
            && self.config.rules.mob_griefing
            && !crate::items::item_ignores(&entity.base, source.kind))
        .then_some(floored(amount))
    }

    fn ask_hurt_projectile(&self, id: EntityId, amount: f32) -> Option<f32> {
        let entity = self.entities.store.get(id)?;
        let shootable = match entity.base.kind {
            rspigot_entities::EntityKind::Fireball => {
                matches!(entity.state, EntityState::Hurting(_))
            }
            rspigot_entities::EntityKind::ShulkerBullet => {
                matches!(entity.state, EntityState::Bullet(_))
            }
            _ => false,
        };
        (shootable && !entity.base.is_removed()).then_some(amount)
    }

    fn apply_hurt_projectile(&mut self, id: EntityId, source: &DamageSource) -> bool {
        if self
            .entities
            .store
            .get(id)
            .is_some_and(|entity| entity.base.kind == rspigot_entities::EntityKind::ShulkerBullet)
        {
            return self.bullet_shot_down(id);
        }
        let Some(attacker) = source.causing.as_ref().and_then(|causing| causing.player) else {
            return false;
        };
        let Some(player) = self.players.get(&attacker) else {
            return false;
        };
        let (uuid, rotation) = (player.profile.id.0, player.rotation);
        let look = rspigot_domain::mth::view_vector(rotation.pitch, rotation.yaw);
        self.deflect_projectile(id, uuid, look);
        false
    }

    fn apply_hurt_item(&mut self, id: EntityId, amount: f32) -> bool {
        let Some(EntityState::Item(state)) = self.entities.store.get_mut(id).map(|e| &mut e.state)
        else {
            return false;
        };
        state.health -= amount.ceil() as i32;
        if state.health <= 0 {
            self.spill_destroyed_item(id);
            self.remove_entity(id, RemovalReason::Killed, Some(EntityRemoveCause::Death));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::{DamageFlavor, SourceEntity};
    use rspigot_domain::Vec3;
    use rspigot_domain::text::Component;
    use rspigot_entities::EntityKind;

    fn entity(kind: EntityKind) -> SourceEntity {
        SourceEntity {
            entity: EntityId(1),
            player: None,
            kind,
            creative: false,
            name: Component::text("x"),
            position: Vec3::new(0.0, 0.0, 0.0),
        }
    }

    fn block() -> Option<(BlockPos, BlockStateId)> {
        Some((BlockPos::new(0, 0, 0), BlockStateId(1)))
    }

    fn cause(source: &DamageSource) -> EntityDamageCause {
        blame_of(source).0
    }

    fn lone(kind: DamageType) -> EntityDamageCause {
        cause(&DamageSource::new(kind))
    }

    fn by(kind: DamageType, who: EntityKind) -> EntityDamageCause {
        cause(&DamageSource::by(kind, entity(who)))
    }

    fn at_block(kind: DamageType) -> EntityDamageCause {
        cause(&DamageSource::from_block(kind, block()))
    }

    #[test]
    fn causeless_damage_follows_the_spigot_table() {
        use EntityDamageCause as C;
        let table = [
            (DamageType::InWall, C::Suffocation),
            (DamageType::Cramming, C::Cramming),
            (DamageType::Freeze, C::Freeze),
            (DamageType::OutsideBorder, C::WorldBorder),
            (DamageType::HotFloor, C::Custom),
            (DamageType::Campfire, C::Custom),
            (DamageType::Stalagmite, C::Custom),
            (DamageType::SonicBoom, C::Custom),
            (DamageType::Fireworks, C::BlockExplosion),
            (DamageType::Explosion, C::BlockExplosion),
            (DamageType::BadRespawnPoint, C::BlockExplosion),
            (DamageType::PlayerExplosion, C::BlockExplosion),
            (DamageType::InFire, C::Fire),
            (DamageType::Starve, C::Starvation),
            (DamageType::Wither, C::Wither),
            (DamageType::Drown, C::Drowning),
            (DamageType::OnFire, C::FireTick),
            (DamageType::Magic, C::Magic),
            (DamageType::Fall, C::Fall),
            (DamageType::FlyIntoWall, C::FlyIntoWall),
            (DamageType::DryOut, C::Dryout),
            (DamageType::GenericKill, C::Kill),
            (DamageType::Generic, C::Custom),
            (DamageType::OutOfWorld, C::Void),
            (DamageType::Lava, C::Lava),
        ];
        for (kind, expected) in table {
            assert_eq!(lone(kind), expected, "{kind:?}");
        }
    }

    #[test]
    fn a_flavored_causeless_damage_names_poison() {
        let poison = DamageSource::new(DamageType::Magic).poison();
        assert_eq!(cause(&poison), EntityDamageCause::Poison);
        assert_eq!(poison.flavor, DamageFlavor::Poison);
    }

    #[test]
    fn block_damage_follows_the_spigot_table() {
        use EntityDamageCause as C;
        let table = [
            (DamageType::Cactus, C::Contact),
            (DamageType::SweetBerryBush, C::Contact),
            (DamageType::Stalagmite, C::Contact),
            (DamageType::FallingStalactite, C::Contact),
            (DamageType::FallingAnvil, C::Contact),
            (DamageType::HotFloor, C::HotFloor),
            (DamageType::Campfire, C::Campfire),
            (DamageType::InFire, C::Fire),
            (DamageType::Magic, C::Magic),
            (DamageType::Generic, C::Contact),
            (DamageType::Lava, C::Lava),
            (DamageType::OutOfWorld, C::Void),
        ];
        for (kind, expected) in table {
            assert_eq!(at_block(kind), expected, "{kind:?}");
        }
    }

    #[test]
    fn explosions_name_block_or_entity_explosions() {
        use EntityDamageCause as C;
        assert_eq!(
            by(DamageType::Explosion, EntityKind::Tnt),
            C::BlockExplosion
        );
        assert_eq!(
            by(DamageType::Explosion, EntityKind::Creeper),
            C::EntityExplosion
        );
        assert_eq!(
            by(DamageType::Fireworks, EntityKind::FireworkRocket),
            C::EntityExplosion
        );
        let tnt = DamageSource::by(DamageType::Explosion, entity(EntityKind::Tnt));
        assert!(matches!(blame_of(&tnt).1, Blame::Entity));
    }

    #[test]
    fn damage_with_an_author_follows_the_spigot_table() {
        use EntityDamageCause as C;
        assert_eq!(
            by(DamageType::MobAttack, EntityKind::Zombie),
            C::EntityAttack
        );
        assert_eq!(by(DamageType::Thorns, EntityKind::Zombie), C::Thorns);
        assert_eq!(by(DamageType::SonicBoom, EntityKind::Warden), C::SonicBoom);
        assert_eq!(
            by(DamageType::FallingStalactite, EntityKind::FallingBlock),
            C::FallingBlock
        );
        assert_eq!(
            by(DamageType::LightningBolt, EntityKind::LightningBolt),
            C::Lightning
        );
        assert_eq!(by(DamageType::Fall, EntityKind::Zombie), C::Fall);
        assert_eq!(by(DamageType::Magic, EntityKind::Witch), C::Magic);
        assert_eq!(
            by(DamageType::IndirectMagic, EntityKind::Witch),
            C::EntityAttack
        );
        assert_eq!(by(DamageType::Arrow, EntityKind::Arrow), C::Projectile);
        assert_eq!(
            by(DamageType::IndirectMagic, EntityKind::SplashPotion),
            C::Magic
        );
    }
}
