mod common;

use common::*;
use rspigot_core::events::Inbound;
use rspigot_domain::BlockPos;
use rspigot_entities::EntityKind as Kind;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn world() -> Scene {
    let mut s = scene(&["Alice"]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    console(&mut s, "difficulty normal");
    s
}

fn team(s: &mut Scene, rule: &str, members: &[&str]) {
    console(s, "team add t");
    console(s, &format!("team modify t collisionRule {rule}"));
    for member in members {
        console(s, &format!("team join t {member}"));
    }
}

fn crowd_of_thirty_one(grouped: bool) -> Scene {
    let mut s = world();
    console(&mut s, "gamerule max_entity_cramming 24");
    console(
        &mut s,
        "summon minecraft:cow 8.5 64 8.5 {NoAI:1b,Tags:[\"me\"]}",
    );
    for _ in 0..30 {
        console(&mut s, "summon minecraft:cow 8.5 64 8.5 {NoAI:1b}");
    }
    if grouped {
        team(&mut s, "never", &["@e[tag=me]"]);
    }
    s.tick(120);
    s
}

fn first_cow_unharmed(s: &Scene) -> bool {
    let mut cows = s.server.entities_of(Kind::Cow);
    cows.sort_by_key(|cow| cow.id.0);
    cows.first().is_some_and(|cow| cow.health == Some(10.0))
}

fn cows_harmed(s: &Scene) -> usize {
    31 - s
        .server
        .entities_of(Kind::Cow)
        .iter()
        .filter(|cow| cow.health == Some(10.0))
        .count()
}

#[test]
fn a_never_colliding_team_member_takes_no_cramming_damage() {
    let s = crowd_of_thirty_one(true);
    assert!(first_cow_unharmed(&s));
    assert!(cows_harmed(&s) > 0);
}

#[test]
fn the_same_crowd_without_a_team_takes_cramming_damage() {
    let s = crowd_of_thirty_one(false);
    assert!(cows_harmed(&s) > 0);
}

fn boat_with_cow(grouped: bool) -> (Scene, f64) {
    let mut s = world();
    console(&mut s, "summon minecraft:oak_boat 4.5 64 4.5");
    console(&mut s, "summon minecraft:cow 5.3 64 4.5 {NoAI:1b}");
    if grouped {
        team(
            &mut s,
            "pushOwnTeam",
            &["@e[type=oak_boat]", "@e[type=cow]"],
        );
    }
    s.tick(10);
    (s, 5.3)
}

#[test]
fn a_boat_ignores_a_cow_of_its_own_push_own_team_team() {
    let (s, start) = boat_with_cow(true);
    assert_eq!(s.server.entities_of(Kind::Cow)[0].position.x, start);
}

#[test]
fn a_boat_still_deals_with_a_cow_without_a_team() {
    let (s, start) = boat_with_cow(false);
    assert_ne!(s.server.entities_of(Kind::Cow)[0].position.x, start);
}

fn cart_with_cow(grouped: bool) -> (Scene, f64) {
    let mut s = world();
    console(
        &mut s,
        "fill 0 64 3 20 64 3 minecraft:rail[shape=east_west]",
    );
    console(&mut s, "summon minecraft:cow 6.5 64.0625 3.5 {NoAI:1b}");
    console(
        &mut s,
        "summon minecraft:minecart 2.5 64.0625 3.5 {Motion:[0.4d,0.0d,0.0d]}",
    );
    if grouped {
        team(
            &mut s,
            "pushOwnTeam",
            &["@e[type=minecart]", "@e[type=cow]"],
        );
    }
    s.tick(10);
    (s, 6.5)
}

#[test]
fn a_cart_ignores_a_cow_of_its_own_push_own_team_team() {
    let (s, start) = cart_with_cow(true);
    assert_eq!(s.server.entities_of(Kind::Cow)[0].position.x, start);
}

#[test]
fn a_cart_still_deals_with_a_cow_without_a_team() {
    let (s, start) = cart_with_cow(false);
    assert_ne!(s.server.entities_of(Kind::Cow)[0].position.x, start);
}

fn zombie_beside_alice(grouped: bool) -> f32 {
    let mut s = world();
    console(&mut s, "gamemode survival Alice");
    console(&mut s, "summon minecraft:zombie 2.5 64 0.5");
    if grouped {
        team(&mut s, "always", &["Alice", "@e[type=zombie]"]);
    } else {
        team(&mut s, "always", &["@e[type=zombie]"]);
    }
    let alice = s.players[0].id;
    s.tick(100);
    s.server.player_health(alice).unwrap()
}

#[test]
fn a_zombie_does_not_target_a_player_of_its_own_team() {
    assert_eq!(zombie_beside_alice(true), 20.0);
}

#[test]
fn a_zombie_targets_a_player_outside_its_team() {
    assert!(zombie_beside_alice(false) < 20.0);
}
