mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{Inbound, InputState, PlayerInput};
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

fn seated() -> Scene {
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
    console(
        &mut s,
        "fill 3 64 5 14 64 5 minecraft:rail[shape=east_west]",
    );
    console(&mut s, "tp Alice 5.5 64 5.5 270 0");
    s.tick(2);
    console(&mut s, "summon minecraft:minecart 5.5 64.0625 5.5");
    console(&mut s, "ride @p mount @e[type=minecraft:minecart]");
    s.tick(3);
    s
}

fn hold(s: &mut Scene, input: InputState) {
    let alice = s.players[0].clone();
    send_input(&mut s.server, &alice, PlayerInput::Input(input));
}

fn cart(s: &Scene) -> (Vec3, Vec3) {
    let found = s.server.entities_of(Kind::Minecart);
    assert_eq!(found.len(), 1);
    (found[0].position, found[0].velocity)
}

#[test]
fn a_rider_holding_forward_gets_a_stopped_minecart_rolling_the_way_they_look() {
    let mut s = seated();
    let (start, _) = cart(&s);
    hold(
        &mut s,
        InputState {
            forward: true,
            ..Default::default()
        },
    );
    s.tick(20);
    let (position, velocity) = cart(&s);
    assert!(position.x > start.x + 0.1, "{position:?} from {start:?}");
    assert!(velocity.x > 0.0, "{velocity:?}");
    assert!((position.z - start.z).abs() < 1.0e-6);
}

#[test]
fn a_rider_without_input_leaves_the_minecart_where_it_is() {
    let mut s = seated();
    let (start, _) = cart(&s);
    s.tick(20);
    let (position, velocity) = cart(&s);
    assert_eq!(position.x, start.x);
    assert_eq!(velocity.horizontal_distance_sqr(), 0.0);
}

#[test]
fn releasing_the_keys_lets_the_minecart_coast_without_further_pushes() {
    let mut s = seated();
    hold(
        &mut s,
        InputState {
            forward: true,
            ..Default::default()
        },
    );
    s.tick(5);
    hold(&mut s, InputState::default());
    s.tick(1);
    let (_, first) = cart(&s);
    s.tick(1);
    let (_, second) = cart(&s);
    assert!(second.x < first.x, "{first:?} {second:?}");
}
