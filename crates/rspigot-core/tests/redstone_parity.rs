mod common;
#[path = "common/screen.rs"]
mod screen;
#[path = "common/seeded.rs"]
mod seeded;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::{ClientEvent, Direction, Hand, Inbound, PlayerInput};
use rspigot_core::plugins::{Answer, BlockOrder, Order, Question};
use rspigot_domain::{BlockPos, Vec3};
use seeded::{Seed, world};

fn put(s: &mut Scene, pos: BlockPos, kind: &str) {
    s.act(Order::Block {
        pos,
        order: BlockOrder::Set(kind.to_owned()),
    });
}

fn output_of(s: &Scene, comparator: BlockPos) -> Option<i32> {
    s.server
        .block_entity_nbt(comparator)
        .and_then(|saved| saved.get_i32("OutputSignal"))
}

const SENSOR: BlockPos = BlockPos::new(4, 64, 4);
const COMPARATOR: BlockPos = BlockPos::new(4, 64, 5);

fn sensor_rig(kind: BlockKind, phase: &'static str, power: &'static str) -> Scene {
    let mut s = world(
        vec![
            Seed::block(SENSOR, kind)
                .with("sculk_sensor_phase", phase)
                .with("power", power)
                .carrying("last_vibration_frequency", 9),
            Seed::block(COMPARATOR, BlockKind::Comparator).with("facing", "north"),
        ],
        Vec::new(),
    );
    put(&mut s, COMPARATOR.offset(1, 0, 0), "minecraft:stone");
    s.tick(4);
    s
}

#[test]
fn a_comparator_on_an_active_sculk_sensor_reads_the_last_vibration_frequency() {
    let s = sensor_rig(BlockKind::SculkSensor, "active", "5");
    assert_eq!(output_of(&s, COMPARATOR), Some(9));
}

#[test]
fn a_comparator_on_a_calibrated_sensor_reads_the_frequency_too() {
    let mut s = world(
        vec![
            Seed::block(SENSOR, BlockKind::CalibratedSculkSensor)
                .with("facing", "east")
                .with("sculk_sensor_phase", "active")
                .with("power", "3")
                .carrying("last_vibration_frequency", 12),
            Seed::block(COMPARATOR, BlockKind::Comparator).with("facing", "north"),
        ],
        Vec::new(),
    );
    put(&mut s, COMPARATOR.offset(1, 0, 0), "minecraft:stone");
    s.tick(4);
    assert_eq!(output_of(&s, COMPARATOR), Some(12));
}

#[test]
fn a_comparator_on_an_inactive_or_cooling_sculk_sensor_reads_zero() {
    for phase in ["inactive", "cooldown"] {
        let s = sensor_rig(BlockKind::SculkSensor, phase, "7");
        assert_eq!(output_of(&s, COMPARATOR).unwrap_or(0), 0, "{phase}");
    }
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn prop(s: &mut Scene, pos: BlockPos, name: &str) -> String {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state
            .properties
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_default(),
        other => panic!("expected a block, got {other:?}"),
    }
}

const PLATE: BlockPos = BlockPos::new(4, 64, 8);
const WIRE: BlockPos = BlockPos::new(3, 64, 12);

fn plate_pressed_by(kind: BlockKind, summon: &str) -> bool {
    let mut s = world(vec![Seed::block(PLATE, kind)], Vec::new());
    console(&mut s, &format!("summon {summon}"));
    s.tick(4);
    prop(&mut s, PLATE, "powered") == "true"
}

fn trip_pressed_by(summon: &str) -> bool {
    let mut s = world(
        vec![
            Seed::block(BlockPos::new(1, 64, 12), BlockKind::Stone),
            Seed::block(BlockPos::new(6, 64, 12), BlockKind::Stone),
            Seed::block(BlockPos::new(2, 64, 12), BlockKind::TripwireHook).with("facing", "east"),
            Seed::block(WIRE, BlockKind::Tripwire),
            Seed::block(BlockPos::new(4, 64, 12), BlockKind::Tripwire),
            Seed::block(BlockPos::new(5, 64, 12), BlockKind::TripwireHook).with("facing", "west"),
        ],
        Vec::new(),
    );
    s.tick(2);
    console(&mut s, &format!("summon {summon}"));
    s.tick(4);
    prop(&mut s, WIRE, "powered") == "true"
}

