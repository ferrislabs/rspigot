use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::unbounded;
use rspigot_core::events::{Inbound, PreLoginVerdict};
use rspigot_core::ports::{AuthError, SessionVerifier};
use rspigot_core::status::StatusBoard;
use rspigot_domain::player::GameProfile;
use rspigot_network::{NetLink, NetworkConfig, serve};
use rspigot_protocol::codec::{Decode, Encode, decode_string};
use rspigot_protocol::frame::{FrameDecoder, FrameEncoder};
use rspigot_protocol::handshake::{ClientIntent, Intention};
use rspigot_protocol::ids;
use rspigot_protocol::login::ServerboundHello;
use rspigot_protocol::status::{StatusRequest, StatusResponse};
use rspigot_protocol::{PacketKind, Protocol, split_packet_id, write_packet_with_id};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use uuid::Uuid;

const OUTDATED_CLIENT: &str = "Outdated client! Please use 26.1-26.4.1";
const OUTDATED_SERVER: &str = "Outdated server! I'm still on 26.1-26.4.1";

struct Never;

impl SessionVerifier for Never {
    fn verify(&self, username: &str, _: &str, _: Option<IpAddr>) -> Result<GameProfile, AuthError> {
        Err(AuthError::NotAuthenticated(username.to_owned()))
    }
}

struct Started {
    address: SocketAddr,
    _stop: watch::Sender<bool>,
}

async fn start(config: NetworkConfig) -> Started {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("bound");
    let config = NetworkConfig {
        bind: address,
        online_mode: false,
        connection_throttle: Duration::ZERO,
        ..config
    };
    let (sender, game) = unbounded::<Inbound<NetLink>>();
    std::thread::spawn(move || {
        while let Ok(message) = game.recv() {
            if let Inbound::PreLogin { reply, .. } = message {
                let _ = reply.send(PreLoginVerdict::Allowed);
            }
        }
    });
    let (stop, stopped) = watch::channel(false);
    tokio::spawn(serve(
        listener,
        config,
        Arc::new(Never),
        StatusBoard::new(20),
        sender,
        stopped,
    ));
    Started {
        address,
        _stop: stop,
    }
}

fn wire(kind: PacketKind) -> i32 {
    kind.id(Protocol::V26_3).expect("a 26.3 packet")
}

fn frame<P: Encode>(kind: PacketKind, packet: &P) -> Vec<u8> {
    frame_for(Protocol::V26_3, kind, packet)
}

fn frame_for<P: Encode>(protocol: Protocol, kind: PacketKind, packet: &P) -> Vec<u8> {
    let id = kind.id(protocol).expect("a packet of that protocol");
    let mut body = Vec::new();
    write_packet_with_id(protocol, id, packet, &mut body);
    let mut frames = Vec::new();
    FrameEncoder::new()
        .encode_packet(&body, &mut frames)
        .expect("framed");
    frames
}

fn handshake(protocol_version: i32, intent: ClientIntent) -> Vec<u8> {
    frame(
        ids::handshake::serverbound::INTENTION,
        &Intention {
            protocol_version,
            host: "localhost".to_owned(),
            port: 25565,
            intent,
        },
    )
}

async fn first_answer(address: SocketAddr, frames: &[u8]) -> (i32, Vec<u8>) {
    let mut stream = TcpStream::connect(address).await.expect("connected");
    stream.write_all(frames).await.expect("sent");
    let mut decoder = FrameDecoder::new();
    let mut buffer = [0u8; 4096];
    let packet = loop {
        if let Some(packet) = decoder.next_packet().expect("a frame") {
            break packet;
        }
        let read = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buffer))
            .await
            .expect("in time")
            .expect("read");
        assert!(read > 0, "closed without an answer");
        decoder.feed(&buffer[..read]);
    };
    let (id, body) = split_packet_id(&packet).expect("an id");
    (id, body.to_vec())
}

async fn login_answer(address: SocketAddr, protocol: Protocol) -> (i32, Vec<u8>) {
    let mut frames = handshake(protocol.number(), ClientIntent::Login);
    frames.extend(frame_for(
        protocol,
        ids::login::serverbound::HELLO,
        &ServerboundHello {
            name: "Steve".to_owned(),
            profile_id: Uuid::nil(),
        },
    ));
    first_answer(address, &frames).await
}

