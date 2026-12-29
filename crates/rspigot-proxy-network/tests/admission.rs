use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use rspigot_core::ports::{AuthError, SessionVerifier};
use rspigot_domain::player::GameProfile;
use rspigot_network::verify_velocity;
use rspigot_protocol::codec::decode_exact;
use rspigot_protocol::common::{
    ChatVisibility, ClientInformation, Identifier, MainHand, ParticleStatus,
};
use rspigot_protocol::frame::{Compression, FrameDecoder, FrameEncoder};
use rspigot_protocol::handshake::{ClientIntent, Intention};
use rspigot_protocol::ids;
use rspigot_protocol::login::{
    CustomQuery, CustomQueryAnswer, LoginAcknowledged, LoginCompression, LoginDisconnect,
    LoginFinished, ServerboundHello,
};
use rspigot_protocol::status::{StatusRequest, StatusResponse};
use rspigot_protocol::types::GameProfile as WireProfile;
use rspigot_protocol::{
    Packet, PacketKind, Protocol, split_packet_id, write_packet, write_packet_with_id,
};
use rspigot_proxy_core::{BuiltinCommands, ForcedHosts, NoHooks, ServerRegistry};
use rspigot_proxy_network::{LiveSettings, ProxySettings, Shared, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

fn wire(kind: PacketKind) -> i32 {
    kind.id(Protocol::V26_3).unwrap()
}

const SECRET: &[u8] = b"forwarding-secret";

struct Offline;

impl SessionVerifier for Offline {
    fn verify(
        &self,
        name: &str,
        _: &str,
        _: Option<std::net::IpAddr>,
    ) -> Result<GameProfile, AuthError> {
        Err(AuthError::NotAuthenticated(name.to_owned()))
    }
}

struct Peer {
    stream: TcpStream,
    encoder: FrameEncoder,
    decoder: FrameDecoder,
}

impl Peer {
    fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            encoder: FrameEncoder::new(),
            decoder: FrameDecoder::new(),
        }
    }

    async fn send<P: Packet>(&mut self, packet: &P) {
        let mut body = Vec::new();
        write_packet(Protocol::V26_3, packet, &mut body).unwrap();
        let mut out = Vec::new();
        self.encoder.encode_packet(&body, &mut out).unwrap();
        self.stream.write_all(&out).await.unwrap();
    }

    async fn next(&mut self) -> Vec<u8> {
        let mut chunk = [0u8; 8192];
        loop {
            if let Some(packet) = self.decoder.next_packet().unwrap() {
                return packet;
            }
            let read = tokio::time::timeout(Duration::from_secs(5), self.stream.read(&mut chunk))
                .await
                .expect("timed out")
                .unwrap();
            assert!(read > 0, "connection closed");
            self.decoder.feed(&chunk[..read]);
        }
    }

    fn compress(&mut self, threshold: usize, level: u32) {
        self.encoder
            .set_compression(Some(Compression { threshold, level }));
        self.decoder.set_compression(Some(threshold));
    }
}

fn settings() -> ProxySettings {
    ProxySettings {
        online_mode: false,
        compression_threshold: Some(256),
        forwarding_secret: SECRET.to_vec(),
        login_timeout: Duration::from_secs(5),
        connect_timeout: Duration::from_secs(2),
        builtin_commands: BuiltinCommands::none(),
        live: LiveSettings {
            motd: "Admission".to_owned(),
            max_players: 50,
            login_ratelimit: Duration::ZERO,
            ..LiveSettings::default()
        },
        ..ProxySettings::default()
    }
}

async fn listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    (listener, address)
}

async fn start(
    backends: &[String],
    settings: ProxySettings,
) -> (String, Arc<Shared<Offline, NoHooks>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let names: Vec<String> = (0..backends.len()).map(|i| format!("server-{i}")).collect();
    let servers = names
        .iter()
        .cloned()
        .zip(backends.iter().cloned())
        .collect();
    let registry = ServerRegistry::new(servers, names).unwrap();
    let shared = Arc::new(Shared::new(settings, registry, Offline, NoHooks).unwrap());
    tokio::spawn(serve(listener, Arc::clone(&shared)));
    (address, shared)
}

