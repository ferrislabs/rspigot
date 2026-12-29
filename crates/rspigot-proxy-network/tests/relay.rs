use std::sync::Arc;
use std::time::Duration;

use rspigot_core::ports::{AuthError, SessionVerifier};
use rspigot_domain::player::{GameProfile, PlayerId};
use rspigot_network::verify_velocity;
use rspigot_protocol::codec::{Encode, VarInt, decode_exact};
use rspigot_protocol::common::{Identifier, ResourcePackPop};
use rspigot_protocol::frame::{Compression, FrameDecoder, FrameEncoder};
use rspigot_protocol::handshake::{ClientIntent, Intention};
use rspigot_protocol::ids;
use rspigot_protocol::login::{
    CustomQuery, CustomQueryAnswer, LoginAcknowledged, LoginCompression, LoginDisconnect,
    LoginFinished, ServerboundHello,
};
use rspigot_protocol::play::chat::SystemChat;
use rspigot_protocol::play::commands::{
    CommandNode, CommandNodeKind, CommandSuggestions, Commands,
};
use rspigot_protocol::play::player::{
    PlayerInfoActions, PlayerInfoEntry, PlayerInfoRemove, PlayerInfoUpdate,
};
use rspigot_protocol::play::types::GameMode;
use rspigot_protocol::status::{PingRequest, PongResponse, StatusRequest, StatusResponse};
use rspigot_protocol::types::{GameProfile as WireProfile, JsonText};
use rspigot_protocol::{
    Packet, PacketKind, Protocol, split_packet_id, write_packet, write_packet_with_id,
};
use std::future::Future;
use std::sync::Mutex;

use rspigot_proxy_core::{
    AdminCommands, ArgumentKind, BuiltinCommands, CommandArgument, CommandSpec, ConnectCause,
    ConnectOutcome, Invocation, Permissions, PlayerView, ProxyHooks, ServerRegistry, Verdict,
};
use rspigot_proxy_network::{LiveSettings, ProxySettings, Shared, TransferTarget, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

fn wire(kind: PacketKind) -> i32 {
    kind.id(Protocol::V26_3).unwrap()
}

const SECRET: &[u8] = b"forwarding-secret";
const BIG: usize = 4096;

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
        self.send_raw(&body).await;
    }

    async fn send_raw(&mut self, packet: &[u8]) {
        let mut out = Vec::new();
        self.encoder.encode_packet(packet, &mut out).unwrap();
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

    fn compress(&mut self, threshold: usize) {
        self.compress_level(threshold, 6);
    }

    fn compress_level(&mut self, threshold: usize, level: u32) {
        self.encoder
            .set_compression(Some(Compression { threshold, level }));
        self.decoder.set_compression(Some(threshold));
    }
}

fn settings(secret: &[u8]) -> ProxySettings {
    ProxySettings {
        online_mode: false,
        compression_threshold: Some(256),
        compression_level: 6,
        forwarding_secret: secret.to_vec(),
        login_timeout: Duration::from_secs(5),
        connect_timeout: Duration::from_secs(2),
        read_timeout: Duration::from_secs(30),
        proxy_protocol: false,
        max_connections: 4096,
        builtin_commands: BuiltinCommands::none(),
        live: LiveSettings {
            motd: "Hypolia".to_owned(),
            max_players: 50,
            login_ratelimit: Duration::ZERO,
            ..LiveSettings::default()
        },
    }
}

async fn start_proxy(backend: String, secret: &[u8]) -> String {
    start_proxy_with(&[backend], secret).await
}

async fn start_proxy_with(backends: &[String], secret: &[u8]) -> String {
    start_hooked(backends, secret, Recorder::default()).await.0
}

async fn start_hooked(
    backends: &[String],
    secret: &[u8],
    hooks: Recorder,
) -> (String, Arc<Shared<Offline, Recorder>>) {
    start_tuned(backends, secret, hooks, |_| {}).await
}

async fn start_tuned(
    backends: &[String],
    secret: &[u8],
    hooks: Recorder,
    tune: impl FnOnce(&mut ProxySettings),
) -> (String, Arc<Shared<Offline, Recorder>>) {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("rspigot_proxy_network=debug")
        .with_test_writer()
        .try_init();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let names: Vec<String> = (0..backends.len()).map(|i| format!("server-{i}")).collect();
    let servers = names
        .iter()
        .cloned()
        .zip(backends.iter().cloned())
        .collect();
    let registry = ServerRegistry::new(servers, names).unwrap();
    let mut tuned = settings(secret);
    tune(&mut tuned);
    let shared = Arc::new(Shared::new(tuned, registry, Offline, hooks).unwrap());
    tokio::spawn(serve(listener, Arc::clone(&shared)));
    (address, shared)
}

#[derive(Default)]
struct Recorder {
    invocations: Mutex<Vec<Invocation>>,
    connected: Mutex<Vec<(String, Option<String>)>>,
    initial: Mutex<Option<Verdict>>,
    pre_connect: Mutex<Option<Verdict>>,
    causes: Mutex<Vec<ConnectCause>>,
    kicked: Mutex<Option<Verdict>>,
}

impl ProxyHooks for Recorder {
    fn command(&self, _player: &PlayerView, invocation: Invocation) {
        self.invocations.lock().unwrap().push(invocation);
    }

    fn connected(&self, _player: &PlayerView, server: &str, previous: Option<&str>) {
        self.connected
            .lock()
            .unwrap()
            .push((server.to_owned(), previous.map(str::to_owned)));
    }

    fn initial_server(
        &self,
        _player: PlayerView,
        _candidates: Vec<String>,
    ) -> impl Future<Output = Verdict> + Send {
        let verdict = self
            .initial
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(Verdict::Allow);
        async move { verdict }
    }

    fn pre_connect(
        &self,
        _player: PlayerView,
        _target: String,
        cause: ConnectCause,
    ) -> impl Future<Output = Verdict> + Send {
        self.causes.lock().unwrap().push(cause);
        let verdict = self
            .pre_connect
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(Verdict::Allow);
        async move { verdict }
    }

    fn kicked(
        &self,
        _player: PlayerView,
        _server: String,
        _reason: String,
        _fallbacks: Vec<String>,
    ) -> impl Future<Output = Verdict> + Send {
        let verdict = self
            .kicked
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(Verdict::Allow);
        async move { verdict }
    }
}

async fn listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    (listener, address)
}

async fn login(proxy: &str, name: &str) -> Peer {
    let mut player = client(proxy, ClientIntent::Login).await;
    player
        .send(&ServerboundHello {
            name: name.to_owned(),
            profile_id: Uuid::nil(),
        })
        .await;
    player
}

async fn finish_login(player: &mut Peer, backend: &mut Peer, id: Uuid) {
    finish_login_with(player, backend, id, None).await;
}

async fn announce_compression(backend: &mut Peer, threshold: Option<i32>) {
    if let Some(threshold) = threshold {
        backend.send(&LoginCompression { threshold }).await;
        backend.compress_level(usize::try_from(threshold).unwrap(), 1);
    }
}

async fn finish_login_with(
    player: &mut Peer,
    backend: &mut Peer,
    id: Uuid,
    threshold: Option<i32>,
) {
    announce_compression(backend, threshold).await;
    backend
        .send(&LoginFinished {
            profile: WireProfile {
                id,
                name: "Steve".to_owned(),
                properties: Vec::new(),
            },
            session_id: Uuid::from_u128(9),
            options: 0,
        })
        .await;
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_COMPRESSION));
    let LoginCompression { threshold } = decode_exact(Protocol::V26_3, body).unwrap();
    player.compress(usize::try_from(threshold).unwrap());
    let packet = player.next().await;
    let (id, _) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_FINISHED));
    player.send(&LoginAcknowledged).await;
    let packet = backend.next().await;
    let (id, _) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::serverbound::LOGIN_ACKNOWLEDGED));
}

async fn expect_closed(peer: &mut Peer) {
    let mut chunk = [0u8; 64];
    let read = tokio::time::timeout(Duration::from_secs(5), peer.stream.read(&mut chunk))
        .await
        .expect("timed out");
    assert!(matches!(read, Ok(0) | Err(_)), "connection still open");
}

fn raw(id: i32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    VarInt(id).encode(Protocol::V26_3, &mut out);
    out.extend_from_slice(body);
    out
}

async fn client(proxy: &str, intent: ClientIntent) -> Peer {
    let mut peer = Peer::new(TcpStream::connect(proxy).await.unwrap());
    peer.send(&Intention {
        protocol_version: rspigot_data::PROTOCOL_VERSION,
        host: "play.example.com".to_owned(),
        port: 25565,
        intent,
    })
    .await;
    peer
}

async fn backend_accepts_forwarded_player(
    listener: &TcpListener,
) -> (Peer, rspigot_network::Forwarded) {
    backend_accepts_named(listener, "Steve").await
}

async fn backend_accepts_named(
    listener: &TcpListener,
    name: &str,
) -> (Peer, rspigot_network::Forwarded) {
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
    assert_eq!(answer.transaction_id, 7);
    let payload = answer.payload.expect("forwarding payload");
    match verify_velocity(SECRET, &payload, Protocol::V26_3) {
        Ok(forwarded) => (backend, forwarded),
        Err(error) => {
            backend
                .send(&LoginDisconnect {
                    reason: JsonText(format!("{{\"text\":\"{error}\"}}")),
                })
                .await;
            panic!("forwarding refused: {error}");
        }
    }
}

