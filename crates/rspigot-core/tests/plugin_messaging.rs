mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use common::*;
use rspigot_core::events::{ClientEvent, Inbound, PlayerInput};
use rspigot_core::plugins::{
    ActionErrorKind, Answer, EventKind, EventPayload, FromPlugin, Order, PlayerOrder, ServerOrder,
    ToPlugin,
};

static NEXT: AtomicU64 = AtomicU64::new(90_000);

fn act_as(s: &mut Scene, connection: u64, order: Order) -> Answer {
    let request = NEXT.fetch_add(1, Ordering::Relaxed);
    common::order(
        &mut s.server,
        connection,
        FromPlugin::Action { request, order },
    );
    let mailbox = if connection == 1 {
        s.plugin.clone()
    } else {
        panic!("only the first plugin is answered here");
    };
    mailbox
        .received()
        .into_iter()
        .find_map(|message| match message {
            ToPlugin::Answer {
                request: answered,
                answer,
            } if answered == request => Some(answer),
            _ => None,
        })
        .expect("the server answers the action")
}

fn act(s: &mut Scene, order: Order) -> Answer {
    act_as(s, 1, order)
}

fn observing() -> Vec<rspigot_core::plugins::HandlerSpec> {
    vec![
        observe(1, EventKind::PlayerRegisterChannel),
        observe(2, EventKind::PlayerUnregisterChannel),
    ]
}

fn payload(s: &mut Scene, channel: &str, data: &[u8]) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::CustomPayload {
            channel: channel.to_owned(),
            data: data.to_vec(),
        },
    );
}

fn payloads(s: &Scene) -> Vec<(String, Vec<u8>)> {
    s.players[0]
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::CustomPayload { channel, data } => Some((channel, data)),
            _ => None,
        })
        .collect()
}

fn send(s: &mut Scene, channel: &str, data: Vec<u8>) -> Answer {
    let alice = s.players[0].clone();
    act(
        s,
        to(
            &alice,
            PlayerOrder::SendPluginMessage {
                channel: channel.to_owned(),
                data,
            },
        ),
    )
}

fn outgoing(s: &mut Scene, channel: &str) -> Answer {
    act(
        s,
        Order::Server(ServerOrder::RegisterOutgoingChannel(channel.to_owned())),
    )
}

fn registered(s: &Scene) -> Vec<String> {
    settled_for(&s.plugin, EventKind::PlayerRegisterChannel)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::PlayerRegisterChannel(event) => Some(event.channel),
            _ => None,
        })
        .collect()
}

fn unregistered(s: &Scene) -> Vec<String> {
    settled_for(&s.plugin, EventKind::PlayerUnregisterChannel)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::PlayerUnregisterChannel(event) => Some(event.channel),
            _ => None,
        })
        .collect()
}

#[test]
fn register_and_unregister_payloads_fire_events_and_the_player_listens_on_c_d_only() {
    let mut s = scene_with(&["Alice"], observing());
    payload(&mut s, "minecraft:register", b"a:b\0c:d");
    payload(&mut s, "minecraft:unregister", b"a:b");

    assert_eq!(registered(&s), vec!["a:b".to_owned(), "c:d".to_owned()]);
    assert_eq!(unregistered(&s), vec!["a:b".to_owned()]);

    assert_eq!(outgoing(&mut s, "a:b"), Answer::Done);
    assert_eq!(outgoing(&mut s, "c:d"), Answer::Done);
    assert_eq!(send(&mut s, "a:b", vec![1]), Answer::Done);
    assert!(payloads(&s).is_empty());
    assert_eq!(send(&mut s, "c:d", vec![2]), Answer::Done);
    assert_eq!(payloads(&s), vec![("c:d".to_owned(), vec![2])]);
}

#[test]
fn a_player_keeps_at_most_128_channels_and_the_129th_is_ignored_without_event() {
    let mut s = scene_with(&["Alice"], observing());
    let names: Vec<String> = (0..129).map(|n| format!("mg:c{n}")).collect();
    payload(&mut s, "minecraft:register", names.join("\0").as_bytes());

    assert_eq!(registered(&s).len(), 128);
    assert!(!registered(&s).contains(&"mg:c128".to_owned()));
    assert_eq!(outgoing(&mut s, "mg:c128"), Answer::Done);
    assert_eq!(outgoing(&mut s, "mg:c127"), Answer::Done);
    assert_eq!(send(&mut s, "mg:c128", vec![1]), Answer::Done);
    assert!(payloads(&s).is_empty());
    assert_eq!(send(&mut s, "mg:c127", vec![1]), Answer::Done);
    assert_eq!(payloads(&s).len(), 1);
}

#[test]
fn registering_twice_or_unregistering_an_unknown_channel_fires_nothing() {
    let mut s = scene_with(&["Alice"], observing());
    payload(&mut s, "minecraft:register", b"a:b\0\0bad channel\0a:b");
    payload(&mut s, "minecraft:unregister", b"x:y");

    assert_eq!(registered(&s), vec!["a:b".to_owned()]);
    assert!(unregistered(&s).is_empty());
}

#[test]
fn only_the_plugin_that_registered_the_incoming_channel_receives_the_payload() {
    let mut s = scene(&["Alice"]);
    let other = connect(&mut s.server, 2, "other");
    common::order(
        &mut s.server,
        2,
        FromPlugin::Order(Order::Server(ServerOrder::RegisterIncomingChannel(
            "mg:lobby".to_owned(),
        ))),
    );

    payload(&mut s, "mg:lobby", &[7, 8]);
    payload(&mut s, "mg:other", &[9]);

    let heard: Vec<_> = heard(&other)
        .into_iter()
        .filter_map(|message| match message {
            ToPlugin::PluginMessage {
                channel,
                player,
                data,
            } => Some((channel, player.name, data)),
            _ => None,
        })
        .collect();
    assert_eq!(
        heard,
        vec![("mg:lobby".to_owned(), "Alice".to_owned(), vec![7, 8])]
    );
    assert!(
        !s.plugin
            .received()
            .iter()
            .any(|message| matches!(message, ToPlugin::PluginMessage { .. }))
    );
}

