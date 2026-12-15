mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::plugins::events::PlayerTeleportCause;
use rspigot_core::plugins::{InventoryOrder, ItemSpec, Order};
use rspigot_core::waypoints::{WaypointData, WaypointOperation, WaypointPacket};
use rspigot_domain::player::ClientSettings;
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

const WIDE_VIEW: u8 = 32;

fn pair() -> Scene {
    let server = configured(|config| config.view_distance = WIDE_VIEW);
    let mut s = scene_on(server, &[], Vec::new());
    let settings = ClientSettings {
        view_distance: WIDE_VIEW,
        ..ClientSettings::default()
    };
    for name in ["Alice", "Bob"] {
        let player = join_with(&mut s.server, name, settings.clone());
        s.players.push(player);
    }
    s.server.deliver();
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
fn a_source_stepping_one_block_updates_and_a_jump_tracks_again() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "tp Bob 1.5 64 0.5");
    s.tick(1);
    let stepped = only(packets(&alice));
    assert_eq!(stepped.operation, WaypointOperation::Update);
    assert_eq!(stepped.data, Some(WaypointData::Vec3i(1, 64, 0)));
    console(&mut s, "tp Bob 1.9 64 0.9");
    s.tick(1);
    assert!(packets(&alice).is_empty());
    console(&mut s, "tp Bob 40.5 64 -3.5");
    s.tick(1);
    let jumped = only(packets(&alice));
    assert_eq!(jumped.operation, WaypointOperation::Track);
    assert_eq!(jumped.data, Some(WaypointData::Vec3i(40, 64, -4)));
    s.tick(3);
    assert!(packets(&alice).is_empty());
}

#[test]
fn the_far_threshold_is_three_hundred_and_thirty_two_blocks() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "tp Bob 331.5 64 0.5");
    s.tick(1);
    assert!(matches!(
        only(packets(&alice)).data,
        Some(WaypointData::Vec3i(331, 64, 0))
    ));
    console(&mut s, "tp Bob 333.5 64 0.5");
    s.tick(1);
    let far = only(packets(&alice));
    assert_eq!(far.operation, WaypointOperation::Track);
    let Some(WaypointData::Azimuth(angle)) = far.data else {
        panic!("{far:?}");
    };
    assert!(
        (angle + std::f32::consts::FRAC_PI_2).abs() < 1.0e-4,
        "{angle}"
    );
    console(&mut s, "tp Bob 331.5 64 0.5");
    s.tick(1);
    let near = only(packets(&alice));
    assert_eq!(near.operation, WaypointOperation::Track);
    assert!(matches!(near.data, Some(WaypointData::Vec3i(331, 64, 0))));
}

#[test]
fn the_azimuth_is_the_yaw_towards_the_source() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "tp Bob 0.5 64 400.5");
    s.tick(1);
    let Some(WaypointData::Azimuth(south)) = only(packets(&alice)).data else {
        panic!("azimuth expected");
    };
    assert!(south.abs() < 1.0e-4, "{south}");
    console(&mut s, "tp Bob -399.5 64 0.5");
    s.tick(1);
    let Some(WaypointData::Azimuth(west)) = only(packets(&alice)).data else {
        panic!("azimuth expected");
    };
    assert!(
        (west - std::f32::consts::FRAC_PI_2).abs() < 1.0e-4,
        "{west}"
    );
}

