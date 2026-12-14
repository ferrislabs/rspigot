mod common;

use common::*;
use rspigot_core::events::{ClientEvent, Inbound, PlayerInput};
use rspigot_core::plugins::events::{PlayerMove, PlayerRotate, PlayerRotatePatch};
use rspigot_core::plugins::{
    Answer, EventKind, EventPatch, EventPayload, Location, Phase, Question,
};
use rspigot_domain::{Rotation, Vec3};

const SPAWN: Vec3 = Vec3::new(0.5, 64.0, 0.5);
const STEP: f64 = 0.03;

fn walk_to(s: &mut Scene, player: &Player, x: f64) {
    send_input(
        &mut s.server,
        player,
        PlayerInput::Move {
            position: Some(Vec3::new(x, 64.0, 0.5)),
            rotation: None,
            on_ground: true,
        },
    );
}

fn look(s: &mut Scene, player: &Player, yaw: f32, pitch: f32) {
    send_input(
        &mut s.server,
        player,
        PlayerInput::Move {
            position: None,
            rotation: Some(Rotation::new(yaw, pitch)),
            on_ground: true,
        },
    );
}

fn moves(s: &Scene) -> Vec<PlayerMove> {
    settled_for(&s.plugin, EventKind::PlayerMove)
        .into_iter()
        .filter_map(|fired| match fired.payload {
            EventPayload::PlayerMove(event) => Some(event),
            _ => None,
        })
        .collect()
}

fn turns(s: &Scene) -> Vec<PlayerRotate> {
    settled_for(&s.plugin, EventKind::PlayerRotate)
        .into_iter()
        .filter_map(|fired| match fired.payload {
            EventPayload::PlayerRotate(event) => Some(event),
            _ => None,
        })
        .collect()
}

fn rotation_of(s: &mut Scene, player: &Player) -> Rotation {
    match s.ask(Question::Player(player.id)) {
        Answer::Player(state) => state.player.rotation,
        other => panic!("expected the player, got {other:?}"),
    }
}

fn teleports(player: &Player) -> Vec<(Vec3, Rotation)> {
    player
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::Teleport {
                position, rotation, ..
            } => Some((position, rotation)),
            _ => None,
        })
        .collect()
}

fn confirm_teleports(s: &mut Scene, player: &Player) {
    for event in player.link.take() {
        if let ClientEvent::Teleport { id, .. } = event {
            s.server.handle(Inbound::Input {
                player: player.id,
                input: PlayerInput::TeleportConfirm(id),
            });
        }
    }
    s.server.deliver();
}

fn at(position: Vec3, rotation: Rotation) -> Location {
    Location {
        world: "minecraft:overworld".to_owned(),
        position,
        rotation,
    }
}

#[test]
fn small_steps_accumulate_into_one_move_from_the_last_fired_position() {
    let mut s = scene_with(&["Alice"], vec![observe(1, EventKind::PlayerMove)]);
    let alice = s.players[0].clone();
    walk_to(&mut s, &alice, 0.5 + STEP);
    walk_to(&mut s, &alice, 0.5 + 2.0 * STEP);
    assert!(moves(&s).is_empty());
    walk_to(&mut s, &alice, 0.5 + 3.0 * STEP);
    let fired = moves(&s);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].from.position, SPAWN);
    assert_eq!(
        fired[0].to.as_ref().map(|to| to.position),
        Some(Vec3::new(0.5 + 3.0 * STEP, 64.0, 0.5))
    );
    walk_to(&mut s, &alice, 0.5 + 4.0 * STEP);
    assert_eq!(moves(&s).len(), 1);
    walk_to(&mut s, &alice, 0.5 + 6.0 * STEP);
    let fired = moves(&s);
    assert_eq!(fired.len(), 2);
    assert_eq!(
        fired[1].from.position,
        Vec3::new(0.5 + 3.0 * STEP, 64.0, 0.5)
    );
}

#[test]
fn a_step_that_fires_nothing_still_moves_the_player() {
    let mut s = scene_with(&["Alice"], vec![observe(1, EventKind::PlayerMove)]);
    let alice = s.players[0].clone();
    walk_to(&mut s, &alice, 0.5 + STEP);
    assert_eq!(
        s.server.player_location(alice.id),
        Some(Vec3::new(0.5 + STEP, 64.0, 0.5))
    );
    assert!(moves(&s).is_empty());
}

#[test]
fn a_pure_rotation_never_fires_a_move_and_fires_a_rotate_once_ten_degrees_add_up() {
    let mut s = scene_with(
        &["Alice"],
        vec![
            observe(1, EventKind::PlayerMove),
            observe(2, EventKind::PlayerRotate),
        ],
    );
    let alice = s.players[0].clone();
    look(&mut s, &alice, 6.0, 0.0);
    assert!(turns(&s).is_empty());
    look(&mut s, &alice, 6.0, 3.0);
    assert!(turns(&s).is_empty());
    look(&mut s, &alice, 8.0, 7.0);
    let fired = turns(&s);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].from.rotation, Rotation::default());
    assert_eq!(
        fired[0].to.as_ref().map(|to| to.rotation),
        Some(Rotation::new(8.0, 7.0))
    );
    assert_eq!(fired[0].from.position, SPAWN);
    look(&mut s, &alice, 30.0, 7.0);
    let fired = turns(&s);
    assert_eq!(fired.len(), 2);
    assert_eq!(fired[1].from.rotation, Rotation::new(8.0, 7.0));
    assert!(moves(&s).is_empty());
}