#[tokio::test]
async fn a_client_reaches_the_backend_with_its_forwarded_identity() {
    let backend_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let backend_address = backend_listener.local_addr().unwrap().to_string();
    let proxy = start_proxy(backend_address, SECRET).await;

    let mut player = client(&proxy, ClientIntent::Login).await;
    player
        .send(&ServerboundHello {
            name: "Steve".to_owned(),
            profile_id: Uuid::nil(),
        })
        .await;

    let (mut backend, forwarded) = backend_accepts_forwarded_player(&backend_listener).await;
    assert_eq!(forwarded.id, PlayerId::offline("Steve").0);
    assert_eq!(forwarded.name.as_deref(), Some("Steve"));
    assert!(forwarded.address.is_loopback());

    backend.send(&LoginCompression { threshold: 128 }).await;
    backend.compress(128);
    backend
        .send(&LoginFinished {
            profile: WireProfile {
                id: forwarded.id,
                name: "Steve".to_owned(),
                properties: Vec::new(),
            },
            session_id: Uuid::from_u128(9),
            options: 0,
        })
        .await;

    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_COMPRESSION));
    let LoginCompression { threshold } = decode_exact(Protocol::V26_3, body).unwrap();
    player.compress(usize::try_from(threshold).unwrap());

    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_FINISHED));
    let finished: LoginFinished = decode_exact(Protocol::V26_3, body).unwrap();
    assert_eq!(finished.profile.id, forwarded.id);

    player.send(&LoginAcknowledged).await;
    let packet = backend.next().await;
    let (id, _) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::serverbound::LOGIN_ACKNOWLEDGED));

    let mut big = Vec::new();
    write_packet_with_id(
        Protocol::V26_3,
        wire(ids::configuration::clientbound::CUSTOM_PAYLOAD),
        &vec![7u8; BIG],
        &mut big,
    );
    backend.send_raw(&big).await;
    assert_eq!(player.next().await, big);

    let mut small = Vec::new();
    write_packet_with_id(
        Protocol::V26_3,
        wire(ids::configuration::serverbound::CUSTOM_PAYLOAD),
        &vec![1u8; 3],
        &mut small,
    );
    player.send_raw(&small).await;
    player.send_raw(&big).await;
    assert_eq!(backend.next().await, small);
    assert_eq!(backend.next().await, big);
}

#[tokio::test]
async fn a_wrong_forwarding_secret_shows_the_backend_refusal() {
    let backend_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let backend_address = backend_listener.local_addr().unwrap().to_string();
    let proxy = start_proxy(backend_address, b"not-the-secret").await;

    let mut player = client(&proxy, ClientIntent::Login).await;
    player
        .send(&ServerboundHello {
            name: "Steve".to_owned(),
            profile_id: Uuid::nil(),
        })
        .await;

    let backend =
        tokio::spawn(async move { backend_accepts_forwarded_player(&backend_listener).await });
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_DISCONNECT));
    let LoginDisconnect { reason } = decode_exact(Protocol::V26_3, body).unwrap();
    assert!(reason.0.contains("signature"), "{}", reason.0);
    assert!(backend.await.is_err());
}

#[tokio::test]
async fn an_unreachable_backend_disconnects_the_client_with_a_reason() {
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = unused.local_addr().unwrap().to_string();
    drop(unused);
    let proxy = start_proxy(address, SECRET).await;

    let mut player = client(&proxy, ClientIntent::Login).await;
    player
        .send(&ServerboundHello {
            name: "Steve".to_owned(),
            profile_id: Uuid::nil(),
        })
        .await;
    let packet = player.next().await;
    let (id, _) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_DISCONNECT));
}

#[tokio::test]
async fn an_outdated_client_is_told_which_version_to_use() {
    let proxy = start_proxy("127.0.0.1:1".to_owned(), SECRET).await;
    let mut player = Peer::new(TcpStream::connect(&proxy).await.unwrap());
    player
        .send(&Intention {
            protocol_version: 700,
            host: "play.example.com".to_owned(),
            port: 25565,
            intent: ClientIntent::Login,
        })
        .await;
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_DISCONNECT));
    let LoginDisconnect { reason } = decode_exact(Protocol::V26_3, body).unwrap();
    assert!(reason.0.contains("multiplayer.disconnect.incompatible"));
}

#[tokio::test]
async fn the_server_list_ping_shows_the_motd_and_answers_the_ping() {
    let proxy = start_proxy("127.0.0.1:1".to_owned(), SECRET).await;
    let mut player = client(&proxy, ClientIntent::Status).await;
    player.send(&StatusRequest).await;
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(StatusResponse::KIND));
    let response: StatusResponse = decode_exact(Protocol::V26_3, body).unwrap();
    let value: serde_json::Value = serde_json::from_str(&response.json).unwrap();
    assert_eq!(value["description"]["text"], "Hypolia");
    assert_eq!(value["players"]["max"], 50);
    assert_eq!(value["players"]["online"], 0);

    player.send(&PingRequest { time: 42 }).await;
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(PongResponse::KIND));
    let pong: PongResponse = decode_exact(Protocol::V26_3, body).unwrap();
    assert_eq!(pong.time, 42);
}

#[tokio::test]
async fn a_dead_first_server_sends_the_player_to_the_next_try_server() {
    let (dead, dead_address) = listener().await;
    drop(dead);
    let (alive, alive_address) = listener().await;
    let proxy = start_proxy_with(&[dead_address, alive_address], SECRET).await;
    let mut player = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&alive).await;
    finish_login(&mut player, &mut backend, forwarded.id).await;
}

#[tokio::test]
async fn a_refusal_is_shown_without_trying_the_next_server() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let proxy = start_proxy_with(&[first_address, second_address], SECRET).await;
    let mut player = login(&proxy, "Steve").await;
    let (mut backend, _) = backend_accepts_forwarded_player(&first).await;
    backend
        .send(&LoginDisconnect {
            reason: JsonText("{\"text\":\"You are banned\"}".to_owned()),
        })
        .await;
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_DISCONNECT));
    let LoginDisconnect { reason } = decode_exact(Protocol::V26_3, body).unwrap();
    assert!(reason.0.contains("banned"));
    let next = tokio::time::timeout(Duration::from_millis(300), second.accept()).await;
    assert!(next.is_err(), "the proxy tried the next server");
}

#[tokio::test]
async fn the_same_account_cannot_join_twice() {
    let (backend_listener, address) = listener().await;
    let proxy = start_proxy(address, SECRET).await;
    let mut first = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&backend_listener).await;
    finish_login(&mut first, &mut backend, forwarded.id).await;

    let mut second = login(&proxy, "Steve").await;
    let packet = second.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_DISCONNECT));
    let LoginDisconnect { reason } = decode_exact(Protocol::V26_3, body).unwrap();
    assert!(reason.0.contains("already connected"));
}

#[tokio::test]
async fn the_ping_counts_the_players_connected_through_the_proxy() {
    let (backend_listener, address) = listener().await;
    let proxy = start_proxy(address, SECRET).await;
    let mut player = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&backend_listener).await;
    finish_login(&mut player, &mut backend, forwarded.id).await;

    let mut ping = client(&proxy, ClientIntent::Status).await;
    ping.send(&StatusRequest).await;
    let packet = ping.next().await;
    let (_, body) = split_packet_id(&packet).unwrap();
    let response: StatusResponse = decode_exact(Protocol::V26_3, body).unwrap();
    let value: serde_json::Value = serde_json::from_str(&response.json).unwrap();
    assert_eq!(value["players"]["online"], 1);
}

#[tokio::test]
async fn losing_the_backend_in_play_tells_the_player_and_closes() {
    let (backend_listener, address) = listener().await;
    let proxy = start_proxy(address, SECRET).await;
    let mut player = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&backend_listener).await;
    finish_login(&mut player, &mut backend, forwarded.id).await;

    let finish = raw(
        wire(ids::configuration::serverbound::FINISH_CONFIGURATION),
        &[],
    );
    player.send_raw(&finish).await;
    assert_eq!(backend.next().await, finish);
    drop(backend);

    let packet = player.next().await;
    let (id, _) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::play::clientbound::DISCONNECT));
    expect_closed(&mut player).await;
}

#[tokio::test]
async fn losing_the_backend_in_configuration_uses_the_configuration_disconnect() {
    let (backend_listener, address) = listener().await;
    let proxy = start_proxy(address, SECRET).await;
    let mut player = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&backend_listener).await;
    finish_login(&mut player, &mut backend, forwarded.id).await;
    drop(backend);

    let packet = player.next().await;
    let (id, _) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::configuration::clientbound::DISCONNECT));
}

#[tokio::test]
async fn a_kick_reaches_the_player_and_ends_the_session() {
    let (backend_listener, address) = listener().await;
    let proxy = start_proxy(address, SECRET).await;
    let mut player = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&backend_listener).await;
    finish_login(&mut player, &mut backend, forwarded.id).await;

    let kick = raw(
        wire(ids::configuration::clientbound::DISCONNECT),
        &[8, 0, 4, b'b', b'y', b'e', b'!'],
    );
    backend.send_raw(&kick).await;
    assert_eq!(player.next().await, kick);
    expect_closed(&mut player).await;

    let mut again = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&backend_listener).await;
    finish_login(&mut again, &mut backend, forwarded.id).await;
}

