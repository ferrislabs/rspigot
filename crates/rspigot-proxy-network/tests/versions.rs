use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rspigot_core::ports::{AuthError, SessionVerifier};
use rspigot_domain::player::{GameProfile, PlayerId};
use rspigot_network::verify_velocity;
use rspigot_protocol::codec::{Decode, Encode, VarInt, decode_exact};
use rspigot_protocol::common::Identifier;
use rspigot_protocol::crypto::{KeyExchange, SessionKeys, Side};
use rspigot_protocol::frame::{Compression, FrameDecoder, FrameEncoder};
use rspigot_protocol::handshake::{ClientIntent, Intention};
use rspigot_protocol::ids;
use rspigot_protocol::login::{
    ApplyOptions, ClientboundHello, ClientboundKey, CustomQuery, CustomQueryAnswer, Key,
    LoginAcknowledged, LoginDisconnect, LoginFinished, OPTION_COMPRESSION, OPTION_ENCRYPTION,
    OptionsApplied, ServerboundHello, SessionKey, SetupCompression,
};
use rspigot_protocol::play::commands::{CommandNode, CommandNodeKind, Commands};
use rspigot_protocol::status::{StatusRequest, StatusResponse};
use rspigot_protocol::types::GameProfile as WireProfile;
use rspigot_protocol::{
    Packet, PacketKind, Protocol, split_packet_id, write_packet, write_packet_with_id,
};
use rspigot_proxy_core::{BuiltinCommands, CommandSpec, ProxyHooks, ServerRegistry};
use rspigot_proxy_network::{LiveSettings, ProxySettings, Shared, TransferTarget, serve, text};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

const SECRET: &[u8] = b"forwarding-secret";
const NAME: &str = "Steve";
const BIG: usize = 4096;
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Clone, Default)]
struct Verifier {
    hashes: Arc<Mutex<Vec<String>>>,
    refuses: bool,
}

impl SessionVerifier for Verifier {
    fn verify(&self, name: &str, hash: &str, _: Option<IpAddr>) -> Result<GameProfile, AuthError> {
        self.hashes.lock().unwrap().push(hash.to_owned());
        if self.refuses {
            return Err(AuthError::NotAuthenticated(name.to_owned()));
        }
        Ok(GameProfile {
            id: PlayerId::offline(name),
            name: name.to_owned(),
            properties: Vec::new(),
        })
    }
}

struct Quiet;

impl ProxyHooks for Quiet {}

struct Peer {
    protocol: Protocol,
    stream: TcpStream,
    encoder: FrameEncoder,
    decoder: FrameDecoder,
}

impl Peer {
    fn new(protocol: Protocol, stream: TcpStream) -> Self {
        Self {
            protocol,
            stream,
            encoder: FrameEncoder::new(),
            decoder: FrameDecoder::new(),
        }
    }

    fn id(&self, kind: PacketKind) -> i32 {
        kind.id(self.protocol).unwrap()
    }

    async fn send<P: Packet>(&mut self, packet: &P) {
        let mut body = Vec::new();
        write_packet(self.protocol, packet, &mut body).unwrap();
        self.send_raw(&body).await;
    }

    async fn send_raw(&mut self, packet: &[u8]) {
        let mut out = Vec::new();
        self.encoder.encode_packet(packet, &mut out).unwrap();
        self.stream.write_all(&out).await.unwrap();
    }

    fn raw(&self, kind: PacketKind, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        write_packet_with_id(self.protocol, self.id(kind), &Raw(body), &mut out);
        out
    }

    async fn try_next(&mut self) -> Option<Vec<u8>> {
        let mut chunk = [0u8; 8192];
        loop {
            if let Some(packet) = self.decoder.next_packet().unwrap() {
                return Some(packet);
            }
            let read = tokio::time::timeout(PATIENCE, self.stream.read(&mut chunk))
                .await
                .expect("timed out")
                .unwrap_or(0);
            if read == 0 {
                return None;
            }
            self.decoder.feed(&chunk[..read]);
        }
    }

    async fn next(&mut self) -> Vec<u8> {
        self.try_next().await.expect("connection closed")
    }

    async fn read<P: Packet + Decode>(&mut self) -> P {
        let packet = self.next().await;
        let (id, body) = split_packet_id(&packet).unwrap();
        assert_eq!(id, self.id(P::KIND), "unexpected packet");
        decode_exact(self.protocol, body).unwrap()
    }

    async fn expect(&mut self, kind: PacketKind) -> Vec<u8> {
        let packet = self.next().await;
        let (id, _) = split_packet_id(&packet).unwrap();
        assert_eq!(id, self.id(kind), "unexpected packet");
        packet
    }

