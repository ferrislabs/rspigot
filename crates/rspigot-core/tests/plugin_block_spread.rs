#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;

use std::sync::Arc;
use std::time::Duration;

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{Inbound, PlayerInput};
use rspigot_core::plugins::events::{BlockGrow, BlockSpread};
use rspigot_core::plugins::{EventKind, EventPayload, HandlerSpec};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::{BlockEntity, ChunkColumn};
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, Identifier, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_nbt::Compound;

const SPOT: BlockPos = BlockPos::new(4, 64, 4);

fn day_scene(
    generator: impl ChunkGenerator + 'static,
    seed: u64,
    speed: i32,
    handlers: Vec<HandlerSpec>,
) -> Scene {
    let mut config = GameConfig {
        view_distance: 4,
        chunk_workers: 2,
        spawn_protection: 0,
        ..GameConfig::default()
    };
    config.rules.random_tick_speed = speed;
    let data = LevelData {
        spawn_mobs: false,
        day_time: 6_000,
        daylight_cycle: false,
        ..LevelData::default()
    };
    let mut server: Server<Link> = Server::new(
        config,
        data,
        Arc::new(NoStore),
        Arc::new(generator),
        StatusBoard::new(20),
    )
    .with_rng_seed(seed);
    server.wait_for_spawn(Duration::from_secs(10));
    scene_on(server, &["Alice"], handlers)
}

fn spread_of(fired: &Fired) -> BlockSpread {
    match &fired.payload {
        EventPayload::BlockSpread(event) => event.clone(),
        other => panic!("expected a spread, got {other:?}"),
    }
}

fn grow_of(fired: &Fired) -> BlockGrow {
    match &fired.payload {
        EventPayload::BlockGrow(event) => event.clone(),
        other => panic!("expected a grow, got {other:?}"),
    }
}

fn answer_all(s: &mut Scene, kind: EventKind, ticks: u32, cancel: bool) -> Vec<Fired> {
    let mut answered: Vec<Fired> = Vec::new();
    for _ in 0..ticks {
        for asked in asked_for(&s.plugin, kind) {
            if answered.iter().any(|done| done.id == asked.id) {
                continue;
            }
            rule_on(&mut s.server, 1, asked.id, cancel, None);
            answered.push(asked);
        }
        s.tick(1);
    }
    answered
}

fn deciding_spread() -> Vec<HandlerSpec> {
    vec![deciding(1, EventKind::BlockSpread)]
}

fn brown_mushroom_cells() -> Cells {
    let mut cells = Cells::default();
    for x in 0..9 {
        for z in 0..9 {
            cells = cells.block(BlockPos::new(x, 63, z), BlockKind::Mycelium);
        }
    }
    cells.block(SPOT, BlockKind::BrownMushroom)
}

#[test]
fn a_brown_mushroom_spreading_asks_a_spread_from_the_mushroom_and_a_cancel_keeps_the_air() {
    let mut s = day_scene(brown_mushroom_cells(), 3, 4096, deciding_spread());
    let asked = answer_all(&mut s, EventKind::BlockSpread, 200, true);
    assert!(!asked.is_empty());
    for fired in &asked {
        let event = spread_of(fired);
        assert_eq!(event.source, SPOT);
        assert_eq!(event.new_state.state.kind, "minecraft:brown_mushroom");
        assert_ne!(event.block, SPOT);
        assert_eq!(kind_at(&s, event.block), Some(BlockKind::Air));
    }
}

#[test]
fn a_brown_mushroom_spreading_without_a_veto_plants_the_new_mushroom() {
    let mut s = day_scene(
        brown_mushroom_cells(),
        3,
        4096,
        vec![observe(1, EventKind::BlockSpread)],
    );
    s.tick(200);
    let heard = settled_for(&s.plugin, EventKind::BlockSpread);
    let event = spread_of(heard.first().expect("a mushroom spread"));
    assert_eq!(event.source, SPOT);
    assert_eq!(kind_at(&s, event.block), Some(BlockKind::BrownMushroom));
}

