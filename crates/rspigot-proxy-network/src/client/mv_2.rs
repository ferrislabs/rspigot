use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rspigot_core::ports::{AuthError, SessionVerifier};
use rspigot_domain::player::{GameProfile, PlayerId};
use rspigot_network::verify_velocity;
use rspigot_protocol::codec::{Decode, Encode, VarInt, decode_exact};
use rspigot_protocol::common::Identifier;
use rspigot_protocol::frame::{Compression, FrameDecoder, FrameEncoder};
use rspigot_protocol::ids;
use rspigot_protocol::login::{
    ClientboundHello, CustomQuery, CustomQueryAnswer, Key, LoginAcknowledged, LoginCompression,
    LoginFinished, ServerboundHello,
};
use rspigot_protocol::play::commands::{
    ArgumentParser, CommandNode, CommandNodeKind, Commands, SimpleParser, parser,
};
use rspigot_protocol::types::GameProfile as WireProfile;
use rspigot_protocol::{
    Packet, PacketKind, Protocol, split_packet_id, write_packet, write_packet_with_id,
};
use rspigot_proxy_core::{BuiltinCommands, CommandSpec, ProxyHooks, ServerRegistry};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

use super::{authenticate, join};
use crate::{LiveSettings, ProxySettings, Shared, TransferTarget, text, wire};

const SECRET: &[u8] = b"forwarding-secret";
const NAME: &str = "Steve";
const HOST: &str = "play.example.com";
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Clone, Default)]
struct Verifier {
    hashes: Arc<Mutex<Vec<String>>>,
}