fn intention(host: &str, intent: ClientIntent) -> Intention {
    Intention {
        protocol_version: rspigot_data::PROTOCOL_VERSION,
        host: host.to_owned(),
        port: 25565,
        intent,
    }
}

async fn client(proxy: &str, host: &str, intent: ClientIntent) -> Peer {
    let mut peer = Peer::new(TcpStream::connect(proxy).await.unwrap());
    peer.send(&intention(host, intent)).await;
    peer
}

async fn login(proxy: &str, host: &str, name: &str) -> Peer {
    let mut player = client(proxy, host, ClientIntent::Login).await;
    player
        .send(&ServerboundHello {
            name: name.to_owned(),
            profile_id: Uuid::nil(),
        })
        .await;
    player
}

async fn backend_accepts(listener: &TcpListener, name: &str) -> (Peer, rspigot_network::Forwarded) {
    let (stream, _) = listener.accept().await.unwrap();
    let mut backend = Peer::new(stream);
    let packet = backend.next().await;
    let (id, _) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::handshake::serverbound::INTENTION));
    let packet = backend.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::serverbound::HELLO));
    let hello: ServerboundHello = decode_exact(Protocol::V26_3, body).unwrap();
    assert_eq!(hello.name, name);
    backend
        .send(&CustomQuery {
            transaction_id: 7,
            channel: Identifier::parse("velocity:player_info").unwrap(),
            data: vec![4],
        })
        .await;
    let packet = backend.next().await;
    let (_, body) = split_packet_id(&packet).unwrap();
    let answer: CustomQueryAnswer = decode_exact(Protocol::V26_3, body).unwrap();
    let payload = answer.payload.expect("forwarding payload");
    let forwarded =
        verify_velocity(SECRET, &payload, Protocol::V26_3).expect("forwarding accepted");
    (backend, forwarded)
}

async fn finish_login(player: &mut Peer, backend: &mut Peer, id: Uuid, name: &str) {
    backend
        .send(&LoginFinished {
            profile: WireProfile {
                id,
                name: name.to_owned(),
                properties: Vec::new(),
            },
            session_id: Uuid::from_u128(9),
            options: 0,
        })
        .await;
    let packet = player.next().await;
    let (packet_id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(packet_id, wire(ids::login::clientbound::LOGIN_COMPRESSION));
    let LoginCompression { threshold } = decode_exact(Protocol::V26_3, body).unwrap();
    player.compress(usize::try_from(threshold).unwrap(), 6);
    let packet = player.next().await;
    let (packet_id, _) = split_packet_id(&packet).unwrap();
    assert_eq!(packet_id, wire(ids::login::clientbound::LOGIN_FINISHED));
    player.send(&LoginAcknowledged).await;
    let packet = backend.next().await;
    let (packet_id, _) = split_packet_id(&packet).unwrap();
    assert_eq!(packet_id, wire(ids::login::serverbound::LOGIN_ACKNOWLEDGED));
}

async fn join(proxy: &str, listener: &TcpListener, name: &str) -> (Peer, Peer) {
    let mut player = login(proxy, "play.example.com", name).await;
    let (mut backend, forwarded) = backend_accepts(listener, name).await;
    finish_login(&mut player, &mut backend, forwarded.id, name).await;
    (player, backend)
}

async fn refused_login(proxy: &str, backend: &TcpListener, name: &str) {
    let mut player = login(proxy, "play.example.com", name).await;
    let (mut refusing, _) = backend_accepts(backend, name).await;
    refusing
        .send(&LoginDisconnect {
            reason: rspigot_protocol::types::JsonText("{\"text\":\"No\"}".to_owned()),
        })
        .await;
    let reason = disconnect_reason(&mut player).await;
    assert!(reason.contains("No"), "{reason}");
}

async fn expect_closed(peer: &mut Peer) {
    let mut chunk = [0u8; 64];
    let read = tokio::time::timeout(Duration::from_secs(5), peer.stream.read(&mut chunk))
        .await
        .expect("timed out");
    assert!(matches!(read, Ok(0) | Err(_)), "connection still open");
}

async fn status_json(proxy: &str) -> serde_json::Value {
    let mut player = client(proxy, "play.example.com", ClientIntent::Status).await;
    player.send(&StatusRequest).await;
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(StatusResponse::KIND));
    let response: StatusResponse = decode_exact(Protocol::V26_3, body).unwrap();
    serde_json::from_str(&response.json).unwrap()
}