async fn refusal(address: SocketAddr, protocol: i32, intent: ClientIntent) -> Value {
    let mut frames = handshake(protocol, intent);
    if intent == ClientIntent::Login {
        frames.extend(frame(
            ids::login::serverbound::HELLO,
            &ServerboundHello {
                name: "Steve".to_owned(),
                profile_id: Uuid::nil(),
            },
        ));
    }
    let (id, body) = first_answer(address, &frames).await;
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_DISCONNECT));
    let json = decode_string(&mut body.as_slice(), 262_144).expect("a reason");
    serde_json::from_str(&json).expect("json")
}

fn text(reason: &Value) -> &str {
    reason
        .as_str()
        .or_else(|| reason["text"].as_str())
        .expect("a text reason")
}

async fn status_of(address: SocketAddr, protocol: i32) -> Value {
    let mut frames = handshake(protocol, ClientIntent::Status);
    frames.extend(frame(
        ids::status::serverbound::STATUS_REQUEST,
        &StatusRequest,
    ));
    let (id, body) = first_answer(address, &frames).await;
    assert_eq!(id, wire(ids::status::clientbound::STATUS_RESPONSE));
    let response =
        StatusResponse::decode(Protocol::V26_3, &mut body.as_slice()).expect("a status response");
    serde_json::from_str(&response.json).expect("json")
}

#[tokio::test(flavor = "multi_thread")]
async fn mv_22_handshake_accepts_the_listed_protocols_and_refuses_the_rest() {
    let server = start(NetworkConfig::default()).await;
    let first = [
        (Protocol::V26_1, ids::login::clientbound::LOGIN_COMPRESSION),
        (Protocol::V26_2, ids::login::clientbound::LOGIN_COMPRESSION),
        (Protocol::V26_3, ids::login::clientbound::LOGIN_COMPRESSION),
        (Protocol::V26_4, ids::login::clientbound::SETUP_COMPRESSION),
        (
            Protocol::V26_4_1,
            ids::login::clientbound::SETUP_COMPRESSION,
        ),
    ];
    for (protocol, kind) in first {
        let (id, _) = login_answer(server.address, protocol).await;
        assert_eq!(
            id,
            kind.id(protocol).expect("a packet of that protocol"),
            "{protocol:?}"
        );
    }
    for protocol in [773, 774, -1] {
        let reason = refusal(server.address, protocol, ClientIntent::Login).await;
        assert_eq!(text(&reason), OUTDATED_CLIENT, "{protocol}");
    }
    for protocol in [780, 9999, i32::MAX] {
        let reason = refusal(server.address, protocol, ClientIntent::Login).await;
        assert_eq!(text(&reason), OUTDATED_SERVER, "{protocol}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_is_refused_before_its_protocol_is_looked_at() {
    let closed = start(NetworkConfig::default()).await;
    let reason = refusal(closed.address, 774, ClientIntent::Transfer).await;
    assert_eq!(
        reason["translate"],
        "multiplayer.disconnect.transfers_disabled"
    );
    let open = start(NetworkConfig {
        accepts_transfers: true,
        ..NetworkConfig::default()
    })
    .await;
    let reason = refusal(open.address, 774, ClientIntent::Transfer).await;
    assert_eq!(text(&reason), OUTDATED_CLIENT);
}

#[tokio::test(flavor = "multi_thread")]
async fn mv_4_status_reports_the_client_protocol_when_it_is_accepted() {
    let server = start(NetworkConfig::default()).await;
    for (protocol, reported) in [
        (775, 775),
        (776, 776),
        (777, 777),
        (778, 778),
        (779, 779),
        (9999, 777),
        (-1, 777),
    ] {
        let status = status_of(server.address, protocol).await;
        assert_eq!(status["version"]["protocol"], reported, "{protocol}");
        assert_eq!(status["version"]["name"], "rspigot 26.1-26.4.1");
    }
    let renamed = start(NetworkConfig {
        version_name: "Proxy 1.0".to_owned(),
        ..NetworkConfig::default()
    })
    .await;
    let status = status_of(renamed.address, 777).await;
    assert_eq!(status["version"]["name"], "Proxy 1.0");
}