fn string_body(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    text.to_owned().encode(Protocol::V26_3, &mut out);
    out
}

fn id_of(packet: &[u8]) -> i32 {
    split_packet_id(packet).unwrap().0
}

struct InPlay {
    name: String,
    player: Peer,
    backend: Peer,
    information: Vec<u8>,
    brand: Vec<u8>,
    chat_session: Vec<u8>,
}

async fn join_and_play(proxy: &str, first: &TcpListener) -> InPlay {
    join_and_play_with(proxy, first, None).await
}

async fn join_and_play_with(
    proxy: &str,
    first: &TcpListener,
    backend_threshold: Option<i32>,
) -> InPlay {
    join_and_play_as(proxy, first, "Steve", backend_threshold).await
}

async fn join_and_play_as(
    proxy: &str,
    first: &TcpListener,
    name: &str,
    backend_threshold: Option<i32>,
) -> InPlay {
    let mut player = login(proxy, name).await;
    let (mut backend, forwarded) = backend_accepts_named(first, name).await;
    finish_login_with(&mut player, &mut backend, forwarded.id, backend_threshold).await;
    let information = raw(
        wire(ids::configuration::serverbound::CLIENT_INFORMATION),
        &[5, b'e', b'n', b'_', b'u', b's', 10],
    );
    let mut brand_body = string_body("minecraft:brand");
    brand_body.extend(string_body("vanilla"));
    let brand = raw(
        wire(ids::configuration::serverbound::CUSTOM_PAYLOAD),
        &brand_body,
    );
    let finish = raw(
        wire(ids::configuration::serverbound::FINISH_CONFIGURATION),
        &[],
    );
    let chat_session = raw(
        wire(ids::play::serverbound::CHAT_SESSION_UPDATE),
        &[1, 2, 3, 4],
    );
    for packet in [&information, &brand, &finish, &chat_session] {
        player.send_raw(packet).await;
        assert_eq!(&backend.next().await, packet);
    }
    let mut tab = Vec::new();
    write_packet(
        Protocol::V26_3,
        &PlayerInfoUpdate {
            actions: PlayerInfoActions(1),
            entries: vec![PlayerInfoEntry {
                profile_id: Uuid::from_u128(77),
                name: "Npc".to_owned(),
                properties: Vec::new(),
                chat_session: None,
                game_mode: GameMode::Survival,
                listed: true,
                latency: 0,
                display_name: None,
                list_order: 0,
                show_hat: true,
            }],
        },
        &mut tab,
    )
    .unwrap();
    backend.send_raw(&tab).await;
    assert_eq!(player.next().await, tab);
    InPlay {
        name: name.to_owned(),
        player,
        backend,
        information,
        brand,
        chat_session,
    }
}

async fn expect_moved(game: &mut InPlay, second: &TcpListener) -> Peer {
    expect_moved_with(game, second, true).await
}

async fn expect_moved_with(game: &mut InPlay, second: &TcpListener, notice: bool) -> Peer {
    expect_moved_on(game, second, notice, None).await
}

async fn expect_moved_on(
    game: &mut InPlay,
    second: &TcpListener,
    notice: bool,
    backend_threshold: Option<i32>,
) -> Peer {
    expect_moved_capturing(game, second, notice, backend_threshold)
        .await
        .0
}

async fn expect_moved_capturing(
    game: &mut InPlay,
    second: &TcpListener,
    notice: bool,
    backend_threshold: Option<i32>,
) -> (Peer, Vec<Vec<u8>>) {
    expect_moved_full(game, second, notice, backend_threshold, false).await
}

fn pack_pop() -> Vec<u8> {
    let mut out = Vec::new();
    write_packet_with_id(
        Protocol::V26_3,
        wire(ids::configuration::clientbound::RESOURCE_PACK_POP),
        &ResourcePackPop { id: None },
        &mut out,
    );
    out
}

async fn expect_moved_full(
    game: &mut InPlay,
    second: &TcpListener,
    notice: bool,
    backend_threshold: Option<i32>,
    pop: bool,
) -> (Peer, Vec<Vec<u8>>) {
    let (mut next, forwarded) = backend_accepts_named(second, &game.name).await;
    announce_compression(&mut next, backend_threshold).await;
    next.send(&LoginFinished {
        profile: WireProfile {
            id: forwarded.id,
            name: game.name.clone(),
            properties: Vec::new(),
        },
        session_id: Uuid::from_u128(10),
        options: 0,
    })
    .await;
    let mut seen = Vec::new();
    let mut packets = Vec::new();
    for _ in 0..(3 + usize::from(notice)) {
        let packet = game.player.next().await;
        seen.push(id_of(&packet));
        packets.push(packet);
    }
    if !notice {
        seen.insert(0, wire(ids::play::clientbound::SYSTEM_CHAT));
    }
    assert_eq!(
        seen,
        [
            wire(ids::play::clientbound::SYSTEM_CHAT),
            wire(ids::play::clientbound::PLAYER_INFO_REMOVE),
            wire(ids::play::clientbound::CLEAR_TITLES),
            wire(ids::play::clientbound::START_CONFIGURATION),
        ]
    );
    game.player
        .send_raw(&raw(
            wire(ids::play::serverbound::CONFIGURATION_ACKNOWLEDGED),
            &[],
        ))
        .await;
    assert_eq!(
        id_of(&next.next().await),
        wire(ids::login::serverbound::LOGIN_ACKNOWLEDGED)
    );
    assert_eq!(next.next().await, game.information);
    assert_eq!(next.next().await, game.brand);

    if pop {
        assert_eq!(game.player.next().await, pack_pop());
    }
    let registry = raw(
        wire(ids::configuration::clientbound::REGISTRY_DATA),
        &[1, 2, 3],
    );
    next.send_raw(&registry).await;
    assert_eq!(game.player.next().await, registry);
    let finish = raw(
        wire(ids::configuration::serverbound::FINISH_CONFIGURATION),
        &[],
    );
    game.player.send_raw(&finish).await;
    assert_eq!(next.next().await, finish);
    assert_eq!(next.next().await, game.chat_session);
    (next, packets)
}

#[tokio::test]
async fn a_kick_in_play_moves_the_player_to_the_next_server() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_kick = true,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;

    game.backend
        .send_raw(&raw(
            wire(ids::play::clientbound::DISCONNECT),
            &[8, 0, 4, b'b', b'y', b'e', b'!'],
        ))
        .await;
    let mut next = expect_moved(&mut game, &second).await;

    let chat = raw(
        wire(ids::play::serverbound::CHAT_COMMAND),
        &string_body("list"),
    );
    game.player.send_raw(&chat).await;
    assert_eq!(next.next().await, chat);
}

#[tokio::test]
async fn a_backend_lost_in_play_moves_the_player_to_the_next_server() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let proxy = start_proxy_with(&[first_address, second_address], SECRET).await;
    let mut game = join_and_play(&proxy, &first).await;
    game.backend.stream.shutdown().await.unwrap();
    let _next = expect_moved(&mut game, &second).await;
}

