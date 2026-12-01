mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{Inbound, PlayerInput};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, EntityId, Rotation, Vec3};
use rspigot_entities::EntityKind as Kind;

struct Flat;

impl ChunkGenerator for Flat {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(0));
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..=63 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z),
                        BlockStateId(1),
                    );
                }
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(0.5, 64.0, 0.5)
    }
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn lagoon() -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        ..GameConfig::default()
    };
    let level = LevelData {
        spawn_mobs: false,
        daylight_cycle: false,
        ..LevelData::default()
    };
    let mut server = Server::new(
        config,
        level,
        Arc::new(NoStore),
        Arc::new(Flat),
        StatusBoard::new(20),
    )
    .with_rng_seed(3);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    console(&mut s, "fill 1 64 1 14 70 14 minecraft:water");
    s.tick(20);
    console(&mut s, "summon minecraft:oak_boat 4.5 69.6 4.5");
    console(&mut s, "summon minecraft:dolphin 8.5 66 8.5");
    s
}

fn dolphin(s: &Scene) -> EntityId {
    s.server.entities_of(Kind::Dolphin)[0].id
}

fn boat_position(s: &Scene) -> Vec3 {
    s.server.entities_of(Kind::OakBoat)[0].position
}

fn steer(s: &mut Scene, to: Vec3) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::MoveVehicle {
            position: to,
            rotation: Rotation::new(270.0, 0.0),
            on_ground: false,
        },
    );
    alice.link.take();
}

#[test]
fn a_dolphin_near_a_boat_driven_by_a_moving_player_starts_following_it() {
    let mut s = lagoon();
    let dolphin = dolphin(&s);
    console(&mut s, "ride @p mount @e[type=minecraft:oak_boat]");
    s.tick(2);
    let mut followed = false;
    for _ in 0..60 {
        let at = boat_position(&s);
        steer(&mut s, Vec3::new(at.x + 0.1, at.y, at.z));
        s.tick(1);
        followed |= s.server.dolphin_follows_boat(dolphin);
    }
    assert!(followed, "the follow goal ran");
}

#[test]
fn a_dolphin_near_a_boat_whose_player_stays_still_does_not_follow_it() {
    let mut s = lagoon();
    let dolphin = dolphin(&s);
    console(&mut s, "ride @p mount @e[type=minecraft:oak_boat]");
    s.tick(2);
    for _ in 0..60 {
        s.tick(1);
        assert!(!s.server.dolphin_follows_boat(dolphin));
    }
}
