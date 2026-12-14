mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::Inbound;
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, Vec3};

const MOBS: i32 = 150;
const RUNS: usize = 3;
const MAX_RATIO: f64 = 3.0;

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

fn field() -> Scene {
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
    s
}

fn best_of_runs(s: &mut Scene) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..RUNS {
        let started = Instant::now();
        console(s, "fill 0 70 0 15 85 15 minecraft:stone");
        best = best.min(started.elapsed());
        console(s, "fill 0 70 0 15 85 15 minecraft:air");
    }
    best
}

#[test]
fn changing_4096_blocks_costs_little_more_with_150_idle_mobs_loaded() {
    let mut s = field();
    best_of_runs(&mut s);
    let empty = best_of_runs(&mut s);
    for i in 0..MOBS {
        let x = 0.5 + f64::from(i % 15);
        let z = 0.5 + f64::from(i / 15);
        console(&mut s, &format!("summon minecraft:cow {x} 64 {z}"));
    }
    let crowded = best_of_runs(&mut s);
    let ratio = crowded.as_secs_f64() / empty.as_secs_f64();
    println!("empty {empty:?} crowded {crowded:?} ratio {ratio:.2}");
    assert!(ratio < MAX_RATIO, "ratio {ratio:.2}");
}