fn bamboo_cells() -> Cells {
    Cells::default()
        .block(SPOT.offset(0, -1, 0), BlockKind::GrassBlock)
        .state(
            SPOT,
            BlockKind::Bamboo,
            &[("leaves", "small"), ("age", "0"), ("stage", "0")],
        )
        .state(
            SPOT.offset(0, 1, 0),
            BlockKind::Bamboo,
            &[("leaves", "large"), ("age", "0"), ("stage", "0")],
        )
        .state(
            SPOT.offset(0, 2, 0),
            BlockKind::Bamboo,
            &[("leaves", "none"), ("age", "0"), ("stage", "0")],
        )
}

#[test]
fn a_growing_bamboo_asks_a_spread_not_a_grow_and_a_cancel_keeps_the_leaves() {
    let mut s = day_scene(
        bamboo_cells(),
        5,
        4096,
        vec![
            deciding(1, EventKind::BlockSpread),
            observe(1, EventKind::BlockGrow),
        ],
    );
    let asked = answer_all(&mut s, EventKind::BlockSpread, 300, true);
    assert!(!asked.is_empty());
    let top = SPOT.offset(0, 2, 0);
    for fired in &asked {
        let event = spread_of(fired);
        assert_eq!(event.source, top);
        assert_eq!(event.block, top.offset(0, 1, 0));
        assert_eq!(event.new_state.state.kind, "minecraft:bamboo");
        assert_eq!(kind_at(&s, event.block), Some(BlockKind::Air));
    }
    assert_eq!(
        property_at(&s, SPOT.offset(0, 1, 0), "leaves").as_deref(),
        Some("large")
    );
    assert_eq!(property_at(&s, SPOT, "leaves").as_deref(), Some("small"));
    assert!(settled_for(&s.plugin, EventKind::BlockGrow).is_empty());
}

#[test]
fn a_bamboo_sapling_growing_asks_a_spread_from_the_sapling() {
    let cells = Cells::default()
        .block(SPOT.offset(0, -1, 0), BlockKind::GrassBlock)
        .block(SPOT, BlockKind::BambooSapling);
    let mut s = day_scene(cells, 5, 4096, deciding_spread());
    let asked = answer_all(&mut s, EventKind::BlockSpread, 300, true);
    assert!(!asked.is_empty());
    for fired in &asked {
        let event = spread_of(fired);
        assert_eq!(event.source, SPOT);
        assert_eq!(event.block, SPOT.offset(0, 1, 0));
        assert_eq!(kind_at(&s, event.block), Some(BlockKind::Air));
    }
}

#[test]
fn a_growing_kelp_asks_a_spread_and_a_cancel_keeps_the_head_and_the_water() {
    let cells = Cells::default()
        .block(SPOT, BlockKind::Kelp)
        .block(SPOT.offset(0, 1, 0), BlockKind::Water);
    let mut s = day_scene(cells, 5, 4096, deciding_spread());
    let asked = answer_all(&mut s, EventKind::BlockSpread, 300, true);
    assert!(!asked.is_empty());
    for fired in &asked {
        let event = spread_of(fired);
        assert_eq!(event.source, SPOT);
        assert_eq!(event.block, SPOT.offset(0, 1, 0));
        assert_eq!(event.new_state.state.kind, "minecraft:kelp");
    }
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Kelp));
    assert_eq!(kind_at(&s, SPOT.offset(0, 1, 0)), Some(BlockKind::Water));
}

#[test]
fn a_growing_kelp_without_a_veto_gains_a_head_and_a_body() {
    let cells = Cells::default()
        .block(SPOT, BlockKind::Kelp)
        .block(SPOT.offset(0, 1, 0), BlockKind::Water);
    let mut s = day_scene(cells, 5, 4096, vec![observe(1, EventKind::BlockSpread)]);
    s.tick(300);
    assert!(!settled_for(&s.plugin, EventKind::BlockSpread).is_empty());
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::KelpPlant));
    assert_eq!(kind_at(&s, SPOT.offset(0, 1, 0)), Some(BlockKind::Kelp));
}

