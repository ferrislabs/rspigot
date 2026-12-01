mod common;
#[path = "common/screen.rs"]
mod screen;
#[path = "common/seeded.rs"]
mod seeded;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{ClientEvent, Hand, Inbound, PlayerInput};
use rspigot_core::plugins::{Answer, BlockOrder, Order, Question};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, EntityId, Vec3};
use rspigot_entities::EntityKind as Kind;
use seeded::{Seed, contents};

const OWNER: &str = "Owner:[I;1,2,3,4]";
const LAND: &str = "9.5 64 8.5";
const WATER: &str = "11.5 62 8.5";

struct Pond;

fn in_pond(x: i32, z: i32) -> bool {
    (11..=14).contains(&x) && (6..=10).contains(&z)
}

impl ChunkGenerator for Pond {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let biome = rspigot_data::registries::biome_id("minecraft:plains").unwrap();
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(biome));
        for x in 0..16 {
            for z in 0..16 {
                let (wx, wz) = (pos.min_block_x() + x, pos.min_block_z() + z);
                let at = |y: i32| BlockPos::new(wx, y, wz);
                for y in 55..=61 {
                    chunk.set_block(at(y), BlockStateId(1));
                }
                if pos.x == 0 && in_pond(wx, wz) {
                    chunk.set_block(at(62), BlockKind::Water.default_state());
                    chunk.set_block(at(63), BlockKind::Water.default_state());
                } else {
                    chunk.set_block(at(62), BlockStateId(1));
                    chunk.set_block(at(63), BlockKind::GrassBlock.default_state());
                }
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(8.5, 64.0, 8.5)
    }
}

fn ready(seed: u64) -> Scene {
    let config = GameConfig {
        view_distance: 5,
        chunk_workers: 2,
        spawn_protection: 0,
        ..GameConfig::default()
    };
    let data = LevelData {
        spawn_mobs: false,
        day_time: 6_000,
        daylight_cycle: false,
        ..LevelData::default()
    };
    let mut server = Server::new(
        config,
        data,
        Arc::new(NoStore),
        Arc::new(Pond),
        StatusBoard::new(20),
    )
    .with_rng_seed(seed);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(8, 64, 8));
    s.tick(40);
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn summon(s: &mut Scene, at: &str, nbt: &str) -> EntityId {
    let known: Vec<EntityId> = s
        .server
        .entities_of(Kind::Nautilus)
        .into_iter()
        .map(|entity| entity.id)
        .collect();
    console(s, &format!("summon minecraft:nautilus {at} {nbt}"));
    s.server
        .entities_of(Kind::Nautilus)
        .into_iter()
        .map(|entity| entity.id)
        .find(|id| !known.contains(id))
        .expect("a new nautilus")
}

fn tame(_at: &str) -> String {
    format!("{{NoAI:1b,{OWNER}}}")
}

fn interact(s: &mut Scene, target: EntityId, sneaking: bool) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Interact {
            target,
            hand: Hand::Main,
            sneaking,
            location: Vec3::new(0.0, 0.5, 0.0),
        },
    );
    s.tick(2);
}

fn saved(s: &Scene, id: EntityId) -> String {
    format!("{:?}", s.server.saved_entity(id).expect("a saved mob"))
}

fn sounds(events: &[ClientEvent]) -> Vec<&'static str> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::EntitySound { sound, .. } | ClientEvent::Sound { sound, .. } => {
                Some(*sound)
            }
            _ => None,
        })
        .collect()
}

fn equipment_for(events: &[ClientEvent], entity: EntityId) -> bool {
    events.iter().any(
        |event| matches!(event, ClientEvent::EntityEquipment { entity: e, .. } if *e == entity),
    )
}

fn inventory_count(s: &mut Scene, key: &str) -> i32 {
    let alice = s.players[0].clone();
    match s.ask(Question::Inventory(alice.id)) {
        Answer::Inventory(inventory) => inventory
            .slots
            .into_iter()
            .flatten()
            .filter(|spec| spec.key == key)
            .map(|spec| spec.count)
            .sum(),
        other => panic!("expected the inventory, got {other:?}"),
    }
}

#[test]
fn a_tame_nautilus_takes_one_nautilus_armor_from_the_hand_with_its_sound_and_equipment_packet() {
    let mut s = ready(1);
    let nautilus = summon(&mut s, LAND, &tame(LAND));
    console(&mut s, "give Alice minecraft:iron_nautilus_armor 2");
    s.players[0].link.take();
    interact(&mut s, nautilus, false);
    let events = s.players[0].link.take();
    assert!(saved(&s, nautilus).contains("iron_nautilus_armor"));
    assert!(saved(&s, nautilus).contains("body"));
    assert_eq!(inventory_count(&mut s, "minecraft:iron_nautilus_armor"), 1);
    assert!(
        sounds(&events).contains(&"minecraft:item.armor.equip_nautilus"),
        "{events:?}"
    );
    assert!(equipment_for(&events, nautilus), "{events:?}");
}

