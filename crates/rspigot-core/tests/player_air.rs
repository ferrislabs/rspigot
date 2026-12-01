mod common;

use common::*;
use rspigot_core::events::PlayerInput;
use rspigot_core::events::{ClientEvent, EntityStatus, Inbound, MetadataValue};
use rspigot_domain::BlockPos;
use rspigot_domain::damage::DamageType;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn submerged(names: &[&str]) -> Scene {
    let mut s = scene(names);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    console(&mut s, "fill 0 60 0 3 70 3 minecraft:water");
    console(&mut s, "tp Alice 1.5 64 1.5");
    s
}

fn air(s: &Scene) -> i32 {
    s.server.player_air(s.players[0].id).expect("a player")
}

fn drown_hits(events: &[ClientEvent]) -> usize {
    events
        .iter()
        .filter(|e| {
            matches!(
                e,
                ClientEvent::DamageEvent {
                    kind: DamageType::Drown,
                    ..
                }
            )
        })
        .count()
}

fn air_entries(events: &[ClientEvent]) -> Vec<i32> {
    events
        .iter()
        .filter_map(|e| match e {
            ClientEvent::EntityMetadata { entries, .. } => Some(entries),
            _ => None,
        })
        .flatten()
        .filter(|entry| entry.index == 1)
        .filter_map(|entry| match entry.value {
            MetadataValue::VarInt(air) => Some(air),
            _ => None,
        })
        .collect()
}

#[test]
fn a_survival_player_with_eyes_in_water_loses_one_air_per_tick() {
    let mut s = submerged(&["Alice"]);
    s.tick(1);
    assert_eq!(air(&s), 299);
}

#[test]
fn a_player_kept_underwater_drowns_and_the_air_wraps_back_up() {
    let mut s = submerged(&["Alice"]);
    s.players[0].link.take();
    s.tick(320);
    let events = s.players[0].link.take();
    assert!(drown_hits(&events) >= 1);
    assert!((0..=300).contains(&air(&s)));
}

#[test]
fn drowning_shows_the_bubbles_to_the_player_and_the_trackers() {
    let mut s = submerged(&["Alice", "Bob"]);
    s.tick(2);
    for player in &s.players {
        player.link.take();
    }
    s.tick(320);
    for player in &s.players {
        let seen = player.link.take().iter().any(|e| {
            matches!(
                e,
                ClientEvent::EntityStatus {
                    status: EntityStatus::Event(67),
                    ..
                }
            )
        });
        assert!(seen);
    }
}

#[test]
fn creative_and_spectator_players_keep_their_air_underwater() {
    for mode in ["creative", "spectator"] {
        let mut s = submerged(&["Alice"]);
        console(&mut s, &format!("gamemode {mode} Alice"));
        s.tick(40);
        assert_eq!(air(&s), 300, "{mode}");
    }
}

#[test]
fn a_player_out_of_the_water_refills_four_air_per_tick() {
    let mut s = submerged(&["Alice"]);
    s.tick(100);
    assert_eq!(air(&s), 200);
    console(&mut s, "tp Alice 1.5 80 1.5");
    s.tick(1);
    assert_eq!(air(&s), 204);
}

#[test]
fn the_drowning_damage_rule_stops_the_hurt_but_not_the_air_reset() {
    let mut s = submerged(&["Alice"]);
    console(&mut s, "gamerule drowning_damage false");
    s.players[0].link.take();
    s.tick(320);
    let events = s.players[0].link.take();
    assert_eq!(drown_hits(&events), 0);
    assert_eq!(air(&s), 0);
}

#[test]
fn the_air_metadata_goes_out_only_when_the_air_changed() {
    let mut s = submerged(&["Alice"]);
    s.tick(3);
    s.players[0].link.take();
    s.tick(2);
    let sent = air_entries(&s.players[0].link.take());
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0] - 1, sent[1]);
    assert_eq!(sent[1], air(&s));
    console(&mut s, "gamemode creative Alice");
    s.tick(2);
    s.players[0].link.take();
    s.tick(5);
    assert!(air_entries(&s.players[0].link.take()).is_empty());
}

#[test]
fn a_respawned_player_has_full_air_again() {
    let mut s = submerged(&["Alice"]);
    s.tick(10);
    assert!(air(&s) < 300);
    console(&mut s, "kill Alice");
    s.tick(2);
    send_input(&mut s.server, &s.players[0], PlayerInput::Respawn);
    s.tick(2);
    assert_eq!(air(&s), 300);
}
