use rspigot_domain::EntityId;
use rspigot_domain::entity::living;
use rspigot_entities::EntityKind as Kind;

use crate::ports::ClientLink;
use crate::server::Server;

impl<L: ClientLink> Server<L> {
    pub(crate) fn inactive_villager_tick(&mut self, id: EntityId) {
        if !self.config.world_keys.tick_inactive_villagers {
            return;
        }
        let ticks = self.entities.store.get(id).is_some_and(|entity| {
            entity.base.kind == Kind::Villager
                && entity
                    .living()
                    .is_some_and(|state| living::effective_ai(&entity.base, state))
        });
        if ticks {
            self.villager_custom_ai_step(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use rspigot_domain::entity::species::villager;
    use rspigot_domain::player::{ClientSettings, GameProfile, PlayerId};

    use super::*;
    use crate::config::{GameConfig, LevelData};
    use crate::events::Inbound;
    use crate::status::StatusBoard;
    use crate::world_state::tests::Quiet;

    const UNHAPPY: i32 = 40;
    const TICKS: usize = 30;

    fn server(tick_inactive: bool) -> Server<Quiet> {
        let mut config = GameConfig {
            chunk_workers: 1,
            spawn_chunk_radius: 2,
            view_distance: 4,
            ..GameConfig::default()
        };
        config.activation.misc = 16;
        config.world_keys.tick_inactive_villagers = tick_inactive;
        let mut server = Server::new(
            config,
            LevelData::default(),
            Arc::new(Quiet),
            Arc::new(Quiet),
            StatusBoard::new(1),
        );
        server.wait_for_spawn(Duration::from_secs(10));
        server.handle(Inbound::Join {
            profile: GameProfile {
                id: PlayerId::offline("Alice"),
                name: "Alice".to_owned(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: Quiet,
            address: [127, 0, 0, 1].into(),
            session: 1,
        });
        server.refresh_mob_players();
        server
    }

    fn far_villager(server: &mut Server<Quiet>) -> EntityId {
        server.handle(Inbound::Console(
            "summon minecraft:villager 24.5 64 0.5".to_owned(),
        ));
        let mut found = None;
        for _ in 0..400 {
            server.tick();
            std::thread::sleep(Duration::from_millis(2));
            found = server
                .entities
                .store
                .iter()
                .find(|entity| entity.base.kind == Kind::Villager && entity.base.on_ground)
                .map(|entity| entity.base.id);
            if found.is_some() {
                break;
            }
        }
        let id = found.expect("a villager at rest");
        server.refresh_mob_players();
        if let Some(entity) = server.entities.store.get_mut(id) {
            villager::set_unhappy_counter(&mut entity.base, UNHAPPY);
        }
        id
    }

    fn unhappy_after_ticks(tick_inactive: bool) -> i32 {
        let mut server = server(tick_inactive);
        let id = far_villager(&mut server);
        for _ in 0..TICKS {
            server.tick();
        }
        server
            .entities
            .store
            .get(id)
            .map_or(-1, |entity| villager::unhappy_counter(&entity.base))
    }

    #[test]
    fn an_inactive_villager_still_runs_its_server_step_by_default() {
        assert_eq!(unhappy_after_ticks(true), UNHAPPY - TICKS as i32);
    }

    #[test]
    fn tick_inactive_villagers_false_skips_the_server_step_of_inactive_villagers() {
        assert!(unhappy_after_ticks(false) > UNHAPPY - TICKS as i32);
    }
}
