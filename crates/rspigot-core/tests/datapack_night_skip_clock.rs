mod common;

use common::*;
use rspigot_core::events::{ClientEvent, Direction, Hand, MetadataValue, PlayerInput, Pose};
use rspigot_core::plugins::{Answer, BlockOrder, Order, Question};
use rspigot_domain::dimension_type_info::{DimensionTypeInfo, OVERWORLD_INFO, register};
use rspigot_domain::{BlockPos, Vec3};

const FLOOR: BlockPos = BlockPos::new(2, 63, 0);
const FOOT: BlockPos = BlockPos::new(2, 64, 0);
const HEAD: BlockPos = BlockPos::new(2, 64, 1);

fn set(s: &mut Scene, pos: BlockPos, part: &str) {
    s.act(Order::Block {
        pos,
        order: BlockOrder::SetWith {
            kind: "minecraft:red_bed".to_owned(),
            properties: vec![
                ("part".to_owned(), part.to_owned()),
                ("facing".to_owned(), "south".to_owned()),
            ],
        },
    });
}

fn occupied(s: &mut Scene) -> bool {
    match s.ask(Question::Block(HEAD)) {
        Answer::Block(state) => state
            .properties
            .iter()
            .any(|(name, value)| name == "occupied" && value == "true"),
        other => panic!("expected a block, got {other:?}"),
    }
}

fn lying(events: &[ClientEvent]) -> bool {
    events.iter().any(|event| match event {
        ClientEvent::EntityMetadata { entries, .. } => entries
            .iter()
            .any(|entry| entry.value == MetadataValue::Pose(Pose::Sleeping)),
        _ => false,
    })
}

fn sleeping_scene() -> Scene {
    let server = configured_level(
        |config| config.rules.players_sleeping_percentage = 100,
        |level| level.day_time = 18_000,
    );
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, FLOOR);
    set(&mut s, FOOT, "foot");
    set(&mut s, HEAD, "head");
    s
}

fn sleep_through(s: &mut Scene) -> Player {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos: FOOT,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 0.5, 0.5),
            inside_block: false,
            sequence: 3,
        },
    );
    s.server.deliver();
    alice
}

#[test]
fn a_type_with_its_own_clock_skips_the_night_to_that_clocks_wake_up_marker() {
    use rspigot_domain::world_clock::{
        ClockSpec, MarkerSpec, TimelineSpec, WAKE_UP_MARKER, install,
    };
    let mut spec = ClockSpec::vanilla();
    spec.put_clock("demo:slow");
    spec.put_timeline(TimelineSpec {
        id: "demo:cycle".to_owned(),
        clock: "demo:slow".to_owned(),
        period_ticks: Some(24_000),
        markers: vec![MarkerSpec {
            id: WAKE_UP_MARKER.to_owned(),
            ticks: 5000,
            show_in_commands: false,
        }],
        tracks: Vec::new(),
    });
    install(spec.build());
    register(
        "minecraft:overworld",
        DimensionTypeInfo {
            default_clock: Some("demo:slow"),
            ..OVERWORLD_INFO
        },
    );
    let mut s = sleeping_scene();
    let alice = sleep_through(&mut s);
    s.tick(130);
    let day_time = s.server.level_snapshot().day_time;
    assert!((29_000..29_100).contains(&day_time), "{day_time}");
    assert!(!lying(&alice.link.take()) || !occupied(&mut s));
    assert!(!occupied(&mut s));
}
