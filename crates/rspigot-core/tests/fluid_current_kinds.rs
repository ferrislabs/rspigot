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

fn kind_named(name: &str) -> Kind {
    Kind::from_name(name).expect("a kind")
}

fn first_tick(summon: &str, kind: &str) -> rspigot_core::entities::EntitySnapshot {
    let mut s = stream();
    console(&mut s, &format!("summon {kind} {summon}"));
    s.tick(1);
    let found = s.server.entities_of(kind_named(kind));
    assert_eq!(found.len(), 1, "{kind}");
    found[0]
}

const PUSH: f64 = 0.014;
const AT: &str = "6.5 64.5 5.5";

#[test]
fn a_minecart_in_flowing_water_is_pushed_once_after_it_moved() {
    let e = first_tick("6.5 64.0625 5.5", "minecraft:minecart");
    assert!((e.velocity.x - PUSH).abs() < 1.0e-9, "{:?}", e.velocity);
    assert_eq!(e.position.x, 6.5);
}

#[test]
fn an_arrow_and_a_trident_in_flight_are_pushed_after_their_move() {
    for kind in ["minecraft:arrow", "minecraft:trident"] {
        let e = first_tick(AT, kind);
        assert!(
            (e.velocity.x - PUSH).abs() < 1.0e-9,
            "{kind}: {:?}",
            e.velocity
        );
        assert_eq!(e.position.x, 6.5, "{kind}");
    }
}

#[test]
fn an_arrow_stuck_in_the_ground_is_not_pushed() {
    let mut s = stream();
    console(&mut s, "summon minecraft:arrow 6.5 64.05 5.5");
    s.tick(10);
    let landed = only(&s, Kind::Arrow);
    assert_eq!(s.server.entity_data_bool(landed.id, 10), Some(true));
    s.tick(40);
    let arrow = only(&s, Kind::Arrow);
    assert_eq!(arrow.position, landed.position);
    assert_eq!(arrow.velocity.x, 0.0);
}

#[test]
fn thrown_items_are_pushed_after_their_move() {
    for kind in [
        "minecraft:snowball",
        "minecraft:egg",
        "minecraft:experience_bottle",
        "minecraft:splash_potion",
    ] {
        let e = first_tick(AT, kind);
        assert!(
            (e.velocity.x - PUSH).abs() < 1.0e-9,
            "{kind}: {:?}",
            e.velocity
        );
        assert_eq!(e.position.x, 6.5, "{kind}");
    }
}

#[test]
fn hurting_projectiles_are_pushed_after_their_move() {
    for kind in [
        "minecraft:fireball",
        "minecraft:small_fireball",
        "minecraft:wither_skull",
        "minecraft:wind_charge",
        "minecraft:dragon_fireball",
    ] {
        let e = first_tick(AT, kind);
        assert!(
            (e.velocity.x - PUSH).abs() < 1.0e-9,
            "{kind}: {:?}",
            e.velocity
        );
        assert_eq!(e.position.x, 6.5, "{kind}");
    }
}

#[test]
fn a_shulker_bullet_is_pushed_before_its_move() {
    let e = first_tick(AT, "minecraft:shulker_bullet");
    assert!((e.velocity.x - PUSH).abs() < 1.0e-9, "{:?}", e.velocity);
    assert!((e.position.x - 6.514).abs() < 1.0e-9, "{:?}", e.position);
}

#[test]
fn a_firework_rocket_is_pushed_before_it_accelerates() {
    let e = first_tick(
        &format!("{AT} {{LifeTime:40,FireworksItem:{{id:\"minecraft:firework_rocket\",count:1}}}}"),
        "minecraft:firework_rocket",
    );
    assert!(
        (e.velocity.x - PUSH * 1.15).abs() < 1.0e-9,
        "{:?}",
        e.velocity
    );
}

#[test]
fn a_primed_tnt_is_pushed_after_its_move() {
    let e = first_tick(AT, "minecraft:tnt");
    assert!((e.velocity.x - PUSH).abs() < 1.0e-9, "{:?}", e.velocity);
    assert_eq!(e.position.x, 6.5);
}

#[test]
fn a_falling_block_is_left_alone_by_the_current() {
    let mut s = stream();
    console(
        &mut s,
        "summon minecraft:falling_block 6.5 64.5 5.5 {BlockState:{Name:\"minecraft:sand\"},NoGravity:1b}",
    );
    s.tick(5);
    let sand = only(&s, Kind::FallingBlock);
    assert_eq!(sand.position.x, 6.5);
    assert_eq!(sand.velocity.x, 0.0);
}

#[test]
fn a_boat_and_a_raft_drift_with_the_current_through_their_own_water_drag() {
    for kind in ["minecraft:oak_boat", "minecraft:bamboo_raft"] {
        let mut s = stream();
        console(&mut s, &format!("summon {kind} 6.5 64 5.5"));
        let id = s.server.entities_of(kind_named(kind))[0].id;
        let mut expected = 0.0f64;
        for tick in 0..4 {
            s.tick(1);
            let boat = s
                .server
                .entities_of(kind_named(kind))
                .into_iter()
                .find(|e| e.id == id)
                .expect("boat");
            expected = if tick == 0 {
                PUSH
            } else {
                (expected + PUSH) * 0.9
            };
            assert!(
                (boat.velocity.x - expected).abs() < 1.0e-4,
                "{kind} tick {tick}: {} vs {expected}",
                boat.velocity.x
            );
        }
    }
}
