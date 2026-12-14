use rspigot_domain::EntityId;
use rspigot_domain::entity::{Entity, EntityState};
use rspigot_domain::player::PlayerId;

use crate::events::Hand;
use crate::plugins::decisions::Continuation;
use crate::plugins::events::{EntityShootBow, EntityShootBowPatch, Face, ProjectileHit};
use crate::plugins::objects::slot_of;
use crate::plugins::steps::{Draw, Shooter, ShotStep};
use crate::plugins::{EventPayload, spec_of, view_of_entity};
use crate::ports::ClientLink;
use crate::server::Server;

const BOW_DURABILITY_USE: i32 = 1;

pub(crate) fn face_of(face: rspigot_blocks::Face) -> Face {
    match face {
        rspigot_blocks::Face::Down => Face::Down,
        rspigot_blocks::Face::Up => Face::Up,
        rspigot_blocks::Face::North => Face::North,
        rspigot_blocks::Face::South => Face::South,
        rspigot_blocks::Face::West => Face::West,
        rspigot_blocks::Face::East => Face::East,
    }
}

impl<L: ClientLink> Server<L> {
    fn shooter_entity(&self, shooter: Shooter) -> Option<EntityId> {
        match shooter {
            Shooter::Player(id) => self.players.get(&id).map(|player| player.entity_id),
            Shooter::Mob(id) | Shooter::Crossbow { mob: id, .. } => Some(id),
        }
    }

    pub(crate) fn shoot_bow(&mut self, shooter: Shooter, draw: Draw, arrow: Entity) {
        let Some(entity) = self.shooter_entity(shooter) else {
            return;
        };
        let projectile = view_of_entity(&arrow);
        let Draw {
            weapon,
            ammo,
            hand,
            force,
        } = draw;
        let lane = self.lane_for(None, entity);
        let step = ShotStep {
            shooter,
            force,
            arrow,
        };
        self.fire(lane, Continuation::Shoot(Box::new(step)), move |server| {
            let entity = server.subject_view(entity)?;
            Some(EventPayload::EntityShootBow(EntityShootBow {
                bow: weapon.as_ref().map(spec_of),
                consumable: ammo.as_ref().map(spec_of),
                consume_item: true,
                entity_type: entity.kind.clone(),
                entity,
                force,
                hand: slot_of(hand),
                projectile,
            }))
        });
    }

    pub(super) fn finish_shot(
        &mut self,
        step: ShotStep,
        cancelled: bool,
        patch: EntityShootBowPatch,
    ) {
        let ShotStep {
            shooter,
            force,
            arrow,
        } = step;
        let Some(entity) = self.shooter_entity(shooter) else {
            return;
        };
        let present = match shooter {
            Shooter::Player(id) => self
                .players
                .get(&id)
                .is_some_and(|player| !player.vitals.is_dead()),
            Shooter::Mob(_) | Shooter::Crossbow { .. } => self.entities.store.get(entity).is_some(),
        };
        if !present {
            return;
        }
        if cancelled {
            if let Shooter::Player(id) = shooter {
                self.bow_sound(id, force);
            }
            return;
        }
        let worn_hand = match shooter {
            Shooter::Player(id) => self.hand_holding_shot_weapon(id, &arrow),
            _ => None,
        };
        let replaced = patch
            .projectile
            .is_some_and(|projectile| projectile.id != arrow.base.id);
        if !replaced {
            self.add_entity(arrow, crate::plugins::events::CreatureSpawnReason::Default);
        }
        match shooter {
            Shooter::Player(id) => {
                self.bow_sound(id, force);
                if let Some(hand) = worn_hand {
                    self.hurt_and_break(id, hand, BOW_DURABILITY_USE);
                }
            }
            Shooter::Mob(id) => self.skeleton_sound(id),
            Shooter::Crossbow { mob, hand, wear } => self.crossbow_wear(mob, hand, wear),
        }
    }

