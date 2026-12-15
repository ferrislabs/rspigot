mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_core::config::{GameConfig, LevelData, PluginSettings};
use rspigot_core::events::{Hand, Inbound, PlayerInput};
use rspigot_core::plugins::events::PlayerFishState;
use rspigot_core::plugins::{EventKind, EventPayload};
use rspigot_core::ports::{ChunkGenerator, DatapackError, DatapackSource, PackContents, PackFile};
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, Identifier, Rotation, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_items::ItemKind;
use serde_json::{Value, json};

const BLOCK_TABLE: &str = "minecraft:blocks/poppy";
const MOB_TABLE: &str = "minecraft:entities/cow";
const FISHING_TABLE: &str = "minecraft:gameplay/fishing";
const BARTER_TABLE: &str = "minecraft:gameplay/piglin_bartering";
const SHEAR_TABLE: &str = "minecraft:shearing/snow_golem";
const SHED_TABLE: &str = "minecraft:gameplay/armadillo_shed";
const POPPY: BlockPos = BlockPos::new(2, 64, 0);
const ALWAYS: (i64, i64) = (0, 100_000);
const NEVER: (i64, i64) = (200_000, 300_000);
const BITE_PATIENCE: u32 = 900;
const BARTER_PATIENCE: u32 = 900;

struct Lake;

impl ChunkGenerator for Lake {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let biome = rspigot_data::registries::biome_id("minecraft:plains").unwrap();
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(biome));
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..=61 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z),
                        BlockStateId(1),
                    );
                }
                let lake = pos.x == 0 && pos.z == 0 && z >= 4;
                for y in 62..=63 {
                    let state = if lake {
                        rspigot_blocks::BlockKind::Water.default_state()
                    } else {
                        BlockStateId(1)
                    };
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z),
                        state,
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

struct Packs(PackContents);

impl DatapackSource for Packs {
    fn read_packs(&self) -> Result<Vec<PackContents>, DatapackError> {
        Ok(vec![self.0.clone()])
    }
}

fn gated(condition: &Value) -> String {
    json!({"pools": [{
        "rolls": 1,
        "entries": [{
            "type": "minecraft:item",
            "name": "minecraft:apple",
            "conditions": [condition]
        }]
    }]})
    .to_string()
}

fn packs(condition: &Value) -> Arc<Packs> {
    let table = |id: &str| PackFile {
        id: Identifier::parse(id).unwrap(),
        text: gated(condition),
    };
    Arc::new(Packs(PackContents {
        name: "t".to_owned(),
        loot_tables: vec![
            table(BLOCK_TABLE),
            table(MOB_TABLE),
            table(FISHING_TABLE),
            table(BARTER_TABLE),
            table(SHEAR_TABLE),
            table(SHED_TABLE),
        ],
        ..PackContents::default()
    }))
}

struct Case {
    condition: Value,
    setup: &'static [&'static str],
}

fn time(range: (i64, i64)) -> Value {
    json!({"condition": "minecraft:time_check", "clock": "minecraft:overworld",
           "value": {"min": range.0, "max": range.1}})
}

fn weather() -> Value {
    json!({"condition": "minecraft:weather_check", "raining": true})
}

fn score() -> Value {
    json!({"condition": "minecraft:int_value_check",
           "value": {"type": "minecraft:score",
                     "target": {"type": "minecraft:fixed", "name": "holder"},
                     "score": "n"},
           "range": {"min": 3}})
}

fn storage() -> Value {
    json!({"condition": "minecraft:int_value_check",
           "value": {"type": "minecraft:storage", "storage": "t:s", "path": "x"},
           "range": {"min": 3}})
}

fn cases() -> Vec<(&'static str, Case, Case)> {
    vec![
        (
            "time_check",
            Case {
                condition: time(ALWAYS),
                setup: &[],
            },
            Case {
                condition: time(NEVER),
                setup: &[],
            },
        ),
        (
            "weather_check",
            Case {
                condition: weather(),
                setup: &["weather rain"],
            },
            Case {
                condition: weather(),
                setup: &["weather clear"],
            },
        ),
        (
            "score",
            Case {
                condition: score(),
                setup: &[
                    "scoreboard objectives add n dummy",
                    "scoreboard players set holder n 7",
                ],
            },
            Case {
                condition: score(),
                setup: &[
                    "scoreboard objectives add n dummy",
                    "scoreboard players set holder n 1",
                ],
            },
        ),
        (
            "storage",
            Case {
                condition: storage(),
                setup: &["data merge storage t:s {x:7}"],
            },
            Case {
                condition: storage(),
                setup: &["data merge storage t:s {x:1}"],
            },
        ),
    ]
}

fn world(condition: &Value) -> Scene {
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
        Arc::new(Lake),
        StatusBoard::new(20),
    )
    .with_datapacks(packs(condition))
    .with_rng_seed(7);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], vec![deciding(1, EventKind::PlayerFish)]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn prepare(case: &Case) -> Scene {
    let mut s = world(&case.condition);
    for line in case.setup {
        console(&mut s, line);
    }
    s
}

fn items(s: &Scene) -> usize {
    s.server.entities_of(Kind::Item).len()
}

fn apples(s: &Scene) -> usize {
    s.server
        .ground_items()
        .iter()
        .filter(|(_, stack)| stack.item == ItemKind::Apple.id())
        .count()
}

