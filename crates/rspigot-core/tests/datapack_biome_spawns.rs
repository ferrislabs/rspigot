mod common;

use std::sync::Arc;

use common::*;
use rspigot_blocks::{Block, GrassBlock, Stone};
use rspigot_core::config::{GameConfig, LevelData, SpawningConfig};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_data::spawns::{BiomeSpawns, SpawnCount, Spawner};
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::spawn::state::{CategorySettings, SpawnSettings};
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, Vec3};
use rspigot_entities::EntityKind as Kind;

const BIOME: &str = "minecraft:meadow";
const TICKS: u32 = 60;
const VANILLA_MEADOW: [Kind; 3] = [Kind::Donkey, Kind::Rabbit, Kind::Sheep];
const OTHER_CREATURES: [Kind; 3] = [Kind::Pig, Kind::Chicken, Kind::Horse];

fn biome() -> u16 {
    rspigot_data::registries::biome_id(BIOME).expect("a vanilla biome")
}

struct Meadow;

impl ChunkGenerator for Meadow {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(biome()));
        for x in 0..16 {
            for z in 0..16 {
                let at = |y: i32| BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z);
                for y in 60..63 {
                    chunk.set_block(at(y), Stone::DEFAULT_STATE);
                }
                chunk.set_block(at(63), GrassBlock::DEFAULT_STATE);
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(8.5, 64.0, 8.5)
    }
}

fn every_tick(limit: i32) -> CategorySettings {
    CategorySettings {
        limit,
        ticks_per: 1,
    }
}

fn scene() -> Scene {
    let config = GameConfig {
        view_distance: 4,
        simulation_distance: 4,
        chunk_workers: 2,
        spawning: SpawningConfig {
            categories: SpawnSettings {
                monster: every_tick(0),
                creature: every_tick(10),
                ambient: every_tick(0),
                axolotls: every_tick(0),
                underground_water_creature: every_tick(0),
                water_creature: every_tick(0),
                water_ambient: every_tick(0),
            },
            ..SpawningConfig::default()
        },
        ..GameConfig::default()
    };
    let level = LevelData {
        day_time: 6000,
        daylight_cycle: false,
        spawn_mobs: true,
        ..LevelData::default()
    };
    let mut server: Server<Link> = Server::new(
        config,
        level,
        Arc::new(NoStore),
        Arc::new(Meadow),
        StatusBoard::new(20),
    )
    .with_rng_seed(3);
    server.wait_for_spawn(std::time::Duration::from_secs(10));
    scene_on(server, &["Alice"], Vec::new())
}

fn count(s: &Scene, kinds: &[Kind]) -> usize {
    kinds
        .iter()
        .map(|kind| s.server.entities_of(*kind).len())
        .sum()
}

#[test]
fn a_datapack_biome_spawns_its_own_mob_and_not_the_compiled_ones() {
    let spawns: &'static BiomeSpawns = Box::leak(Box::new(BiomeSpawns {
        creature_probability: 0.1,
        monster: &[],
        creature: Box::leak(Box::new([Spawner {
            entity: Kind::Cow.id().0,
            weight: 1,
            count: SpawnCount::Constant(4),
        }])),
        ambient: &[],
        axolotls: &[],
        underground_water_creature: &[],
        water_creature: &[],
        water_ambient: &[],
        misc: &[],
        costs: &[],
    }));
    rspigot_domain::spawn::register_biome_spawns(biome(), spawns);
    let mut s = scene();
    s.tick(TICKS);
    assert!(count(&s, &[Kind::Cow]) > 0, "no cow spawned");
    assert_eq!(count(&s, &VANILLA_MEADOW), 0);
    assert_eq!(count(&s, &OTHER_CREATURES), 0);
}