    fn hand_holding_shot_weapon(&self, id: PlayerId, arrow: &Entity) -> Option<Hand> {
        let EntityState::Arrow(state) = &arrow.state else {
            return None;
        };
        let weapon = state.weapon.as_ref()?;
        let player = self.players.get(&id)?;
        [Hand::Main, Hand::Off].into_iter().find(|hand| {
            self.hand_slot_of(id, *hand)
                .is_some_and(|slot| player.inventory.get(slot) == Some(weapon))
        })
    }

    pub(crate) fn ask_projectile_hit(&mut self, arrow: EntityId, target: EntityId) {
        let lane = self.lane_for(None, target);
        self.fire(
            lane,
            Continuation::ProjectileHit { arrow, target },
            move |server| {
                let entity = server.entity_view(arrow)?;
                Some(EventPayload::ProjectileHit(ProjectileHit {
                    entity_type: entity.kind.clone(),
                    entity,
                    hit_block: None,
                    hit_block_face: None,
                    hit_entity: Some(server.subject_view(target)?),
                }))
            },
        );
    }

    pub(crate) fn notice_block_hit(
        &mut self,
        arrow: EntityId,
        hit: rspigot_domain::entity::raycast::BlockHit,
    ) {
        let (pos, face) = (hit.pos, hit.face);
        let lane = self.lane_for(None, arrow);
        self.fire(
            lane,
            Continuation::Notice(crate::plugins::EventKind::ProjectileHit),
            move |server| {
                let entity = server.entity_view(arrow)?;
                Some(EventPayload::ProjectileHit(ProjectileHit {
                    entity_type: entity.kind.clone(),
                    entity,
                    hit_block: Some(pos),
                    hit_block_face: Some(face_of(face)),
                    hit_entity: None,
                }))
            },
        );
        self.projectile_hit_state(arrow, hit);
    }

    pub(crate) fn projectile_waits(&self, projectile: EntityId) -> bool {
        self.decisions.anywhere(|then| match then {
            Continuation::ProjectileHit { arrow: waiting, .. } => *waiting == projectile,
            Continuation::Hurt(step) | Continuation::Strike(step) => match step.then {
                crate::plugins::AfterHurt::Arrow(follow) => follow.arrow == projectile,
                crate::plugins::AfterHurt::Thrown(follow) => follow.projectile == projectile,
                crate::plugins::AfterHurt::Hurting(follow) => follow.projectile == projectile,
                crate::plugins::AfterHurt::Bullet(follow) => follow.projectile == projectile,
                _ => false,
            },
            Continuation::Ignite(step) => step.projectile == projectile,
            Continuation::Prime(step) => {
                step.kind == crate::plugins::steps::PrimeKind::Projectile
                    && step.source == projectile
            }
            Continuation::EntityExplode(step) => step.discard == Some(projectile),
            Continuation::Splash(step) => step.potion == projectile,
            Continuation::Linger(step) => step.potion == projectile,
            _ => false,
        })
    }

    pub(super) fn finish_projectile_hit(
        &mut self,
        arrow: EntityId,
        target: EntityId,
        cancelled: bool,
    ) {
        if cancelled {
            return;
        }
        let Some(entity) = self.entities.store.get(arrow) else {
            return;
        };
        let thrown = matches!(entity.state, EntityState::Thrown(_));
        let hurting = matches!(entity.state, EntityState::Hurting(_));
        let bullet = matches!(entity.state, EntityState::Bullet(_));
        let hook = matches!(entity.state, EntityState::Hook(_));
        let rocket = matches!(entity.state, EntityState::Firework(_));
        if rocket {
            self.rocket_hit_entity(arrow);
        } else if hook {
            self.hook_hit_entity(arrow, target);
        } else if bullet {
            self.bullet_hit_entity(arrow, target);
        } else if thrown {
            self.thrown_hit_entity(arrow, target);
        } else if hurting {
            self.hurting_hit_entity(arrow, target);
        } else if self.is_cushion(target) || self.living_entity_alive(target) {
            self.arrow_hit_entity(arrow, target);
        }
    }
}
