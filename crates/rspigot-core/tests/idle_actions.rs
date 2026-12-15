mod common;

use common::*;
use rspigot_core::events::{Hand, PlayerInput};
use rspigot_domain::Vec3;

fn idle_scene() -> Scene {
    scene_on(
        configured(|config| config.player_idle_timeout = 1),
        &["Alice"],
        Vec::new(),
    )
}

fn stays_kickable_after(input: PlayerInput) -> bool {
    let mut s = idle_scene();
    let alice = s.players[0].clone();
    s.tick(1_000);
    send_input(&mut s.server, &alice, input);
    s.tick(300);
    alice.link.disconnected_with().is_some()
}

fn postpones_the_kick(input: PlayerInput) -> bool {
    let mut s = idle_scene();
    let alice = s.players[0].clone();
    s.tick(1_000);
    send_input(&mut s.server, &alice, input);
    s.tick(300);
    alice.link.disconnected_with().is_none()
}

#[test]
fn a_client_tick_end_does_not_postpone_the_idle_kick() {
    assert!(stays_kickable_after(PlayerInput::ClientTickEnd));
}

#[test]
fn a_latency_report_does_not_postpone_the_idle_kick() {
    assert!(stays_kickable_after(PlayerInput::Latency(40)));
}

#[test]
fn a_chat_acknowledgement_does_not_postpone_the_idle_kick() {
    assert!(stays_kickable_after(PlayerInput::ChatAck(0)));
}

#[test]
fn a_move_packet_that_goes_nowhere_does_not_postpone_the_idle_kick() {
    let mut s = idle_scene();
    let alice = s.players[0].clone();
    s.tick(1_000);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Move {
            position: None,
            rotation: None,
            on_ground: true,
        },
    );
    s.tick(300);
    assert!(alice.link.disconnected_with().is_some());
}

#[test]
fn a_swing_postpones_the_idle_kick() {
    assert!(postpones_the_kick(PlayerInput::Swing(Hand::Main)));
}

#[test]
fn choosing_a_hotbar_slot_postpones_the_idle_kick() {
    assert!(postpones_the_kick(PlayerInput::HeldSlot(3)));
}

#[test]
fn a_real_step_postpones_the_idle_kick() {
    let mut s = idle_scene();
    let alice = s.players[0].clone();
    s.tick(1_000);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Move {
            position: Some(Vec3::new(0.8, 64.0, 0.5)),
            rotation: None,
            on_ground: true,
        },
    );
    s.tick(300);
    assert!(alice.link.disconnected_with().is_none());
}
