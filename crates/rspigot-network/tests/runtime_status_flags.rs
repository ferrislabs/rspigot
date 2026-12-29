use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Sender, unbounded};
use rspigot_core::events::Inbound;
use rspigot_core::ports::{AuthError, SessionVerifier};
use rspigot_core::status::{PlayerSample, StatusBoard};
use rspigot_domain::player::{GameProfile, PlayerId};
use rspigot_network::{NetLink, NetworkConfig, serve};
use rspigot_protocol::codec::Decode;
use rspigot_protocol::frame::{FrameDecoder, FrameEncoder};
use rspigot_protocol::handshake::{ClientIntent, Intention};
use rspigot_protocol::ids;
use rspigot_protocol::status::{StatusRequest, StatusResponse};
use rspigot_protocol::{PacketKind, Protocol, split_packet_id, write_packet_with_id};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

struct Offline;

impl SessionVerifier for Offline {
    fn verify(&self, username: &str, _: &str, _: Option<IpAddr>) -> Result<GameProfile, AuthError> {
        Err(AuthError::NotAuthenticated(username.to_owned()))
    }
}

struct Network {
    address: SocketAddr,
    stop: watch::Sender<bool>,
}

impl Drop for Network {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

fn wire(kind: PacketKind) -> i32 {
    kind.id(Protocol::V26_3).expect("a 26.3 packet")
}

async fn network(status: StatusBoard, game: Sender<Inbound<NetLink>>) -> Network {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("bound");
    let config = NetworkConfig {
        bind: address,
        online_mode: false,
        connection_throttle: Duration::ZERO,
        ..NetworkConfig::default()
    };
    let (stop, stopped) = watch::channel(false);
    tokio::spawn(serve(
        listener,
        config,
        Arc::new(Offline),
        status,
        game,
        stopped,
    ));
    Network { address, stop }
}

async fn ask(address: SocketAddr) -> Option<Value> {
    let mut stream = TcpStream::connect(address).await.expect("connected");
    let mut encoder = FrameEncoder::new();
    let mut frames = Vec::new();
    let mut body = Vec::new();
    let intention = Intention {
        protocol_version: rspigot_data::PROTOCOL_VERSION,
        host: "play.example".to_owned(),
        port: 25565,
        intent: ClientIntent::Status,
    };
    write_packet_with_id(
        Protocol::V26_3,
        wire(ids::handshake::serverbound::INTENTION),
        &intention,
        &mut body,
    );
    encoder.encode_packet(&body, &mut frames).expect("framed");
    body.clear();
    write_packet_with_id(
        Protocol::V26_3,
        wire(ids::status::serverbound::STATUS_REQUEST),
        &StatusRequest,
        &mut body,
    );
    encoder.encode_packet(&body, &mut frames).expect("framed");
    stream.write_all(&frames).await.expect("sent");
    let mut decoder = FrameDecoder::new();
    let mut buffer = [0u8; 4096];
    let packet = loop {
        if let Some(packet) = decoder.next_packet().expect("a frame") {
            break packet;
        }
        let read = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buffer))
            .await
            .expect("timed out")
            .expect("read");
        if read == 0 {
            return None;
        }
        decoder.feed(&buffer[..read]);
    };
    let (id, mut body) = split_packet_id(&packet).expect("an id");
    assert_eq!(id, wire(ids::status::clientbound::STATUS_RESPONSE));
    let response = StatusResponse::decode(Protocol::V26_3, &mut body).expect("a status response");
    Some(serde_json::from_str(&response.json).expect("json"))
}

fn sampled_board() -> StatusBoard {
    let status = StatusBoard::new(20);
    status.update(|snapshot| {
        snapshot.sample = vec![PlayerSample {
            id: PlayerId::offline("Alice"),
            name: "Alice".to_owned(),
        }];
    });
    status
}

fn sample_len(json: &Value) -> usize {
    json["players"]["sample"].as_array().map_or(0, Vec::len)
}

#[tokio::test(flavor = "multi_thread")]
async fn hiding_the_players_at_runtime_empties_the_sample_of_the_next_ping() {
    let (game, _inbox) = unbounded();
    let status = sampled_board();
    let net = network(status.clone(), game).await;
    assert_eq!(sample_len(&ask(net.address).await.expect("answered")), 1);
    status.update(|snapshot| snapshot.hide_online_players = Some(true));
    assert_eq!(sample_len(&ask(net.address).await.expect("answered")), 0);
    status.update(|snapshot| snapshot.hide_online_players = Some(false));
    assert_eq!(sample_len(&ask(net.address).await.expect("answered")), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_status_replies_off_at_runtime_stops_answering_pings() {
    let (game, _inbox) = unbounded();
    let status = sampled_board();
    let net = network(status.clone(), game).await;
    assert!(ask(net.address).await.is_some());
    status.update(|snapshot| snapshot.enable_status = Some(false));
    assert!(ask(net.address).await.is_none());
    status.update(|snapshot| snapshot.enable_status = Some(true));
    assert!(ask(net.address).await.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_runtime_motd_shows_in_the_next_ping() {
    let (game, _inbox) = unbounded();
    let status = sampled_board();
    let net = network(status.clone(), game).await;
    status.update(|snapshot| snapshot.motd = Some("Changed".to_owned()));
    let json = ask(net.address).await.expect("answered");
    assert_eq!(json["description"]["text"], "Changed");
}
