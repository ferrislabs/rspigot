mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{ClientEvent, Inbound, PlayerInput};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::BlockEntity;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, Identifier, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_nbt::{Compound, Tag};

const CATALYST: BlockPos = BlockPos::new(8, 64, 8);

const WET: i32 = 64;

struct Pond {
    flooded: bool,
    charged: bool,
}

impl ChunkGenerator for Pond {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let biome = rspigot_data::registries::biome_id("minecraft:plains").unwrap();
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(biome));
        for x in 0..16 {
            for z in 0..16 {
                let (bx, bz) = (pos.min_block_x() + x, pos.min_block_z() + z);
                for y in 60..=63 {
                    chunk.set_block(BlockPos::new(bx, y, bz), BlockKind::Stone.default_state());
                }
                if self.flooded && (4..=14).contains(&bx) && (4..=14).contains(&bz) {
                    chunk.set_block(BlockPos::new(bx, WET, bz), BlockKind::Water.default_state());
                }
            }
        }
        if self.charged {
            for x in 1..=15 {
                for z in 1..=15 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, 63, pos.min_block_z() + z),
                        BlockKind::Sculk.default_state(),
                    );
                }
            }
        }
        if CATALYST.chunk() == pos {
            chunk.set_block(CATALYST, BlockKind::SculkCatalyst.default_state());
            if self.charged {
                let cursor = Compound::new()
                    .with("pos", Tag::IntArray(vec![14, 63, 14]))
                    .with("charge", Tag::Int(1000))
                    .with("decay_delay", Tag::Int(1))
                    .with("update_delay", Tag::Int(0))
                    .with("facings", Tag::List(Vec::new()));
                chunk.set_block_entity(BlockEntity {
                    pos: CATALYST,
                    kind: Identifier::minecraft("sculk_catalyst"),
                    data: Compound::new().with("cursors", Tag::List(vec![Tag::Compound(cursor)])),
                });
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(8.5, 64.0, 12.5)
    }
}

fn field(flooded: bool, charged: bool, seed: u64) -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        ..GameConfig::default()
    };
    let data = LevelData {
        spawn_mobs: false,
        day_time: 18_000,
        daylight_cycle: false,
        ..LevelData::default()
    };
    let mut server = Server::new(
        config,
        data,
        Arc::new(NoStore),
        Arc::new(Pond { flooded, charged }),
        StatusBoard::new(20),
    )
    .with_rng_seed(seed);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    s.tick(30);
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn kill_a_zombie_by_hand(s: &mut Scene) {
    kill_by_hand(s, "zombie", Kind::Zombie);
}

fn kill_by_hand(s: &mut Scene, name: &str, kind: Kind) {
    console(
        s,
        &format!(
            "summon minecraft:{name} 8.5 64 10.5 {{NoAI:1b,Silent:1b,Health:0.5f,PersistenceRequired:1b}}"
        ),
    );
    s.tick(2);
    let alice = s.players[0].clone();
    let target = s.server.entities_of(kind)[0].id;
    send_input(&mut s.server, &alice, PlayerInput::Attack(target));
    s.tick(1);
}

fn blocks_of(s: &Scene, kind: BlockKind) -> Vec<(BlockPos, rspigot_domain::BlockStateId)> {
    let mut found = Vec::new();
    for x in -4..=20 {
        for z in -4..=20 {
            for y in 60..=68 {
                let at = BlockPos::new(x, y, z);
                if let Some(state) = s.server.block_state_at(at)
                    && state.kind() == Some(kind)
                {
                    found.push((at, state));
                }
            }
        }
    }
    found
}

fn faces(state: rspigot_domain::BlockStateId) -> Vec<&'static str> {
    ["down", "up", "north", "south", "west", "east"]
        .into_iter()
        .filter(|name| state.property(name) == Some("true"))
        .collect()
}

#[test]
fn a_death_near_a_catalyst_places_veins_on_the_floor_around_the_new_sculk() {
    let mut s = field(false, false, 7);
    kill_a_zombie_by_hand(&mut s);
    s.tick(120);
    assert!(!blocks_of(&s, BlockKind::Sculk).is_empty());
    let veins = blocks_of(&s, BlockKind::SculkVein);
    assert!(!veins.is_empty());
    assert!(veins.iter().all(|(_, state)| !faces(*state).is_empty()));
    assert!(veins.iter().any(|(_, state)| faces(*state) == ["down"]));
}

