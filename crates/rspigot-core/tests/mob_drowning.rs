mod common;

use common::*;
use rspigot_core::config::PluginSettings;
use rspigot_core::events::{ClientEvent, EntityStatus, Inbound};
use rspigot_core::plugins::events::EntityAirChangePatch;
use rspigot_core::plugins::{EventKind, EventPatch, EventPayload, HandlerSpec};
use rspigot_domain::{BlockPos, EntityId};
use rspigot_entities::EntityKind as Kind;

fn waiting_scene(handlers: Vec<HandlerSpec>) -> Scene {
    let mut server = server(PluginSettings {
        decision_ticks: 1_000,
        ..PluginSettings::default()
    });
    let plugin = connect_with(&mut server, 1, "tester", handlers);
    let alice = join(&mut server, "Alice");
    server.deliver();
    alice.link.take();
    let mut s = Scene {
        server,
        plugin,
        players: vec![alice],
    };
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn lake(s: &mut Scene) {
    console(s, "fill 0 60 0 3 70 3 minecraft:water");
}

fn held_under_water(s: &mut Scene, kind: &str, extra: &str) -> EntityId {
    lake(s);
    console(
        s,
        &format!("summon minecraft:{kind} 1.5 64 1.5 {{NoAI:1b{extra}}}"),
    );
    s.server
        .entities_of(Kind::from_name(&format!("minecraft:{kind}")).expect("a kind"))[0]
        .id
}

fn air_of(s: &Scene, id: EntityId) -> i64 {
    s.server
        .saved_entity(id)
        .and_then(|nbt| nbt.get_i64("Air"))
        .expect("an air supply")
}

fn health_of(s: &Scene, kind: Kind) -> Option<f32> {
    s.server.entities_of(kind).first().and_then(|e| e.health)
}

#[test]
fn a_cow_held_under_water_loses_one_air_a_tick() {
    let mut s = waiting_scene(Vec::new());
    let cow = held_under_water(&mut s, "cow", "");
    assert_eq!(air_of(&s, cow), 300);
    s.tick(100);
    assert_eq!(air_of(&s, cow), 200);
    assert_eq!(health_of(&s, Kind::Cow), Some(10.0));
}

#[test]
fn a_cow_held_under_water_takes_two_damage_each_time_the_air_runs_out_and_dies() {
    let mut s = waiting_scene(Vec::new());
    let cow = held_under_water(&mut s, "cow", "");
    s.tick(319);
    assert_eq!(health_of(&s, Kind::Cow), Some(10.0));
    s.tick(1);
    assert_eq!(health_of(&s, Kind::Cow), Some(8.0));
    assert_eq!(air_of(&s, cow), 0);
    s.tick(20);
    assert_eq!(health_of(&s, Kind::Cow), Some(6.0));
    s.tick(40);
    assert_eq!(health_of(&s, Kind::Cow), Some(2.0));
    s.tick(20);
    assert_eq!(health_of(&s, Kind::Cow), Some(0.0));
    s.tick(40);
    assert!(s.server.entities_of(Kind::Cow).is_empty());
}

#[test]
fn drowning_shows_the_bubble_particles_to_the_trackers() {
    let mut s = waiting_scene(Vec::new());
    held_under_water(&mut s, "cow", ",Air:-19s");
    s.players[0].link.take();
    s.tick(2);
    let popped = s.players[0].link.take().into_iter().any(|event| {
        matches!(
            event,
            ClientEvent::EntityStatus {
                status: EntityStatus::Event(67),
                ..
            }
        )
    });
    assert!(popped);
}

#[test]
fn a_skeleton_under_water_keeps_its_air_like_every_mob_of_the_breathing_tag() {
    let mut s = waiting_scene(Vec::new());
    let skeleton = held_under_water(&mut s, "skeleton", "");
    s.tick(100);
    assert_eq!(air_of(&s, skeleton), 300);
    assert_eq!(health_of(&s, Kind::Skeleton), Some(20.0));
}

#[test]
fn a_cow_with_water_breathing_keeps_its_air() {
    let mut s = waiting_scene(Vec::new());
    let cow = held_under_water(&mut s, "cow", "");
    console(
        &mut s,
        "effect give @e[type=minecraft:cow] minecraft:water_breathing 1000",
    );
    s.tick(100);
    assert_eq!(air_of(&s, cow), 300);
}

#[test]
fn a_cow_out_of_the_water_refills_four_air_a_tick() {
    let mut s = waiting_scene(Vec::new());
    console(
        &mut s,
        "summon minecraft:cow 8.5 80 8.5 {NoAI:1b,NoGravity:1b,Air:100s}",
    );
    let cow = s.server.entities_of(Kind::Cow)[0].id;
    s.tick(10);
    assert_eq!(air_of(&s, cow), 140);
    s.tick(100);
    assert_eq!(air_of(&s, cow), 300);
}

#[test]
fn a_cow_losing_air_tells_the_plugins() {
    let mut s = waiting_scene(vec![observe(1, EventKind::EntityAirChange)]);
    let cow = held_under_water(&mut s, "cow", "");
    s.tick(3);
    let amounts: Vec<i32> = fired(&s.plugin)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::EntityAirChange(change) if change.entity.id == cow => Some(change.amount),
            _ => None,
        })
        .collect();
    assert!(amounts.len() >= 2, "{amounts:?}");
    assert_eq!(amounts[0] - amounts[1], 1);
}

#[test]
fn a_cancelled_air_change_keeps_the_cows_air_and_spares_it() {
    let mut s = waiting_scene(vec![deciding(1, EventKind::EntityAirChange)]);
    let cow = held_under_water(&mut s, "cow", ",Air:-19s");
    s.tick(2);
    let asked = last_asked(&s.plugin, EventKind::EntityAirChange);
    rule_on(&mut s.server, 1, asked.id, true, None);
    assert_eq!(air_of(&s, cow), -19);
    assert_eq!(health_of(&s, Kind::Cow), Some(10.0));
}

#[test]
fn a_patched_air_change_is_the_air_the_cow_ends_with() {
    let mut s = waiting_scene(vec![deciding(1, EventKind::EntityAirChange)]);
    let cow = held_under_water(&mut s, "cow", "");
    s.tick(2);
    let asked = last_asked(&s.plugin, EventKind::EntityAirChange);
    rule_on(
        &mut s.server,
        1,
        asked.id,
        false,
        Some(EventPatch::EntityAirChange(EntityAirChangePatch {
            amount: Some(123),
        })),
    );
    assert_eq!(air_of(&s, cow), 123);
}

#[test]
fn an_air_change_that_reaches_the_threshold_still_hurts_unless_cancelled() {
    let mut s = waiting_scene(vec![deciding(1, EventKind::EntityAirChange)]);
    let cow = held_under_water(&mut s, "cow", ",Air:-19s");
    s.tick(2);
    let asked = last_asked(&s.plugin, EventKind::EntityAirChange);
    rule_on(&mut s.server, 1, asked.id, false, None);
    assert_eq!(air_of(&s, cow), 0);
    assert_eq!(health_of(&s, Kind::Cow), Some(8.0));
}