    fn compress(&mut self, threshold: usize) {
        self.encoder.set_compression(Some(Compression {
            threshold,
            level: 4,
        }));
        self.decoder.set_compression(Some(threshold));
    }
}

struct Raw<'a>(&'a [u8]);

impl Encode for Raw<'_> {
    fn encode(&self, _: Protocol, out: &mut Vec<u8>) {
        out.extend_from_slice(self.0);
    }
}

async fn listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    (listener, address)
}

async fn start(
    backends: &[String],
    verifier: Verifier,
    online_mode: bool,
    compression_threshold: Option<usize>,
) -> (String, Arc<Shared<Verifier, Quiet>>) {
    let (proxy, address) = listener().await;
    let names: Vec<String> = (0..backends.len()).map(|i| format!("server-{i}")).collect();
    let servers = names
        .iter()
        .cloned()
        .zip(backends.iter().cloned())
        .collect();
    let registry = ServerRegistry::new(servers, names).unwrap();
    let settings = ProxySettings {
        online_mode,
        compression_threshold,
        forwarding_secret: SECRET.to_vec(),
        login_timeout: PATIENCE,
        builtin_commands: BuiltinCommands::all(),
        live: LiveSettings {
            login_ratelimit: Duration::ZERO,
            ..LiveSettings::default()
        },
        ..ProxySettings::default()
    };
    let shared = Arc::new(Shared::new(settings, registry, verifier, Quiet).unwrap());
    tokio::spawn(serve(proxy, Arc::clone(&shared)));
    (address, shared)
}

async fn connect(proxy: &str, protocol: Protocol, number: i32, intent: ClientIntent) -> Peer {
    let mut peer = Peer::new(protocol, TcpStream::connect(proxy).await.unwrap());
    peer.send(&Intention {
        protocol_version: number,
        host: "play.example.com".to_owned(),
        port: 25565,
        intent,
    })
    .await;
    peer
}

async fn hello(proxy: &str, protocol: Protocol) -> Peer {
    let mut peer = connect(proxy, protocol, protocol.number(), ClientIntent::Login).await;
    peer.send(&ServerboundHello {
        name: NAME.to_owned(),
        profile_id: Uuid::nil(),
    })
    .await;
    peer
}

async fn backend_login(listener: &TcpListener, protocol: Protocol, threshold: usize) -> Peer {
    let (stream, _) = tokio::time::timeout(PATIENCE, listener.accept())
        .await
        .expect("no backend connection")
        .unwrap();
    let mut backend = Peer::new(protocol, stream);
    let intention = backend.expect(ids::handshake::serverbound::INTENTION).await;
    let (_, mut body) = split_packet_id(&intention).unwrap();
    assert_eq!(
        VarInt::decode(protocol, &mut body).unwrap().0,
        protocol.number()
    );
    let greeting: ServerboundHello = backend.read().await;
    assert_eq!(greeting.name, NAME);
    backend
        .send(&CustomQuery {
            transaction_id: 7,
            channel: Identifier::parse("velocity:player_info").unwrap(),
            data: vec![4],
        })
        .await;
    let answer: CustomQueryAnswer = {
        let packet = backend
            .expect(ids::login::serverbound::CUSTOM_QUERY_ANSWER)
            .await;
        let (_, body) = split_packet_id(&packet).unwrap();
        decode_exact(protocol, body).unwrap()
    };
    let forwarded = verify_velocity(SECRET, &answer.payload.unwrap(), protocol).unwrap();
    backend
        .send(&SetupCompression {
            threshold: i32::try_from(threshold).unwrap(),
        })
        .await;
    backend
        .send(&LoginFinished {
            profile: WireProfile {
                id: forwarded.id,
                name: NAME.to_owned(),
                properties: Vec::new(),
            },
            session_id: Uuid::from_u128(9),
            options: OPTION_COMPRESSION,
        })
        .await;
    backend
}

async fn backend_acknowledged(backend: &mut Peer, threshold: usize) {
    backend
        .expect(ids::login::serverbound::LOGIN_ACKNOWLEDGED)
        .await;
    backend.compress(threshold);
}

async fn acknowledge_and_configure(
    player: &mut Peer,
    backend: &mut Peer,
    threshold: Option<usize>,
) {
    player.send(&LoginAcknowledged).await;
    if let Some(threshold) = threshold {
        player.compress(threshold);
    }
    backend_acknowledged(backend, 128).await;
    configure(player, backend).await;
}