#[test]
fn sending_needs_an_outgoing_registration_and_a_listening_player() {
    let mut s = scene(&["Alice"]);
    payload(&mut s, "minecraft:register", b"mg:lobby");

    let answer = send(&mut s, "mg:lobby", vec![1]);
    let Answer::Failed(error) = answer else {
        panic!("expected a failure, got {answer:?}");
    };
    assert_eq!(error.kind, ActionErrorKind::IncompatibleState);
    assert!(payloads(&s).is_empty());

    assert_eq!(outgoing(&mut s, "mg:lobby"), Answer::Done);
    assert_eq!(send(&mut s, "mg:lobby", vec![1, 2, 3]), Answer::Done);
    assert_eq!(payloads(&s), vec![("mg:lobby".to_owned(), vec![1, 2, 3])]);

    assert_eq!(outgoing(&mut s, "mg:quiet"), Answer::Done);
    assert_eq!(send(&mut s, "mg:quiet", vec![1]), Answer::Done);
    assert!(payloads(&s).is_empty());
}

#[test]
fn the_bungeecord_channel_is_sent_on_bungeecord_main() {
    let mut s = scene(&["Alice"]);
    payload(&mut s, "minecraft:register", b"bungeecord:main");
    assert_eq!(outgoing(&mut s, "BungeeCord"), Answer::Done);
    assert_eq!(send(&mut s, "BungeeCord", vec![5]), Answer::Done);
    assert_eq!(payloads(&s), vec![("bungeecord:main".to_owned(), vec![5])]);
}

#[test]
fn reserved_invalid_long_channels_and_oversized_data_are_invalid_arguments() {
    let mut s = scene(&["Alice"]);
    for channel in ["minecraft:register", "minecraft:unregister", "Bad Channel!"] {
        let Answer::Failed(error) = outgoing(&mut s, channel) else {
            panic!("{channel} was accepted");
        };
        assert_eq!(error.kind, ActionErrorKind::InvalidArgument, "{channel}");
    }
    let long = format!("mg:{}", "a".repeat(62));
    assert_eq!(long.len(), 65);
    let Answer::Failed(error) = outgoing(&mut s, &long) else {
        panic!("a channel of 65 characters was accepted");
    };
    assert_eq!(error.kind, ActionErrorKind::InvalidArgument);

    payload(&mut s, "minecraft:register", b"mg:big");
    assert_eq!(outgoing(&mut s, "mg:big"), Answer::Done);
    let Answer::Failed(error) = send(&mut s, "mg:big", vec![0; 32_767]) else {
        panic!("oversized data was accepted");
    };
    assert_eq!(error.kind, ActionErrorKind::InvalidArgument);
    assert_eq!(send(&mut s, "mg:big", vec![0; 32_766]), Answer::Done);
    assert_eq!(payloads(&s).len(), 1);
}

#[test]
fn an_arriving_player_is_told_the_incoming_channels_in_order() {
    let mut s = scene(&[]);
    s.act(Order::Server(ServerOrder::RegisterIncomingChannel(
        "mg:b".to_owned(),
    )));
    s.act(Order::Server(ServerOrder::RegisterIncomingChannel(
        "mg:a".to_owned(),
    )));
    let bob = arrive(&mut s.server, "Bob");
    s.server.deliver();

    let told: Vec<_> = bob
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::CustomPayload { channel, data } => Some((channel, data)),
            _ => None,
        })
        .collect();
    assert_eq!(
        told,
        vec![("minecraft:register".to_owned(), b"mg:a\0mg:b\0".to_vec())]
    );
}

#[test]
fn a_player_is_told_nothing_without_incoming_channels() {
    let mut s = scene(&[]);
    let bob = arrive(&mut s.server, "Bob");
    s.server.deliver();
    assert!(
        !bob.link
            .take()
            .iter()
            .any(|event| matches!(event, ClientEvent::CustomPayload { .. }))
    );
}

#[test]
fn a_disconnected_plugin_loses_its_channels() {
    let mut s = scene(&["Alice"]);
    s.act(Order::Server(ServerOrder::RegisterIncomingChannel(
        "mg:a".to_owned(),
    )));
    s.act(Order::Server(ServerOrder::RegisterOutgoingChannel(
        "mg:a".to_owned(),
    )));
    s.server
        .handle(Inbound::PluginDisconnected { connection: 1 });

    let again = connect(&mut s.server, 3, "again");
    payload(&mut s, "mg:a", &[1]);
    assert!(
        !again
            .received()
            .iter()
            .any(|message| matches!(message, ToPlugin::PluginMessage { .. }))
    );

    let request = NEXT.fetch_add(1, Ordering::Relaxed);
    let alice = s.players[0].clone();
    payload(&mut s, "minecraft:register", b"mg:a");
    common::order(
        &mut s.server,
        3,
        FromPlugin::Action {
            request,
            order: to(
                &alice,
                PlayerOrder::SendPluginMessage {
                    channel: "mg:a".to_owned(),
                    data: vec![1],
                },
            ),
        },
    );
    let failed = again.received().into_iter().any(|message| {
        matches!(
            message,
            ToPlugin::Answer { request: answered, answer: Answer::Failed(error) }
                if answered == request && error.kind == ActionErrorKind::IncompatibleState
        )
    });
    assert!(failed);
}