#[test]
fn a_wild_or_baby_nautilus_and_a_horse_refuse_nautilus_armor() {
    let mut s = ready(2);
    let wild = summon(&mut s, LAND, "{NoAI:1b}");
    let baby = summon(
        &mut s,
        "9.5 64 9.5",
        &format!("{{NoAI:1b,Age:-24000,{OWNER}}}"),
    );
    console(
        &mut s,
        "summon minecraft:horse 7.5 64 8.5 {NoAI:1b,Tame:1b}",
    );
    let horse = s.server.entities_of(Kind::Horse)[0].id;
    for target in [wild, baby, horse] {
        console(&mut s, "clear Alice");
        console(&mut s, "give Alice minecraft:iron_nautilus_armor 1");
        interact(&mut s, target, false);
        assert!(
            !saved(&s, target).contains("iron_nautilus_armor"),
            "{target:?}"
        );
        assert_eq!(inventory_count(&mut s, "minecraft:iron_nautilus_armor"), 1);
    }
}

#[test]
fn a_tame_nautilus_refuses_horse_armor() {
    let mut s = ready(3);
    let nautilus = summon(&mut s, LAND, &tame(LAND));
    console(&mut s, "give Alice minecraft:iron_horse_armor 1");
    interact(&mut s, nautilus, false);
    assert!(!saved(&s, nautilus).contains("iron_horse_armor"));
    assert_eq!(inventory_count(&mut s, "minecraft:iron_horse_armor"), 1);
}

#[test]
fn a_saddle_sounds_differently_on_land_and_underwater() {
    let mut s = ready(4);
    let dry = summon(&mut s, LAND, &tame(LAND));
    console(&mut s, "give Alice minecraft:saddle 1");
    s.players[0].link.take();
    interact(&mut s, dry, false);
    let events = s.players[0].link.take();
    assert!(saved(&s, dry).contains("saddle"));
    assert!(
        sounds(&events).contains(&"minecraft:item.nautilus_saddle_equip"),
        "{events:?}"
    );
    console(&mut s, "tp Alice 10.5 64 8.5");
    console(&mut s, "give Alice minecraft:saddle 1");
    let wet = summon(&mut s, WATER, &tame(WATER));
    s.tick(2);
    s.players[0].link.take();
    interact(&mut s, wet, false);
    let events = s.players[0].link.take();
    assert!(saved(&s, wet).contains("saddle"));
    assert!(
        sounds(&events).contains(&"minecraft:item.nautilus_saddle_underwater_equip"),
        "{events:?}"
    );
}

#[test]
fn a_dispenser_puts_nautilus_armor_on_a_tame_nautilus_in_front_of_it() {
    let dispenser = BlockPos::new(3, 64, 3);
    let mut s = seeded::world(
        vec![
            Seed::block(dispenser, BlockKind::Dispenser)
                .with("facing", "east")
                .holding("minecraft:diamond_nautilus_armor", 1),
        ],
        Vec::new(),
    );
    console(
        &mut s,
        &format!("summon minecraft:nautilus 4.5 64 3.5 {{NoAI:1b,{OWNER}}}"),
    );
    let nautilus = s.server.entities_of(Kind::Nautilus)[0].id;
    s.act(Order::Block {
        pos: BlockPos::new(3, 64, 2),
        order: BlockOrder::Set("minecraft:redstone_block".to_owned()),
    });
    s.tick(5);
    assert!(saved(&s, nautilus).contains("diamond_nautilus_armor"));
    let alice = s.players[0].clone();
    assert_eq!(contents(&mut s, &alice, dispenser, 1), [None]);
}

#[test]
fn a_sneaking_click_opens_the_mount_screen_of_a_tame_nautilus_only() {
    let mut s = ready(5);
    let tamed = summon(&mut s, LAND, &tame(LAND));
    let wild = summon(&mut s, "9.5 64 9.5", "{NoAI:1b}");
    s.players[0].link.take();
    interact(&mut s, wild, true);
    let events = s.players[0].link.take();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ClientEvent::OpenMountScreen { .. })),
        "{events:?}"
    );
    interact(&mut s, tamed, true);
    let events = s.players[0].link.take();
    assert!(
        events.iter().any(|event| matches!(
            event,
            ClientEvent::OpenMountScreen { entity, columns: 0, .. } if *entity == tamed
        )),
        "{events:?}"
    );
}
