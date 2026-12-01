mod common;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::{ClientEvent, Inbound, InputState, PlayerInput};
use rspigot_core::plugins::EventKind;
use rspigot_domain::{BlockPos, EntityId, Vec3};
use rspigot_entities::EntityKind as Kind;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn ready(mut s: Scene) -> Scene {
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s
}

fn only(s: &Scene, kind: Kind) -> EntityId {
    let found = s.server.entities_of(kind);
    assert_eq!(found.len(), 1, "one {kind:?}");
    found[0].id
}

fn alice(s: &Scene) -> EntityId {
    s.server.player_entity_id(s.players[0].id).unwrap()
}

fn passenger_lists(events: &[ClientEvent], vehicle: EntityId) -> Vec<Vec<EntityId>> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::Passengers {
                vehicle: seen,
                passengers,
            } if *seen == vehicle => Some(passengers.clone()),
            _ => None,
        })
        .collect()
}

fn boarded(s: &mut Scene, vehicle: &str) -> EntityId {
    let kind = match vehicle {
        "horse" => Kind::Horse,
        "oak_boat" => Kind::OakBoat,
        _ => Kind::Minecart,
    };
    s.players[0].link.take();
    console(s, &format!("ride Alice mount @e[type={vehicle}]"));
    s.tick(2);
    let id = only(s, kind);
    let lists = passenger_lists(&s.players[0].link.take(), id);
    assert_eq!(lists.last(), Some(&vec![alice(s)]), "{lists:?}");
    id
}

fn sneak(s: &mut Scene) {
    let player = s.players[0].clone();
    send_input(
        &mut s.server,
        &player,
        PlayerInput::Input(InputState {
            shift: true,
            ..Default::default()
        }),
    );
}

fn water_pool(s: &mut Scene) {
    console(s, "fill 4 64 4 7 70 7 minecraft:water");
}

#[test]
fn a_rider_whose_eyes_enter_source_water_leaves_a_horse() {
    let mut s = ready(scene(&["Alice"]));
    console(&mut s, "summon minecraft:horse 5.5 64 5.5 {NoAI:1b}");
    let horse = boarded(&mut s, "horse");
    water_pool(&mut s);
    s.tick(2);
    let lists = passenger_lists(&s.players[0].link.take(), horse);
    assert_eq!(lists.last(), Some(&Vec::new()), "{lists:?}");
}

#[test]
fn a_plugin_cancelling_vehicle_exit_keeps_the_rider_on_the_horse_underwater() {
    let mut s = ready(scene_with(
        &["Alice"],
        vec![deciding(1, EventKind::VehicleExit)],
    ));
    console(&mut s, "summon minecraft:horse 5.5 64 5.5 {NoAI:1b}");
    let horse = boarded(&mut s, "horse");
    water_pool(&mut s);
    s.tick(1);
    let asked = last_asked(&s.plugin, EventKind::VehicleExit);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    let lists = passenger_lists(&s.players[0].link.take(), horse);
    assert!(lists.iter().all(|list| !list.is_empty()), "{lists:?}");
}

#[test]
fn a_zombie_on_a_chicken_gets_off_when_its_eyes_go_under_water() {
    let mut s = ready(scene(&["Alice"]));
    console(
        &mut s,
        "summon minecraft:chicken 5.5 64 5.5 {NoAI:1b,Passengers:[{id:\"minecraft:zombie\",NoAI:1b}]}",
    );
    let chicken = only(&s, Kind::Chicken);
    s.tick(2);
    assert!(
        s.server
            .saved_entity(chicken)
            .unwrap()
            .get("Passengers")
            .is_some()
    );
    water_pool(&mut s);
    s.tick(2);
    assert!(
        s.server
            .saved_entity(chicken)
            .unwrap()
            .get("Passengers")
            .is_none()
    );
}

#[test]
fn a_dying_zombie_on_a_chicken_does_not_get_off_when_its_eyes_go_under_water() {
    let mut s = ready(scene(&["Alice"]));
    console(
        &mut s,
        "summon minecraft:chicken 5.5 64 5.5 {NoAI:1b,Passengers:[{id:\"minecraft:zombie\",NoAI:1b,Health:0f}]}",
    );
    let chicken = only(&s, Kind::Chicken);
    water_pool(&mut s);
    s.tick(1);
    assert!(
        s.server
            .saved_entity(chicken)
            .unwrap()
            .get("Passengers")
            .is_some()
    );
}