async fn configure(player: &mut Peer, backend: &mut Peer) {
    let registry = backend.raw(ids::configuration::clientbound::REGISTRY_DATA, &[7; BIG]);
    backend.send_raw(&registry).await;
    assert_eq!(player.next().await, registry);
    let finish = player.raw(ids::configuration::serverbound::FINISH_CONFIGURATION, &[]);
    player.send_raw(&finish).await;
    assert_eq!(backend.next().await, finish);
}

fn tree(protocol: Protocol) -> Vec<u8> {
    let mut out = Vec::new();
    write_packet(
        protocol,
        &Commands {
            nodes: vec![
                CommandNode {
                    kind: CommandNodeKind::Root,
                    executable: false,
                    restricted: false,
                    children: vec![1],
                    redirect: None,
                },
                CommandNode {
                    kind: CommandNodeKind::Literal {
                        name: "gamemode".to_owned(),
                    },
                    executable: true,
                    restricted: false,
                    children: Vec::new(),
                    redirect: None,
                },
            ],
            root_index: 0,
        },
        &mut out,
    )
    .unwrap();
    out
}

async fn exchange(player: &mut Peer) -> (KeyExchange, SessionKeys) {
    let key: ClientboundKey = player.read().await;
    assert_eq!(key.server_id, "server");
    assert!(key.should_authenticate);
    let exchange = KeyExchange::new(Side::Client, player.protocol, key.salt, NAME, [3; 32], true);
    let keys = exchange
        .session_keys(&key.server_key, &key.server_id)
        .unwrap();
    (exchange, keys)
}

async fn answer(player: &mut Peer, exchange: &KeyExchange, signature: [u8; 32]) {
    player
        .send(&SessionKey {
            client_key: exchange.public_der().to_vec(),
            signature,
        })
        .await;
}

#[tokio::test]
async fn mv_21_online_login_of_779_through_the_proxy() {
    let protocol = Protocol::V26_4_1;
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let verifier = Verifier::default();
    let (proxy, shared) = start(
        &[first_address, second_address],
        verifier.clone(),
        true,
        Some(256),
    )
    .await;
    shared.register_command(
        1,
        CommandSpec {
            name: "hub".to_owned(),
            aliases: Vec::new(),
            permission: None,
            arguments: Vec::new(),
        },
    );
    let mut player = hello(&proxy, protocol).await;
    let (exchange, keys) = exchange(&mut player).await;
    answer(&mut player, &exchange, *keys.integrity()).await;
    let apply: ApplyOptions = player.read().await;
    assert_eq!(apply.options, OPTION_ENCRYPTION);
    player.send(&OptionsApplied).await;
    player.encoder.enable_encryption_with_key(keys.outgoing());
    player.decoder.enable_encryption_with_key(keys.incoming());
    let mut backend = backend_login(&first, protocol, 128).await;
    let setup: SetupCompression = player.read().await;
    assert_eq!(setup.threshold, 256);
    let finished: LoginFinished = player.read().await;
    assert_eq!(finished.options, OPTION_COMPRESSION);
    assert_eq!(finished.profile.name, NAME);
    acknowledge_and_configure(&mut player, &mut backend, Some(256)).await;
    assert_eq!(
        *verifier.hashes.lock().unwrap(),
        [keys.session_id().to_owned()]
    );

    backend.send_raw(&tree(protocol)).await;
    let packet = player.expect(ids::play::clientbound::COMMANDS).await;
    let (_, body) = split_packet_id(&packet).unwrap();
    let commands: Commands = decode_exact(protocol, body).unwrap();
    assert!(commands.nodes.iter().any(|node| matches!(
        &node.kind,
        CommandNodeKind::Literal { name } if name == "hub"
    )));

    let mut line = Vec::new();
    "server server-1".to_owned().encode(protocol, &mut line);
    let switch = player.raw(ids::play::serverbound::CHAT_COMMAND, &line);
    player.send_raw(&switch).await;
    let mut next = backend_login(&second, protocol, 128).await;
    let start_configuration = player.id(ids::play::clientbound::START_CONFIGURATION);
    while split_packet_id(&player.next().await).unwrap().0 != start_configuration {}
    let acknowledged = player.raw(ids::play::serverbound::CONFIGURATION_ACKNOWLEDGED, &[]);
    player.send_raw(&acknowledged).await;
    backend_acknowledged(&mut next, 128).await;
    configure(&mut player, &mut next).await;
}

