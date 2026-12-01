mod common;

use common::*;
use rspigot_core::events::{ClientEvent, PlayerInput, PlayerListEntry};
use rspigot_domain::player::{ClientSettings, PlayerId};

fn entry_of(events: &[ClientEvent], id: PlayerId) -> Option<PlayerListEntry> {
    events.iter().find_map(|event| match event {
        ClientEvent::PlayerInfo(entries) => entries.iter().find(|e| e.profile.id == id).cloned(),
        _ => None,
    })
}

fn hats(events: &[ClientEvent], id: PlayerId) -> Vec<bool> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::PlayerInfoHat { player, show_hat } if *player == id => Some(*show_hat),
            _ => None,
        })
        .collect()
}

fn settings(skin_parts: u8) -> ClientSettings {
    ClientSettings {
        skin_parts,
        ..ClientSettings::default()
    }
}

#[test]
fn i495_2_the_tab_entry_shows_the_hat_only_with_the_hat_bit() {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    alice.link.take();
    let bare = join_with(&mut s.server, "Bare", settings(0x3F));
    let hatted = join_with(&mut s.server, "Hatted", settings(0x40));
    s.tick(2);
    let events = alice.link.take();
    let bare = entry_of(&events, bare.id).expect("entry of the player without a hat");
    let hatted = entry_of(&events, hatted.id).expect("entry of the player with a hat");
    assert!(!bare.show_hat);
    assert!(hatted.show_hat);
    assert_eq!(bare.list_order, 0);
}

#[test]
fn i495_3_flipping_the_hat_bit_tells_everyone_once() {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    let bob = join_with(&mut s.server, "Bob", settings(0x40));
    s.tick(3);
    alice.link.take();
    bob.link.take();
    send_input(&mut s.server, &bob, PlayerInput::Settings(settings(0x00)));
    s.tick(2);
    assert_eq!(hats(&alice.link.take(), bob.id), vec![false]);
    assert_eq!(hats(&bob.link.take(), bob.id), vec![false]);
    send_input(&mut s.server, &bob, PlayerInput::Settings(settings(0x01)));
    s.tick(2);
    assert!(hats(&alice.link.take(), bob.id).is_empty());
    assert!(hats(&bob.link.take(), bob.id).is_empty());
    send_input(&mut s.server, &bob, PlayerInput::Settings(settings(0x41)));
    s.tick(2);
    assert_eq!(hats(&alice.link.take(), bob.id), vec![true]);
}
