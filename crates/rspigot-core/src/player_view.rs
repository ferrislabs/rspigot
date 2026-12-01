use rspigot_domain::entity::view_anchor::ViewAnchor;
use rspigot_domain::{EntityId, Identifier};
use rustc_hash::FxHashSet;

use crate::ports::ClientLink;
use crate::server::Server;

#[derive(Debug, Default)]
pub struct PlayerView {
    pub(crate) anchor: Option<ViewAnchor>,
    pub(crate) dim: Option<Identifier>,
    pub(crate) edge: FxHashSet<EntityId>,
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn refresh_player_view(&mut self, player: rspigot_domain::player::PlayerId) {
        let Some(found) = self.players.get(&player) else {
            return;
        };
        let view_blocks = self.view_distance_blocks(found);
        let valid = found.view.anchor.is_some_and(|anchor| {
            anchor.still_valid(
                found.position.x,
                found.position.z,
                view_blocks,
                found.streamer.dropped(),
            )
        }) && found.view.dim.as_ref() == Some(&found.dim);
        if !valid {
            self.update_player_view(player);
            return;
        }
        let mut chunks = std::mem::take(&mut self.entities.chunk_scratch);
        let overflow = self
            .players
            .get_mut(&player)
            .is_some_and(|found| found.streamer.take_fresh(&mut chunks));
        if overflow {
            self.entities.chunk_scratch = chunks;
            self.update_player_view(player);
            return;
        }
        let mut ids = std::mem::take(&mut self.entities.view_scratch);
        ids.clear();
        for pos in chunks.iter().copied() {
            ids.extend(
                self.entities
                    .store
                    .in_chunk(pos)
                    .iter()
                    .copied()
                    .filter(|id| self.entities.tracked.contains_key(id)),
            );
        }
        if let Some(found) = self.players.get(&player) {
            ids.extend(found.view.edge.iter().copied());
        }
        for id in ids.iter().copied() {
            self.update_viewer(id, player);
        }
        ids.clear();
        self.entities.view_scratch = ids;
        chunks.clear();
        self.entities.chunk_scratch = chunks;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use proptest::prelude::*;
    use rspigot_domain::player::{ClientSettings, GameProfile, PlayerId};
    use rspigot_domain::text::Component;
    use rspigot_domain::{ChunkPos, EntityId, Vec3};
    use rspigot_entities::EntityKind as Kind;
    use rustc_hash::FxHashSet;

    use crate::config::{GameConfig, LevelData};
    use crate::events::{ClientEvent, Inbound};
    use crate::mob_actions::new_mob;
    use crate::ports::ClientLink;
    use crate::quiet_server::support::Quiet;
    use crate::server::Server;
    use crate::status::StatusBoard;

    #[derive(Clone, Default)]
    struct Tap(Arc<Mutex<Vec<ClientEvent>>>);

    impl Tap {
        fn take(&self) -> Vec<ClientEvent> {
            self.0
                .lock()
                .map(|mut events| std::mem::take(&mut *events))
                .unwrap_or_default()
        }
    }

    impl ClientLink for Tap {
        fn send(&self, event: ClientEvent) {
            if let Ok(mut events) = self.0.lock() {
                events.push(event);
            }
        }

        fn disconnect(&self, _: Component) {}

        fn is_connected(&self) -> bool {
            true
        }
    }

    fn server() -> Server<Tap> {
        let config = GameConfig {
            chunk_workers: 1,
            spawn_chunk_radius: 1,
            view_distance: 4,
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
        server.config.tracking.animals = 16;
        server.config.tracking.monsters = 40;
        server.config.tracking.monster_activation = 56;
        server
    }

    fn join(server: &mut Server<Tap>) -> (PlayerId, Tap) {
        let link = Tap::default();
        let id = PlayerId::offline("Walker");
        server.handle(Inbound::Join {
            profile: GameProfile {
                id,
                name: "Walker".to_owned(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: link.clone(),
            address: [127, 0, 0, 1].into(),
            session: 1,
        });
        server.deliver();
        link.take();
        (id, link)
    }

    fn place(server: &mut Server<Tap>, kind: Kind, x: f64, z: f64) -> EntityId {
        let mut base = server.new_entity_base(kind);
        base.position = Vec3::new(x, 64.0, z);
        server
            .place_entity(new_mob(base))
            .expect("the entity is placed")
    }

    fn oracle(server: &Server<Tap>, player: PlayerId) -> FxHashSet<EntityId> {
        let player = &server.players[&player];
        server
            .entities
            .tracked
            .iter()
            .filter(|(id, tracked)| {
                server
                    .entities
                    .store
                    .get(**id)
                    .is_some_and(|entity| server.sees(player, entity, tracked.range))
            })
            .map(|(id, _)| *id)
            .collect()
    }

    fn walk_to(server: &mut Server<Tap>, id: PlayerId, x: f64, z: f64) {
        let y = server.players[&id].position.y;
        server.apply_move(id, Some(Vec3::new(x, y, z)), None, true);
    }

    #[test]
    fn walking_within_the_anchor_distance_makes_no_full_scan() {
        let mut server = server();
        let (id, _link) = join(&mut server);
        let start = server.players[&id].position;
        let scans = server.entities.view_full_scans;
        for step in 1..=6 {
            walk_to(&mut server, id, start.x + f64::from(step), start.z);
        }
        assert_eq!(server.entities.view_full_scans, scans);
    }

    #[test]
    fn leaving_the_anchor_radius_makes_one_full_scan() {
        let mut server = server();
        let (id, _link) = join(&mut server);
        let start = server.players[&id].position;
        let scans = server.entities.view_full_scans;
        walk_to(&mut server, id, start.x + 9.0, start.z);
        assert_eq!(server.entities.view_full_scans, scans + 1);
        walk_to(&mut server, id, start.x + 10.0, start.z);
        assert_eq!(server.entities.view_full_scans, scans + 1);
    }

    #[test]
    fn changing_the_view_distance_makes_one_full_scan() {
        let mut server = server();
        let (id, _link) = join(&mut server);
        let position = server.players[&id].position;
        let scans = server.entities.view_full_scans;
        if let Some(player) = server.players.get_mut(&id) {
            player.streamer.set_view_distance(
                3,
                &mut server.world.chunks,
                &server.workers,
                &player.link,
            );
        }
        walk_to(&mut server, id, position.x, position.z);
        assert_eq!(server.entities.view_full_scans, scans + 1);
    }

    #[test]
    fn losing_a_chunk_makes_one_full_scan() {
        let mut server = server();
        let (id, _link) = join(&mut server);
        let position = server.players[&id].position;
        let chunk = ChunkPos::new(1, 0);
        if let Some(player) = server.players.get_mut(&id) {
            player.streamer.mark_sent(chunk);
        }
        walk_to(&mut server, id, position.x, position.z);
        let scans = server.entities.view_full_scans;
        if let Some(player) = server.players.get_mut(&id) {
            assert!(player.streamer.resend(chunk));
        }
        walk_to(&mut server, id, position.x, position.z);
        assert_eq!(server.entities.view_full_scans, scans + 1);
    }

    #[test]
    fn a_chunk_sent_after_the_anchor_reveals_its_entity_on_a_rotation_packet() {
        let mut server = server();
        let (id, link) = join(&mut server);
        let position = server.players[&id].position;
        let cow = place(&mut server, Kind::Cow, position.x + 12.0, position.z);
        assert!(!server.players[&id].tracked.contains(&cow));
        link.take();
        let scans = server.entities.view_full_scans;
        let chunk = server.entities.store.get(cow).unwrap().base.chunk();
        if let Some(player) = server.players.get_mut(&id) {
            player.streamer.mark_sent(chunk);
        }
        server.apply_move(
            id,
            None,
            Some(rspigot_domain::Rotation::new(90.0, 0.0)),
            true,
        );
        assert!(server.players[&id].tracked.contains(&cow));
        assert!(link.take().iter().any(
            |event| matches!(event, ClientEvent::SpawnEntity { entity, .. } if *entity == cow)
        ));
        assert_eq!(server.entities.view_full_scans, scans);
    }

    #[test]
    fn respawning_in_the_same_dimension_rescans_the_view() {
        let mut server = server();
        let (id, _link) = join(&mut server);
        let position = server.players[&id].position;
        if let Some(player) = server.players.get_mut(&id) {
            for x in -2..=2 {
                for z in -2..=2 {
                    player.streamer.mark_sent(ChunkPos::new(x, z));
                }
            }
        }
        let cow = place(&mut server, Kind::Cow, position.x + 3.0, position.z);
        server.update_player_view(id);
        assert!(server.players[&id].tracked.contains(&cow));
        if let Some(player) = server.players.get_mut(&id) {
            player.vitals.dead = true;
        }
        assert!(server.players[&id].vitals.is_dead());
        let scans = server.entities.view_full_scans;
        server.respawn(id, crate::plugins::events::PlayerRespawnReason::Death);
        assert_eq!(server.players[&id].tracked, oracle(&server, id));
        assert!(server.entities.view_full_scans > scans);
    }

    #[test]
    fn a_removed_entity_leaves_the_edge_set() {
        let mut server = server();
        let (id, _link) = join(&mut server);
        let position = server.players[&id].position;
        let cow = place(&mut server, Kind::Cow, position.x + 14.0, position.z);
        assert!(server.players[&id].view.edge.contains(&cow));
        server.remove_entity(cow, rspigot_domain::entity::RemovalReason::Discarded, None);
        assert!(!server.players[&id].view.edge.contains(&cow));
    }

    #[derive(Clone, Debug)]
    enum Step {
        Walk(i8, i8),
        Jump(i16, i16),
        View(u8),
        Send(i8, i8),
        Drop(i8, i8),
        Teleport(u8, i8, i8),
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            4 => (-3i8..=3, -3i8..=3).prop_map(|(x, z)| Step::Walk(x, z)),
            1 => (-200i16..=200, -200i16..=200).prop_map(|(x, z)| Step::Jump(x, z)),
            1 => (2u8..=6).prop_map(Step::View),
            3 => (-5i8..=5, -5i8..=5).prop_map(|(x, z)| Step::Send(x, z)),
            1 => (-5i8..=5, -5i8..=5).prop_map(|(x, z)| Step::Drop(x, z)),
            2 => (0u8..60, -8i8..=8, -8i8..=8).prop_map(|(i, x, z)| Step::Teleport(i, x, z)),
        ]
    }

    fn section_center(chunk: i32) -> f64 {
        f64::from(chunk * 16) + 8.0
    }

    fn run(seed: Vec<(u8, i8, i8)>, steps: Vec<Step>) {
        let mut server = server();
        let (id, _link) = join(&mut server);
        let kinds = [
            Kind::Cow,
            Kind::Zombie,
            Kind::Ghast,
            Kind::Pig,
            Kind::Skeleton,
        ];
        let mut entities = Vec::new();
        for (kind, cx, cz) in &seed {
            let kind = kinds[usize::from(*kind) % kinds.len()];
            entities.push(place(
                &mut server,
                kind,
                section_center(i32::from(*cx)),
                section_center(i32::from(*cz)),
            ));
        }
        if let Some(player) = server.players.get_mut(&id) {
            for x in -5..=5 {
                for z in -5..=5 {
                    player.streamer.mark_sent(ChunkPos::new(x, z));
                }
            }
        }
        walk_to(&mut server, id, 0.5, 0.5);
        for step in steps {
            let (chunk, position) = {
                let player = &server.players[&id];
                (player.position.chunk(), player.position)
            };
            match step {
                Step::Walk(dx, dz) => {
                    walk_to(
                        &mut server,
                        id,
                        position.x + f64::from(dx),
                        position.z + f64::from(dz),
                    );
                }
                Step::Jump(x, z) => walk_to(&mut server, id, f64::from(x), f64::from(z)),
                Step::View(distance) => {
                    if let Some(player) = server.players.get_mut(&id) {
                        player.streamer.set_view_distance(
                            distance,
                            &mut server.world.chunks,
                            &server.workers,
                            &player.link,
                        );
                    }
                    walk_to(&mut server, id, position.x, position.z);
                }
                Step::Send(dx, dz) => {
                    if let Some(player) = server.players.get_mut(&id) {
                        player.streamer.mark_sent(ChunkPos::new(
                            chunk.x + i32::from(dx),
                            chunk.z + i32::from(dz),
                        ));
                    }
                    server.apply_move(id, None, None, true);
                }
                Step::Drop(dx, dz) => {
                    if let Some(player) = server.players.get_mut(&id) {
                        player.streamer.resend(ChunkPos::new(
                            chunk.x + i32::from(dx),
                            chunk.z + i32::from(dz),
                        ));
                    }
                    server.apply_move(id, None, None, true);
                }
                Step::Teleport(index, cx, cz) => {
                    let entity = entities[usize::from(index) % entities.len()];
                    if let Some(found) = server.entities.store.get_mut(entity) {
                        found.base.position = Vec3::new(
                            section_center(i32::from(cx)),
                            64.0,
                            section_center(i32::from(cz)),
                        );
                    }
                    server.entities.store.reindex(entity);
                    server.send_entity_changes();
                    server.apply_move(id, None, None, true);
                }
            }
            prop_assert_eq_player(&server, id);
        }
    }

    fn prop_assert_eq_player(server: &Server<Tap>, id: PlayerId) {
        let expected = oracle(server, id);
        let actual: FxHashSet<EntityId> = server.players[&id]
            .tracked
            .iter()
            .filter(|entity| server.entities.tracked.contains_key(entity))
            .copied()
            .collect();
        assert_eq!(actual, expected);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        #[test]
        fn the_incremental_view_equals_the_full_scan_oracle(
            seed in proptest::collection::vec((0u8..5, -8i8..=8, -8i8..=8), 60),
            steps in proptest::collection::vec(step(), 40),
        ) {
            run(seed, steps);
        }
    }
}