#[test]
fn a_receiver_coming_within_range_of_a_far_source_gets_a_block_again() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "tp Bob 400.5 64 0.5");
    s.tick(1);
    packets(&alice);
    console(&mut s, "tp Alice 100.5 64 0.5");
    s.tick(1);
    let near = only(packets(&alice));
    assert_eq!(near.operation, WaypointOperation::Track);
    assert!(matches!(near.data, Some(WaypointData::Vec3i(400, 64, 0))));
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
    console(&mut s, "tp Alice 0.5 64 50.6");
    s.tick(1);
    assert!(packets(&alice).is_empty());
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
fn a_spectator_receiver_sees_the_other_spectators() {
    let mut s = pair();
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    console(&mut s, "gamemode spectator Bob");
    s.tick(1);
    packets(&alice);
    console(&mut s, "gamemode spectator Alice");
    s.tick(1);
    let seen = only(packets(&alice));
    assert_eq!(seen.operation, WaypointOperation::Track);
    assert_eq!(seen.id, bob.id.0);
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

fn far_pair() -> Scene {
    let mut s = pair();
    console(&mut s, "tp Bob 40.5 64 0.5");
    s.tick(1);
    s.players[0].link.take();
    s.players[1].link.take();
    s
}

fn only_for(found: Vec<WaypointPacket>, operation: WaypointOperation) -> WaypointPacket {
    let packet = only(found);
    assert_eq!(packet.operation, operation, "{packet:?}");
    packet
}

#[test]
fn a_source_beyond_the_receive_range_of_the_receiver_is_not_shown_until_it_allows_it() {
    let mut s = far_pair();
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    console(
        &mut s,
        "attribute Alice minecraft:waypoint_receive_range base set 30",
    );
    s.tick(1);
    let hidden = only_for(packets(&alice), WaypointOperation::Untrack);
    assert_eq!(hidden.id, bob.id.0);
    assert!(packets(&bob).is_empty());
    s.tick(2);
    assert!(packets(&alice).is_empty());
    console(
        &mut s,
        "attribute Alice minecraft:waypoint_receive_range base set 41",
    );
    s.tick(1);
    let shown = only_for(packets(&alice), WaypointOperation::Track);
    assert_eq!(shown.data, Some(WaypointData::Vec3i(40, 64, 0)));
}

#[test]
fn a_source_beyond_its_own_transmit_range_is_not_shown_until_it_allows_it() {
    let mut s = far_pair();
    let alice = s.players[0].clone();
    console(
        &mut s,
        "attribute Bob minecraft:waypoint_transmit_range base set 40",
    );
    s.tick(1);
    only_for(packets(&alice), WaypointOperation::Untrack);
    console(
        &mut s,
        "attribute Bob minecraft:waypoint_transmit_range base set 40.5",
    );
    s.tick(1);
    only_for(packets(&alice), WaypointOperation::Track);
}

#[test]
fn a_source_with_no_transmit_range_is_not_a_transmitter() {
    let mut s = far_pair();
    let alice = s.players[0].clone();
    console(
        &mut s,
        "attribute Bob minecraft:waypoint_transmit_range base set 0",
    );
    s.tick(1);
    only_for(packets(&alice), WaypointOperation::Untrack);
    console(
        &mut s,
        "attribute Bob minecraft:waypoint_transmit_range base reset",
    );
    s.tick(1);
    only_for(packets(&alice), WaypointOperation::Track);
}

fn wear(s: &mut Scene, player: &Player, item: Option<&str>) {
    s.act(Order::Inventory {
        player: player.id,
        order: InventoryOrder::Set {
            slot: 39,
            item: item.map(|name| ItemSpec::of(name, 1)),
        },
    });
    s.tick(1);
}

#[test]
fn a_carved_pumpkin_hides_its_wearer_through_the_item_modifier() {
    let mut s = pair();
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    wear(&mut s, &bob, Some("minecraft:carved_pumpkin"));
    let hidden = only_for(packets(&alice), WaypointOperation::Untrack);
    assert_eq!(hidden.id, bob.id.0);
    assert!(packets(&bob).is_empty());
    wear(&mut s, &bob, None);
    only_for(packets(&alice), WaypointOperation::Track);
}

#[test]
fn the_heads_of_players_and_mobs_hide_their_wearer_too() {
    for head in [
        "minecraft:player_head",
        "minecraft:zombie_head",
        "minecraft:creeper_head",
        "minecraft:skeleton_skull",
        "minecraft:wither_skeleton_skull",
        "minecraft:dragon_head",
        "minecraft:piglin_head",
    ] {
        let mut s = pair();
        let alice = s.players[0].clone();
        let bob = s.players[1].clone();
        wear(&mut s, &bob, Some(head));
        only_for(packets(&alice), WaypointOperation::Untrack);
        wear(&mut s, &bob, None);
        only_for(packets(&alice), WaypointOperation::Track);
    }
}

#[test]
fn a_pumpkin_in_the_hand_does_not_hide_anyone() {
    let mut s = pair();
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    s.act(Order::Inventory {
        player: bob.id,
        order: InventoryOrder::Set {
            slot: 0,
            item: Some(ItemSpec::of("minecraft:carved_pumpkin", 1)),
        },
    });
    s.tick(2);
    assert!(packets(&alice).is_empty());
}

#[test]
fn a_mob_with_a_transmit_range_shows_on_the_bar_until_it_dies_or_the_range_goes() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "summon minecraft:zombie 10.5 64 10.5 {NoAI:1b}");
    s.tick(2);
    assert!(packets(&alice).is_empty());
    let zombie = s.server.entities_of(rspigot_entities::EntityKind::Zombie)[0];
    console(
        &mut s,
        "attribute @e[type=minecraft:zombie] minecraft:waypoint_transmit_range base set 100",
    );
    s.tick(1);
    let shown = only_for(packets(&alice), WaypointOperation::Track);
    assert_eq!(shown.id, zombie.uuid);
    assert_eq!(shown.data, Some(WaypointData::Vec3i(10, 64, 10)));
    console(&mut s, "tp @e[type=minecraft:zombie] 200.5 64 0.5");
    s.tick(1);
    let out_of_range = only_for(packets(&alice), WaypointOperation::Untrack);
    assert_eq!(out_of_range.id, zombie.uuid);
    console(&mut s, "tp @e[type=minecraft:zombie] 20.5 64 0.5");
    s.tick(1);
    only_for(packets(&alice), WaypointOperation::Track);
    console(&mut s, "kill @e[type=minecraft:zombie]");
    s.tick(40);
    let gone = only_for(packets(&alice), WaypointOperation::Untrack);
    assert_eq!(gone.id, zombie.uuid);
}

