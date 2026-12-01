use rand::Rng;
use rspigot_domain::entity::living;
use rspigot_domain::entity::save;
use rspigot_domain::world::Difficulty;
use rspigot_domain::{ChunkPos, EntityId, Vec3};
use rspigot_entities::EntityKind;
use rspigot_nbt::{Compound, Tag};
use uuid::Uuid;

use rspigot_domain::damage::DamageType;
use rspigot_domain::entity::{EntityState, Pose, RemovalReason};
use rspigot_domain::player::PlayerId;
use rspigot_entities::SoundSource;

use crate::health::DamageSource;
use crate::mob_actions::new_mob;
use crate::plugins::events::{CreatureSpawnReason, EntityRemoveCause, PlayerTeleportCause};
use crate::plugins::steps::Birth;
use crate::ports::ClientLink;
use crate::server::Server;

pub(crate) const PEARL_DAMAGE: f32 = 5.0;
pub(crate) const ENDERMITE_CHANCE: f32 = 0.05;
const TELEPORT_SOUND: &str = "minecraft:entity.player.teleport";
const PEARL_TICKET_TICKS: u64 = 40;
const PEARL_DIMENSION: &str = "ender_pearl_dimension";

impl<L: ClientLink> Server<L> {
    pub(crate) fn pearl_orphaned(&self, id: EntityId) -> bool {
        let Some(entity) = self.entities.store.get(id) else {
            return false;
        };
        let EntityState::Thrown(state) = &entity.state else {
            return false;
        };
        let Some(owner) = state.owner else {
            return false;
        };
        match self
            .thrown_owner_player(id)
            .and_then(|player| self.players.get(&player))
        {
            Some(player) => {
                player.vitals.is_dead() && self.config.rules.ender_pearls_vanish_on_death
            }
            None => self.entities.store.by_uuid(owner).is_none(),
        }
    }

    pub(crate) fn drop_orphaned_pearl(&mut self, id: EntityId) {
        self.remove_entity(
            id,
            RemovalReason::Discarded,
            Some(EntityRemoveCause::Despawn),
        );
    }

    pub(crate) fn pearl_hit(&mut self, id: EntityId) {
        let Some(position) = self.entities.store.get(id).map(|e| e.base.position) else {
            return;
        };
        let Some(player) = self.thrown_owner_player(id) else {
            self.pearl_hit_mob(id, position);
            return;
        };
        let ready = self
            .players
            .get(&player)
            .is_some_and(|p| !p.vitals.is_dead() && p.sleeping.is_none());
        if ready {
            self.ask_teleport(
                player,
                position,
                None,
                PlayerTeleportCause::EnderPearl,
                None,
            );
        }
    }

    fn pearl_hit_mob(&mut self, id: EntityId, position: Vec3) {
        let Some(EntityState::Thrown(thrown)) = self.entities.store.get(id).map(|e| &e.state)
        else {
            return;
        };
        let Some(owner) = thrown
            .owner
            .and_then(|uuid| self.entities.store.by_uuid(uuid))
        else {
            return;
        };
        let Some(entity) = self.entities.store.get_mut(owner) else {
            return;
        };
        let alive = !entity.base.is_removed()
            && entity.living().is_none_or(|living| {
                !living::is_dead_or_dying(&entity.base, living)
                    && entity.base.pose() != Pose::Sleeping
            });
        if !alive {
            return;
        }
        entity.base.velocity = Vec3::ZERO;
        entity.base.fall_distance = 0.0;
        self.relocate_tracked(owner, position, false, None);
        self.play_sound(
            None,
            position,
            TELEPORT_SOUND,
            SoundSource::Players,
            1.0,
            1.0,
        );
    }

    fn pearl_endermite(&mut self, player: PlayerId) {
        let Some(owner) = self.players.get(&player) else {
            return;
        };
        let (position, rotation) = (owner.position, owner.rotation);
        let roll = self.rng.random::<f32>();
        if !endermite_rolls(
            roll,
            self.world.level.spawn_monsters,
            self.world.difficulty == Difficulty::Peaceful,
        ) {
            return;
        }
        let mut entity = new_mob(self.new_entity_base(EntityKind::Endermite));
        entity.base.snap_to(position, rotation.yaw, rotation.pitch);
        self.spawn_entity(entity, Birth::of(CreatureSpawnReason::EnderPearl));
    }

    pub(crate) fn pearl_landed(&mut self, player: PlayerId) {
        let Some(owner) = self.players.get_mut(&player) else {
            return;
        };
        owner.vitals.fall_distance = 0.0;
        let position = owner.position;
        self.pearl_endermite(player);
        self.hurt(
            player,
            &DamageSource::new(DamageType::EnderPearl),
            PEARL_DAMAGE,
        );
        self.play_sound(
            None,
            position,
            TELEPORT_SOUND,
            SoundSource::Players,
            1.0,
            1.0,
        );
    }