const IGNORED_ON_PLATE: [&str; 7] = [
    "minecraft:armor_stand 4.5 64 8.5 {Marker:1b}",
    "minecraft:marker 4.5 64 8.5",
    "minecraft:bat 4.5 64.1 8.5 {NoAI:1b}",
    "minecraft:interaction 4.5 64 8.5",
    "minecraft:block_display 4.5 64 8.5",
    "minecraft:item_display 4.5 64 8.5",
    "minecraft:text_display 4.5 64 8.5",
];

#[test]
fn entities_that_ignore_block_triggers_do_not_press_a_plate() {
    for summon in IGNORED_ON_PLATE {
        assert!(
            !plate_pressed_by(BlockKind::OakPressurePlate, summon),
            "{summon}"
        );
    }
}

#[test]
fn an_armor_stand_that_is_not_a_marker_presses_an_oak_plate_and_a_pig_a_stone_plate() {
    assert!(plate_pressed_by(
        BlockKind::OakPressurePlate,
        "minecraft:armor_stand 4.5 64 8.5"
    ));
    assert!(plate_pressed_by(
        BlockKind::StonePressurePlate,
        "minecraft:pig 4.5 64 8.5 {NoAI:1b}"
    ));
}

#[test]
fn entities_that_ignore_block_triggers_do_not_trip_a_wire() {
    for summon in [
        "minecraft:marker 3.5 64.1 12.5",
        "minecraft:bat 3.5 64.1 12.5 {NoAI:1b}",
        "minecraft:interaction 3.5 64.1 12.5",
        "minecraft:text_display 3.5 64.1 12.5",
    ] {
        assert!(!trip_pressed_by(summon), "{summon}");
    }
}

#[test]
fn a_pig_still_trips_a_wire() {
    assert!(trip_pressed_by("minecraft:pig 3.5 64.1 12.5 {NoAI:1b}"));
}

const FLOOR: BlockPos = BlockPos::new(2, 63, 2);

fn place_with_components(item: &str) -> (Vec<ClientEvent>, Scene) {
    let mut s = world(Vec::new(), Vec::new());
    console(&mut s, &format!("give Alice {item}"));
    s.tick(1);
    let alice = s.players[0].clone();
    alice.link.take();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos: FLOOR,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 1.0, 0.5),
            inside_block: false,
            sequence: 1,
        },
    );
    s.tick(2);
    (alice.link.take(), s)
}

