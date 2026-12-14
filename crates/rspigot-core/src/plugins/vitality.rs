use rspigot_domain::EntityId;
use rspigot_domain::entity::living::DAMAGE_COOLDOWN;
use rspigot_domain::entity::{Entity, EntityState};
use rustc_hash::FxHashSet;

use crate::plugins::edits::EntityEdit;
use crate::plugins::extras::DamageStateView;
use crate::ports::ClientLink;
use crate::server::Server;

const SIGHT_RANGE: f64 = 128.0;

#[derive(Debug, Default)]
pub(crate) struct Collisions(FxHashSet<EntityId>);

impl Collisions {
    pub(crate) fn passes_through(&self, entity: EntityId) -> bool {
        self.0.contains(&entity)
    }

    fn set(&mut self, entity: EntityId, collidable: bool) {
        if collidable {
            self.0.remove(&entity);
        } else {
            self.0.insert(entity);
        }
    }

    pub(crate) fn retain(&mut self, alive: impl Fn(EntityId) -> bool) {
        self.0.retain(|entity| alive(*entity));
    }
}

fn living_mut(entity: &mut Entity) -> Option<&mut rspigot_domain::entity::living::LivingState> {
    match &mut entity.state {
        EntityState::Living(living) => Some(living),
        _ => None,
    }
}

impl<L: ClientLink> Server<L> {
    pub(super) fn vitality_edit(&mut self, id: EntityId, edit: &EntityEdit) -> Result<(), String> {
        match *edit {
            EntityEdit::SetNoDamageTicks(ticks) => {
                if ticks < 0 {
                    return Err(format!("{ticks} ticks is negative"));
                }
                if let Some(player) = self.player_by_entity_mut(id) {
                    player.vitals.damage_cooldown = ticks.unsigned_abs();
                    return Ok(());
                }
                let living = self
                    .entities
                    .store
                    .get_mut(id)
                    .and_then(living_mut)
                    .ok_or("the entity is not a living entity")?;
                living.damage.cooldown = ticks;
            }
            EntityEdit::SetLastDamage(damage) => {
                if !damage.is_finite() || damage < 0.0 {
                    return Err(format!("{damage} is not a damage"));
                }
                if let Some(player) = self.player_by_entity_mut(id) {
                    player.vitals.last_hurt = damage;
                    return Ok(());
                }
                let living = self
                    .entities
                    .store
                    .get_mut(id)
                    .and_then(living_mut)
                    .ok_or("the entity is not a living entity")?;
                living.last_hurt = damage;
            }
            EntityEdit::SetCollidable(collidable) => {
                if self.player_by_entity(id).is_none() && self.entities.store.get(id).is_none() {
                    return Err("the entity is gone".to_owned());
                }
                self.plugins.collisions.set(id, collidable);
            }
            _ => return Err("this edit is not a vitality edit".to_owned()),
        }
        Ok(())
    }

    pub(super) fn damage_state_of(&self, id: EntityId) -> Option<DamageStateView> {
        let collidable = !self.plugins.collisions.passes_through(id);
        if let Some(player) = self.player_by_entity(id) {
            return Some(DamageStateView {
                no_damage_ticks: i32::try_from(player.vitals.damage_cooldown).unwrap_or(i32::MAX),
                max_no_damage_ticks: DAMAGE_COOLDOWN,
                last_damage: player.vitals.last_hurt,
                collidable,
            });
        }
        match &self.entities.store.get(id)?.state {
            EntityState::Living(living) => Some(DamageStateView {
                no_damage_ticks: living.damage.cooldown,
                max_no_damage_ticks: DAMAGE_COOLDOWN,
                last_damage: living.last_hurt,
                collidable,
            }),
            _ => None,
        }
    }

    fn sight_eye(&self, id: EntityId) -> Option<rspigot_domain::Vec3> {
        if let Some(player) = self.player_by_entity(id) {
            let at = player.position;
            return Some(rspigot_domain::Vec3::new(
                at.x,
                at.y + player.eye_height(),
                at.z,
            ));
        }
        let entity = self.entities.store.get(id)?;
        let at = entity.base.position;
        Some(rspigot_domain::Vec3::new(
            at.x,
            at.y + f64::from(entity.base.eye_height()),
            at.z,
        ))
    }

    pub(super) fn line_of_sight(&self, from: EntityId, to: EntityId) -> Option<bool> {
        let (from, to) = (self.sight_eye(from)?, self.sight_eye(to)?);
        if from.distance_squared(to) > SIGHT_RANGE * SIGHT_RANGE {
            return Some(false);
        }
        Some(rspigot_ai::clip_misses(&self.chunk_view(), from, to))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::commands::Target;
    use crate::config::{GameConfig, LevelData};
    use crate::status::StatusBoard;
    use crate::world_state::tests::Quiet;

    #[test]
    fn a_plugin_entity_that_is_not_collidable_is_pushed_by_nobody() {
        let config = GameConfig {
            chunk_workers: 1,
            spawn_chunk_radius: 1,
            ..GameConfig::default()
        };
        let mut server: Server<Quiet> = Server::new(
            config,
            LevelData::default(),
            Arc::new(Quiet),
            Arc::new(Quiet),
            StatusBoard::new(1),
        );
        server.wait_for_spawn(Duration::from_secs(10));
        let (ghost, other) = (EntityId(77), EntityId(78));
        let pair = |server: &Server<Quiet>| {
            (
                server.pushable_between(Target::Entity(ghost), Target::Entity(other)),
                server.pushable_between(Target::Entity(other), Target::Entity(ghost)),
            )
        };
        assert_eq!(pair(&server), (true, true));

        server.plugins.collisions.set(ghost, false);
        assert_eq!(pair(&server), (false, false));
        assert!(server.pushable_between(Target::Entity(other), Target::Entity(EntityId(79))));

        server.plugins.collisions.set(ghost, true);
        assert_eq!(pair(&server), (true, true));
    }
}
