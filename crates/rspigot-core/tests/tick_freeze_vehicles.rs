mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::Inbound;
use rspigot_core::plugins::{EventKind, EventPayload};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, Vec3};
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

fn frozen_sky() -> Scene {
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
    let mut s = scene_on(
        server,
        &["Alice"],
        vec![observe(1, EventKind::VehicleUpdate)],
    );
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    console(&mut s, "summon minecraft:oak_boat 4.5 90 4.5");
    console(&mut s, "ride @p mount @e[type=minecraft:oak_boat,limit=1]");
    s.tick(1);
    console(&mut s, "summon minecraft:birch_boat 10.5 90 10.5");
    console(&mut s, "summon minecraft:pig 12.5 90 12.5");
    console(&mut s, "tick freeze");
    s
}

fn height(s: &Scene, kind: Kind) -> f64 {
    s.server.entities_of(kind)[0].position.y
}

fn updates_of(s: &Scene, kind: Kind) -> usize {
    let id = s.server.entities_of(kind)[0].id;
    settled_for(&s.plugin, EventKind::VehicleUpdate)
        .iter()
        .filter(|event| {
            matches!(&event.payload, EventPayload::VehicleUpdate(update) if update.vehicle.id == id)
        })
        .count()
}

#[test]
fn a_boat_carrying_a_player_keeps_ticking_while_the_game_is_frozen() {
    let mut s = frozen_sky();
    let before = updates_of(&s, Kind::OakBoat);
    s.tick(10);
    assert!(updates_of(&s, Kind::OakBoat) >= before + 10);
}

#[test]
fn an_empty_boat_stays_frozen() {
    let mut s = frozen_sky();
    let before = updates_of(&s, Kind::BirchBoat);
    s.tick(10);
    assert_eq!(updates_of(&s, Kind::BirchBoat), before);
}

#[test]
fn a_mob_without_a_player_passenger_stays_frozen() {
    let mut s = frozen_sky();
    let before = height(&s, Kind::Pig);
    s.tick(10);
    assert_eq!(height(&s, Kind::Pig), before);
}

#[test]
fn a_mount_carrying_a_player_keeps_ticking_while_the_game_is_frozen() {
    let mut s = frozen_sky();
    console(&mut s, "tick unfreeze");
    console(&mut s, "ride @p dismount");
    console(&mut s, "ride @p mount @e[type=minecraft:pig,limit=1]");
    s.tick(1);
    console(&mut s, "tick freeze");
    let before = height(&s, Kind::Pig);
    s.tick(10);
    assert!(height(&s, Kind::Pig) < before);
}
