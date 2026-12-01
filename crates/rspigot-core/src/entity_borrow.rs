use rspigot_domain::EntityId;
use rspigot_domain::entity::Entity;

use crate::ports::ClientLink;
use crate::server::Server;

impl<L: ClientLink> Server<L> {
    pub(crate) fn with_borrowed_entity<R>(
        &mut self,
        id: EntityId,
        f: impl FnOnce(&mut Self, &mut Entity) -> R,
    ) -> Option<R> {
        let mut entity = self.entities.store.borrow(id)?;
        let result = f(self, &mut entity);
        self.entities.store.restore(entity);
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use rspigot_domain::{EntityId, Vec3};
    use rspigot_entities::EntityKind as Kind;

    use crate::config::{GameConfig, LevelData};
    use crate::mob_actions::new_mob;
    use crate::server::Server;
    use crate::status::StatusBoard;
    use crate::world_state::tests::Quiet;

    fn server() -> Server<Quiet> {
        let mut config = GameConfig {
            chunk_workers: 1,
            spawn_chunk_radius: 1,
            ..GameConfig::default()
        };
        config.activation.monsters = 0;
        config.activation.animals = 0;
        config.activation.misc = 0;
        config.activation.raiders = 0;
        let mut server = Server::new(
            config,
            LevelData::default(),
            Arc::new(Quiet),
            Arc::new(Quiet),
            StatusBoard::new(1),
        )
        .with_rng_seed(5);
        server.wait_for_spawn(Duration::from_secs(10));
        server
    }

    fn axolotl(server: &mut Server<Quiet>) -> EntityId {
        let mut base = server.new_entity_base(Kind::Axolotl);
        base.position = Vec3::new(0.5, 63.0, 0.5);
        server
            .place_entity(new_mob(base))
            .expect("the axolotl is placed")
    }

    #[test]
    fn a_borrowed_entity_is_modified_in_the_closure_and_restored_after_it() {
        let mut server = server();
        let id = axolotl(&mut server);
        let result = server.with_borrowed_entity(id, |_, entity| {
            entity.base.tick_count = 77;
            entity.base.tick_count
        });
        assert_eq!(result, Some(77));
        assert_eq!(server.entities.store.get(id).unwrap().base.tick_count, 77);
        assert_eq!(server.with_borrowed_entity(EntityId(-5), |_, _| ()), None);
    }

    #[test]
    #[should_panic]
    fn looking_the_borrowed_entity_up_in_the_closure_panics_in_debug() {
        let mut server = server();
        let id = axolotl(&mut server);
        server.with_borrowed_entity(id, |server, _| {
            let _ = server.entities.store.get(id);
        });
    }

    #[test]
    fn an_axolotl_out_of_water_ticks_n_times_with_old_position_and_falling_air_and_stays_in_the_store()
     {
        let mut server = server();
        server.world.chunks.hold_timed(
            rspigot_domain::ChunkPos::new(0, 0),
            10_000,
            true,
            &server.workers,
        );
        server.tick();
        let id = axolotl(&mut server);
        server.tick();
        let first = server
            .entities
            .store
            .get(id)
            .expect("present")
            .base
            .tick_count;
        let air = server.entities.store.get(id).unwrap().base.air_supply();
        let mut previous = server.entities.store.get(id).unwrap().base.position;
        let mut last_air = air;
        for n in 1..=10u32 {
            server.tick();
            let entity = server.entities.store.get(id).expect("still present");
            assert_eq!(entity.base.tick_count, first.wrapping_add(n as _));
            assert_eq!(entity.base.old_position, previous);
            previous = entity.base.position;
            last_air = entity.base.air_supply();
        }
        assert!(last_air < air, "{last_air} {air}");
    }

    #[test]
    fn a_zombie_in_water_ticks_n_times_with_old_position_and_stays_in_the_store() {
        let mut server = server();
        server.world.chunks.hold_timed(
            rspigot_domain::ChunkPos::new(0, 0),
            10_000,
            true,
            &server.workers,
        );
        server.tick();
        for x in 0..=4 {
            for z in 0..=4 {
                for y in 58..=70 {
                    server.set_block(
                        rspigot_domain::BlockPos::new(x, y, z),
                        rspigot_blocks::BlockKind::Water.default_state(),
                    );
                }
            }
        }
        let mut base = server.new_entity_base(Kind::Zombie);
        base.position = Vec3::new(2.5, 62.0, 2.5);
        let id = server
            .place_entity(new_mob(base))
            .expect("the zombie is placed");
        server.tick();
        let first = server.entities.store.get(id).unwrap().base.tick_count;
        let mut previous = server.entities.store.get(id).unwrap().base.position;
        for n in 1..=10u32 {
            server.tick();
            let entity = server.entities.store.get(id).expect("still present");
            assert_eq!(entity.base.tick_count, first.wrapping_add(n as _));
            assert_eq!(entity.base.old_position, previous);
            previous = entity.base.position;
            assert!(entity.base.eye_in_water);
        }
    }

    #[test]
    fn the_tick_scratch_is_empty_and_keeps_its_capacity_between_ticks() {
        let mut server = server();
        server.world.chunks.hold_timed(
            rspigot_domain::ChunkPos::new(0, 0),
            10_000,
            true,
            &server.workers,
        );
        server.tick();
        axolotl(&mut server);
        server.tick();
        server.tick();
        assert!(server.entities.tick_scratch.is_empty());
        assert!(server.entities.tick_scratch.capacity() > 0);
    }
}
