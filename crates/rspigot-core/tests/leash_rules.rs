mod common;

use common::*;
use rspigot_core::events::{Hand, Inbound, PlayerInput};
use rspigot_domain::{EntityId, Vec3};
use rspigot_entities::EntityKind as Kind;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn summoned(s: &mut Scene, line: &str, kind: Kind) -> EntityId {
    let before: Vec<EntityId> = s.server.entities_of(kind).iter().map(|e| e.id).collect();
    console(s, line);
    s.server
        .entities_of(kind)
        .iter()
        .map(|e| e.id)
        .find(|id| !before.contains(id))
        .expect("a new entity")
}

fn click(s: &mut Scene, player: &Player, target: EntityId) {
    send_input(
        &mut s.server,
        player,
        PlayerInput::Interact {
            target,
            hand: Hand::Main,
            sneaking: false,
            location: Vec3::new(0.0, 0.5, 0.0),
        },
    );
}

fn leashed(s: &Scene, id: EntityId) -> bool {
    s.server
        .saved_entity(id)
        .is_some_and(|nbt| nbt.get("leash").is_some())
}

fn leash_attempt(command: &str, kind: Kind) -> bool {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    console(&mut s, "give Alice lead 1");
    let mob = summoned(&mut s, command, kind);
    click(&mut s, &alice, mob);
    leashed(&s, mob)
}

#[test]
fn a_villager_cannot_be_leashed() {
    assert!(!leash_attempt(
        "summon villager 1.5 64 0.5 {NoAI:1b}",
        Kind::Villager
    ));
}

#[test]
fn a_wandering_trader_cannot_be_leashed() {
    assert!(!leash_attempt(
        "summon wandering_trader 1.5 64 0.5 {NoAI:1b}",
        Kind::WanderingTrader
    ));
}

#[test]
fn a_turtle_cannot_be_leashed() {
    assert!(!leash_attempt(
        "summon turtle 1.5 64 0.5 {NoAI:1b}",
        Kind::Turtle
    ));
}

#[test]
fn a_panda_cannot_be_leashed() {
    assert!(!leash_attempt(
        "summon panda 1.5 64 0.5 {NoAI:1b}",
        Kind::Panda
    ));
}

#[test]
fn a_bat_cannot_be_leashed() {
    assert!(!leash_attempt("summon bat 1.5 64 0.5 {NoAI:1b}", Kind::Bat));
}

#[test]
fn a_magma_cube_cannot_be_leashed() {
    assert!(!leash_attempt(
        "summon magma_cube 1.5 64 0.5 {NoAI:1b}",
        Kind::MagmaCube
    ));
}

#[test]
fn a_hoglin_can_be_leashed() {
    assert!(leash_attempt(
        "summon hoglin 1.5 64 0.5 {NoAI:1b}",
        Kind::Hoglin
    ));
}

#[test]
fn a_zoglin_can_be_leashed() {
    assert!(leash_attempt(
        "summon zoglin 1.5 64 0.5 {NoAI:1b}",
        Kind::Zoglin
    ));
}

#[test]
fn a_dolphin_can_be_leashed() {
    assert!(leash_attempt(
        "summon dolphin 1.5 64 0.5 {NoAI:1b}",
        Kind::Dolphin
    ));
}

#[test]
fn a_cod_cannot_be_leashed() {
    assert!(!leash_attempt("summon cod 1.5 64 0.5 {NoAI:1b}", Kind::Cod));
}

#[test]
fn a_wolf_can_be_leashed_until_it_turns_angry() {
    assert!(leash_attempt(
        "summon wolf 1.5 64 0.5 {NoAI:1b}",
        Kind::Wolf
    ));
    assert!(!leash_attempt(
        "summon wolf 1.5 64 0.5 {NoAI:1b,AngerTime:600}",
        Kind::Wolf
    ));
}

#[test]
fn a_zombie_horse_can_be_leashed_when_nobody_rides_it() {
    assert!(leash_attempt(
        "summon zombie_horse 1.5 64 0.5 {NoAI:1b}",
        Kind::ZombieHorse
    ));
}

#[test]
fn a_sulfur_cube_can_be_leashed_only_with_a_block_in_its_body() {
    assert!(!leash_attempt(
        "summon sulfur_cube 1.5 64 0.5 {NoAI:1b}",
        Kind::SulfurCube
    ));
}

#[test]
fn a_cow_can_still_be_leashed() {
    assert!(leash_attempt("summon cow 1.5 64 0.5 {NoAI:1b}", Kind::Cow));
}