#[test]
fn a_budding_amethyst_growing_a_bud_asks_a_spread_and_a_cancel_keeps_the_air() {
    let cells = Cells::default().block(SPOT, BlockKind::BuddingAmethyst);
    let mut s = day_scene(cells, 9, 4096, deciding_spread());
    let asked = answer_all(&mut s, EventKind::BlockSpread, 300, true);
    assert!(!asked.is_empty());
    for fired in &asked {
        let event = spread_of(fired);
        assert_eq!(event.source, SPOT);
        assert_eq!(event.new_state.state.kind, "minecraft:small_amethyst_bud");
        assert_eq!(kind_at(&s, event.block), Some(BlockKind::Air));
    }
}

#[test]
fn a_budding_amethyst_without_a_veto_grows_a_bud() {
    let cells = Cells::default().block(SPOT, BlockKind::BuddingAmethyst);
    let mut s = day_scene(cells, 9, 4096, vec![observe(1, EventKind::BlockSpread)]);
    s.tick(300);
    let heard = settled_for(&s.plugin, EventKind::BlockSpread);
    let event = spread_of(heard.first().expect("a bud spread"));
    assert!(matches!(
        kind_at(&s, event.block),
        Some(
            BlockKind::SmallAmethystBud
                | BlockKind::MediumAmethystBud
                | BlockKind::LargeAmethystBud
                | BlockKind::AmethystCluster
        )
    ));
}

fn chorus_cells(age: &str, floor: BlockKind) -> Cells {
    Cells::default().block(SPOT.offset(0, -1, 0), floor).state(
        SPOT,
        BlockKind::ChorusFlower,
        &[("age", age)],
    )
}

#[test]
fn a_chorus_flower_growing_up_asks_a_spread_and_a_cancel_keeps_the_stem_unset() {
    let mut s = day_scene(
        chorus_cells("0", BlockKind::EndStone),
        11,
        4096,
        deciding_spread(),
    );
    let asked = answer_all(&mut s, EventKind::BlockSpread, 100, true);
    assert!(!asked.is_empty());
    for fired in &asked {
        let event = spread_of(fired);
        assert_eq!(event.source, SPOT);
        assert_eq!(event.block, SPOT.offset(0, 1, 0));
        assert_eq!(event.new_state.state.kind, "minecraft:chorus_flower");
    }
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::ChorusFlower));
    assert_eq!(kind_at(&s, SPOT.offset(0, 1, 0)), Some(BlockKind::Air));
}

#[test]
fn a_chorus_flower_growing_up_without_a_veto_sets_the_stem_and_the_flower() {
    let mut s = day_scene(
        chorus_cells("0", BlockKind::EndStone),
        11,
        4096,
        vec![observe(1, EventKind::BlockSpread)],
    );
    s.tick(40);
    assert!(!settled_for(&s.plugin, EventKind::BlockSpread).is_empty());
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::ChorusPlant));
}

#[test]
fn a_chorus_flower_that_dies_asks_a_grow_and_a_cancel_keeps_it_alive() {
    let mut s = day_scene(
        chorus_cells("4", BlockKind::Stone),
        11,
        4096,
        vec![
            deciding(1, EventKind::BlockGrow),
            observe(1, EventKind::BlockSpread),
        ],
    );
    let asked = answer_all(&mut s, EventKind::BlockGrow, 100, true);
    assert!(!asked.is_empty());
    for fired in &asked {
        let event = grow_of(fired);
        assert_eq!(event.block, SPOT);
        assert_eq!(event.new_state.state.kind, "minecraft:chorus_flower");
    }
    assert_eq!(property_at(&s, SPOT, "age").as_deref(), Some("4"));
    assert!(settled_for(&s.plugin, EventKind::BlockSpread).is_empty());
}

fn drip_cells() -> Cells {
    Cells::default()
        .block(BlockPos::new(4, 70, 4), BlockKind::DripstoneBlock)
        .block(BlockPos::new(4, 71, 4), BlockKind::Water)
        .state(
            BlockPos::new(4, 69, 4),
            BlockKind::PointedDripstone,
            &[
                ("thickness", "tip"),
                ("vertical_direction", "down"),
                ("waterlogged", "false"),
            ],
        )
}