impl SessionVerifier for Verifier {
    fn verify(&self, name: &str, hash: &str, _: Option<IpAddr>) -> Result<GameProfile, AuthError> {
        self.hashes.lock().unwrap().push(hash.to_owned());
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
        let body = self.expect(P::KIND).await;
        let (_, body) = split_packet_id(&body).unwrap();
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

struct Proxy {
    shared: Arc<Shared<Verifier, Quiet>>,
    verifier: Verifier,
    player: Peer,
}

async fn start(
    protocol: Protocol,
    backends: &[String],
    online_mode: bool,
    threshold: Option<usize>,
) -> Proxy {
    let (listener, address) = listener().await;
    let names: Vec<String> = (0..backends.len()).map(|i| format!("server-{i}")).collect();
    let servers = names
        .iter()
        .cloned()
        .zip(backends.iter().cloned())
        .collect();
    let registry = ServerRegistry::new(servers, names).unwrap();
    let settings = ProxySettings {
        online_mode,
        compression_threshold: threshold,
        forwarding_secret: SECRET.to_vec(),
        login_timeout: PATIENCE,
        builtin_commands: BuiltinCommands::all(),
        live: LiveSettings {
            login_ratelimit: Duration::ZERO,
            ..LiveSettings::default()
        },
        ..ProxySettings::default()
    };
    let verifier = Verifier::default();
    let shared = Arc::new(Shared::new(settings, registry, verifier.clone(), Quiet).unwrap());
    let serving = Arc::clone(&shared);
    tokio::spawn(async move {
        let (stream, peer) = listener.accept().await.unwrap();
        let (mut reader, mut writer) = wire::split(stream, protocol);
        let player = authenticate(&mut reader, &mut writer, &serving, peer).await;
        if let Ok(Some(player)) = player {
            let _ = join(reader, writer, &serving, player, HOST).await;
        }
    });
    let mut player = Peer::new(protocol, TcpStream::connect(address).await.unwrap());
    player
        .send(&ServerboundHello {
            name: NAME.to_owned(),
            profile_id: Uuid::nil(),
        })
        .await;
    Proxy {
        shared,
        verifier,
        player,
    }
}

async fn backend_login(protocol: Protocol, listener: &TcpListener) -> Peer {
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
    let packet = backend
        .expect(ids::login::serverbound::CUSTOM_QUERY_ANSWER)
        .await;
    let (_, body) = split_packet_id(&packet).unwrap();
    let answer: CustomQueryAnswer = decode_exact(protocol, body).unwrap();
    let forwarded = verify_velocity(SECRET, &answer.payload.unwrap(), protocol).unwrap();
    backend.send(&LoginCompression { threshold: 128 }).await;
    backend.compress(128);
    backend
        .send(&LoginFinished {
            profile: WireProfile {
                id: forwarded.id,
                name: NAME.to_owned(),
                properties: Vec::new(),
            },
            session_id: Uuid::from_u128(9),
            options: 0,
        })
        .await;
    backend
}

async fn configure(player: &mut Peer, backend: &mut Peer) {
    let registry = backend.raw(ids::configuration::clientbound::REGISTRY_DATA, &[7; 4096]);
    backend.send_raw(&registry).await;
    assert_eq!(player.next().await, registry);
    let finish = player.raw(ids::configuration::serverbound::FINISH_CONFIGURATION, &[]);
    player.send_raw(&finish).await;
    assert_eq!(backend.next().await, finish);
}

async fn finish_login(player: &mut Peer, listener: &TcpListener) -> Peer {
    let mut backend = backend_login(player.protocol, listener).await;
    let _: LoginFinished = player.read().await;
    player.send(&LoginAcknowledged).await;
    backend
        .expect(ids::login::serverbound::LOGIN_ACKNOWLEDGED)
        .await;
    configure(player, &mut backend).await;
    backend
}

fn argument(name: &str, parser_id: i32) -> CommandNode {
    CommandNode {
        kind: CommandNodeKind::Argument {
            name: name.to_owned(),
            parser: ArgumentParser::Simple(SimpleParser::new(parser_id).unwrap()),
            suggestions: None,
        },
        executable: true,
        restricted: false,
        children: Vec::new(),
        redirect: None,
    }
}

fn backend_tree() -> Commands {
    Commands {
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
                    name: "open".to_owned(),
                },
                executable: false,
                restricted: false,
                children: vec![2, 3],
                redirect: None,
            },
            argument("dialog", parser::DIALOG),
            argument("uuid", parser::UUID),
        ],
        root_index: 0,
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

async fn tree_keeps_dialog_and_uuid(protocol: Protocol) {
    let (first, first_address) = listener().await;
    let mut proxy = start(protocol, &[first_address], false, None).await;
    proxy.shared.register_command(
        1,
        CommandSpec {
            name: "hub".to_owned(),
            aliases: Vec::new(),
            permission: None,
            arguments: Vec::new(),
        },
    );
    let mut backend = finish_login(&mut proxy.player, &first).await;

    let mut sent = Vec::new();
    write_packet(protocol, &backend_tree(), &mut sent).unwrap();
    backend.send_raw(&sent).await;
    let packet = proxy.player.expect(ids::play::clientbound::COMMANDS).await;

    assert!(contains(&packet, b"\x06dialog\x37"));
    assert!(contains(&packet, b"\x04uuid\x38"));
    let (_, body) = split_packet_id(&packet).unwrap();
    let commands: Commands = decode_exact(protocol, body).unwrap();
    assert_eq!(commands.nodes[2], backend_tree().nodes[2]);
    assert_eq!(commands.nodes[3], backend_tree().nodes[3]);
    assert!(commands.nodes.iter().any(|node| matches!(
        &node.kind,
        CommandNodeKind::Literal { name } if name == "hub"
    )));
}

async fn switch_kick_and_transfer_use_the_ids_of(protocol: Protocol) {
    let (first, first_address) = listener().await;
    let (second, second_address) = listener().await;
    let mut proxy = start(protocol, &[first_address, second_address], false, None).await;
    let mut backend = finish_login(&mut proxy.player, &first).await;
    let player = &mut proxy.player;
    let push = player.raw(ids::play::clientbound::RESOURCE_PACK_PUSH, &[0; 4]);
    backend.send_raw(&push).await;
    assert_eq!(player.next().await, push);

    let mut line = Vec::new();
    "server server-1".to_owned().encode(protocol, &mut line);
    let switch = player.raw(ids::play::serverbound::CHAT_COMMAND, &line);
    player.send_raw(&switch).await;
    let mut next = backend_login(protocol, &second).await;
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
    configure(player, &mut next).await;

    assert!(
        proxy
            .shared
            .kick(PlayerId::offline(NAME).0, text::legacy("bye"))
    );
    player.expect(ids::play::clientbound::DISCONNECT).await;
    assert_eq!(player.try_next().await, None);

    let (backend_listener, address) = listener().await;
    let mut proxy = start(protocol, &[address], false, None).await;
    let _backend = finish_login(&mut proxy.player, &backend_listener).await;
    let target = TransferTarget {
        host: "other.example.com".to_owned(),
        port: 25565,
    };
    assert_eq!(proxy.shared.begin_shutdown_to("restart", Some(&target)), 1);
    proxy.player.expect(ids::play::clientbound::TRANSFER).await;
    assert_eq!(proxy.player.try_next().await, None);
}

async fn offline_and_online_login_through_the_proxy(
    protocol: Protocol,
    login_finished_length: usize,
) {
    for threshold in [Some(128), None] {
        let (backend_listener, address) = listener().await;
        let mut proxy = start(protocol, &[address], false, threshold).await;
        let mut backend = backend_login(protocol, &backend_listener).await;
        if threshold.is_some() {
            let setup: LoginCompression = proxy.player.read().await;
            assert_eq!(setup.threshold, 128);
            proxy.player.compress(128);
        }
        let packet = proxy
            .player
            .expect(ids::login::clientbound::LOGIN_FINISHED)
            .await;
        let (_, body) = split_packet_id(&packet).unwrap();
        assert_eq!(body.len(), login_finished_length);
        let finished: LoginFinished = decode_exact(protocol, body).unwrap();
        assert_eq!(finished.profile.name, NAME);
        proxy.player.send(&LoginAcknowledged).await;
        backend
            .expect(ids::login::serverbound::LOGIN_ACKNOWLEDGED)
            .await;
        configure(&mut proxy.player, &mut backend).await;
    }

    let mut online = start(protocol, &["127.0.0.1:1".to_owned()], true, None).await;
    let request: ClientboundHello = online.player.read().await;
    assert!(request.should_authenticate);
    assert!(!request.public_key.is_empty());
    online
        .player
        .send(&Key {
            encrypted_secret: vec![1; 128],
            encrypted_challenge: vec![2; 128],
        })
        .await;
    assert_eq!(online.player.try_next().await, None);
    assert!(online.verifier.hashes.lock().unwrap().is_empty());
}

const LOGIN_FINISHED_WITHOUT_SESSION_ID: usize = 16 + 1 + NAME.len() + 1;
const LOGIN_FINISHED_WITH_SESSION_ID: usize = LOGIN_FINISHED_WITHOUT_SESSION_ID + 16;

#[tokio::test]
async fn mv_2_proxy_tree_of_776_keeps_dialog_and_uuid() {
    tree_keeps_dialog_and_uuid(Protocol::V26_2).await;
}

#[tokio::test]
async fn mv_3_proxy_tree_of_775_keeps_dialog_and_uuid() {
    tree_keeps_dialog_and_uuid(Protocol::V26_1).await;
}

#[tokio::test]
async fn mv_2_proxy_writes_switch_kick_and_transfer_with_776_ids() {
    switch_kick_and_transfer_use_the_ids_of(Protocol::V26_2).await;
}

#[tokio::test]
async fn mv_3_proxy_writes_switch_kick_and_transfer_with_775_ids() {
    switch_kick_and_transfer_use_the_ids_of(Protocol::V26_1).await;
}

#[tokio::test]
async fn mv_2_offline_and_online_login_of_776_through_the_proxy() {
    offline_and_online_login_through_the_proxy(Protocol::V26_2, LOGIN_FINISHED_WITH_SESSION_ID)
        .await;
}

#[tokio::test]
async fn mv_3_offline_and_online_login_of_775_through_the_proxy() {
    offline_and_online_login_through_the_proxy(Protocol::V26_1, LOGIN_FINISHED_WITHOUT_SESSION_ID)
        .await;
}