#[test]
fn a_turn_across_the_yaw_seam_counts_the_short_way() {
    let mut s = scene_with(&["Alice"], vec![observe(1, EventKind::PlayerRotate)]);
    let alice = s.players[0].clone();
    look(&mut s, &alice, 350.0, 0.0);
    assert!(turns(&s).is_empty());
    look(&mut s, &alice, 348.0, 0.0);
    assert_eq!(turns(&s).len(), 1);
}

#[test]
fn a_packet_past_both_thresholds_fires_the_move_then_the_rotate() {
    let mut s = scene_with(
        &["Alice"],
        vec![
            observe(1, EventKind::PlayerMove),
            observe(2, EventKind::PlayerRotate),
        ],
    );
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Move {
            position: Some(Vec3::new(1.5, 64.0, 0.5)),
            rotation: Some(Rotation::new(40.0, 0.0)),
            on_ground: true,
        },
    );
    let order: Vec<EventKind> = fired_kinds(&s.plugin)
        .into_iter()
        .filter(|(phase, _)| *phase == Phase::Settled)
        .map(|(_, kind)| kind)
        .filter(|kind| matches!(kind, EventKind::PlayerMove | EventKind::PlayerRotate))
        .collect();
    assert_eq!(order, [EventKind::PlayerMove, EventKind::PlayerRotate]);
    assert_eq!(
        moves(&s)[0].to.as_ref().map(|to| to.rotation),
        Some(Rotation::new(40.0, 0.0))
    );
    assert_eq!(
        turns(&s)[0].to.as_ref().map(|to| to.rotation),
        Some(Rotation::new(40.0, 0.0))
    );
    assert_eq!(rotation_of(&mut s, &alice), Rotation::new(40.0, 0.0));
}

#[test]
fn cancelling_a_rotate_restores_the_rotation_and_keeps_the_position() {
    let mut s = scene_with(&["Alice"], vec![deciding(1, EventKind::PlayerRotate)]);
    let alice = s.players[0].clone();
    alice.link.take();
    let nudged = Vec3::new(0.5 + STEP / 3.0, 64.0, 0.5);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Move {
            position: Some(nudged),
            rotation: Some(Rotation::new(90.0, 10.0)),
            on_ground: true,
        },
    );
    let asked = last_asked(&s.plugin, EventKind::PlayerRotate);
    rule_on(&mut s.server, 1, asked.id, true, None);
    assert_eq!(s.server.player_location(alice.id), Some(nudged));
    assert_eq!(rotation_of(&mut s, &alice), Rotation::default());
    assert_eq!(teleports(&alice), [(nudged, Rotation::default())]);
}

#[test]
fn a_rotate_decider_that_allows_it_lets_the_turn_through() {
    let mut s = scene_with(&["Alice"], vec![deciding(1, EventKind::PlayerRotate)]);
    let alice = s.players[0].clone();
    look(&mut s, &alice, 90.0, 10.0);
    let asked = last_asked(&s.plugin, EventKind::PlayerRotate);
    rule_on(&mut s.server, 1, asked.id, false, None);
    assert_eq!(rotation_of(&mut s, &alice), Rotation::new(90.0, 10.0));
}

#[test]
fn set_to_on_a_rotate_changes_the_rotation_only() {
    let mut s = scene_with(&["Alice"], vec![deciding(1, EventKind::PlayerRotate)]);
    let alice = s.players[0].clone();
    alice.link.take();
    look(&mut s, &alice, 90.0, 10.0);
    let asked = last_asked(&s.plugin, EventKind::PlayerRotate);
    rule_on(
        &mut s.server,
        1,
        asked.id,
        false,
        Some(EventPatch::PlayerRotate(PlayerRotatePatch {
            to: Some(at(Vec3::new(50.0, 80.0, 50.0), Rotation::new(45.0, -5.0))),
        })),
    );
    assert_eq!(s.server.player_location(alice.id), Some(SPAWN));
    assert_eq!(rotation_of(&mut s, &alice), Rotation::new(45.0, -5.0));
    assert_eq!(teleports(&alice), [(SPAWN, Rotation::new(45.0, -5.0))]);
}

#[test]
fn a_teleport_measures_the_next_move_from_the_new_place() {
    let mut s = scene_with(&["Alice"], vec![observe(1, EventKind::PlayerMove)]);
    let alice = s.players[0].clone();
    walk_to(&mut s, &alice, 0.5 + STEP);
    s.server
        .handle(Inbound::Console("tp Alice 40.5 64 0.5".to_owned()));
    s.server.deliver();
    confirm_teleports(&mut s, &alice);
    walk_to(&mut s, &alice, 40.5 + STEP);
    assert!(moves(&s).is_empty());
    walk_to(&mut s, &alice, 40.5 + 3.0 * STEP);
    let fired = moves(&s);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].from.position, Vec3::new(40.5, 64.0, 0.5));
}
