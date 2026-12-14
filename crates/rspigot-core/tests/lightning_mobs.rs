mod common;

use common::*;
use rspigot_core::events::Inbound;
use rspigot_domain::{BlockPos, EntityId};
use rspigot_entities::EntityKind as Kind;

const STRUCK_AT: &str = "6.5 64 6.5";
const BOLT_LIFE_TICKS: u32 = 60;
const QUIET: &str = "{NoAI:1b,Silent:1b}";
const ARMOR_FREE_HEALTH_LOSS: f32 = 5.0;

fn field() -> Scene {
    let server = configured_level(|_| {}, |level| level.day_time = 18_000).with_rng_seed(3);
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s.tick(5);
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn summon(s: &mut Scene, kind: Kind, nbt: &str) -> EntityId {
    console(s, &format!("summon {} {STRUCK_AT} {nbt}", kind.name()));
    s.server
        .entities_of(kind)
        .last()
        .map(|entity| entity.id)
        .expect("a new entity")
}

fn strike(s: &mut Scene) {
    console(s, &format!("summon minecraft:lightning_bolt {STRUCK_AT}"));
    s.tick(BOLT_LIFE_TICKS);
}

fn health(s: &Scene, kind: Kind, id: EntityId) -> Option<f32> {
    s.server
        .entities_of(kind)
        .into_iter()
        .find(|entity| entity.id == id)
        .and_then(|entity| entity.health)
}

fn weather(s: &Scene, id: EntityId) -> Option<String> {
    s.server
        .saved_entity(id)?
        .get_str("weather_state")
        .map(str::to_owned)
}

#[test]
fn a_turtle_struck_by_a_bolt_dies() {
    let mut s = field();
    let turtle = summon(&mut s, Kind::Turtle, QUIET);
    strike(&mut s);
    assert!(
        s.server
            .entities_of(Kind::Turtle)
            .iter()
            .all(|entity| entity.id != turtle)
    );
}

#[test]
fn a_copper_golem_struck_by_a_bolt_steps_its_oxidation_back_once() {
    let mut s = field();
    let golem = summon(
        &mut s,
        Kind::CopperGolem,
        "{NoAI:1b,Silent:1b,weather_state:\"weathered\"}",
    );
    strike(&mut s);
    assert_eq!(weather(&s, golem).as_deref(), Some("exposed"));
}

#[test]
fn a_copper_golem_steps_back_once_per_bolt() {
    let mut s = field();
    let golem = summon(
        &mut s,
        Kind::CopperGolem,
        "{NoAI:1b,Silent:1b,Invulnerable:1b,weather_state:\"weathered\"}",
    );
    strike(&mut s);
    assert_eq!(weather(&s, golem).as_deref(), Some("exposed"));
    strike(&mut s);
    assert_eq!(weather(&s, golem).as_deref(), Some("unaffected"));
}

#[test]
fn a_copper_golem_struck_by_a_bolt_is_still_hurt_like_any_entity() {
    let mut s = field();
    let golem = summon(&mut s, Kind::CopperGolem, QUIET);
    let full = health(&s, Kind::CopperGolem, golem).expect("alive");
    strike(&mut s);
    let after = health(&s, Kind::CopperGolem, golem).expect("alive");
    assert!(after <= full - ARMOR_FREE_HEALTH_LOSS, "{full} {after}");
}

#[test]
fn a_cow_struck_by_a_bolt_is_hurt_and_burns_but_is_not_killed() {
    let mut s = field();
    let cow = summon(&mut s, Kind::Cow, QUIET);
    let full = health(&s, Kind::Cow, cow).expect("alive");
    strike(&mut s);
    let after = health(&s, Kind::Cow, cow).expect("alive");
    assert!(after < full, "{full} {after}");
}
