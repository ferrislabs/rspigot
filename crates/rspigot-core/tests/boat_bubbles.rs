mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_core::config::{GameConfig, LevelData, PluginSettings};
use rspigot_core::events::{ClientEvent, EntityStatus, Inbound};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, EntityId, Vec3};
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

fn lake(floor_block: &str) -> Scene {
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
    console(&mut s, "fill 3 64 3 7 70 7 minecraft:water");
    console(&mut s, &format!("setblock 5 64 5 minecraft:{floor_block}"));
    s.tick(20);
    console(&mut s, "summon minecraft:oak_boat 5.5 70.6 5.5");
    s
}

fn boat_of(s: &Scene) -> (EntityId, Vec3) {
    let found = s.server.entities_of(Kind::OakBoat);
    assert_eq!(found.len(), 1);
    (found[0].id, found[0].velocity)
}

fn statuses(s: &Scene, boat: EntityId) -> Vec<i8> {
    s.players[0]
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::EntityStatus {
                entity,
                status: EntityStatus::Event(code),
            } if entity == boat => Some(code),
            _ => None,
        })
        .collect()
}

#[test]
fn an_empty_boat_above_an_upward_column_is_lifted_after_sixty_ticks_without_the_generic_push() {
    let mut s = lake("soul_sand");
    let (boat, _) = boat_of(&s);
    s.players[0].link.take();
    let mut lifted_at = None;
    for tick in 0..200 {
        s.tick(1);
        if statuses(&s, boat).contains(&72) {
            lifted_at = Some(tick);
            break;
        }
    }
    let tick = lifted_at.expect("the boat is lifted");
    assert!(tick >= 59, "lifted after {tick}");
    let (_, velocity) = boat_of(&s);
    assert_eq!(velocity.y, 0.6);
}

#[test]
fn a_piloted_boat_above_a_downward_column_throws_its_rider_and_keeps_its_speed() {
    let mut s = lake("magma_block");
    let (boat, _) = boat_of(&s);
    console(&mut s, "ride @p mount @e[type=minecraft:oak_boat]");
    s.tick(1);
    s.players[0].link.take();
    let mut dragged = false;
    let mut emptied = false;
    for _ in 0..200 {
        s.tick(1);
        let events = s.players[0].link.take();
        emptied |= events.iter().any(|event| {
            matches!(event, ClientEvent::Passengers { vehicle, passengers }
                if *vehicle == boat && passengers.is_empty())
        });
        dragged |= events.iter().any(|event| {
            matches!(event, ClientEvent::EntityStatus {
                entity,
                status: EntityStatus::Event(71),
            } if *entity == boat)
        });
        if dragged {
            break;
        }
    }
    assert!(dragged, "event 71 was sent");
    assert!(emptied, "the rider left the boat");
    let (_, velocity) = boat_of(&s);
    assert_eq!(velocity, Vec3::ZERO);
}

fn vertical_speed_after(extra: bool) -> f64 {
    let mut s = lake("soul_sand");
    if extra {
        console(&mut s, "setblock 6 71 5 minecraft:water");
        console(&mut s, "setblock 6 72 5 minecraft:stone");
        console(&mut s, "setblock 6 64 5 minecraft:soul_sand");
        s.tick(5);
    } else {
        s.tick(5);
    }
    boat_of(&s).1.y
}

#[test]
fn a_boat_over_an_open_column_and_a_covered_column_gets_both_the_lift_and_the_generic_push() {
    let open_only = vertical_speed_after(false);
    let both = vertical_speed_after(true);
    println!("{open_only} {both}");
    assert!(both > open_only, "{both} vs {open_only}");
}