async fn disconnect_reason(player: &mut Peer) -> String {
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_DISCONNECT));
    let LoginDisconnect { reason } = decode_exact(Protocol::V26_3, body).unwrap();
    reason.0
}

fn information(allows_listing: bool) -> Vec<u8> {
    let mut body = Vec::new();
    write_packet_with_id(
        Protocol::V26_3,
        wire(ids::configuration::serverbound::CLIENT_INFORMATION),
        &ClientInformation {
            language: "en_us".to_owned(),
            view_distance: 10,
            chat_visibility: ChatVisibility::Full,
            chat_colors: true,
            model_customisation: 0x7F,
            main_hand: MainHand::Right,
            text_filtering_enabled: false,
            allows_listing,
            particle_status: ParticleStatus::All,
        },
        &mut body,
    );
    body
}

async fn send_raw(peer: &mut Peer, packet: &[u8]) {
    let mut out = Vec::new();
    peer.encoder.encode_packet(packet, &mut out).unwrap();
    peer.stream.write_all(&out).await.unwrap();
}

fn v1_header(address: &str) -> Vec<u8> {
    format!("PROXY TCP4 {address} 10.0.0.1 5555 25565\r\n").into_bytes()
}

fn v2_header(source: [u8; 4]) -> Vec<u8> {
    let mut header = vec![
        0x0D, 0x0A, 0x0D, 0x0A, 0x00, 0x0D, 0x0A, 0x51, 0x55, 0x49, 0x54, 0x0A, 0x21, 0x11, 0x00,
        0x0C,
    ];
    header.extend_from_slice(&source);
    header.extend_from_slice(&[10, 0, 0, 1]);
    header.extend_from_slice(&5555u16.to_be_bytes());
    header.extend_from_slice(&25565u16.to_be_bytes());
    header
}

async fn proxied_login(
    proxy: &str,
    header: &[u8],
    backend: &TcpListener,
) -> rspigot_network::Forwarded {
    let mut stream = TcpStream::connect(proxy).await.unwrap();
    stream.write_all(header).await.unwrap();
    let mut player = Peer::new(stream);
    player
        .send(&intention("play.example.com", ClientIntent::Login))
        .await;
    player
        .send(&ServerboundHello {
            name: "Steve".to_owned(),
            profile_id: Uuid::nil(),
        })
        .await;
    let (_backend, forwarded) = backend_accepts(backend, "Steve").await;
    forwarded
}

fn proxy_protocol_settings() -> ProxySettings {
    ProxySettings {
        proxy_protocol: true,
        ..settings()
    }
}