#[tokio::test]
async fn a_kick_with_no_live_fallback_reaches_the_player() {
    let (first, first_address) = listener().await;
    let (dead, dead_address) = listener().await;
    drop(dead);
    let (proxy, _shared) = start_tuned(
        &[first_address, dead_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_kick = true,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;

    let kick = raw(
        wire(ids::play::clientbound::DISCONNECT),
        &[8, 0, 4, b'b', b'y', b'e', b'!'],
    );
    game.backend.send_raw(&kick).await;
    assert_eq!(game.player.next().await, kick);
    expect_closed(&mut game.player).await;
}

fn spec(name: &str, permission: Option<&str>, arguments: Vec<CommandArgument>) -> CommandSpec {
    CommandSpec {
        name: name.to_owned(),
        aliases: Vec::new(),
        permission: permission.map(str::to_owned),
        arguments,
    }
}

fn steve() -> Uuid {
    PlayerId::offline("Steve").0
}

fn tree_packet(literals: &[&str]) -> Vec<u8> {
    let mut nodes = vec![CommandNode {
        kind: CommandNodeKind::Root,
        executable: false,
        restricted: false,
        children: (1..=literals.len() as i32).collect(),
        redirect: None,
    }];
    for name in literals {
        nodes.push(CommandNode {
            kind: CommandNodeKind::Literal {
                name: (*name).to_owned(),
            },
            executable: true,
            restricted: false,
            children: Vec::new(),
            redirect: None,
        });
    }
    let mut out = Vec::new();
    write_packet(
        Protocol::V26_3,
        &Commands {
            nodes,
            root_index: 0,
        },
        &mut out,
    )
    .unwrap();
    out
}

fn literals_of(packet: &[u8]) -> Vec<String> {
    let (id, body) = split_packet_id(packet).unwrap();
    assert_eq!(id, wire(ids::play::clientbound::COMMANDS));
    let tree: Commands = decode_exact(Protocol::V26_3, body).unwrap();
    tree.nodes[tree.root_index as usize]
        .children
        .iter()
        .filter_map(|child| match &tree.nodes[*child as usize].kind {
            CommandNodeKind::Literal { name } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_proxy_command_reaches_the_plugin_and_never_the_backend() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    shared.register_command(1, spec("hub", None, Vec::new()));
    let mut game = join_and_play(&proxy, &first).await;

    game.player
        .send_raw(&raw(
            wire(ids::play::serverbound::CHAT_COMMAND),
            &string_body("hub"),
        ))
        .await;
    let list = raw(
        wire(ids::play::serverbound::CHAT_COMMAND),
        &string_body("list"),
    );
    game.player.send_raw(&list).await;
    assert_eq!(game.backend.next().await, list);
    let invocations = shared.hooks().invocations.lock().unwrap().clone();
    assert_eq!(invocations.len(), 1);
    assert_eq!(invocations[0].command, "hub");
}

#[tokio::test]
async fn the_command_tree_shows_proxy_commands_the_player_may_use() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    shared.register_command(1, spec("hub", None, Vec::new()));
    shared.register_command(
        1,
        spec(
            "server",
            Some("proxy.command.server"),
            vec![CommandArgument {
                name: "server".to_owned(),
                kind: ArgumentKind::Server,
                optional: true,
                choices: Vec::new(),
            }],
        ),
    );
    let mut game = join_and_play(&proxy, &first).await;

    game.backend
        .send_raw(&tree_packet(&["gamemode", "hub"]))
        .await;
    assert_eq!(literals_of(&game.player.next().await), ["gamemode", "hub"]);

    shared.set_permissions(
        steve(),
        Permissions::new(["proxy.command.*".to_owned()], []),
    );
    assert_eq!(
        literals_of(&game.player.next().await),
        ["gamemode", "hub", "server"]
    );

    let mut request = Vec::new();
    VarInt(3).encode(Protocol::V26_3, &mut request);
    request.extend(string_body("/server se"));
    game.player
        .send_raw(&raw(
            wire(ids::play::serverbound::COMMAND_SUGGESTION),
            &request,
        ))
        .await;
    let packet = game.player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::play::clientbound::COMMAND_SUGGESTIONS));
    let suggestions: CommandSuggestions = decode_exact(Protocol::V26_3, body).unwrap();
    assert_eq!(suggestions.id, 3);
    assert_eq!(suggestions.start, 8);
    let texts: Vec<&str> = suggestions
        .suggestions
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(texts, ["server-0"]);
}

#[tokio::test]
async fn a_plugin_can_move_a_player_and_learns_the_outcome() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_hooked(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;

    assert_eq!(
        shared.connect(steve(), "server-0").await,
        ConnectOutcome::AlreadyThere
    );
    assert_eq!(
        shared.connect(steve(), "nowhere").await,
        ConnectOutcome::UnknownServer
    );
    let mover = Arc::clone(&shared);
    let outcome = tokio::spawn(async move { mover.connect(steve(), "server-1").await });
    let _next = expect_moved_with(&mut game, &second, false).await;
    assert_eq!(outcome.await.unwrap(), ConnectOutcome::Connected);
    let connected = shared.hooks().connected.lock().unwrap().clone();
    assert_eq!(
        connected,
        [
            ("server-0".to_owned(), None),
            ("server-1".to_owned(), Some("server-0".to_owned()))
        ]
    );
    assert_eq!(
        shared.player("Steve").unwrap().server.as_deref(),
        Some("server-1")
    );
}

#[tokio::test]
async fn plugins_send_messages_and_kick() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    shared.send_message(None, &rspigot_proxy_network::text::legacy("§aHello"));
    assert_eq!(
        id_of(&game.player.next().await),
        wire(ids::play::clientbound::SYSTEM_CHAT)
    );
    assert!(shared.kick(steve(), rspigot_proxy_network::text::legacy("§cBye")));
    assert_eq!(
        id_of(&game.player.next().await),
        wire(ids::play::clientbound::DISCONNECT)
    );
    expect_closed(&mut game.player).await;
}

#[tokio::test]
async fn a_pre_connect_deny_refuses_the_login_with_its_message() {
    let (_first, first_address) = listener().await;
    let hooks = Recorder::default();
    *hooks.pre_connect.lock().unwrap() = Some(Verdict::Deny("§cMaintenance".to_owned()));
    let (proxy, _shared) = start_hooked(&[first_address], SECRET, hooks).await;
    let mut player = login(&proxy, "Steve").await;
    let packet = player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_DISCONNECT));
    let LoginDisconnect { reason } = decode_exact(Protocol::V26_3, body).unwrap();
    assert!(reason.0.contains("Maintenance"));
}

#[tokio::test]
async fn the_initial_server_hook_picks_where_the_player_lands() {
    let (_first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let hooks = Recorder::default();
    *hooks.initial.lock().unwrap() = Some(Verdict::Redirect {
        server: "server-1".to_owned(),
        message: None,
    });
    let (proxy, _shared) = start_hooked(&[first_address, second_address], SECRET, hooks).await;
    let mut player = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&second).await;
    finish_login(&mut player, &mut backend, forwarded.id).await;
}

#[tokio::test]
async fn a_kicked_hook_can_refuse_the_fallback() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let hooks = Recorder::default();
    *hooks.kicked.lock().unwrap() = Some(Verdict::Deny("§cBanned".to_owned()));
    let (proxy, _shared) = start_hooked(&[first_address, second_address], SECRET, hooks).await;
    let mut game = join_and_play(&proxy, &first).await;
    game.backend
        .send_raw(&raw(
            wire(ids::play::clientbound::DISCONNECT),
            &[8, 0, 1, b'x'],
        ))
        .await;
    assert_eq!(
        id_of(&game.player.next().await),
        wire(ids::play::clientbound::DISCONNECT)
    );
    expect_closed(&mut game.player).await;
    let next = tokio::time::timeout(Duration::from_millis(300), second.accept()).await;
    assert!(next.is_err(), "the proxy moved the player anyway");
}

#[tokio::test]
async fn the_metrics_count_logins_kicks_and_switches() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_kick = true,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    game.backend
        .send_raw(&raw(
            wire(ids::play::clientbound::DISCONNECT),
            &[8, 0, 1, b'x'],
        ))
        .await;
    let _next = expect_moved(&mut game, &second).await;

    let text = shared.render_metrics();
    assert!(text.contains("rspigot_proxy_logins_total 1\n"), "{text}");
    assert!(text.contains("rspigot_proxy_kicks_total 1\n"), "{text}");
    assert!(text.contains("rspigot_proxy_switches_total 1\n"), "{text}");
    assert!(text.contains("rspigot_proxy_players 1\n"), "{text}");
    assert!(
        text.contains("rspigot_proxy_server_players{server=\"server-1\"} 1\n"),
        "{text}"
    );
}

#[tokio::test]
async fn a_shutdown_warns_the_players_and_refuses_new_logins() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    assert_eq!(shared.begin_shutdown("§eRestarting"), 1);
    assert_eq!(
        id_of(&game.player.next().await),
        wire(ids::play::clientbound::DISCONNECT)
    );
    expect_closed(&mut game.player).await;
    for _ in 0..100 {
        if shared.online() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(shared.online(), 0);

    let mut late = login(&proxy, "Alex").await;
    let packet = late.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::login::clientbound::LOGIN_DISCONNECT));
    let LoginDisconnect { reason } = decode_exact(Protocol::V26_3, body).unwrap();
    assert!(reason.0.contains("restarting"));
    assert!(
        shared
            .render_metrics()
            .contains("rspigot_proxy_shutting_down 1\n")
    );
}

fn chunk_packet() -> Vec<u8> {
    let mut body = Vec::with_capacity(40_000);
    for index in 0..40_000usize {
        body.push((index * 7 % 251) as u8);
    }
    raw(wire(ids::play::clientbound::LEVEL_CHUNK_WITH_LIGHT), &body)
}

fn metric(text: &str, name: &str) -> u64 {
    text.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))
        .unwrap_or_else(|| panic!("missing {name}: {text}"))
        .parse()
        .unwrap()
}

async fn start_first(first_address: String) -> (String, Arc<Shared<Offline, Recorder>>) {
    start_hooked(&[first_address], SECRET, Recorder::default()).await
}

#[tokio::test]
async fn equal_thresholds_relay_a_chunk_without_deflating() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_first(first_address).await;
    let mut game = join_and_play_with(&proxy, &first, Some(256)).await;

    let chunk = chunk_packet();
    game.backend.send_raw(&chunk).await;
    assert_eq!(game.player.next().await, chunk);

    let text = shared.render_metrics();
    assert_eq!(
        metric(&text, "rspigot_proxy_bytes_deflated_total"),
        0,
        "{text}"
    );
    assert!(
        metric(&text, "rspigot_proxy_frames_passthrough_total") >= 1,
        "{text}"
    );
}

