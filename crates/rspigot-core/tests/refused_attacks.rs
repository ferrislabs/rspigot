mod common;

use common::*;
use rspigot_core::events::{Inbound, PlayerInput};
use rspigot_core::plugins::{Answer, EntityView, Question};
use rspigot_domain::{EntityId, Vec3};

const INVALID_ENTITY: &str = "multiplayer.disconnect.invalid_entity_attacked";

fn spawn(s: &mut Scene, kind: &str) -> EntityView {
    let Answer::Spawned(view) = s.ask(Question::Spawn {
        kind: kind.into(),
        position: Vec3::new(1.5, 64.0, 0.5),
    }) else {
        panic!("expected the spawned {kind}");
    };
    view
}

fn health(s: &mut Scene, id: EntityId) -> f32 {
    match s.ask(Question::Entity(id)) {
        Answer::Entity(details) => details.health.unwrap_or(0.0),
        _ => panic!("expected the entity {id:?}"),
    }
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn disconnect_text(s: &Scene) -> Option<String> {
    s.players[0]
        .link
        .disconnected_with()
        .map(|reason| reason.plain_text())
}

fn attack_on(kind: &str) -> Option<String> {
    let mut s = scene_with(&["Alice"], Vec::new());
    let target = spawn(&mut s, kind);
    s.tick(2);
    let alice = s.players[0].clone();
    send_input(&mut s.server, &alice, PlayerInput::Attack(target.id));
    disconnect_text(&s)
}

#[test]
fn attacking_an_arrow_disconnects_the_attacker() {
    assert_eq!(
        attack_on("minecraft:arrow").as_deref(),
        Some(INVALID_ENTITY)
    );
}

#[test]
fn attacking_a_spectral_arrow_disconnects_the_attacker() {
    assert_eq!(
        attack_on("minecraft:spectral_arrow").as_deref(),
        Some(INVALID_ENTITY)
    );
}

#[test]
fn attacking_a_trident_disconnects_the_attacker() {
    assert_eq!(
        attack_on("minecraft:trident").as_deref(),
        Some(INVALID_ENTITY)
    );
}

#[test]
fn attacking_a_fireball_is_not_refused() {
    assert_eq!(attack_on("minecraft:fireball"), None);
}

#[test]
fn attacking_oneself_disconnects_the_attacker() {
    let mut s = scene_with(&["Alice"], Vec::new());
    let alice = s.players[0].clone();
    let own = match s.ask(Question::Player(alice.id)) {
        Answer::Player(state) => EntityId(state.player.entity_id),
        _ => panic!("expected the player"),
    };
    send_input(&mut s.server, &alice, PlayerInput::Attack(own));
    assert_eq!(disconnect_text(&s).as_deref(), Some(INVALID_ENTITY));
}

#[test]
fn a_target_outside_the_world_border_is_ignored_without_a_kick() {
    let mut s = scene_with(&["Alice"], Vec::new());
    let target = spawn(&mut s, "minecraft:cow");
    s.tick(25);
    console(&mut s, "worldborder center 500 500");
    console(&mut s, "worldborder set 10");
    let before = health(&mut s, target.id);
    let alice = s.players[0].clone();
    send_input(&mut s.server, &alice, PlayerInput::Attack(target.id));
    assert_eq!(health(&mut s, target.id), before);
    assert_eq!(disconnect_text(&s), None);
}

#[test]
fn a_target_inside_the_world_border_is_still_hit() {
    let mut s = scene_with(&["Alice"], Vec::new());
    let target = spawn(&mut s, "minecraft:cow");
    s.tick(25);
    let before = health(&mut s, target.id);
    let alice = s.players[0].clone();
    send_input(&mut s.server, &alice, PlayerInput::Attack(target.id));
    assert!(health(&mut s, target.id) < before);
}