    pub(crate) fn pearl_saves(&self, owner: Uuid) -> Vec<Compound> {
        let world = self.world.level.uuid;
        let dimension = self.world.dimension.key.to_string();
        self.entities
            .store
            .iter()
            .filter(|entity| entity.base.kind == EntityKind::EnderPearl)
            .filter(|entity| !entity.base.is_removed())
            .filter(|entity| {
                matches!(&entity.state, EntityState::Thrown(state) if state.owner == Some(owner))
            })
            .filter_map(|entity| self.entity_nbt(entity, world))
            .map(|mut nbt| {
                nbt.insert(PEARL_DIMENSION, dimension.as_str());
                nbt
            })
            .collect()
    }

    pub(crate) fn hold_pearl_chunks(&mut self, id: EntityId) {
        if self.thrown_owner_player(id).is_none() {
            return;
        }
        let Some(chunk) = self
            .entities
            .store
            .get(id)
            .map(|entity| entity.base.position.chunk())
        else {
            return;
        };
        self.hold_chunks_around(chunk);
    }

    pub(crate) fn hold_chunks_around(&mut self, chunk: ChunkPos) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                let at = ChunkPos::new(chunk.x + dx, chunk.z + dz);
                self.world.chunks.hold_timed(
                    at,
                    PEARL_TICKET_TICKS,
                    dx == 0 && dz == 0,
                    &self.workers,
                );
            }
        }
    }

    pub(crate) fn queue_saved_pearls(&mut self, pearls: &[Compound]) {
        let here = self.world.dimension.key.to_string();
        for nbt in pearls {
            if nbt.get_str(PEARL_DIMENSION).is_some_and(|key| key != here) {
                tracing::warn!("Skipping a saved ender pearl from another dimension");
                continue;
            }
            let Some(position) = pearl_position(nbt) else {
                continue;
            };
            let chunk = position.chunk();
            self.hold_chunks_around(chunk);
            self.pending_pearls.push((chunk, nbt.clone()));
        }
    }

    pub(crate) fn spawn_pending_pearls(&mut self) {
        if self.pending_pearls.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending_pearls);
        for (chunk, nbt) in pending {
            if !self.world.chunks.is_loaded(chunk) {
                self.hold_chunks_around(chunk);
                self.pending_pearls.push((chunk, nbt));
                continue;
            }
            let id = self.allocate_entity_id_for(EntityKind::EnderPearl);
            let uuid = self.random_uuid();
            match save::load_entity(&nbt, id, uuid) {
                Ok(entity) => {
                    let _ = self.place_entity(entity);
                    self.hold_chunks_around(chunk);
                }
                Err(error) => tracing::warn!(%error, "Skipping a saved ender pearl"),
            }
        }
    }
}

pub(crate) fn endermite_rolls(roll: f32, spawn_monsters: bool, peaceful: bool) -> bool {
    roll < ENDERMITE_CHANCE && spawn_monsters && !peaceful
}

fn pearl_position(nbt: &Compound) -> Option<Vec3> {
    let list = nbt.get_list("Pos").filter(|list| list.len() == 3)?;
    let mut axes = [0.0; 3];
    for (axis, tag) in axes.iter_mut().zip(list) {
        match tag {
            Tag::Double(value) => *axis = *value,
            _ => return None,
        }
    }
    Some(Vec3::new(axes[0], axes[1], axes[2]))
}

#[cfg(test)]
mod tests {
    use crate::events::{ClientEvent, Inbound, PlayerInput};
    use crate::mob_actions::new_mob;
    use crate::server::Server;
    use rspigot_domain::entity::Entity;
    use rspigot_domain::entity::thrown::ThrownState;
    use rspigot_domain::player::GameMode;
    use rspigot_domain::world::Difficulty;
    use rspigot_domain::{EntityId, Vec3};
    use rspigot_entities::EntityKind;
    use uuid::Uuid;

    use super::*;
    use crate::end_tests::arrive;

    #[test]
    fn an_endermite_needs_a_low_roll_monsters_and_no_peaceful_difficulty() {
        assert!(endermite_rolls(0.0, true, false));
        assert!(endermite_rolls(0.049, true, false));
        assert!(!endermite_rolls(0.05, true, false));
        assert!(!endermite_rolls(0.5, true, false));
        assert!(!endermite_rolls(0.0, false, false));
        assert!(!endermite_rolls(0.0, true, true));
    }

    fn landings(difficulty: Difficulty, monsters: bool) -> (usize, Vec3) {
        let (mut server, id, _) = arrive();
        server.world.difficulty = difficulty;
        server.world.level.spawn_monsters = monsters;
        let player = server.players.get_mut(&id).expect("player");
        player.game_mode = GameMode::Creative;
        let at = player.position;
        for _ in 0..400 {
            server.pearl_landed(id);
        }
        (server.entities_of(EntityKind::Endermite).len(), at)
    }

