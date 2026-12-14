mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_core::config::{GameConfig, LevelData, PluginSettings};
use rspigot_core::events::Inbound;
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

fn world() -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        plugins: PluginSettings {
            decision_ticks: 1_000,
            ..PluginSettings::default()
        },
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
    s
}

fn stream() -> Scene {
    let mut s = world();
    console(&mut s, "setblock 3 64 5 minecraft:water");
    s.tick(80);
    s
}

fn only(s: &Scene, kind: Kind) -> rspigot_core::entities::EntitySnapshot {
    let found = s.server.entities_of(kind);
    assert_eq!(found.len(), 1);
    found[0]
}

#[test]
fn an_item_dropped_in_flowing_water_drifts_along_the_flow() {
    let mut s = stream();
    console(
        &mut s,
        "summon minecraft:item 6.5 64 5.5 {Item:{id:\"minecraft:dirt\",count:1},PickupDelay:0s}",
    );
    let start = only(&s, Kind::Item).position;
    s.tick(10);
    let item = only(&s, Kind::Item);
    assert!(item.position.x > start.x + 0.3, "{:?}", item.position);
    assert!(
        (item.position.z - start.z).abs() < 0.2,
        "{:?}",
        item.position
    );
}

#[test]
fn an_item_at_the_bottom_of_still_water_rises() {
    let mut s = world();
    console(&mut s, "fill 3 64 3 7 68 7 minecraft:water");
    s.tick(20);
    console(
        &mut s,
        "summon minecraft:item 5.5 64 5.5 {Item:{id:\"minecraft:dirt\",count:1},PickupDelay:0s}",
    );
    s.tick(200);
    let item = only(&s, Kind::Item);
    assert!(item.position.y > 66.5, "{:?}", item.position);
    assert!(item.position.y < 69.2, "{:?}", item.position);
}

#[test]
fn a_cow_standing_in_flowing_water_is_pushed_and_a_cod_is_not() {
    let mut s = stream();
    console(&mut s, "summon minecraft:cow 6.5 64 5.5 {NoAI:1b}");
    console(&mut s, "summon minecraft:cod 6.5 64 4.5 {NoAI:1b}");
    s.tick(1);
    let cow = only(&s, Kind::Cow);
    let cod = only(&s, Kind::Cod);
    assert!(cow.velocity.x > 0.0, "{:?}", cow.velocity);
    assert!(
        (cow.velocity.length() - 0.014).abs() < 1.0e-6,
        "{:?}",
        cow.velocity
    );
    assert_eq!(cod.velocity.x, 0.0);
}

#[test]
fn a_cow_with_ai_in_flowing_water_is_carried_downstream() {
    let mut s = stream();
    console(&mut s, "summon minecraft:cow 6.5 64 5.5");
    let start = only(&s, Kind::Cow).position;
    s.tick(20);
    let cow = only(&s, Kind::Cow);
    assert!(cow.position.x > start.x + 0.3, "{:?}", cow.position);
}