fn block_path(case: &Case) -> bool {
    let mut s = prepare(case);
    console(
        &mut s,
        &format!(
            "setblock {} {} {} minecraft:poppy",
            POPPY.x, POPPY.y, POPPY.z
        ),
    );
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Dig {
            action: rspigot_core::events::DigAction::Start,
            pos: POPPY,
            face: rspigot_core::events::Direction::Up,
            sequence: 1,
        },
    );
    s.tick(2);
    items(&s) > 0
}

fn mob_path(case: &Case) -> bool {
    let mut s = prepare(case);
    console(&mut s, "summon minecraft:cow 3.5 64 0.5 {NoAI:1b}");
    console(&mut s, "kill @e[type=minecraft:cow]");
    s.tick(2);
    items(&s) > 0
}

fn barter_path(case: &Case) -> bool {
    let mut s = prepare(case);
    console(&mut s, "summon minecraft:piglin 3.5 64 0.5 {IsBaby:0b}");
    console(
        &mut s,
        "summon minecraft:item 3.5 64 0.5 {Item:{id:\"minecraft:gold_ingot\",count:1},PickupDelay:0s}",
    );
    for _ in 0..BARTER_PATIENCE {
        s.tick(1);
        if items(&s) > 0 && s.server.entities_of(Kind::Piglin).len() == 1 {
            let carried = items(&s);
            s.tick(1);
            return carried > 0;
        }
    }
    false
}

fn cast(s: &mut Scene) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: Rotation::new(0.0, 15.0),
        },
    );
    s.tick(1);
}

fn fishing_path(case: &Case) -> bool {
    let mut s = prepare(case);
    console(&mut s, "give Alice fishing_rod");
    cast(&mut s);
    let mut bitten = false;
    for _ in 0..BITE_PATIENCE {
        s.tick(1);
        let asked = asked_for(&s.plugin, EventKind::PlayerFish);
        for fired in asked {
            if let EventPayload::PlayerFish(event) = &fired.payload
                && event.state == PlayerFishState::Bite
            {
                bitten = true;
            }
        }
        if bitten {
            break;
        }
        let last = last_asked_id(&s);
        if let Some(id) = last {
            rule_on(&mut s.server, 1, id, false, None);
        }
    }
    assert!(bitten, "no bite");
    let bite = last_asked(&s.plugin, EventKind::PlayerFish);
    rule_on(&mut s.server, 1, bite.id, false, None);
    s.tick(1);
    cast(&mut s);
    let reel = last_asked(&s.plugin, EventKind::PlayerFish);
    rule_on(&mut s.server, 1, reel.id, false, None);
    s.tick(1);
    items(&s) > 0
}

fn last_asked_id(s: &Scene) -> Option<u64> {
    asked_for(&s.plugin, EventKind::PlayerFish)
        .last()
        .map(|asked| asked.id)
}

fn check(path: impl Fn(&Case) -> bool) {
    for (name, holds, fails) in cases() {
        assert!(path(&holds), "{name} holding");
        assert!(!path(&fails), "{name} failing");
    }
}

#[test]
fn block_drops_run_their_table_in_the_world() {
    check(block_path);
}

#[test]
fn mob_drops_run_their_table_in_the_world() {
    check(mob_path);
}

#[test]
fn bartering_runs_its_table_in_the_world() {
    check(barter_path);
}

#[test]
fn fishing_runs_its_table_in_the_world() {
    check(fishing_path);
}

fn explosion_path(case: &Case) -> bool {
    let mut s = prepare(case);
    console(
        &mut s,
        &format!(
            "setblock {} {} {} minecraft:poppy",
            POPPY.x, POPPY.y, POPPY.z
        ),
    );
    console(&mut s, "summon minecraft:tnt 2.5 64 1.5 {fuse:1}");
    s.tick(5);
    apples(&s) > 0
}

fn support_path(case: &Case) -> bool {
    let mut s = prepare(case);
    console(
        &mut s,
        &format!(
            "setblock {} {} {} minecraft:poppy",
            POPPY.x, POPPY.y, POPPY.z
        ),
    );
    console(
        &mut s,
        &format!(
            "setblock {} {} {} minecraft:air",
            POPPY.x,
            POPPY.y - 1,
            POPPY.z
        ),
    );
    s.tick(5);
    apples(&s) > 0
}

fn shear_path(case: &Case) -> bool {
    let mut s = prepare(case);
    console(&mut s, "summon minecraft:snow_golem 1.5 64 3.5 {NoAI:1b}");
    let golem = s.server.entities_of(Kind::SnowGolem)[0].id;
    console(&mut s, "give Alice minecraft:shears 1");
    let alice = s.players[0].clone();
    send_input(&mut s.server, &alice, PlayerInput::HeldSlot(0));
    s.tick(2);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Interact {
            target: golem,
            hand: Hand::Main,
            sneaking: false,
            location: Vec3::new(0.0, 0.5, 0.0),
        },
    );
    s.tick(2);
    apples(&s) > 0
}

fn gift_path(case: &Case) -> bool {
    let mut s = prepare(case);
    console(
        &mut s,
        "summon minecraft:armadillo 5.5 64 5.5 {scute_time:3}",
    );
    s.tick(10);
    apples(&s) > 0
}

#[test]
fn explosion_drops_run_their_table_in_the_world() {
    check(explosion_path);
}

#[test]
fn support_loss_drops_run_their_table_in_the_world() {
    check(support_path);
}

#[test]
fn shearing_runs_its_table_in_the_world() {
    check(shear_path);
}

#[test]
fn a_mob_gift_runs_its_table_in_the_world() {
    check(gift_path);
}