#[tokio::test]
async fn different_thresholds_recompress_a_chunk_for_the_client() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_first(first_address).await;
    let mut game = join_and_play_with(&proxy, &first, Some(128)).await;

    let chunk = chunk_packet();
    game.backend.send_raw(&chunk).await;
    assert_eq!(game.player.next().await, chunk);

    let text = shared.render_metrics();
    assert!(
        metric(&text, "rspigot_proxy_bytes_deflated_total") >= 40_000,
        "{text}"
    );
    assert_eq!(
        metric(&text, "rspigot_proxy_frames_passthrough_total"),
        0,
        "{text}"
    );
}

#[tokio::test]
async fn equal_thresholds_still_rewrite_the_tree_track_the_tab_list_and_handle_kicks() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_kick = true,
    )
    .await;
    shared.register_command(1, spec("hub", None, Vec::new()));
    let mut game = join_and_play_with(&proxy, &first, Some(256)).await;

    game.backend.send_raw(&tree_packet(&["gamemode"])).await;
    assert_eq!(literals_of(&game.player.next().await), ["gamemode", "hub"]);

    let mut tab = Vec::new();
    write_packet(
        Protocol::V26_3,
        &PlayerInfoUpdate {
            actions: PlayerInfoActions(1),
            entries: vec![PlayerInfoEntry {
                profile_id: Uuid::from_u128(78),
                name: "Bot".to_owned(),
                properties: Vec::new(),
                chat_session: None,
                game_mode: GameMode::Survival,
                listed: true,
                latency: 0,
                display_name: None,
                list_order: 0,
                show_hat: true,
            }],
        },
        &mut tab,
    )
    .unwrap();
    game.backend.send_raw(&tab).await;
    assert_eq!(game.player.next().await, tab);

    game.backend
        .send_raw(&raw(
            wire(ids::play::clientbound::DISCONNECT),
            &[8, 0, 4, b'b', b'y', b'e', b'!'],
        ))
        .await;
    let (_next, seen) = expect_moved_capturing(&mut game, &second, true, None).await;
    let remove = seen
        .iter()
        .find(|packet| id_of(packet) == wire(ids::play::clientbound::PLAYER_INFO_REMOVE))
        .unwrap();
    let (_, body) = split_packet_id(remove).unwrap();
    let PlayerInfoRemove { profile_ids } = decode_exact(Protocol::V26_3, body).unwrap();
    assert_eq!(profile_ids, [Uuid::from_u128(77), Uuid::from_u128(78)]);
}

#[tokio::test]
async fn a_switch_to_a_backend_with_another_threshold_recomputes_the_passthrough() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_kick = true,
    )
    .await;
    let mut game = join_and_play_with(&proxy, &first, Some(256)).await;

    let chunk = chunk_packet();
    game.backend.send_raw(&chunk).await;
    assert_eq!(game.player.next().await, chunk);
    let text = shared.render_metrics();
    assert_eq!(
        metric(&text, "rspigot_proxy_bytes_deflated_total"),
        0,
        "{text}"
    );

    game.backend
        .send_raw(&raw(
            wire(ids::play::clientbound::DISCONNECT),
            &[8, 0, 1, b'x'],
        ))
        .await;
    let mut next = expect_moved_on(&mut game, &second, true, Some(128)).await;
    let finish = raw(
        wire(ids::configuration::clientbound::FINISH_CONFIGURATION),
        &[],
    );
    next.send_raw(&finish).await;
    assert_eq!(game.player.next().await, finish);

    next.send_raw(&chunk).await;
    assert_eq!(game.player.next().await, chunk);
    let text = shared.render_metrics();
    assert!(
        metric(&text, "rspigot_proxy_bytes_deflated_total") >= 40_000,
        "{text}"
    );
}

fn kick_packet() -> Vec<u8> {
    raw(
        wire(ids::play::clientbound::DISCONNECT),
        &[8, 0, 4, b'b', b'y', b'e', b'!'],
    )
}

async fn expect_no_login(second: &TcpListener) {
    let next = tokio::time::timeout(Duration::from_millis(400), second.accept()).await;
    assert!(next.is_err(), "the proxy moved the player");
}

#[tokio::test]
async fn a_kick_is_forwarded_and_closes_when_failover_on_kick_is_off() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_kick = false,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    let kick = kick_packet();
    game.backend.send_raw(&kick).await;
    assert_eq!(game.player.next().await, kick);
    expect_closed(&mut game.player).await;
    expect_no_login(&second).await;
}

#[tokio::test]
async fn a_kick_moves_the_player_when_failover_on_kick_is_on() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_kick = true,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    game.backend.send_raw(&kick_packet()).await;
    let _next = expect_moved(&mut game, &second).await;
}

#[tokio::test]
async fn a_kicked_hook_redirect_moves_the_player_even_without_failover_on_kick() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let hooks = Recorder::default();
    *hooks.kicked.lock().unwrap() = Some(Verdict::Redirect {
        server: "server-1".to_owned(),
        message: None,
    });
    let (proxy, _shared) = start_hooked(&[first_address, second_address], SECRET, hooks).await;
    let mut game = join_and_play(&proxy, &first).await;
    game.backend.send_raw(&kick_packet()).await;
    let _next = expect_moved(&mut game, &second).await;
}

#[tokio::test]
async fn a_backend_cut_in_play_tells_the_player_when_failover_on_disconnect_is_off() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_unexpected_disconnect = false,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    game.backend.stream.shutdown().await.unwrap();
    let packet = game.player.next().await;
    assert_eq!(id_of(&packet), wire(ids::play::clientbound::DISCONNECT));
    assert!(
        String::from_utf8_lossy(&packet).contains("went down"),
        "{packet:?}"
    );
    expect_closed(&mut game.player).await;
    expect_no_login(&second).await;
}

async fn in_configuration(proxy: &str, first: &TcpListener) -> (Peer, Peer, Vec<u8>, Vec<u8>) {
    let mut player = login(proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(first).await;
    finish_login(&mut player, &mut backend, forwarded.id).await;
    let information = raw(
        wire(ids::configuration::serverbound::CLIENT_INFORMATION),
        &[5, b'e', b'n', b'_', b'u', b's', 10],
    );
    let mut brand_body = string_body("minecraft:brand");
    brand_body.extend(string_body("vanilla"));
    let brand = raw(
        wire(ids::configuration::serverbound::CUSTOM_PAYLOAD),
        &brand_body,
    );
    for packet in [&information, &brand] {
        player.send_raw(packet).await;
        assert_eq!(&backend.next().await, packet);
    }
    (player, backend, information, brand)
}

#[tokio::test]
async fn a_backend_cut_before_any_configuration_packet_moves_the_player_to_the_next_server() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let proxy = start_proxy_with(&[first_address, second_address], SECRET).await;
    let (mut player, backend, information, brand) = in_configuration(&proxy, &first).await;
    drop(backend);

    let (mut next, forwarded) = backend_accepts_forwarded_player(&second).await;
    next.send(&LoginFinished {
        profile: WireProfile {
            id: forwarded.id,
            name: "Steve".to_owned(),
            properties: Vec::new(),
        },
        session_id: Uuid::from_u128(10),
        options: 0,
    })
    .await;
    assert_eq!(
        id_of(&next.next().await),
        wire(ids::login::serverbound::LOGIN_ACKNOWLEDGED)
    );
    assert_eq!(next.next().await, information);
    assert_eq!(next.next().await, brand);
    let registry = raw(
        wire(ids::configuration::clientbound::REGISTRY_DATA),
        &[1, 2, 3],
    );
    next.send_raw(&registry).await;
    assert_eq!(player.next().await, registry);
}

#[tokio::test]
async fn a_backend_cut_after_a_configuration_packet_reached_the_client_disconnects_it() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let proxy = start_proxy_with(&[first_address, second_address], SECRET).await;
    let (mut player, mut backend, _, _) = in_configuration(&proxy, &first).await;
    let registry = raw(
        wire(ids::configuration::clientbound::REGISTRY_DATA),
        &[1, 2, 3],
    );
    backend.send_raw(&registry).await;
    assert_eq!(player.next().await, registry);
    drop(backend);
    assert_eq!(
        id_of(&player.next().await),
        wire(ids::configuration::clientbound::DISCONNECT)
    );
    expect_closed(&mut player).await;
    expect_no_login(&second).await;
}

fn quick(settings: &mut ProxySettings) {
    settings.read_timeout = Duration::from_millis(500);
}

async fn wait_until_empty(shared: &Shared<Offline, Recorder>) {
    let started = std::time::Instant::now();
    while !shared
        .render_metrics()
        .contains("rspigot_proxy_players 0\n")
    {
        assert!(started.elapsed() < Duration::from_secs(5), "session stuck");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn a_silent_backend_moves_the_player_after_the_read_timeout() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        quick,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    let chat = raw(
        wire(ids::play::serverbound::CHAT_COMMAND),
        &string_body("list"),
    );
    for _ in 0..3 {
        game.player.send_raw(&chat).await;
        assert_eq!(game.backend.next().await, chat);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let _next = expect_moved(&mut game, &second).await;
}

#[tokio::test]
async fn a_silent_client_is_closed_after_the_read_timeout_and_can_log_in_again() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_tuned(&[first_address], SECRET, Recorder::default(), quick).await;
    let mut game = join_and_play(&proxy, &first).await;
    expect_closed(&mut game.player).await;
    wait_until_empty(&shared).await;
    assert_eq!(
        metric(
            &shared.render_metrics(),
            "rspigot_proxy_read_timeouts_total"
        ),
        1
    );
    let mut again = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&first).await;
    finish_login(&mut again, &mut backend, forwarded.id).await;
}