    #[test]
    fn repeated_landings_now_and_then_bring_an_endermite_at_the_player() {
        let (count, at) = landings(Difficulty::Normal, true);
        assert!((1..80).contains(&count), "{count}");
        let (mut server, id, _) = arrive();
        server.world.difficulty = Difficulty::Normal;
        server.players.get_mut(&id).expect("player").game_mode = GameMode::Creative;
        for _ in 0..400 {
            server.pearl_landed(id);
        }
        let mites = server.entities_of(EntityKind::Endermite);
        assert!(mites.iter().all(|mite| mite.position == at));
    }

    #[test]
    fn peaceful_or_monsterless_worlds_never_get_an_endermite() {
        assert_eq!(landings(Difficulty::Peaceful, true).0, 0);
        assert_eq!(landings(Difficulty::Normal, false).0, 0);
    }

    fn ground(server: &mut Server<crate::end_tests::Tap>, x: i32, z: i32) {
        server.set_block(
            rspigot_domain::BlockPos::new(x, 59, z),
            rspigot_blocks::BlockKind::Stone.default_state(),
        );
    }

    fn new_zombie(server: &mut Server<crate::end_tests::Tap>, at: Vec3) -> EntityId {
        let mut base = server.new_entity_base(EntityKind::Zombie);
        base.position = at;
        living::set_no_ai(&mut base, true);
        server.place_entity(new_mob(base)).expect("placed")
    }

    fn new_pearl(server: &mut Server<crate::end_tests::Tap>, owner: Uuid, at: Vec3) -> EntityId {
        let mut base = server.new_entity_base(EntityKind::EnderPearl);
        base.position = at;
        base.old_position = at;
        base.velocity = Vec3::new(0.0, -0.5, 0.0);
        let mut state = ThrownState::new(&mut base, 1);
        state.owner = Some(owner);
        let entity = Entity::new(base, EntityState::Thrown(Box::new(state)));
        server.place_entity(entity).expect("placed")
    }

    fn zombie_throws(dead: bool) -> (Server<crate::end_tests::Tap>, EntityId, Vec3) {
        let (mut server, alice, link) = arrive();
        server.handle(Inbound::Input {
            player: alice,
            input: PlayerInput::Loaded,
        });
        server.deliver();
        crate::end_tests::run_until(&mut server, 500, |server| {
            server.entity_ticking(rspigot_domain::ChunkPos::new(0, 0))
        });
        assert!(server.entity_ticking(rspigot_domain::ChunkPos::new(0, 0)));
        ground(&mut server, 5, 5);
        ground(&mut server, 10, 10);
        let zombie = new_zombie(&mut server, Vec3::new(10.5, 60.0, 10.5));
        let uuid = server.entities.store.get(zombie).expect("zombie").base.uuid;
        if dead {
            server.remove_entity(zombie, RemovalReason::Killed, None);
        }
        let pearl = new_pearl(&mut server, uuid, Vec3::new(5.5, 62.0, 5.5));
        link.take();
        let mut last = Vec3::new(5.5, 62.0, 5.5);
        for _ in 0..20 {
            if let Some(entity) = server.entities.store.get(pearl) {
                last = entity.base.position;
            }
            server.tick();
            server.deliver();
            if server.entities.store.get(pearl).is_none() {
                break;
            }
        }
        assert!(server.entities.store.get(pearl).is_none());
        let sounds = link
            .take()
            .into_iter()
            .filter(|event| {
                matches!(
                    event,
                    ClientEvent::Sound {
                        sound: TELEPORT_SOUND,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(sounds, usize::from(!dead));
        (server, zombie, last)
    }

    #[test]
    fn a_living_zombie_owner_is_taken_to_the_landing_with_no_speed_and_no_endermite() {
        let (server, zombie, landing) = zombie_throws(false);
        let entity = server.entities.store.get(zombie).expect("zombie");
        assert!((entity.base.position.x - landing.x).abs() < 0.01);
        assert!((entity.base.position.z - landing.z).abs() < 0.01);
        assert!(entity.base.position.y > 59.0 && entity.base.position.y < 62.0);
        assert_eq!(entity.base.velocity.x, 0.0);
        assert_eq!(entity.base.fall_distance, 0.0);
        assert!(server.entities_of(EntityKind::Endermite).is_empty());
    }

    #[test]
    fn a_pearl_whose_zombie_owner_is_dead_vanishes_without_a_teleport() {
        let (server, zombie, _) = zombie_throws(true);
        assert!(server.entities.store.get(zombie).is_none());
    }
}
