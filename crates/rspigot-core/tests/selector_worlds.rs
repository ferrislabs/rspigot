mod common;

use std::sync::Arc;

use common::*;
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::events::Inbound;
use rspigot_domain::Identifier;
use rspigot_domain::world::Dimension;

const SPOT: &str = "10 80 10";

fn dimensions(extra: &[(&str, Dimension)]) -> Scene {
    let mut server = configured(|_| {});
    for (key, dimension) in [
        (Identifier::minecraft("the_nether"), Dimension::nether()),
        (Identifier::minecraft("the_end"), Dimension::end()),
    ] {
        server.load_dimension(key, dimension, Arc::new(Floor), Arc::new(NoStore));
    }
    for (key, dimension) in extra {
        server.load_dimension(
            Identifier::parse(key).expect("a valid identifier"),
            dimension.clone(),
            Arc::new(Floor),
            Arc::new(NoStore),
        );
    }
    let mut s = scene_on(server, &["Alice", "Bob"], Vec::new());
    s.server.handle(Inbound::Console("op Alice".to_owned()));
    s.server.deliver();
    s
}

fn run(s: &mut Scene, line: &str) -> CommandOutcome {
    let alice = s.players[0].id;
    let outcome = execute(&mut s.server, CommandSender::Player(alice), line);
    s.server.deliver();
    outcome
}

fn nether_scene() -> Scene {
    let mut s = dimensions(&[]);
    let outcome = run(
        &mut s,
        "execute in minecraft:the_nether run tp Bob 10 80 10",
    );
    assert_eq!(outcome, CommandOutcome::Success);
    s.tick(5);
    s
}

fn sees(s: &mut Scene, selector: &str) -> bool {
    run(
        s,
        &format!("execute in minecraft:overworld if entity {selector}"),
    ) == CommandOutcome::Success
}

#[test]
fn a_selector_without_a_positional_option_still_counts_other_dimensions() {
    let mut s = nether_scene();
    assert!(sees(&mut s, "@a[name=Bob]"));
    assert!(sees(&mut s, "@e[name=Bob]"));
    assert!(sees(&mut s, "@p[name=Bob]"));
}

#[test]
fn distance_does_not_reach_a_player_in_another_dimension() {
    let mut s = nether_scene();
    assert!(!sees(&mut s, "@a[distance=..100000,name=Bob]"));
    assert!(sees(&mut s, "@a[distance=..100000,name=Alice]"));
}

#[test]
fn x_y_z_and_the_volume_do_not_reach_another_dimension() {
    let mut s = nether_scene();
    for selector in [
        "@a[x=10,name=Bob]",
        "@a[y=80,name=Bob]",
        "@a[z=10,name=Bob]",
        "@a[dx=100000,name=Bob]",
        "@a[dy=100000,name=Bob]",
        "@a[dz=100000,name=Bob]",
        "@a[x=0,y=0,z=0,dx=100000,dy=100000,dz=100000,name=Bob]",
    ] {
        assert!(!sees(&mut s, selector), "{selector}");
    }
    assert!(sees(
        &mut s,
        "@a[x=0,y=0,z=0,dx=100000,dy=100000,dz=100000,name=Alice]"
    ));
}

#[test]
fn entity_selectors_are_limited_the_same_way() {
    let mut s = nether_scene();
    assert!(!sees(&mut s, "@e[distance=..100000,name=Bob]"));
    assert!(sees(&mut s, "@e[distance=..100000,name=Alice]"));
}

#[test]
fn the_sorted_variants_are_limited_only_by_a_positional_option() {
    let mut s = nether_scene();
    assert!(sees(&mut s, "@a[sort=nearest,name=Bob]"));
    assert!(sees(&mut s, "@p[name=Bob]"));
    assert!(!sees(&mut s, "@a[sort=nearest,distance=..100000,name=Bob]"));
    assert!(!sees(&mut s, "@p[distance=..100000,name=Bob]"));
}

#[test]
fn the_selector_follows_the_source_dimension() {
    let mut s = nether_scene();
    let in_nether = run(
        &mut s,
        "execute in minecraft:the_nether if entity @a[distance=..100000,name=Bob]",
    );
    assert_eq!(in_nether, CommandOutcome::Success);
    let in_nether = run(
        &mut s,
        "execute in minecraft:the_nether if entity @a[distance=..100000,name=Alice]",
    );
    assert_eq!(in_nether, CommandOutcome::Failure);
}

#[test]
fn two_worlds_of_the_same_kind_do_not_see_each_other() {
    let mut s = dimensions(&[
        ("rspigot:arena_a", Dimension::overworld()),
        ("rspigot:arena_b", Dimension::overworld()),
    ]);
    let outcome = run(
        &mut s,
        &format!("execute in rspigot:arena_a run tp Alice {SPOT}"),
    );
    assert_eq!(outcome, CommandOutcome::Success);
    let outcome = run(
        &mut s,
        &format!("execute in rspigot:arena_b run tp Bob {SPOT}"),
    );
    assert_eq!(outcome, CommandOutcome::Success);
    s.tick(5);
    let count = |s: &mut Scene, world: &str, selector: &str| {
        run(s, &format!("execute in {world} if entity {selector}")) == CommandOutcome::Success
    };
    assert!(count(
        &mut s,
        "rspigot:arena_a",
        "@a[distance=..100,name=Alice]"
    ));
    assert!(!count(
        &mut s,
        "rspigot:arena_a",
        "@a[distance=..100,name=Bob]"
    ));
    assert!(count(
        &mut s,
        "rspigot:arena_b",
        "@a[distance=..100,name=Bob]"
    ));
    assert!(!count(
        &mut s,
        "rspigot:arena_b",
        "@a[distance=..100,name=Alice]"
    ));
    assert!(count(&mut s, "rspigot:arena_a", "@a[name=Bob]"));
}
