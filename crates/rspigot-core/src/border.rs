use std::sync::Arc;

use rspigot_domain::damage::DamageType;
use rspigot_domain::player::PlayerId;
use rspigot_domain::world_border::{BorderView, WorldBorder};
use rspigot_nbt::Compound;

use crate::chunks::{ChunkJob, Priority};
use crate::events::ClientEvent;
use crate::health::DamageSource;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

pub(crate) const BORDER_DATA: &str = "world_border";

impl<L: ClientLink> Server<L> {
    pub(crate) fn border_event(&self) -> ClientEvent {
        ClientEvent::Border(self.world.border.view(self.world.level.game_time))
    }

    pub(crate) fn broadcast_border_change(&mut self, before: &BorderView, after: &BorderView) {
        let mut events = Vec::new();
        if (before.center_x, before.center_z) != (after.center_x, after.center_z) {
            events.push(ClientEvent::BorderCenter {
                x: after.center_x,
                z: after.center_z,
            });
        }
        if (before.old_size, before.new_size, before.lerp_time)
            != (after.old_size, after.new_size, after.lerp_time)
        {
            events.push(if after.lerp_time > 0 {
                ClientEvent::BorderLerp {
                    old_size: after.old_size,
                    new_size: after.new_size,
                    time: after.lerp_time,
                }
            } else {
                ClientEvent::BorderSize(after.new_size)
            });
        }
        if before.warning_time != after.warning_time {
            events.push(ClientEvent::BorderWarningDelay(after.warning_time));
        }
        if before.warning_blocks != after.warning_blocks {
            events.push(ClientEvent::BorderWarningDistance(after.warning_blocks));
        }
        for event in events {
            self.push(Audience::Dimension(self.world.dimension.key.clone()), event);
        }
    }

    pub(crate) fn load_world_border(&mut self) {
        let Some(nbt) = self.world.level.world_border.take() else {
            return;
        };
        self.world.border = WorldBorder::from_nbt(&nbt, self.world.level.game_time);
        self.world.level.world_border = Some(nbt);
    }

    pub(crate) fn save_world_border(&mut self) {
        let nbt: Compound = self.world.border.to_nbt(self.world.level.game_time);
        self.world.level.world_border = Some(nbt);
    }

    pub(crate) fn save_world_border_data(&mut self) {
        self.save_world_border();
        if let Some(data) = &self.world.level.world_border {
            self.workers.submit(
                Priority::BACKGROUND,
                ChunkJob::SaveData {
                    dimension: Arc::clone(&self.world.dimension),
                    name: BORDER_DATA,
                    data: Arc::new(data.clone()),
                },
            );
        }
    }

    pub(crate) fn tick_border(&mut self) {
        let now = self.world.level.game_time;
        self.world.border.tick(now);
        let damage_per_block = self.world.border.damage_per_block();
        if damage_per_block <= 0.0 {
            return;
        }
        let safe_zone = self.world.border.safe_zone();
        let hurt: Vec<(PlayerId, f32)> = self
            .players
            .values()
            .filter(|player| !player.vitals.is_dead())
            .filter_map(|player| {
                let outside =
                    self.world
                        .border
                        .distance_to_border(player.position.x, player.position.z, now)
                        + safe_zone;
                (outside < 0.0).then(|| {
                    let amount = (-outside * damage_per_block).floor().max(1.0);
                    (player.id, amount as f32)
                })
            })
            .collect();
        for (id, amount) in hurt {
            self.hurt(id, &DamageSource::new(DamageType::OutsideBorder), amount);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use rspigot_domain::entity::living;
    use rspigot_domain::player::{ClientSettings, GameProfile};
    use rspigot_domain::{EntityId, Vec3};
    use rspigot_entities::EntityKind as Kind;

    use crate::config::{GameConfig, LevelData};
    use crate::events::Inbound;
    use crate::mob_actions::new_mob;
    use crate::server::Server;
    use crate::status::StatusBoard;
    use crate::world_state::tests::Quiet;

    use super::*;

    fn outside_the_border() -> (Server<Quiet>, PlayerId, EntityId) {
        let config = GameConfig {
            chunk_workers: 1,
            spawn_chunk_radius: 2,
            ..GameConfig::default()
        };
        let mut server = Server::new(
            config,
            LevelData::default(),
            Arc::new(Quiet),
            Arc::new(Quiet),
            StatusBoard::new(1),
        )
        .with_rng_seed(3);
        server.wait_for_spawn(Duration::from_secs(10));
        let id = PlayerId::offline("Alice");
        server.handle(Inbound::Join {
            profile: GameProfile {
                id,
                name: "Alice".to_owned(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: Quiet,
            address: [127, 0, 0, 1].into(),
            session: 1,
        });
        server.deliver();
        server.world.border.set_size(10.0);
        server.world.border.set_damage_per_block(2.0);
        server.world.border.set_safe_zone(0.0);
        let player = server.players.get_mut(&id).unwrap();
        player.position = Vec3::new(8.5, 64.0, 0.5);
        player.vitals.load_timeout = 0;
        let mut base = server.new_entity_base(Kind::Cow);
        base.position = Vec3::new(8.5, 63.0, 3.5);
        let cow = server.place_entity(new_mob(base)).expect("a cow");
        (server, id, cow)
    }

    #[test]
    fn a_player_outside_the_border_is_hurt_by_the_distance_times_the_damage_per_block() {
        let (mut server, id, _) = outside_the_border();
        let before = server.player_health(id).unwrap();
        server.tick_border();
        assert_eq!(server.player_health(id), Some(before - 7.0));
    }

    #[test]
    fn a_mob_outside_the_border_is_not_hurt_because_the_vanilla_border_damage_is_gated_on_players()
    {
        let (mut server, _, cow) = outside_the_border();
        let before = living::health(&server.entities.store.get(cow).unwrap().base);
        server.tick_border();
        for _ in 0..3 {
            server.tick();
        }
        let after = living::health(&server.entities.store.get(cow).unwrap().base);
        assert_eq!(after, before);
    }
}