#[tokio::test]
async fn a_second_connection_over_the_cap_is_closed_and_counted() {
    let (proxy, shared) = start(
        &["127.0.0.1:1".to_owned()],
        ProxySettings {
            max_connections: 1,
            ..settings()
        },
    )
    .await;
    let mut first = client(&proxy, "play.example.com", ClientIntent::Status).await;
    first.send(&StatusRequest).await;
    let packet = first.next().await;
    assert_eq!(
        split_packet_id(&packet).unwrap().0,
        wire(StatusResponse::KIND)
    );

    let mut second = client(&proxy, "play.example.com", ClientIntent::Status).await;
    expect_closed(&mut second).await;
    assert!(
        shared
            .render_metrics()
            .contains("rspigot_proxy_connections_refused_total 1\n")
    );

    drop(first);
    let mut served = false;
    for _ in 0..50 {
        let mut third = client(&proxy, "play.example.com", ClientIntent::Status).await;
        third.send(&StatusRequest).await;
        let mut chunk = [0u8; 1];
        let read = tokio::time::timeout(Duration::from_secs(1), third.stream.peek(&mut chunk))
            .await
            .unwrap_or(Ok(0));
        if matches!(read, Ok(n) if n > 0) {
            served = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(served, "the permit was never released");
}

#[tokio::test]
async fn a_v1_proxy_header_sets_the_forwarded_address() {
    let (backend, address) = listener().await;
    let (proxy, _) = start(&[address], proxy_protocol_settings()).await;
    let forwarded = proxied_login(&proxy, &v1_header("203.0.113.7"), &backend).await;
    assert_eq!(forwarded.address.to_string(), "203.0.113.7");
}

#[tokio::test]
async fn a_v2_proxy_header_sets_the_forwarded_address() {
    let (backend, address) = listener().await;
    let (proxy, _) = start(&[address], proxy_protocol_settings()).await;
    let forwarded = proxied_login(&proxy, &v2_header([203, 0, 113, 8]), &backend).await;
    assert_eq!(forwarded.address.to_string(), "203.0.113.8");
}

#[tokio::test]
async fn a_connection_without_a_proxy_header_is_closed_when_the_protocol_is_on() {
    let (proxy, _) = start(&["127.0.0.1:1".to_owned()], proxy_protocol_settings()).await;
    let mut player = client(&proxy, "play.example.com", ClientIntent::Status).await;
    player.send(&StatusRequest).await;
    expect_closed(&mut player).await;
}

#[tokio::test]
async fn a_client_without_a_proxy_header_works_when_the_protocol_is_off() {
    let (proxy, _) = start(&["127.0.0.1:1".to_owned()], settings()).await;
    assert_eq!(status_json(&proxy).await["players"]["online"], 0);
}

#[tokio::test]
async fn a_second_login_from_the_same_ip_is_throttled_but_status_pings_are_not() {
    let (backend, address) = listener().await;
    let mut config = settings();
    config.live.login_ratelimit = Duration::from_secs(3);
    let (proxy, shared) = start(&[address], config).await;
    refused_login(&proxy, &backend, "Steve").await;

    let mut second = login(&proxy, "play.example.com", "Alex").await;
    let reason = disconnect_reason(&mut second).await;
    assert!(
        reason.contains("You are logging in too fast, try again later."),
        "{reason}"
    );
    assert!(
        shared
            .render_metrics()
            .contains("rspigot_proxy_logins_throttled_total 1\n")
    );

    assert_eq!(status_json(&proxy).await["players"]["online"], 0);
    assert_eq!(status_json(&proxy).await["players"]["online"], 0);
}

#[tokio::test]
async fn the_throttle_limit_lets_that_many_attempts_through_per_window() {
    let (backend, address) = listener().await;
    let mut config = settings();
    config.live.login_ratelimit = Duration::from_secs(30);
    config.live.login_throttle_limit = 2;
    let (proxy, _shared) = start(&[address], config).await;
    refused_login(&proxy, &backend, "Steve").await;
    refused_login(&proxy, &backend, "Alex").await;

    let mut third = login(&proxy, "play.example.com", "Herobrine").await;
    let reason = disconnect_reason(&mut third).await;
    assert!(reason.contains("You are logging in too fast"), "{reason}");
}

#[tokio::test]
async fn successful_logins_from_one_address_never_use_up_the_limit() {
    let (backend, address) = listener().await;
    let mut config = settings();
    config.live.login_ratelimit = Duration::from_secs(30);
    config.live.login_throttle_limit = 3;
    let (proxy, shared) = start(&[address], config).await;
    let mut players = Vec::new();
    for name in ["Steve", "Alex", "Bob", "Carl", "Dana", "Eve"] {
        players.push(join(&proxy, &backend, name).await);
    }
    assert_eq!(shared.online(), 6);
    assert!(
        shared
            .render_metrics()
            .contains("rspigot_proxy_logins_throttled_total 0\n")
    );
}

#[tokio::test]
async fn abandoned_logins_still_count_against_the_limit() {
    let (_backend, address) = listener().await;
    let mut config = settings();
    config.live.login_ratelimit = Duration::from_secs(30);
    config.live.login_throttle_limit = 2;
    let (proxy, _shared) = start(&[address], config).await;
    for _ in 0..2 {
        let abandoned = login(&proxy, "play.example.com", "Steve").await;
        drop(abandoned);
    }
    let mut third = login(&proxy, "play.example.com", "Alex").await;
    let reason = disconnect_reason(&mut third).await;
    assert!(reason.contains("You are logging in too fast"), "{reason}");
}

#[tokio::test]
async fn connections_over_the_per_address_cap_are_closed_and_counted() {
    let mut config = settings();
    config.live.max_connections_per_ip = 1;
    let (proxy, shared) = start(&["127.0.0.1:1".to_owned()], config).await;
    let mut first = client(&proxy, "play.example.com", ClientIntent::Status).await;
    first.send(&StatusRequest).await;
    let packet = first.next().await;
    assert_eq!(
        split_packet_id(&packet).unwrap().0,
        wire(StatusResponse::KIND)
    );

    let mut second = client(&proxy, "play.example.com", ClientIntent::Status).await;
    expect_closed(&mut second).await;
    assert!(
        shared
            .render_metrics()
            .contains("rspigot_proxy_connections_refused_total 1\n")
    );
}

#[tokio::test]
async fn a_login_over_max_players_is_refused_and_the_first_player_stays() {
    let (backend, address) = listener().await;
    let mut config = settings();
    config.live.max_players = 1;
    let (proxy, shared) = start(&[address], config).await;
    let (_player, _backend) = join(&proxy, &backend, "Steve").await;

    let mut second = login(&proxy, "play.example.com", "Alex").await;
    let reason = disconnect_reason(&mut second).await;
    assert!(
        reason.contains("multiplayer.disconnect.server_full"),
        "{reason}"
    );
    assert_eq!(shared.online(), 1);
}

#[tokio::test]
async fn a_forced_host_sends_the_player_to_its_server_first() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let mut config = settings();
    config.live.forced_hosts = ForcedHosts::new(BTreeMap::from([(
        "game.test".to_owned(),
        vec!["server-1".to_owned()],
    )]));
    let (proxy, _) = start(&[first_address, second_address], config).await;
    let mut player = login(&proxy, "Game.Test", "Steve").await;
    let (mut backend, forwarded) = backend_accepts(&second, "Steve").await;
    finish_login(&mut player, &mut backend, forwarded.id, "Steve").await;
    assert!(
        tokio::time::timeout(Duration::from_millis(200), first.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn the_status_sample_holds_twelve_players_and_hides_unlisted_ones() {
    let (backend, address) = listener().await;
    let (proxy, _) = start(&[address], settings()).await;
    let mut players = Vec::new();
    for index in 0..13 {
        let name = format!("P{index}");
        let (mut player, mut peer) = join(&proxy, &backend, &name).await;
        send_raw(&mut player, &information(index != 12)).await;
        let packet = peer.next().await;
        assert_eq!(
            split_packet_id(&packet).unwrap().0,
            wire(ids::configuration::serverbound::CLIENT_INFORMATION)
        );
        players.push((player, peer));
    }
    let value = status_json(&proxy).await;
    assert_eq!(value["players"]["online"], 13);
    let sample = value["players"]["sample"].as_array().unwrap();
    assert_eq!(sample.len(), 12);
    let anonymous = serde_json::json!({
        "name": "Anonymous Player",
        "id": "00000000-0000-0000-0000-000000000000",
    });
    let mut named = 0;
    for entry in sample {
        assert_ne!(entry["name"], "P12");
        if entry["name"] == "Anonymous Player" {
            assert_eq!(entry, &anonymous);
        } else {
            assert!(entry["name"].as_str().unwrap().starts_with('P'));
            assert_ne!(entry["id"], "00000000-0000-0000-0000-000000000000");
            named += 1;
        }
    }
    assert!(named >= 11);
    drop(players);
}

#[tokio::test]
async fn the_status_sample_lists_every_player_when_there_are_few() {
    let (backend, address) = listener().await;
    let (proxy, _) = start(&[address], settings()).await;
    let mut players = Vec::new();
    for name in ["Steve", "Alex"] {
        let (mut player, mut peer) = join(&proxy, &backend, name).await;
        send_raw(&mut player, &information(true)).await;
        peer.next().await;
        players.push((player, peer));
    }
    let value = status_json(&proxy).await;
    let sample = value["players"]["sample"].as_array().unwrap();
    assert_eq!(sample.len(), 2);
    let mut names: Vec<&str> = sample
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["Alex", "Steve"]);
    drop(players);
}

async fn status_json_for(proxy: &str, host: &str) -> serde_json::Value {
    let mut player = client(proxy, host, ClientIntent::Status).await;
    player.send(&StatusRequest).await;
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(StatusResponse::KIND));
    let response: StatusResponse = decode_exact(Protocol::V26_3, body).unwrap();
    serde_json::from_str(&response.json).unwrap()
}

fn serve_status(listener: TcpListener, json: &'static str) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let mut backend = Peer::new(stream);
            let _handshake = backend.next().await;
            let _request = backend.next().await;
            backend
                .send(&StatusResponse {
                    json: json.to_owned(),
                })
                .await;
        }
    })
}