fn noise_packet() -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut body = Vec::with_capacity(16_000);
    for _ in 0..16_000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        body.push((state >> 24) as u8);
    }
    raw(wire(ids::play::clientbound::LEVEL_CHUNK_WITH_LIGHT), &body)
}

#[tokio::test]
async fn a_client_that_stops_reading_is_dropped_within_a_bounded_time() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_tuned(&[first_address], SECRET, Recorder::default(), quick).await;
    let game = join_and_play(&proxy, &first).await;
    let InPlay {
        player,
        mut backend,
        ..
    } = game;
    let flood = tokio::spawn(async move {
        let packet = noise_packet();
        for _ in 0..4_000 {
            if backend
                .stream
                .write_all(&{
                    let mut out = Vec::new();
                    backend.encoder.encode_packet(&packet, &mut out).unwrap();
                    out
                })
                .await
                .is_err()
            {
                break;
            }
        }
    });
    wait_until_empty(&shared).await;
    assert_eq!(
        metric(
            &shared.render_metrics(),
            "rspigot_proxy_read_timeouts_total"
        ),
        1
    );
    drop(player);
    flood.abort();
    let mut again = login(&proxy, "Steve").await;
    let (mut backend, forwarded) = backend_accepts_forwarded_player(&first).await;
    finish_login(&mut again, &mut backend, forwarded.id).await;
}

#[tokio::test]
async fn a_resource_pack_pushed_in_play_is_popped_in_configuration_on_switch() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_kick = true,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    let push = raw(wire(ids::play::clientbound::RESOURCE_PACK_PUSH), &[1, 2, 3]);
    game.backend.send_raw(&push).await;
    assert_eq!(game.player.next().await, push);
    game.backend.send_raw(&kick_packet()).await;
    let _ = expect_moved_full(&mut game, &second, true, None, true).await;
}

#[tokio::test]
async fn without_a_resource_pack_push_the_switch_sends_no_pop() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_kick = true,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    game.backend.send_raw(&kick_packet()).await;
    let _ = expect_moved_full(&mut game, &second, true, None, false).await;
}

fn builtin_all(settings: &mut ProxySettings) {
    settings.builtin_commands = BuiltinCommands::all();
}

async fn chat_text(peer: &mut Peer) -> String {
    let packet = peer.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::play::clientbound::SYSTEM_CHAT));
    let chat: SystemChat = decode_exact(Protocol::V26_3, body).unwrap();
    rspigot_proxy_network::text::to_legacy(&chat.content)
}

fn command_line(line: &str) -> Vec<u8> {
    raw(
        wire(ids::play::serverbound::CHAT_COMMAND),
        &string_body(line),
    )
}

async fn expect_backend_sees(game: &mut InPlay, line: &str) {
    let probe = command_line(line);
    game.player.send_raw(&probe).await;
    assert_eq!(game.backend.next().await, probe);
}

fn allow(shared: &Shared<Offline, Recorder>, nodes: &[&str]) {
    shared.set_permissions(
        steve(),
        Permissions::new(nodes.iter().map(|node| (*node).to_owned()), []),
    );
}

#[tokio::test]
async fn the_server_command_lists_moves_and_reports_unknown_servers_without_reaching_the_backend() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        builtin_all,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;

    game.player.send_raw(&command_line("server")).await;
    assert_eq!(
        chat_text(&mut game.player).await,
        "You are connected to server-0. Servers: server-0, server-1"
    );
    game.player.send_raw(&command_line("server nope")).await;
    assert_eq!(chat_text(&mut game.player).await, "Unknown server: nope");
    game.player.send_raw(&command_line("server server-0")).await;
    assert_eq!(
        chat_text(&mut game.player).await,
        "You are already connected to server-0."
    );
    expect_backend_sees(&mut game, "list").await;

    game.player.send_raw(&command_line("server server-1")).await;
    let _next = expect_moved_with(&mut game, &second, false).await;
}

#[tokio::test]
async fn glist_goes_to_the_backend_without_permission_and_answers_with_it() {
    let (first, first_address) = listener().await;
    let (proxy, shared) =
        start_tuned(&[first_address], SECRET, Recorder::default(), builtin_all).await;
    let mut game = join_and_play(&proxy, &first).await;

    expect_backend_sees(&mut game, "glist").await;
    allow(&shared, &["rspigot.command.glist"]);
    game.player.send_raw(&command_line("glist")).await;
    assert_eq!(
        chat_text(&mut game.player).await,
        "[server-0] (1): Steve\nTotal players online: 1"
    );
    expect_backend_sees(&mut game, "list").await;
}

#[tokio::test]
async fn send_without_permission_goes_to_the_backend() {
    let (first, first_address) = listener().await;
    let (_second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        builtin_all,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;

    expect_backend_sees(&mut game, "send Steve server-1").await;
}

struct Pair {
    steve: InPlay,
    alex: InPlay,
    alex_backend: Peer,
    second: TcpListener,
    shared: Arc<Shared<Offline, Recorder>>,
}

async fn send_pair() -> Pair {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        builtin_all,
    )
    .await;
    let steve = join_and_play(&proxy, &first).await;
    let mut alex = join_and_play_as(&proxy, &first, "Alex", None).await;
    allow(&shared, &["rspigot.command.send"]);
    alex.player.send_raw(&command_line("server server-1")).await;
    let alex_backend = expect_moved_with(&mut alex, &second, false).await;
    Pair {
        steve,
        alex,
        alex_backend,
        second,
        shared,
    }
}

async fn send_moves_only_steve(line: &str, count: usize) {
    let Pair {
        mut steve,
        alex: _alex,
        alex_backend: _alex_backend,
        second,
        shared,
    } = send_pair().await;
    steve.player.send_raw(&command_line(line)).await;
    assert_eq!(
        chat_text(&mut steve.player).await,
        format!("Sending {count} player(s) to server-1.")
    );
    let _next = expect_moved_with(&mut steve, &second, false).await;
    assert_eq!(
        shared.player("Steve").unwrap().server.as_deref(),
        Some("server-1")
    );
    assert_eq!(
        shared.player("Alex").unwrap().server.as_deref(),
        Some("server-1")
    );
}

#[tokio::test]
async fn send_moves_a_named_player_case_insensitively_and_only_that_player() {
    send_moves_only_steve("send STEVE server-1", 1).await;
}

#[tokio::test]
async fn send_all_targets_every_connected_player() {
    send_moves_only_steve("send all server-1", 2).await;
}

#[tokio::test]
async fn send_current_excludes_players_on_other_servers() {
    send_moves_only_steve("send current server-1", 1).await;
}

#[tokio::test]
async fn send_leaves_a_player_still_in_configuration_untouched() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        builtin_all,
    )
    .await;
    let mut steve = join_and_play(&proxy, &first).await;
    allow(&shared, &["rspigot.command.send"]);
    let mut alex = login(&proxy, "Alex").await;
    let (mut backend, forwarded) = backend_accepts_named(&first, "Alex").await;
    finish_login(&mut alex, &mut backend, forwarded.id).await;

    steve
        .player
        .send_raw(&command_line("send all server-1"))
        .await;
    assert_eq!(
        chat_text(&mut steve.player).await,
        "Sending 2 player(s) to server-1."
    );
    let _next = expect_moved_with(&mut steve, &second, false).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(300), alex.next())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn send_reports_unknown_players_unknown_servers_and_usage() {
    let (first, first_address) = listener().await;
    let (proxy, shared) =
        start_tuned(&[first_address], SECRET, Recorder::default(), builtin_all).await;
    let mut game = join_and_play(&proxy, &first).await;
    allow(&shared, &["rspigot.command.send"]);

    game.player
        .send_raw(&command_line("send Alex server-0"))
        .await;
    assert_eq!(chat_text(&mut game.player).await, "Unknown player: Alex");
    game.player.send_raw(&command_line("send all nope")).await;
    assert_eq!(chat_text(&mut game.player).await, "Unknown server: nope");
    game.player.send_raw(&command_line("send all")).await;
    assert_eq!(
        chat_text(&mut game.player).await,
        "Usage: /send <player|all|current> <server>"
    );
}

#[tokio::test]
async fn a_disabled_builtin_command_goes_to_the_backend_and_is_not_in_the_tree() {
    let (first, first_address) = listener().await;
    let (proxy, _shared) = start_tuned(&[first_address], SECRET, Recorder::default(), |settings| {
        settings.builtin_commands = BuiltinCommands {
            server: false,
            glist: true,
            send: true,
        };
    })
    .await;
    let mut game = join_and_play(&proxy, &first).await;

    expect_backend_sees(&mut game, "server").await;
    game.backend.send_raw(&tree_packet(&["gamemode"])).await;
    assert_eq!(literals_of(&game.player.next().await), ["gamemode"]);
}

