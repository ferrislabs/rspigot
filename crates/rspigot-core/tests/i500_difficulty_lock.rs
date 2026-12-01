mod common;

use common::*;
use rspigot_core::events::{ClientEvent, Inbound, PlayerInput};
use rspigot_domain::world::Difficulty;

fn operator_scene(locked: bool) -> Scene {
    let server = configured_level(|_| {}, |level| level.difficulty_locked = locked);
    let mut s = scene_on(server, &["Alice"], Vec::new());
    s.server.handle(Inbound::Console("op Alice".to_owned()));
    s.server.deliver();
    s.players[0].link.take();
    s
}

fn difficulty_events(s: &Scene) -> Vec<(Difficulty, bool)> {
    s.players[0]
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::Difficulty { difficulty, locked } => Some((difficulty, locked)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_server_started_locked_ignores_an_operator_difficulty_change() {
    let mut s = operator_scene(true);
    let alice = s.players[0].id;
    let before = s.server.level_snapshot();
    assert!(before.difficulty_locked);
    s.server.handle(Inbound::Input {
        player: alice,
        input: PlayerInput::ChangeDifficulty(Difficulty::Hard),
    });
    s.server.deliver();
    assert!(difficulty_events(&s).is_empty());
}

#[test]
fn a_server_started_unlocked_applies_an_operator_difficulty_change() {
    let mut s = operator_scene(false);
    let alice = s.players[0].id;
    s.server.handle(Inbound::Input {
        player: alice,
        input: PlayerInput::ChangeDifficulty(Difficulty::Hard),
    });
    s.server.deliver();
    assert_eq!(difficulty_events(&s), vec![(Difficulty::Hard, false)]);
}

#[test]
fn an_operator_locking_the_difficulty_is_returned_in_the_level_data_at_shutdown() {
    let mut s = operator_scene(false);
    let alice = s.players[0].id;
    assert!(!s.server.level_snapshot().difficulty_locked);
    s.server.handle(Inbound::Input {
        player: alice,
        input: PlayerInput::LockDifficulty(true),
    });
    s.server.deliver();
    assert!(s.server.level_snapshot().difficulty_locked);
    s.server.handle(Inbound::Input {
        player: alice,
        input: PlayerInput::LockDifficulty(false),
    });
    s.server.deliver();
    assert!(!s.server.level_snapshot().difficulty_locked);
}