const BACKEND_STATUS: &str = r#"{"version":{"name":"Backend","protocol":1},"players":{"max":9,"online":4},"description":{"text":"from the backend"}}"#;

#[tokio::test]
async fn a_forced_host_can_show_its_own_motd() {
    let mut config = settings();
    config.live.forced_hosts = ForcedHosts::new(BTreeMap::from([(
        "sw.example.com".to_owned(),
        vec!["server-0".to_owned()],
    )]));
    config.live.host_motds =
        BTreeMap::from([("sw.example.com".to_owned(), "SheepWars".to_owned())]);
    let (proxy, _shared) = start(&["127.0.0.1:1".to_owned()], config).await;
    assert_eq!(
        status_json_for(&proxy, "SW.example.com.").await["description"]["text"],
        "SheepWars"
    );
    assert_eq!(
        status_json_for(&proxy, "other.example.com").await["description"]["text"],
        "Admission"
    );
}

#[tokio::test]
async fn passthrough_shows_the_default_servers_status() {
    let (backend, address) = listener().await;
    let _stub = serve_status(backend, BACKEND_STATUS);
    let mut config = settings();
    config.live.ping_passthrough = true;
    let (proxy, _shared) = start(&[address], config).await;
    let value = status_json_for(&proxy, "play.example.com").await;
    assert_eq!(value["description"]["text"], "from the backend");
    assert_eq!(value["players"]["online"], 4);
}

