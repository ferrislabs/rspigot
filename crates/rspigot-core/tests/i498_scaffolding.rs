#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::{ClientEvent, Direction, Hand, InputState, PlayerInput};
use rspigot_domain::{BlockPos, Rotation, Vec3};

fn at(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos::new(x, y, z)
}

fn scaffolds(cells: Cells, positions: &[BlockPos]) -> Cells {
    positions.iter().fold(cells, |cells, pos| {
        cells.state(
            *pos,
            BlockKind::Scaffolding,
            &[("distance", "0"), ("bottom", "false")],
        )
    })
}

fn start(cells: Cells) -> (Scene, Player) {
    let mut s = scene_of(cells, 7, 0);
    let alice = s.players[0].clone();
    console(&mut s, "gamemode survival Alice");
    console(&mut s, "clear Alice");
    console(&mut s, "give Alice scaffolding 5");
    alice.link.take();
    (s, alice)
}

fn stand(s: &mut Scene, alice: &Player, x: f64, y: f64, z: f64) {
    console(s, &format!("tp Alice {x} {y} {z}"));
    s.tick(1);
    for event in alice.link.take() {
        if let ClientEvent::Teleport { id, .. } = event {
            send_input(&mut s.server, alice, PlayerInput::TeleportConfirm(id));
        }
    }
}

fn look(s: &mut Scene, alice: &Player, yaw: f32) {
    send_input(
        &mut s.server,
        alice,
        PlayerInput::Move {
            position: None,
            rotation: Some(Rotation::new(yaw, 0.0)),
            on_ground: true,
        },
    );
}

fn sneak(s: &mut Scene, alice: &Player, shift: bool) {
    send_input(
        &mut s.server,
        alice,
        PlayerInput::Input(InputState {
            shift,
            ..InputState::default()
        }),
    );
    s.tick(1);
}

fn click(s: &mut Scene, alice: &Player, pos: BlockPos, face: Direction) {
    send_input(
        &mut s.server,
        alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos,
            face,
            cursor: Vec3::new(0.5, 0.5, 0.5),
            inside_block: false,
            sequence: 11,
        },
    );
    s.tick(2);
}

fn remaining(alice: &Player) -> Option<u8> {
    let events = alice.link.take();
    events.iter().rev().find_map(|event| match event {
        ClientEvent::InventorySlot {
            slot: 36, stack, ..
        } => Some(stack.as_ref().map_or(0, |stack| stack.count.get())),
        ClientEvent::InventoryContent { slots, .. } => slots
            .get(36)
            .map(|slot| slot.as_ref().map_or(0, |stack| stack.count.get())),
        _ => None,
    })
}

fn is_scaffold(s: &Scene, pos: BlockPos) -> bool {
    kind_at(s, pos) == Some(BlockKind::Scaffolding)
}

#[test]
fn i498_1_clicking_the_side_of_a_column_places_above_its_top() {
    let cells = scaffolds(
        Cells::default(),
        &[at(4, 64, 4), at(4, 65, 4), at(4, 66, 4)],
    );
    let (mut s, alice) = start(cells);
    stand(&mut s, &alice, 5.5, 64.0, 7.5);
    click(&mut s, &alice, at(4, 64, 4), Direction::North);
    assert!(is_scaffold(&s, at(4, 67, 4)));
    assert_eq!(kind_at(&s, at(4, 64, 3)), Some(BlockKind::Air));
    assert_eq!(remaining(&alice), Some(4));
}

#[test]
fn i498_2_clicking_the_top_extends_east_and_seven_aligned_refuse() {
    let (mut s, alice) = start(scaffolds(Cells::default(), &[at(4, 64, 4)]));
    stand(&mut s, &alice, 4.5, 64.0, 7.5);
    look(&mut s, &alice, -90.0);
    click(&mut s, &alice, at(4, 64, 4), Direction::Up);
    assert!(is_scaffold(&s, at(5, 64, 4)));
    assert_eq!(remaining(&alice), Some(4));

    let row: Vec<BlockPos> = (4..=11).map(|x| at(x, 64, 4)).collect();
    let (mut s, alice) = start(scaffolds(Cells::default(), &row));
    stand(&mut s, &alice, 4.5, 64.0, 7.5);
    look(&mut s, &alice, -90.0);
    click(&mut s, &alice, at(4, 64, 4), Direction::Up);
    assert_eq!(kind_at(&s, at(12, 64, 4)), Some(BlockKind::Air));
    assert!(matches!(remaining(&alice), None | Some(5)));
}