#[test]
fn a_vein_stands_in_the_air_cell_above_the_sculk_floor_not_inside_it() {
    let mut s = field(false, false, 7);
    kill_a_zombie_by_hand(&mut s);
    s.tick(120);
    for (at, _) in blocks_of(&s, BlockKind::SculkVein) {
        let below = s
            .server
            .block_state_at(BlockPos::new(at.x, at.y - 1, at.z))
            .and_then(|state| state.kind());
        assert_ne!(below, Some(BlockKind::Air));
    }
}

#[test]
fn a_death_in_a_pond_places_waterlogged_veins() {
    let mut s = field(true, false, 7);
    kill_a_zombie_by_hand(&mut s);
    s.tick(120);
    let veins = blocks_of(&s, BlockKind::SculkVein);
    assert!(!veins.is_empty());
    assert!(
        veins
            .iter()
            .any(|(_, state)| state.property("waterlogged") == Some("true"))
    );
}

#[test]
fn the_catalyst_reports_each_charge_with_level_event_3006() {
    let mut s = field(false, false, 7);
    s.players[0].link.take();
    kill_a_zombie_by_hand(&mut s);
    let mut events = Vec::new();
    for _ in 0..40 {
        s.tick(1);
        events.extend(s.players[0].link.take());
    }
    let charges: Vec<(BlockPos, i32)> = events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::LevelEvent {
                event: 3006,
                pos,
                data,
            } => Some((*pos, *data)),
            _ => None,
        })
        .collect();
    assert!(!charges.is_empty());
    assert!(charges.iter().any(|(_, data)| data >> 6 >= 1));
}

#[test]
fn the_catalyst_saves_its_cursors_with_the_vanilla_keys() {
    let mut s = field(false, false, 7);
    kill_a_zombie_by_hand(&mut s);
    s.tick(2);
    let saved = s.server.block_entity_nbt(CATALYST).unwrap();
    let cursors = saved.get_list("cursors").unwrap();
    assert!(!cursors.is_empty());
    let rspigot_nbt::Tag::Compound(first) = &cursors[0] else {
        panic!("a cursor is a compound");
    };
    assert_eq!(first.get_int_array("pos").map(<[i32]>::len), Some(3));
    assert!(first.get_i32("charge").is_some_and(|charge| charge > 0));
    assert!(first.get_i32("decay_delay").is_some());
    assert!(first.get_i32("update_delay").is_some());
}

fn growths(s: &Scene) -> Vec<BlockPos> {
    blocks_of(s, BlockKind::SculkSensor)
        .into_iter()
        .chain(blocks_of(s, BlockKind::SculkShrieker))
        .map(|(at, _)| at)
        .collect()
}

#[test]
fn a_charged_cursor_on_sculk_far_from_the_catalyst_grows_sensors_and_shriekers_above_it() {
    let mut s = field(false, true, 5);
    kill_a_zombie_by_hand(&mut s);
    s.tick(400);
    let grown = growths(&s);
    assert!(!grown.is_empty());
    for at in &grown {
        assert_eq!(
            s.server
                .block_state_at(BlockPos::new(at.x, at.y - 1, at.z))
                .and_then(|state| state.kind()),
            Some(BlockKind::Sculk),
        );
        let from_catalyst = (at.x - CATALYST.x).pow(2) + (at.z - CATALYST.z).pow(2);
        assert!(
            from_catalyst >= 16,
            "{at:?} grew inside the no growth radius"
        );
    }
}

#[test]
fn growing_shriekers_cannot_summon() {
    let mut found = 0;
    for seed in 1..=12 {
        let mut s = field(false, true, seed);
        kill_a_zombie_by_hand(&mut s);
        s.tick(600);
        for (_, state) in blocks_of(&s, BlockKind::SculkShrieker) {
            found += 1;
            assert_eq!(state.property("can_summon"), Some("false"));
        }
    }
    assert!(found > 0);
}