#[tokio::test]
async fn passthrough_follows_the_forced_host_server() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let _first = serve_status(first, BACKEND_STATUS);
    let _second = serve_status(
        second,
        r#"{"version":{"name":"B","protocol":1},"players":{"max":2,"online":1},"description":{"text":"forced"}}"#,
    );
    let mut config = settings();
    config.live.ping_passthrough = true;
    config.live.forced_hosts = ForcedHosts::new(BTreeMap::from([(
        "sw.example.com".to_owned(),
        vec!["server-1".to_owned()],
    )]));
    let (proxy, _shared) = start(&[first_address, second_address], config).await;
    assert_eq!(
        status_json_for(&proxy, "sw.example.com").await["description"]["text"],
        "forced"
    );
    assert_eq!(
        status_json_for(&proxy, "play.example.com").await["description"]["text"],
        "from the backend"
    );
}

#[tokio::test]
async fn passthrough_to_a_dead_server_shows_the_cannot_connect_motd() {
    let mut config = settings();
    config.live.ping_passthrough = true;
    let (proxy, _shared) = start(&["127.0.0.1:1".to_owned()], config).await;
    let value = status_json_for(&proxy, "play.example.com").await;
    assert_eq!(value["description"]["text"], "§cCan't connect to server.");
}

async fn accepted_handshake(listener: &TcpListener) -> (Peer, Intention) {
    let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("no backend connection")
        .unwrap();
    let mut backend = Peer::new(stream);
    let packet = backend.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::handshake::serverbound::INTENTION));
    let intention = decode_exact(Protocol::V26_3, body).unwrap();
    (backend, intention)
}

