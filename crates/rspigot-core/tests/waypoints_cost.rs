mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::plugins::events::PlayerTeleportCause;
use rspigot_core::waypoints::{WaypointData, WaypointOperation, WaypointPacket};
use rspigot_domain::world::Dimension;
use rspigot_domain::{Identifier, Vec3};

const FAR_PLAYERS: usize = 120;
const NEAR_PLAYERS: usize = 20;
const RUNS: usize = 5;
const TICKS_PER_RUN: u32 = 10;
const MAX_RATIO: f64 = 12.0;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn packets(player: &Player) -> Vec<WaypointPacket> {
    player
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::TrackedWaypoint(packet) => Some(*packet),
            _ => None,
        })
        .collect()
}

fn pair() -> Scene {
    let mut s = scene(&["Alice", "Bob"]);
    s.tick(2);
    s.players[0].link.take();
    s.players[1].link.take();
    s
}

fn nether_pair() -> Scene {
    let mut server = configured(|_| {});
    server.load_dimension(
        Identifier::minecraft("the_nether"),
        Dimension::nether(),
        Arc::new(Floor),
        Arc::new(NoStore),
    );
    let mut s = scene_on(server, &["Alice", "Bob"], Vec::new());
    s.tick(2);
    s.players[0].link.take();
    s.players[1].link.take();
    s
}

fn only(found: Vec<WaypointPacket>) -> WaypointPacket {
    assert_eq!(found.len(), 1, "{found:?}");
    found.into_iter().next().expect("one packet")
}

#[test]
fn joining_tracks_both_ways_and_an_idle_tick_sends_nothing() {
    let mut s = scene(&["Alice"]);
    s.tick(2);
    let alice = s.players[0].clone();
    alice.link.take();
    let bob = join(&mut s.server, "Bob");
    s.tick(1);
    let seen = only(packets(&alice));
    assert_eq!(seen.operation, WaypointOperation::Track);
    assert_eq!(seen.id, bob.id.0);
    assert!(matches!(seen.data, Some(WaypointData::Vec3i(..))));
    let back = only(packets(&bob));
    assert_eq!(back.operation, WaypointOperation::Track);
    assert_eq!(back.id, alice.id.0);
    s.tick(3);
    assert!(packets(&alice).is_empty());
    assert!(packets(&bob).is_empty());
}

#[test]
fn leaving_untracks_for_the_players_who_stay() {
    let mut s = pair();
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    s.server.handle(leave_of(&bob));
    s.server.deliver();
    s.tick(1);
    let gone = only(packets(&alice));
    assert_eq!(gone.operation, WaypointOperation::Untrack);
    assert_eq!(gone.id, bob.id.0);
    assert_eq!(gone.data, None);
    s.tick(2);
    assert!(packets(&alice).is_empty());
}

#[test]
fn a_source_moving_in_range_sends_its_new_block_and_standing_still_sends_nothing() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "tp Bob 40.5 64 -3.5");
    s.tick(1);
    let moved = only(packets(&alice));
    assert_eq!(moved.operation, WaypointOperation::Update);
    assert_eq!(moved.data, Some(WaypointData::Vec3i(40, 64, -4)));
    s.tick(3);
    assert!(packets(&alice).is_empty());
}

#[test]
fn crossing_the_far_threshold_switches_between_a_block_and_an_azimuth() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "tp Bob 127.5 64 0.5");
    s.tick(1);
    assert!(matches!(
        only(packets(&alice)).data,
        Some(WaypointData::Vec3i(127, 64, 0))
    ));
    console(&mut s, "tp Bob 129.5 64 0.5");
    s.tick(1);
    let far = only(packets(&alice));
    assert_eq!(far.operation, WaypointOperation::Update);
    let Some(WaypointData::Azimuth(angle)) = far.data else {
        panic!("{far:?}");
    };
    assert!(angle.abs() < 1.0e-3, "{angle}");
    console(&mut s, "tp Bob 127.5 64 0.5");
    s.tick(1);
    assert!(matches!(
        only(packets(&alice)).data,
        Some(WaypointData::Vec3i(127, 64, 0))
    ));
}

#[test]
fn a_receiver_moving_changes_the_data_of_a_far_source() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "tp Bob 200.5 64 0.5");
    s.tick(1);
    packets(&alice);
    console(&mut s, "tp Alice 100.5 64 0.5");
    s.tick(1);
    let near = only(packets(&alice));
    assert_eq!(near.operation, WaypointOperation::Update);
    assert!(matches!(near.data, Some(WaypointData::Vec3i(200, 64, 0))));
}

#[test]
fn a_receiver_moving_alone_updates_the_azimuth_of_a_far_source() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "tp Bob 400.5 64 0.5");
    s.tick(1);
    let first = only(packets(&alice));
    console(&mut s, "tp Alice 0.5 64 50.5");
    s.tick(1);
    let second = only(packets(&alice));
    assert_eq!(second.operation, WaypointOperation::Update);
    assert_ne!(first.data, second.data);
}