#[test]
fn a_player_in_a_boat_stays_aboard_with_the_eyes_under_water() {
    let mut s = ready(scene(&["Alice"]));
    console(&mut s, "summon minecraft:oak_boat 5.5 64 5.5");
    let boat = boarded(&mut s, "oak_boat");
    water_pool(&mut s);
    s.tick(3);
    let lists = passenger_lists(&s.players[0].link.take(), boat);
    assert!(lists.iter().all(|list| !list.is_empty()), "{lists:?}");
}

#[test]
fn a_rider_whose_eyes_are_in_a_bubble_column_stays_on_the_horse() {
    let mut s = ready(scene(&["Alice"]));
    console(&mut s, "summon minecraft:horse 5.5 64 5.5 {NoAI:1b}");
    let horse = boarded(&mut s, "horse");
    console(&mut s, "fill 4 63 4 7 63 7 minecraft:soul_sand");
    console(&mut s, "fill 4 64 4 7 70 7 minecraft:bubble_column");
    s.tick(2);
    let at = s.server.player_position(s.players[0].id).unwrap();
    let eye = Vec3::new(at.x, at.y + 1.62, at.z).block();
    let state = s.server.block_state_at(eye).unwrap();
    assert_eq!(state.kind(), Some(BlockKind::BubbleColumn), "{eye:?}");
    let lists = passenger_lists(&s.players[0].link.take(), horse);
    assert!(lists.iter().all(|list| !list.is_empty()), "{lists:?}");
}

#[test]
fn leaving_a_stranded_boat_puts_the_player_on_the_ground_beside_it() {
    let mut s = ready(scene(&["Alice"]));
    console(&mut s, "summon minecraft:oak_boat 5.5 64 5.5");
    boarded(&mut s, "oak_boat");
    sneak(&mut s);
    s.tick(2);
    let at = s.server.player_position(s.players[0].id).unwrap();
    let reach = (1.375 * f64::from(std::f32::consts::SQRT_2) + 0.6) / 2.0;
    assert!((at.y - 64.0).abs() < 1e-6, "{at:?}");
    let beside = ((at.x - 5.5).powi(2) + (at.z - 5.5).powi(2)).sqrt();
    assert!(beside > reach - 0.35 && beside < reach * 1.5, "{at:?}");
}

#[test]
fn leaving_a_boat_on_open_water_uses_the_top_of_the_boat() {
    let mut s = ready(scene(&["Alice"]));
    console(&mut s, "fill 2 61 2 9 63 9 minecraft:water");
    console(&mut s, "summon minecraft:oak_boat 5.5 63 5.5");
    boarded(&mut s, "oak_boat");
    let boat = only(&s, Kind::OakBoat);
    sneak(&mut s);
    s.tick(2);
    let at = s.server.player_position(s.players[0].id).unwrap();
    let top = s
        .server
        .entities_of(Kind::OakBoat)
        .iter()
        .find(|entity| entity.id == boat)
        .map(|entity| entity.position)
        .unwrap();
    assert!(
        (at.x - top.x).abs() < 1e-3 && (at.z - top.z).abs() < 1e-3,
        "{at:?} {top:?}"
    );
    assert!(at.y > 63.4, "{at:?}");
}

#[test]
fn leaving_a_minecart_heading_east_steps_to_the_first_free_offset() {
    let mut s = ready(scene(&["Alice"]));
    console(&mut s, "setblock 5 64 5 minecraft:rail[shape=east_west]");
    console(
        &mut s,
        "summon minecraft:minecart 5.5 64 5.5 {Rotation:[180f,0f]}",
    );
    boarded(&mut s, "minecart");
    sneak(&mut s);
    s.tick(2);
    let at = s.server.player_position(s.players[0].id).unwrap();
    assert!((at.x - 5.5).abs() < 1e-6, "{at:?}");
    assert!((at.y - 64.0).abs() < 1e-6, "{at:?}");
    assert!((at.z - 6.5).abs() < 1e-6, "{at:?}");
}

#[test]
fn leaving_a_boxed_in_minecart_uses_the_default_spot() {
    let mut s = ready(scene(&["Alice"]));
    console(
        &mut s,
        "summon minecraft:minecart 5.5 64 5.5 {Rotation:[180f,0f]}",
    );
    boarded(&mut s, "minecart");
    console(&mut s, "fill 4 64 4 6 67 6 minecraft:stone");
    console(&mut s, "fill 5 64 5 5 67 5 minecraft:air");
    sneak(&mut s);
    s.tick(2);
    let at = s.server.player_position(s.players[0].id).unwrap();
    assert!(
        (at.x - 5.5).abs() < 1e-6 && (at.z - 5.5).abs() < 1e-6,
        "{at:?}"
    );
    assert!(at.y > 64.4, "{at:?}");
}
