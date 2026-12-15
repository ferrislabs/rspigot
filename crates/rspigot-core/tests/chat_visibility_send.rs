mod common;

use common::*;
use rspigot_core::events::{ClientEvent, PlayerInput};
use rspigot_domain::player::{ChatVisibility, ClientSettings};

fn is_chat(event: &ClientEvent) -> bool {
    matches!(
        event,
        ClientEvent::PlayerChat { .. }
            | ClientEvent::SignedChat(_)
            | ClientEvent::ChatMessage { .. }
    )
}

fn visibility(chat_visibility: ChatVisibility) -> ClientSettings {
    ClientSettings {
        chat_visibility,
        ..ClientSettings::default()
    }
}

#[test]
fn a_commands_only_player_is_told_cannot_send_and_is_not_broadcast() {
    let mut server = calm_server();
    let alice = join_with(&mut server, "Alice", visibility(ChatVisibility::System));
    let bob = join(&mut server, "Bob");
    alice.link.take();
    bob.link.take();
    send_input(&mut server, &alice, PlayerInput::Chat("hi".to_owned()));
    assert!(!bob.link.take().iter().any(is_chat));
    let told = alice.link.take();
    assert!(!told.iter().any(is_chat));
    assert!(told.iter().any(|event| matches!(
        event,
        ClientEvent::SystemChat { message, overlay: false }
            if format!("{message:?}").contains("chat.cannotSend")
    )));
}

#[test]
fn a_commands_only_player_still_runs_commands() {
    let mut server = calm_server();
    let alice = join_with(&mut server, "Alice", visibility(ChatVisibility::System));
    alice.link.take();
    send_input(&mut server, &alice, PlayerInput::Command("list".to_owned()));
    assert!(
        !system_texts(&alice)
            .iter()
            .any(|line| line.contains("chat.cannotSend"))
    );
}

#[test]
fn a_full_chat_player_still_broadcasts() {
    let mut server = calm_server();
    let alice = join(&mut server, "Alice");
    let bob = join(&mut server, "Bob");
    alice.link.take();
    bob.link.take();
    send_input(&mut server, &alice, PlayerInput::Chat("hi".to_owned()));
    assert!(bob.link.take().iter().any(is_chat));
}