#[test]
fn a_growing_stalactite_asks_a_spread_and_a_cancel_places_nothing() {
    let mut s = day_scene(drip_cells(), 4, 4096, deciding_spread());
    let asked = answer_all(&mut s, EventKind::BlockSpread, 600, true);
    assert!(!asked.is_empty());
    for fired in &asked {
        let event = spread_of(fired);
        assert_eq!(event.source, BlockPos::new(4, 69, 4));
        assert_eq!(event.new_state.state.kind, "minecraft:pointed_dripstone");
        assert_eq!(kind_at(&s, event.block), Some(BlockKind::Air));
    }
}

#[test]
fn a_growing_stalactite_without_a_veto_places_the_new_tip() {
    let mut s = day_scene(
        drip_cells(),
        4,
        4096,
        vec![observe(1, EventKind::BlockSpread)],
    );
    s.tick(600);
    let heard = settled_for(&s.plugin, EventKind::BlockSpread);
    let event = spread_of(heard.first().expect("a stalactite spread"));
    assert_eq!(kind_at(&s, event.block), Some(BlockKind::PointedDripstone));
}

const CATALYST: BlockPos = BlockPos::new(8, 64, 8);

struct Meadow;

impl ChunkGenerator for Meadow {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let biome = rspigot_data::registries::biome_id("minecraft:plains").unwrap();
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(biome));
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..=63 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z),
                        BlockKind::Stone.default_state(),
                    );
                }
            }
        }
        if CATALYST.chunk() == pos {
            chunk.set_block(CATALYST, BlockKind::SculkCatalyst.default_state());
            chunk.set_block_entity(BlockEntity {
                pos: CATALYST,
                kind: Identifier::minecraft("sculk_catalyst"),
                data: Compound::new(),
            });
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(8.5, 64.0, 12.5)
    }
}

fn catalyst_scene(handlers: Vec<HandlerSpec>) -> Scene {
    let mut s = day_scene(Meadow, 7, 3, handlers);
    s.tick(30);
    s
}

fn kill_a_zombie_by_hand(s: &mut Scene) {
    s.server.handle(Inbound::Console(
        "summon minecraft:zombie 8.5 64 10.5 {NoAI:1b,Silent:1b,Health:0.5f,PersistenceRequired:1b}"
            .to_owned(),
    ));
    s.server.deliver();
    s.tick(2);
    let alice = s.players[0].clone();
    let target = s.server.entities_of(Kind::Zombie)[0].id;
    send_input(&mut s.server, &alice, PlayerInput::Attack(target));
    s.tick(1);
}

fn sculk_blocks(s: &Scene) -> usize {
    let mut count = 0;
    for x in -4..=20 {
        for z in -4..=20 {
            for y in 60..=66 {
                let at = BlockPos::new(x, y, z);
                if kind_at(s, at) == Some(BlockKind::Sculk) {
                    count += 1;
                }
            }
        }
    }
    count
}

#[test]
fn a_sculk_charge_placing_sculk_asks_a_spread_from_the_catalyst_and_a_cancel_places_none() {
    let mut s = catalyst_scene(deciding_spread());
    kill_a_zombie_by_hand(&mut s);
    let asked = answer_all(&mut s, EventKind::BlockSpread, 120, true);
    assert!(!asked.is_empty());
    for fired in &asked {
        let event = spread_of(fired);
        match event.new_state.state.kind.as_str() {
            "minecraft:sculk" => assert_eq!(event.source, CATALYST),
            "minecraft:sculk_vein" => {}
            other => panic!("unexpected spread of {other}"),
        }
    }
    assert_eq!(sculk_blocks(&s), 0);
}

#[test]
fn a_sculk_charge_without_a_veto_spreads_sculk_after_the_event() {
    let mut s = catalyst_scene(vec![observe(1, EventKind::BlockSpread)]);
    kill_a_zombie_by_hand(&mut s);
    s.tick(120);
    assert!(!settled_for(&s.plugin, EventKind::BlockSpread).is_empty());
    assert!(sculk_blocks(&s) > 0);
}