#[test]
fn a_mob_never_receives_and_a_mob_without_range_never_transmits() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "summon minecraft:zombie 10.5 64 10.5 {NoAI:1b}");
    s.tick(3);
    assert!(packets(&alice).is_empty());
}

#[test]
fn a_rider_does_not_see_the_transmitting_mount_it_sits_on() {
    let mut s = pair();
    let alice = s.players[0].clone();
    console(&mut s, "summon minecraft:horse 6.5 64 0.5 {NoAI:1b}");
    s.tick(1);
    console(
        &mut s,
        "attribute @e[type=minecraft:horse] minecraft:waypoint_transmit_range base set 100",
    );
    s.tick(1);
    only_for(packets(&alice), WaypointOperation::Track);
    console(&mut s, "ride Alice mount @e[type=minecraft:horse]");
    s.tick(2);
    only_for(packets(&alice), WaypointOperation::Untrack);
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

fn narrow_pair() -> Scene {
    let mut s = scene(&["Alice", "Bob"]);
    s.tick(2);
    s.players[0].link.take();
    s.players[1].link.take();
    s
}

fn bob_to(s: &mut Scene, x: &str) {
    console(s, &format!("tp Bob {x} 64 0.5"));
    s.tick(1);
}

#[test]
fn a_source_past_the_view_distance_is_tracked_by_chunk() {
    let mut s = narrow_pair();
    let alice = s.players[0].clone();
    bob_to(&mut s, "100.5");
    let found = only_for(packets(&alice), WaypointOperation::Track);
    assert_eq!(found.data, Some(WaypointData::Chunk(6, 0)));
}

#[test]
fn a_source_inside_the_view_distance_keeps_the_block_kind() {
    let mut s = narrow_pair();
    let alice = s.players[0].clone();
    bob_to(&mut s, "56.5");
    let found = only_for(packets(&alice), WaypointOperation::Track);
    assert_eq!(found.data, Some(WaypointData::Vec3i(56, 64, 0)));
}

#[test]
fn a_source_past_the_far_threshold_keeps_the_azimuth_kind_beyond_the_view() {
    let mut s = narrow_pair();
    let alice = s.players[0].clone();
    bob_to(&mut s, "400.5");
    let found = only_for(packets(&alice), WaypointOperation::Track);
    assert!(
        matches!(found.data, Some(WaypointData::Azimuth(_))),
        "{found:?}"
    );
}

#[test]
fn a_chunk_source_updates_only_when_it_changes_chunk() {
    let mut s = narrow_pair();
    let alice = s.players[0].clone();
    bob_to(&mut s, "100.5");
    packets(&alice);
    bob_to(&mut s, "101.5");
    assert!(packets(&alice).is_empty());
    bob_to(&mut s, "112.5");
    let found = only_for(packets(&alice), WaypointOperation::Update);
    assert_eq!(found.data, Some(WaypointData::Chunk(7, 0)));
}

#[test]
fn a_chunk_source_jumping_two_chunks_is_tracked_again() {
    let mut s = narrow_pair();
    let alice = s.players[0].clone();
    bob_to(&mut s, "100.5");
    packets(&alice);
    bob_to(&mut s, "132.5");
    let found = only_for(packets(&alice), WaypointOperation::Track);
    assert_eq!(found.data, Some(WaypointData::Chunk(8, 0)));
}

#[test]
fn a_block_source_leaving_the_view_becomes_a_chunk_and_back() {
    let mut s = narrow_pair();
    let alice = s.players[0].clone();
    bob_to(&mut s, "56.5");
    packets(&alice);
    bob_to(&mut s, "72.5");
    let out = only_for(packets(&alice), WaypointOperation::Track);
    assert_eq!(out.data, Some(WaypointData::Chunk(4, 0)));
    bob_to(&mut s, "40.5");
    let back = only_for(packets(&alice), WaypointOperation::Track);
    assert_eq!(back.data, Some(WaypointData::Vec3i(40, 64, 0)));
}

#[test]
fn a_chunk_source_crossing_the_far_threshold_by_a_jump_becomes_azimuth_and_back() {
    let mut s = narrow_pair();
    let alice = s.players[0].clone();
    bob_to(&mut s, "100.5");
    packets(&alice);
    bob_to(&mut s, "400.5");
    let far = only_for(packets(&alice), WaypointOperation::Track);
    assert!(
        matches!(far.data, Some(WaypointData::Azimuth(_))),
        "{far:?}"
    );
    bob_to(&mut s, "100.5");
    let near = only_for(packets(&alice), WaypointOperation::Track);
    assert_eq!(near.data, Some(WaypointData::Chunk(6, 0)));
}

#[test]
fn a_receiver_moving_so_the_chunk_source_is_in_view_gets_a_block_again() {
    let mut s = narrow_pair();
    let alice = s.players[0].clone();
    bob_to(&mut s, "100.5");
    packets(&alice);
    console(&mut s, "tp Alice 80.5 64 0.5");
    s.tick(2);
    let found = only_for(packets(&alice), WaypointOperation::Track);
    assert_eq!(found.data, Some(WaypointData::Vec3i(100, 64, 0)));
}