#[tokio::test]
async fn a_plugin_command_named_server_replaces_the_builtin() {
    let (first, first_address) = listener().await;
    let (proxy, shared) =
        start_tuned(&[first_address], SECRET, Recorder::default(), builtin_all).await;
    shared.register_command(1, spec("server", None, Vec::new()));
    let mut game = join_and_play(&proxy, &first).await;

    game.player.send_raw(&command_line("server")).await;
    expect_backend_sees(&mut game, "list").await;
    let invocations = shared.hooks().invocations.lock().unwrap().clone();
    assert_eq!(invocations.len(), 1);
    assert_eq!(invocations[0].command, "server");
    assert_eq!(invocations[0].owner, 1);
}

fn utf_args(parts: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(&(part.len() as u16).to_be_bytes());
        out.extend_from_slice(part.as_bytes());
    }
    out
}

fn bungee_from_backend(channel: &str, parts: &[&str]) -> Vec<u8> {
    let mut body = string_body(channel);
    body.extend(utf_args(parts));
    raw(wire(ids::play::clientbound::CUSTOM_PAYLOAD), &body)
}

fn bungee_to_backend(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut body = string_body(channel);
    body.extend_from_slice(data);
    raw(wire(ids::play::serverbound::CUSTOM_PAYLOAD), &body)
}

async fn assert_player_sees_next(game: &mut InPlay) {
    let sentinel = noise_packet();
    game.backend.send_raw(&sentinel).await;
    assert_eq!(game.player.next().await, sentinel);
}

#[tokio::test]
async fn a_bungee_connect_moves_the_player_through_the_switch_path_and_never_reaches_the_client() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_hooked(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;

    game.backend
        .send_raw(&bungee_from_backend(
            "bungeecord:main",
            &["Connect", "server-1"],
        ))
        .await;
    let _next = expect_moved_with(&mut game, &second, false).await;
    assert_eq!(
        shared.player("Steve").unwrap().server.as_deref(),
        Some("server-1")
    );
}

#[tokio::test]
async fn a_bungee_connect_runs_the_pre_connect_hook_and_a_denial_keeps_the_player() {
    let (first, first_address) = listener().await;
    let (_second, second_address) = listener().await;
    let (proxy, shared) = start_hooked(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    *shared.hooks().pre_connect.lock().unwrap() = Some(Verdict::Deny("no".to_owned()));

    game.backend
        .send_raw(&bungee_from_backend(
            "bungeecord:main",
            &["Connect", "server-1"],
        ))
        .await;
    assert_eq!(
        id_of(&game.player.next().await),
        wire(ids::play::clientbound::SYSTEM_CHAT)
    );
    assert_eq!(
        shared.player("Steve").unwrap().server.as_deref(),
        Some("server-0")
    );
}

#[tokio::test]
async fn a_bungee_connect_to_an_unknown_server_leaves_the_player_where_they_are() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    game.backend
        .send_raw(&bungee_from_backend(
            "bungeecord:main",
            &["Connect", "nowhere"],
        ))
        .await;
    assert_player_sees_next(&mut game).await;
    assert_eq!(
        shared.player("Steve").unwrap().server.as_deref(),
        Some("server-0")
    );
}