#[test]
fn changing_dimension_untracks_then_meeting_again_tracks() {
    let mut s = nether_pair();
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    s.server.change_dimension(
        bob.id,
        Identifier::minecraft("the_nether"),
        Vec3::new(8.5, 70.0, 8.5),
        None,
        PlayerTeleportCause::NetherPortal,
    );
    s.server.deliver();
    s.tick(3);
    let left = packets(&alice);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].operation, WaypointOperation::Untrack);
    assert_eq!(left[0].id, bob.id.0);
    let gone = packets(&bob);
    assert!(
        gone.iter()
            .any(|p| p.operation == WaypointOperation::Untrack && p.id == alice.id.0),
        "{gone:?}"
    );
    s.server.change_dimension(
        alice.id,
        Identifier::minecraft("the_nether"),
        Vec3::new(10.5, 70.0, 8.5),
        None,
        PlayerTeleportCause::NetherPortal,
    );
    s.server.deliver();
    s.tick(3);
    let met = packets(&alice);
    assert!(
        met.iter()
            .any(|p| p.operation == WaypointOperation::Track && p.id == bob.id.0),
        "{met:?}"
    );
    let met_back = packets(&bob);
    assert!(
        met_back
            .iter()
            .any(|p| p.operation == WaypointOperation::Track && p.id == alice.id.0),
        "{met_back:?}"
    );
}

#[test]
fn turning_the_locator_bar_off_and_on_untracks_then_tracks_everyone() {
    let mut s = pair();
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    console(&mut s, "gamerule locator_bar false");
    s.tick(1);
    let off = only(packets(&alice));
    assert_eq!(off.operation, WaypointOperation::Untrack);
    assert_eq!(off.id, bob.id.0);
    assert_eq!(only(packets(&bob)).operation, WaypointOperation::Untrack);
    s.tick(2);
    assert!(packets(&alice).is_empty());
    console(&mut s, "gamerule locator_bar true");
    s.tick(1);
    let on = only(packets(&alice));
    assert_eq!(on.operation, WaypointOperation::Track);
    assert_eq!(on.id, bob.id.0);
    assert_eq!(only(packets(&bob)).operation, WaypointOperation::Track);
}

#[test]
fn a_spectator_stops_transmitting_but_keeps_receiving() {
    let mut s = pair();
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    console(&mut s, "gamemode spectator Bob");
    s.tick(1);
    let hidden = only(packets(&alice));
    assert_eq!(hidden.operation, WaypointOperation::Untrack);
    assert_eq!(hidden.id, bob.id.0);
    assert!(packets(&bob).is_empty());
    console(&mut s, "gamemode survival Bob");
    s.tick(1);
    assert_eq!(only(packets(&alice)).operation, WaypointOperation::Track);
}

#[test]
fn a_new_icon_color_updates_every_receiver_of_the_source() {
    let mut s = pair();
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    console(&mut s, "op Alice");
    s.server
        .handle(Inbound::Console("waypoint modify Bob color red".to_owned()));
    s.server.deliver();
    s.tick(1);
    let updated = only(packets(&alice));
    assert_eq!(updated.operation, WaypointOperation::Update);
    assert_eq!(updated.id, bob.id.0);
    assert_eq!(updated.icon.color, Some(0xFF5555));
    assert!(packets(&bob).is_empty());
}

fn wide_scene(players: usize) -> Scene {
    let names: Vec<String> = (0..players).map(|index| format!("P{index:03}")).collect();
    let borrowed: Vec<&str> = names.iter().map(String::as_str).collect();
    let server = configured(|config| config.max_players = 400);
    scene_on(server, &borrowed, Vec::new())
}

fn waypoint_pass(scene: &mut Scene) -> Duration {
    let before = scene.server.tick_profile();
    scene.tick(TICKS_PER_RUN);
    let window = scene.server.tick_profile().since(&before);
    window
        .passes()
        .iter()
        .find(|(name, _)| *name == "sync_waypoints")
        .map_or(Duration::ZERO, |(_, stat)| stat.mean())
}

fn best_pass(players: usize) -> Duration {
    let mut scene = wide_scene(players);
    scene.tick(10);
    (0..RUNS)
        .map(|_| waypoint_pass(&mut scene))
        .min()
        .unwrap_or(Duration::ZERO)
}

#[test]
fn the_waypoint_pass_of_idle_players_does_not_grow_with_their_square() {
    let few = best_pass(NEAR_PLAYERS);
    let many = best_pass(FAR_PLAYERS);
    let ratio = many.as_secs_f64() / few.as_secs_f64().max(1.0e-9);
    eprintln!(
        "waypoint pass: {NEAR_PLAYERS} players {few:?}, {FAR_PLAYERS} players {many:?}, ratio {ratio:.1}"
    );
    assert!(
        ratio < MAX_RATIO,
        "{FAR_PLAYERS} players cost {ratio:.1} times {NEAR_PLAYERS} players"
    );
}