#[tokio::test]
async fn mv_21_a_wrong_signature_closes_before_the_verifier() {
    let verifier = Verifier::default();
    let (proxy, _shared) = start(&["127.0.0.1:1".to_owned()], verifier.clone(), true, None).await;
    let mut player = hello(&proxy, Protocol::V26_4_1).await;
    let (exchange, keys) = exchange(&mut player).await;
    let mut signature = *keys.integrity();
    signature[0] ^= 1;
    answer(&mut player, &exchange, signature).await;
    assert_eq!(player.try_next().await, None);
    assert!(verifier.hashes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn mv_21_a_refused_session_is_told_in_clear() {
    let verifier = Verifier {
        refuses: true,
        ..Verifier::default()
    };
    let (proxy, _shared) = start(&["127.0.0.1:1".to_owned()], verifier, true, None).await;
    let mut player = hello(&proxy, Protocol::V26_4).await;
    let (exchange, keys) = exchange(&mut player).await;
    answer(&mut player, &exchange, *keys.integrity()).await;
    let refusal: LoginDisconnect = player.read().await;
    assert!(refusal.reason.0.contains("unverified_username"));
    assert_eq!(player.try_next().await, None);
}

#[tokio::test]
async fn mv_21_offline_login_of_778_through_the_proxy() {
    let protocol = Protocol::V26_4;
    for threshold in [Some(128), None] {
        let (backend_listener, address) = listener().await;
        let (proxy, _shared) = start(&[address], Verifier::default(), false, threshold).await;
        let mut player = hello(&proxy, protocol).await;
        let mut backend = backend_login(&backend_listener, protocol, 128).await;
        if threshold.is_some() {
            let setup: SetupCompression = player.read().await;
            assert_eq!(setup.threshold, 128);
        }
        let finished: LoginFinished = player.read().await;
        assert_eq!(
            finished.options,
            threshold.map_or(0, |_| OPTION_COMPRESSION)
        );
        acknowledge_and_configure(&mut player, &mut backend, threshold).await;
    }
}

#[tokio::test]
async fn mv_22_the_proxy_refuses_what_it_does_not_list() {
    let (proxy, _shared) = start(
        &["127.0.0.1:1".to_owned()],
        Verifier::default(),
        false,
        None,
    )
    .await;
    for number in [773, 774, 780] {
        let mut player = connect(&proxy, Protocol::V26_3, number, ClientIntent::Login).await;
        let refusal: LoginDisconnect = player.read().await;
        assert!(refusal.reason.0.contains("incompatible"), "{number}");
        assert!(refusal.reason.0.contains("26.1-26.4.1"), "{number}");
        let mut pinger = connect(&proxy, Protocol::V26_3, number, ClientIntent::Status).await;
        pinger.send(&StatusRequest).await;
        let status: StatusResponse = pinger.read().await;
        assert!(status.json.contains("\"protocol\":777"), "{number}");
        assert!(status.json.contains("26.1-26.4.1"), "{number}");
    }
    for protocol in [
        Protocol::V26_1,
        Protocol::V26_2,
        Protocol::V26_3,
        Protocol::V26_4,
        Protocol::V26_4_1,
    ] {
        let mut player = hello(&proxy, protocol).await;
        let refusal: LoginDisconnect = player.read().await;
        assert!(!refusal.reason.0.contains("incompatible"), "{protocol:?}");
        let mut pinger = connect(&proxy, protocol, protocol.number(), ClientIntent::Status).await;
        pinger.send(&StatusRequest).await;
        let status: StatusResponse = pinger.read().await;
        let expected = format!("\"protocol\":{}", protocol.number());
        assert!(status.json.contains(&expected), "{protocol:?}");
    }
}

const PLAY_PROTOCOLS: [Protocol; 3] = [Protocol::V26_3, Protocol::V26_4, Protocol::V26_4_1];

async fn backend_join(listener: &TcpListener, protocol: Protocol) -> Peer {
    let (stream, _) = tokio::time::timeout(PATIENCE, listener.accept())
        .await
        .expect("no backend connection")
        .unwrap();
    let mut backend = Peer::new(protocol, stream);
    backend.expect(ids::handshake::serverbound::INTENTION).await;
    let _: ServerboundHello = backend.read().await;
    backend
        .send(&LoginFinished {
            profile: WireProfile {
                id: PlayerId::offline(NAME).0,
                name: NAME.to_owned(),
                properties: Vec::new(),
            },
            session_id: Uuid::from_u128(9),
            options: 0,
        })
        .await;
    backend
}

async fn in_play(proxy: &str, listener: &TcpListener, protocol: Protocol) -> (Peer, Peer) {
    let mut player = hello(proxy, protocol).await;
    let mut backend = backend_join(listener, protocol).await;
    let _: LoginFinished = player.read().await;
    player.send(&LoginAcknowledged).await;
    backend
        .expect(ids::login::serverbound::LOGIN_ACKNOWLEDGED)
        .await;
    configure(&mut player, &mut backend).await;
    (player, backend)
}

#[tokio::test]
async fn mv_21_the_proxy_writes_switch_and_kick_with_the_ids_of_the_client_protocol() {
    for protocol in PLAY_PROTOCOLS {
        let (first, first_address) = listener().await;
        let (second, second_address) = listener().await;
        let (proxy, shared) = start(
            &[first_address, second_address],
            Verifier::default(),
            false,
            None,
        )
        .await;
        let (mut player, mut backend) = in_play(&proxy, &first, protocol).await;
        let push = backend.raw(ids::play::clientbound::RESOURCE_PACK_PUSH, &[0; 4]);
        backend.send_raw(&push).await;
        assert_eq!(player.next().await, push, "{protocol:?}");

        let mut line = Vec::new();
        "server server-1".to_owned().encode(protocol, &mut line);
        let switch = player.raw(ids::play::serverbound::CHAT_COMMAND, &line);
        player.send_raw(&switch).await;
        let mut next = backend_join(&second, protocol).await;
        player.expect(ids::play::clientbound::CLEAR_TITLES).await;
        player
            .expect(ids::play::clientbound::START_CONFIGURATION)
            .await;
        let acknowledged = player.raw(ids::play::serverbound::CONFIGURATION_ACKNOWLEDGED, &[]);
        player.send_raw(&acknowledged).await;
        next.expect(ids::login::serverbound::LOGIN_ACKNOWLEDGED)
            .await;
        player
            .expect(ids::configuration::clientbound::RESOURCE_PACK_POP)
            .await;
        configure(&mut player, &mut next).await;

        assert!(shared.kick(PlayerId::offline(NAME).0, text::legacy("bye")));
        player.expect(ids::play::clientbound::DISCONNECT).await;
        assert_eq!(player.try_next().await, None, "{protocol:?}");
    }
}

#[tokio::test]
async fn mv_21_the_proxy_writes_a_transfer_with_the_id_of_the_client_protocol() {
    for protocol in PLAY_PROTOCOLS {
        let (backend_listener, address) = listener().await;
        let (proxy, shared) = start(&[address], Verifier::default(), false, None).await;
        let (mut player, _backend) = in_play(&proxy, &backend_listener, protocol).await;
        let target = TransferTarget {
            host: "other.example.com".to_owned(),
            port: 25565,
        };
        assert_eq!(shared.begin_shutdown_to("restart", Some(&target)), 1);
        player.expect(ids::play::clientbound::TRANSFER).await;
        assert_eq!(player.try_next().await, None, "{protocol:?}");
    }
}

#[tokio::test]
async fn mv_21_online_777_starts_the_rsa_exchange_and_refuses_a_bad_key() {
    let protocol = Protocol::V26_3;
    let verifier = Verifier::default();
    let (proxy, _shared) = start(&["127.0.0.1:1".to_owned()], verifier.clone(), true, None).await;
    let mut player = hello(&proxy, protocol).await;
    let request: ClientboundHello = player.read().await;
    assert!(request.should_authenticate);
    assert!(!request.public_key.is_empty());
    player
        .send(&Key {
            encrypted_secret: vec![1; 128],
            encrypted_challenge: vec![2; 128],
        })
        .await;
    assert_eq!(player.try_next().await, None);
    assert!(verifier.hashes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn mv_21_a_26_4_backend_that_asks_for_encryption_is_refused() {
    for protocol in [Protocol::V26_4, Protocol::V26_4_1] {
        let (backend_listener, address) = listener().await;
        let (proxy, _shared) = start(&[address], Verifier::default(), false, None).await;
        let mut player = hello(&proxy, protocol).await;
        let (stream, _) = backend_listener.accept().await.unwrap();
        let mut backend = Peer::new(protocol, stream);
        backend.expect(ids::handshake::serverbound::INTENTION).await;
        let _: ServerboundHello = backend.read().await;
        let exchange = KeyExchange::new(Side::Server, protocol, 1, "server", [5; 32], true);
        backend
            .send(&ClientboundKey {
                salt: 1,
                server_id: "server".to_owned(),
                server_key: exchange.public_der().to_vec(),
                should_authenticate: true,
            })
            .await;
        assert_eq!(backend.try_next().await, None, "{protocol:?}");
        let refusal: LoginDisconnect = player.read().await;
        assert!(
            refusal.reason.0.contains("Could not connect"),
            "{protocol:?}"
        );
        assert_eq!(player.try_next().await, None, "{protocol:?}");
    }
}