#[test]
fn i498_3_sneaking_goes_toward_the_face_or_away_when_the_eye_is_inside() {
    let cells = scaffolds(Cells::default(), &[at(4, 64, 4), at(4, 65, 4)]);
    let (mut s, alice) = start(cells.clone());
    stand(&mut s, &alice, 7.5, 64.0, 4.5);
    sneak(&mut s, &alice, true);
    click(&mut s, &alice, at(4, 65, 4), Direction::West);
    assert!(is_scaffold(&s, at(3, 65, 4)));
    assert_eq!(kind_at(&s, at(5, 65, 4)), Some(BlockKind::Air));

    let (mut s, alice) = start(cells);
    stand(&mut s, &alice, 4.5, 64.0, 4.5);
    sneak(&mut s, &alice, true);
    click(&mut s, &alice, at(4, 65, 4), Direction::West);
    assert!(is_scaffold(&s, at(5, 65, 4)));
    assert_eq!(kind_at(&s, at(3, 65, 4)), Some(BlockKind::Air));
}

#[test]
fn i498_4_a_placement_at_distance_seven_is_refused() {
    let cells = Cells::default().block(at(4, 70, 4), BlockKind::Stone);
    let (mut s, alice) = start(cells);
    console(&mut s, "gamemode creative Alice");
    stand(&mut s, &alice, 7.5, 69.0, 4.5);
    console(&mut s, "gamemode survival Alice");
    click(&mut s, &alice, at(4, 70, 4), Direction::East);
    assert_eq!(kind_at(&s, at(5, 70, 4)), Some(BlockKind::Air));
    assert_eq!(kind_at(&s, at(4, 70, 4)), Some(BlockKind::Stone));
}

#[test]
fn i498_5_the_placed_state_carries_distance_bottom_and_water() {
    let hanging = BlockKind::Scaffolding
        .state_with(&[("distance", "2"), ("bottom", "true")])
        .unwrap();
    let cells = Cells::default()
        .block(at(6, 70, 4), BlockKind::Stone)
        .block(at(8, 64, 8), BlockKind::Water);
    let mut cells = cells.block(at(2, 69, 4), BlockKind::Stone);
    for (x, distance, bottom) in [(2, "0", "false"), (3, "1", "true")] {
        let state = BlockKind::Scaffolding
            .state_with(&[("distance", distance), ("bottom", bottom)])
            .unwrap();
        cells.blocks.push((at(x, 70, 4), state));
    }
    cells.blocks.push((at(4, 70, 4), hanging));
    let (mut s, alice) = start(cells);
    console(&mut s, "gamemode creative Alice");
    stand(&mut s, &alice, 8.5, 69.0, 4.5);
    console(&mut s, "gamemode survival Alice");
    click(&mut s, &alice, at(6, 70, 4), Direction::West);
    assert_eq!(
        property_at(&s, at(5, 70, 4), "distance").as_deref(),
        Some("3")
    );
    assert_eq!(
        property_at(&s, at(5, 70, 4), "bottom").as_deref(),
        Some("true")
    );

    stand(&mut s, &alice, 10.5, 64.0, 10.5);
    click(&mut s, &alice, at(10, 63, 8), Direction::Up);
    assert_eq!(
        property_at(&s, at(10, 64, 8), "distance").as_deref(),
        Some("0")
    );
    assert_eq!(
        property_at(&s, at(10, 64, 8), "bottom").as_deref(),
        Some("false")
    );

    click(&mut s, &alice, at(8, 63, 8), Direction::Up);
    assert_eq!(
        property_at(&s, at(8, 64, 8), "waterlogged").as_deref(),
        Some("true")
    );
}

fn column_world() -> (Scene, Player) {
    let cells = scaffolds(
        Cells::default(),
        &[at(4, 64, 4), at(4, 65, 4), at(4, 66, 4)],
    );
    let mut s = scene_of(cells, 7, 0);
    let alice = s.players[0].clone();
    console(&mut s, "gamemode survival Alice");
    (s, alice)
}

fn step_down(s: &mut Scene, alice: &Player, sneaking: bool) -> f64 {
    stand(s, alice, 4.5, 67.0, 4.5);
    sneak(s, alice, sneaking);
    let before = s.server.player_location(alice.id).unwrap();
    send_input(
        &mut s.server,
        alice,
        PlayerInput::Move {
            position: Some(Vec3::new(before.x, before.y - 0.15, before.z)),
            rotation: None,
            on_ground: false,
        },
    );
    s.server.player_location(alice.id).unwrap().y
}

#[test]
fn i498_8_a_sneaking_player_descends_into_the_column() {
    let (mut s, alice) = column_world();
    let y = step_down(&mut s, &alice, true);
    assert!((y - 66.85).abs() < 1e-6, "{y}");
}

#[test]
fn i498_8_a_standing_player_cannot_pass_under_the_platform() {
    let (mut s, alice) = column_world();
    let y = step_down(&mut s, &alice, false);
    assert!(y > 66.99, "{y}");
}
