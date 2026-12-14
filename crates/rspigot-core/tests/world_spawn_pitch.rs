mod common;

use common::*;
use rspigot_core::events::{ClientEvent, Inbound, PlayerInput};
use rspigot_core::plugins::PlayerOrder;
use rspigot_domain::Rotation;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn respawn_rotation(s: &mut Scene) -> Rotation {
    let alice = s.players[0].clone();
    s.act(to(&alice, PlayerOrder::Kill));
    s.tick(2);
    alice.link.take();
    send_input(&mut s.server, &alice, PlayerInput::Respawn);
    s.server.deliver();
    alice
        .link
        .take()
        .iter()
        .rev()
        .find_map(|event| match event {
            ClientEvent::Teleport { rotation, .. } => Some(*rotation),
            _ => None,
        })
        .expect("the player is teleported")
}

#[test]
fn setworldspawn_with_a_rotation_announces_yaw_and_pitch() {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    alice.link.take();
    console(&mut s, "setworldspawn 4 64 4 45 10");
    let announced = alice.link.take().into_iter().find_map(|event| match event {
        ClientEvent::SpawnPosition { yaw, pitch, .. } => Some((yaw, pitch)),
        _ => None,
    });
    assert_eq!(announced, Some((45.0, 10.0)));
}

#[test]
fn a_respawning_player_gets_the_yaw_and_pitch_of_the_world_spawn() {
    let mut s = scene(&["Alice"]);
    console(&mut s, "setworldspawn 4 64 4 45 10");
    assert_eq!(respawn_rotation(&mut s), Rotation::new(45.0, 10.0));
}

#[test]
fn a_world_spawn_without_a_rotation_gives_the_default_one() {
    let mut s = scene(&["Alice"]);
    assert_eq!(respawn_rotation(&mut s), Rotation::new(0.0, 0.0));
}