fn block_entity_updates(events: &[ClientEvent]) -> Vec<(&'static str, Vec<String>)> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::BlockEntityUpdate { kind, data, .. } => Some((
                *kind,
                data.iter()
                    .map(|(key, _)| key.to_owned())
                    .collect::<Vec<_>>(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn a_decorated_pot_placed_with_sherds_sends_them_to_the_viewers_at_once() {
    let (events, s) = place_with_components(
        "minecraft:decorated_pot[pot_decorations=[\"minecraft:brick\",\"minecraft:angler_pottery_sherd\",\"minecraft:brick\",\"minecraft:brick\"]]",
    );
    let placed = BlockPos::new(2, 64, 2);
    assert_eq!(
        s.server
            .block_state_at(placed)
            .and_then(|state| state.kind()),
        Some(BlockKind::DecoratedPot)
    );
    assert_eq!(
        block_entity_updates(&events),
        vec![("decorated_pot", vec!["sherds".to_owned()])]
    );
}

#[test]
fn the_block_entity_update_follows_the_block_change() {
    let (events, _) = place_with_components(
        "minecraft:decorated_pot[pot_decorations=[\"minecraft:brick\",\"minecraft:angler_pottery_sherd\",\"minecraft:brick\",\"minecraft:brick\"]]",
    );
    let block = events.iter().position(|event| {
        matches!(
            event,
            ClientEvent::BlockUpdate { .. } | ClientEvent::SectionBlocks { .. }
        )
    });
    let entity = events
        .iter()
        .position(|event| matches!(event, ClientEvent::BlockEntityUpdate { .. }));
    assert!(block.is_some() && entity.is_some() && block < entity);
}

#[test]
fn a_banner_placed_with_patterns_sends_them() {
    let (events, _) = place_with_components(
        "minecraft:white_banner[banner_patterns=[{pattern:\"minecraft:border\",color:\"red\"}]]",
    );
    assert_eq!(
        block_entity_updates(&events),
        vec![("banner", vec!["patterns".to_owned()])]
    );
}

#[test]
fn a_plain_decorated_pot_sends_no_block_entity_data_of_its_own() {
    let (events, _) = place_with_components("minecraft:decorated_pot");
    assert!(block_entity_updates(&events).is_empty());
}

const MAX_WIRE_POWER: i32 = 15;
const FIELD_ORIGIN: i32 = 3;
const FIELD_SOURCE: BlockPos = BlockPos::new(2, 64, 3);

fn wire_field(side: i32) -> Scene {
    let mut seeds = Vec::new();
    for x in 0..side {
        for z in 0..side {
            seeds.push(Seed::block(
                BlockPos::new(FIELD_ORIGIN + x, 64, FIELD_ORIGIN + z),
                BlockKind::RedstoneWire,
            ));
        }
    }
    world(seeds, Vec::new())
}

fn field_power(s: &mut Scene, x: i32, z: i32) -> String {
    prop(
        s,
        BlockPos::new(FIELD_ORIGIN + x, 64, FIELD_ORIGIN + z),
        "power",
    )
}

#[test]
fn a_five_by_five_wire_field_settles_on_a_default_thread() {
    settle_the_wire_field(5);
}

#[test]
fn a_seventeen_by_seventeen_wire_field_settles_on_a_default_thread() {
    settle_the_wire_field(17);
}

fn expected_power(x: i32, z: i32) -> String {
    (MAX_WIRE_POWER - (x + z)).max(0).to_string()
}

fn settle_the_wire_field(side: i32) {
    let mut s = wire_field(side);
    put(&mut s, FIELD_SOURCE, "minecraft:redstone_block");
    s.tick(3);
    let last = side - 1;
    for (x, z) in [
        (0, 0),
        (last, 0),
        (0, last),
        (last, last),
        (last / 2, last / 3),
    ] {
        assert_eq!(field_power(&mut s, x, z), expected_power(x, z), "{x},{z}");
    }
    put(&mut s, FIELD_SOURCE, "minecraft:air");
    s.tick(3);
    for (x, z) in [(0, 0), (last, last), (last / 2, 0)] {
        assert_eq!(field_power(&mut s, x, z), "0", "{x},{z}");
    }
}

const LAMP: BlockPos = BlockPos::new(8, 64, 8);
const LAMP_SOURCE: BlockPos = BlockPos::new(9, 64, 8);

fn lamp_lit_with_limit(limit: Option<i64>) -> String {
    let mut s = seeded::world_configured(Vec::new(), Vec::new(), false, |config| {
        if let Some(limit) = limit {
            config.max_chained_neighbor_updates = limit;
        }
    });
    put(&mut s, LAMP, "minecraft:redstone_lamp");
    s.tick(1);
    put(&mut s, LAMP_SOURCE, "minecraft:redstone_block");
    s.tick(4);
    prop(&mut s, LAMP, "lit")
}

#[test]
fn a_lamp_beside_a_redstone_block_lights_with_the_default_limit() {
    assert_eq!(lamp_lit_with_limit(None), "true");
}

#[test]
fn a_zero_limit_skips_every_chained_neighbour_update() {
    assert_eq!(lamp_lit_with_limit(Some(0)), "false");
}

#[test]
fn a_negative_limit_is_unbounded() {
    assert_eq!(lamp_lit_with_limit(Some(-1)), "true");
}
