mod fake_host;

use fake_host::*;
use rspigot_plugin_protocol::v1::{self, from_plugin, player_order, server_order, to_plugin};

fn message(channel: &str, data: Vec<u8>) -> to_plugin::Body {
    to_plugin::Body::PluginMessage(v1::PluginMessage {
        channel: channel.to_owned(),
        player: Some(steve()),
        data,
    })
}

#[tokio::test]
async fn a_subscription_registers_the_channel_and_hands_over_the_messages() {
    let mut called = calling(|player| {
        Box::pin(async move {
            let mut inbox = player.server().messaging().subscribe("mg:lobby");
            let first = inbox.recv().await.unwrap();
            assert_eq!(first.channel, "mg:lobby");
            assert_eq!(first.player.name, "Steve");
            assert_eq!(first.data, vec![1, 2, 3]);
            let second = inbox.recv().await.unwrap();
            assert_eq!(second.data, vec![4]);
        })
    })
    .await;
    assert_eq!(
        called.session.hear().await,
        from_plugin::Body::Server(v1::ServerOrder {
            order: Some(server_order::Order::RegisterIncomingChannel(
                "mg:lobby".to_owned()
            )),
        })
    );
    called.session.say(message("mg:other", vec![9]));
    called.session.say(message("mg:lobby", vec![1, 2, 3]));
    called.session.say(message("mg:lobby", vec![4]));
    called.finished().await;
}

#[tokio::test]
async fn sending_a_plugin_message_emits_the_player_order() {
    let mut called = calling(|player| {
        Box::pin(async move {
            player.messaging().send("mg:lobby", vec![5, 6]);
        })
    })
    .await;
    assert_eq!(
        called.session.hear().await,
        from_plugin::Body::Player(v1::PlayerOrder {
            player: "00000000-0000-0000-0000-000000000001".to_owned(),
            order: Some(player_order::Order::SendPluginMessage(
                v1::PluginMessageOut {
                    channel: "mg:lobby".to_owned(),
                    data: vec![5, 6],
                }
            )),
        })
    );
    called.finished().await;
}

#[tokio::test]
async fn the_channel_orders_are_emitted_by_the_server_handle() {
    let mut called = calling(|player| {
        Box::pin(async move {
            let messaging = player.server().messaging();
            messaging.register_outgoing("BungeeCord");
            messaging.unregister_outgoing("BungeeCord");
            messaging.unregister_incoming("mg:lobby");
        })
    })
    .await;
    for order in [
        server_order::Order::RegisterOutgoingChannel("BungeeCord".to_owned()),
        server_order::Order::UnregisterOutgoingChannel("BungeeCord".to_owned()),
        server_order::Order::UnregisterIncomingChannel("mg:lobby".to_owned()),
    ] {
        assert_eq!(
            called.session.hear().await,
            from_plugin::Body::Server(v1::ServerOrder { order: Some(order) })
        );
    }
    called.finished().await;
}