#[tokio::test]
async fn bungee_queries_are_answered_to_the_asking_backend_on_the_same_channel() {
    let (first, first_address) = listener().await;
    let (proxy, _shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    game.backend
        .send_raw(&bungee_from_backend("bungeecord:main", &["GetServer"]))
        .await;
    assert_eq!(
        game.backend.next().await,
        bungee_to_backend("bungeecord:main", &utf_args(&["GetServer", "server-0"]))
    );
    game.backend
        .send_raw(&bungee_from_backend(
            "bungeecord:main",
            &["PlayerList", "ALL"],
        ))
        .await;
    assert_eq!(
        game.backend.next().await,
        bungee_to_backend(
            "bungeecord:main",
            &utf_args(&["PlayerList", "ALL", "Steve"])
        )
    );
    assert_player_sees_next(&mut game).await;
}

#[tokio::test]
async fn the_legacy_bungeecord_channel_is_consumed_and_answered_on_itself() {
    let (first, first_address) = listener().await;
    let (proxy, _shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    game.backend
        .send_raw(&bungee_from_backend("BungeeCord", &["GetServers"]))
        .await;
    assert_eq!(
        game.backend.next().await,
        bungee_to_backend("BungeeCord", &utf_args(&["GetServers", "server-0"]))
    );
    assert_player_sees_next(&mut game).await;
}

#[tokio::test]
async fn bungee_message_and_kick_player_act_on_the_named_player() {
    let (first, first_address) = listener().await;
    let (proxy, _shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    game.backend
        .send_raw(&bungee_from_backend(
            "bungeecord:main",
            &["Message", "Steve", "§ahello"],
        ))
        .await;
    assert_eq!(
        id_of(&game.player.next().await),
        wire(ids::play::clientbound::SYSTEM_CHAT)
    );
    game.backend
        .send_raw(&bungee_from_backend(
            "bungeecord:main",
            &["KickPlayer", "Steve", "bye"],
        ))
        .await;
    assert_eq!(
        id_of(&game.player.next().await),
        wire(ids::play::clientbound::DISCONNECT)
    );
}

#[tokio::test]
async fn an_unknown_bungee_subchannel_is_ignored_and_not_forwarded() {
    let (first, first_address) = listener().await;
    let (proxy, _shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    game.backend
        .send_raw(&bungee_from_backend("bungeecord:main", &["Nope"]))
        .await;
    assert_player_sees_next(&mut game).await;
}

#[tokio::test]
async fn a_plugin_message_of_another_channel_still_reaches_the_client() {
    let (first, first_address) = listener().await;
    let (proxy, _shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    let other = bungee_from_backend("minecraft:other", &["x"]);
    game.backend.send_raw(&other).await;
    assert_eq!(game.player.next().await, other);
}

#[tokio::test]
async fn a_client_message_on_the_bungee_channels_never_reaches_the_backend() {
    let (first, first_address) = listener().await;
    let (proxy, _shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    for channel in ["bungeecord:main", "BungeeCord"] {
        game.player
            .send_raw(&bungee_to_backend(
                channel,
                &utf_args(&["Connect", "server-0"]),
            ))
            .await;
    }
    let sentinel = raw(wire(ids::play::serverbound::CHAT_SESSION_UPDATE), &[9, 9]);
    game.player.send_raw(&sentinel).await;
    assert_eq!(game.backend.next().await, sentinel);
}

fn forward_from_backend(subchannel: &str, target: &str, payload: &[u8]) -> Vec<u8> {
    let mut body = string_body("bungeecord:main");
    body.extend(utf_args(&[subchannel, target, "chat"]));
    body.extend_from_slice(&(payload.len() as i16).to_be_bytes());
    body.extend_from_slice(payload);
    raw(wire(ids::play::clientbound::CUSTOM_PAYLOAD), &body)
}

fn forwarded_to_backend(payload: &[u8]) -> Vec<u8> {
    let mut data = utf_args(&["chat"]);
    data.extend_from_slice(&(payload.len() as i16).to_be_bytes());
    data.extend_from_slice(payload);
    bungee_to_backend("bungeecord:main", &data)
}

async fn answered(game: &mut InPlay) {
    game.backend
        .send_raw(&bungee_from_backend("bungeecord:main", &["GetServer"]))
        .await;
    let reply = game.backend.next().await;
    assert_eq!(
        reply,
        bungee_to_backend("bungeecord:main", &utf_args(&["GetServer", "server-0"]))
    );
}

#[tokio::test]
async fn ip_replies_carry_the_real_client_port() {
    let (first, first_address) = listener().await;
    let (proxy, _shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;
    let port = game.player.stream.local_addr().unwrap().port();

    game.backend
        .send_raw(&bungee_from_backend("bungeecord:main", &["IP"]))
        .await;
    let mut data = utf_args(&["IP", "127.0.0.1"]);
    data.extend_from_slice(&i32::from(port).to_be_bytes());
    assert_eq!(
        game.backend.next().await,
        bungee_to_backend("bungeecord:main", &data)
    );
}

#[tokio::test]
async fn forward_reaches_other_servers_live_and_never_the_senders_own() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_hooked(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
    )
    .await;
    let mut alex = join_and_play_as(&proxy, &first, "Alex", None).await;
    let mut second_player = join_and_play(&proxy, &first).await;
    let mover = Arc::clone(&shared);
    tokio::spawn(async move { mover.connect(steve(), "server-1").await });
    let mut elsewhere = expect_moved_with(&mut second_player, &second, false).await;

    for (target, payload) in [("ONLINE", b"a"), ("ALL", b"b"), ("server-1", b"c")] {
        alex.backend
            .send_raw(&forward_from_backend("Forward", target, payload))
            .await;
        assert_eq!(elsewhere.next().await, forwarded_to_backend(payload));
    }
    answered(&mut alex).await;
}

#[tokio::test]
async fn forward_to_player_reaches_the_target_backend_only() {
    let (first, first_address) = listener().await;
    let (proxy, _shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut alex = join_and_play_as(&proxy, &first, "Alex", None).await;
    let mut second_player = join_and_play(&proxy, &first).await;

    alex.backend
        .send_raw(&forward_from_backend("ForwardToPlayer", "Steve", b"psst"))
        .await;
    assert_eq!(
        second_player.backend.next().await,
        forwarded_to_backend(b"psst")
    );
    answered(&mut alex).await;
}

#[tokio::test]
async fn a_forward_to_an_empty_server_is_delivered_when_a_player_arrives_but_online_is_not_queued()
{
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_hooked(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
    )
    .await;
    let mut alex = join_and_play_as(&proxy, &first, "Alex", None).await;
    let mut second_player = join_and_play(&proxy, &first).await;

    alex.backend
        .send_raw(&forward_from_backend("Forward", "ONLINE", b"online"))
        .await;
    alex.backend
        .send_raw(&forward_from_backend("Forward", "ALL", b"all"))
        .await;
    answered(&mut alex).await;
    let mover = Arc::clone(&shared);
    tokio::spawn(async move { mover.connect(steve(), "server-1").await });
    let mut arrived = expect_moved_with(&mut second_player, &second, false).await;
    assert_eq!(arrived.next().await, forwarded_to_backend(b"all"));
}

async fn admin_game() -> (InPlay, InPlay, Arc<Shared<Offline, Recorder>>) {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    shared.enable_admin_commands(AdminCommands::all());
    let host = join_and_play(&proxy, &first).await;
    let alex = join_and_play_as(&proxy, &first, "Alex", None).await;
    (host, alex, shared)
}

async fn within<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), future)
        .await
        .expect("timed out")
}

#[tokio::test]
async fn admin_commands_need_their_bungeecord_permission_and_bungee_needs_none() {
    let (mut host, _alex, _shared) = admin_game().await;
    for line in [
        "end",
        "ip Alex",
        "alert hi",
        "alertraw {}",
        "find Alex",
        "greload",
        "perms",
    ] {
        expect_backend_sees(&mut host, line).await;
    }
    host.player.send_raw(&command_line("bungee")).await;
    let text = chat_text(&mut host.player).await;
    assert!(text.contains("rspigot-proxy version"), "{text}");
}

#[tokio::test]
async fn end_stops_the_proxy_with_the_given_message() {
    let (mut host, _alex, shared) = admin_game().await;
    shared.set_permissions(
        steve(),
        Permissions::new(["bungeecord.command.end".to_owned()], []),
    );
    host.player.send_raw(&command_line("end &cBye now")).await;
    assert_eq!(within(shared.stopped()).await.as_deref(), Some("&cBye now"));
    host.player.send_raw(&command_line("end")).await;
    assert_eq!(within(shared.stopped()).await, None);
}

#[tokio::test]
async fn ip_and_find_answer_for_a_named_player_and_report_unknown_ones() {
    let (mut host, _alex, shared) = admin_game().await;
    shared.set_permissions(
        steve(),
        Permissions::new(
            [
                "bungeecord.command.ip".to_owned(),
                "bungeecord.command.find".to_owned(),
            ],
            [],
        ),
    );
    host.player.send_raw(&command_line("ip alex")).await;
    let text = chat_text(&mut host.player).await;
    assert!(text.starts_with("§9IP of Alex is 127.0.0.1:"), "{text}");
    host.player.send_raw(&command_line("ip")).await;
    assert_eq!(
        chat_text(&mut host.player).await,
        "§cPlease follow this command by a username."
    );
    host.player.send_raw(&command_line("ip nobody")).await;
    assert_eq!(
        chat_text(&mut host.player).await,
        "§cThat user is not online."
    );
    host.player.send_raw(&command_line("find ALEX")).await;
    assert_eq!(
        chat_text(&mut host.player).await,
        "§aAlex §ris online at server-0"
    );
    host.player.send_raw(&command_line("find nobody")).await;
    assert_eq!(
        chat_text(&mut host.player).await,
        "§cThat user is not online."
    );
}

#[tokio::test]
async fn alert_and_alertraw_broadcast_to_every_player() {
    let (mut host, mut alex, shared) = admin_game().await;
    shared.set_permissions(
        steve(),
        Permissions::new(
            [
                "bungeecord.command.alert".to_owned(),
                "bungeecord.command.alertraw".to_owned(),
            ],
            [],
        ),
    );
    host.player
        .send_raw(&command_line("alert Restart soon"))
        .await;
    assert_eq!(
        chat_text(&mut alex.player).await,
        "§8[§4Alert§8]§r Restart soon"
    );
    assert_eq!(
        chat_text(&mut host.player).await,
        "§8[§4Alert§8]§r Restart soon"
    );
    host.player.send_raw(&command_line("alert &hplain")).await;
    assert_eq!(chat_text(&mut alex.player).await, "plain");
    let _ = chat_text(&mut host.player).await;
    host.player
        .send_raw(&command_line(r#"alertraw {"text":"raw","color":"red"}"#))
        .await;
    assert_eq!(chat_text(&mut alex.player).await, "§craw");
    let _ = chat_text(&mut host.player).await;
    host.player.send_raw(&command_line("alertraw {oops")).await;
    let text = chat_text(&mut host.player).await;
    assert!(
        text.starts_with("§cAn error occurred while parsing your message:"),
        "{text}"
    );
    host.player.send_raw(&command_line("alert")).await;
    assert_eq!(
        chat_text(&mut host.player).await,
        "§cYou must supply a message."
    );
}

#[tokio::test]
async fn greload_asks_the_application_to_reload_and_perms_lists_the_nodes() {
    let (mut host, _alex, shared) = admin_game().await;
    shared.set_permissions(
        steve(),
        Permissions::new(
            [
                "bungeecord.command.reload".to_owned(),
                "bungeecord.command.perms".to_owned(),
            ],
            [],
        ),
    );
    host.player.send_raw(&command_line("greload")).await;
    assert!(chat_text(&mut host.player).await.contains("reloaded"));
    within(shared.reload_requested()).await;
    host.player.send_raw(&command_line("perms")).await;
    assert_eq!(
        chat_text(&mut host.player).await,
        "§6You have the following permissions:\n§9- bungeecord.command.perms\n- bungeecord.command.reload"
    );
}

#[tokio::test]
async fn a_typed_server_command_reaches_pre_connect_as_a_command() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        builtin_all,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    game.player.send_raw(&command_line("server server-1")).await;
    let _next = expect_moved_with(&mut game, &second, false).await;
    assert_eq!(
        *shared.hooks().causes.lock().unwrap(),
        [ConnectCause::Join, ConnectCause::Command]
    );
}

#[tokio::test]
async fn a_move_ordered_through_the_api_reaches_pre_connect_as_plugin() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, shared) = start_hooked(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    let mover = Arc::clone(&shared);
    tokio::spawn(async move { mover.connect(steve(), "server-1").await });
    let _next = expect_moved_with(&mut game, &second, false).await;
    assert_eq!(
        *shared.hooks().causes.lock().unwrap(),
        [ConnectCause::Join, ConnectCause::Plugin]
    );
}

#[tokio::test]
async fn a_shutdown_with_a_transfer_target_moves_players_with_the_transfer_packet() {
    let (first, first_address) = listener().await;
    let (proxy, shared) = start_hooked(&[first_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;

    let target = TransferTarget {
        host: "proxy-2.example.com".to_owned(),
        port: 25570,
    };
    assert_eq!(shared.begin_shutdown_to("§eRestarting", Some(&target)), 1);
    let packet = game.player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::play::clientbound::TRANSFER));
    let transfer: rspigot_protocol::common::Transfer = decode_exact(Protocol::V26_3, body).unwrap();
    assert_eq!(transfer.host, "proxy-2.example.com");
    assert_eq!(transfer.port, 25570);
    expect_closed(&mut game.player).await;
}

#[tokio::test]
async fn a_failed_fallback_shows_the_reason_the_backend_gave() {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let (proxy, _shared) = start_tuned(
        &[first_address, second_address],
        SECRET,
        Recorder::default(),
        |settings| settings.live.failover_on_unexpected_disconnect = true,
    )
    .await;
    let mut game = join_and_play(&proxy, &first).await;
    drop(game.backend);

    let (mut refusing, _) = backend_accepts_named(&second, "Steve").await;
    refusing
        .send(&LoginDisconnect {
            reason: JsonText("{\"text\":\"The lobby is full\"}".to_owned()),
        })
        .await;
    let packet = game.player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::play::clientbound::DISCONNECT));
    let disconnect: rspigot_protocol::common::Disconnect =
        decode_exact(Protocol::V26_3, body).unwrap();
    assert_eq!(
        rspigot_proxy_network::text::to_legacy(&disconnect.reason),
        "The lobby is full"
    );
}

#[tokio::test]
async fn a_failed_fallback_without_a_reason_keeps_the_fixed_message() {
    let (first, first_address) = listener().await;
    let (dead, dead_address) = listener().await;
    drop(dead);
    let (proxy, _shared) =
        start_hooked(&[first_address, dead_address], SECRET, Recorder::default()).await;
    let mut game = join_and_play(&proxy, &first).await;
    drop(game.backend);

    let packet = game.player.next().await;
    let (id, body) = split_packet_id(&packet).unwrap();
    assert_eq!(id, wire(ids::play::clientbound::DISCONNECT));
    let disconnect: rspigot_protocol::common::Disconnect =
        decode_exact(Protocol::V26_3, body).unwrap();
    assert_eq!(
        rspigot_proxy_network::text::to_legacy(&disconnect.reason),
        "The server you were on went down."
    );
}