async fn client_speaking(proxy: &str, protocol_version: i32, intent: ClientIntent) -> Peer {
    let mut peer = Peer::new(TcpStream::connect(proxy).await.unwrap());
    peer.send(&Intention {
        protocol_version,
        ..intention("play.example.com", intent)
    })
    .await;
    peer
}

async fn status_protocol(proxy: &str, protocol_version: i32) -> serde_json::Value {
    let mut player = client_speaking(proxy, protocol_version, ClientIntent::Status).await;
    player.send(&StatusRequest).await;
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(StatusResponse::KIND));
    let response: StatusResponse = decode_exact(Protocol::V26_3, body).unwrap();
    let value: serde_json::Value = serde_json::from_str(&response.json).unwrap();
    value["version"]["protocol"].clone()
}

#[tokio::test]
async fn mv_7_backend_handshake_carries_the_client_protocol() {
    let (backend, address) = listener().await;
    let (proxy, _) = start(&[address], settings()).await;
    let mut player = client_speaking(&proxy, 777, ClientIntent::Login).await;
    player
        .send(&ServerboundHello {
            name: "Steve".to_owned(),
            profile_id: Uuid::nil(),
        })
        .await;
    let (_backend, handshake) = accepted_handshake(&backend).await;
    assert_eq!(handshake.protocol_version, 777);
}

#[tokio::test]
async fn a_refused_protocol_gets_the_incompatible_message() {
    let (backend, address) = listener().await;
    let (proxy, _) = start(&[address], settings()).await;
    for protocol_version in [774, 780, 9999, -1, i32::MAX] {
        for intent in [ClientIntent::Login, ClientIntent::Transfer] {
            let mut player = client_speaking(&proxy, protocol_version, intent).await;
            let reason: serde_json::Value =
                serde_json::from_str(&disconnect_reason(&mut player).await).unwrap();
            assert_eq!(reason["translate"], "multiplayer.disconnect.incompatible");
        }
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(200), backend.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn status_answers_an_unknown_protocol_with_the_reference() {
    let (proxy, _) = start(&["127.0.0.1:1".to_owned()], settings()).await;
    assert_eq!(status_protocol(&proxy, 9999).await, 777);
    assert_eq!(status_protocol(&proxy, 777).await, 777);
}

#[tokio::test]
async fn a_passthrough_ping_never_carries_an_unaccepted_protocol() {
    let (backend, address) = listener().await;
    let mut config = settings();
    config.live.ping_passthrough = true;
    let (proxy, _) = start(&[address], config).await;
    let mut player = client_speaking(&proxy, 9999, ClientIntent::Status).await;
    player.send(&StatusRequest).await;
    let (mut server, handshake) = accepted_handshake(&backend).await;
    assert_eq!(handshake.protocol_version, 777);
    let _request = server.next().await;
    server
        .send(&StatusResponse {
            json: BACKEND_STATUS.to_owned(),
        })
        .await;
    player.next().await;
}
