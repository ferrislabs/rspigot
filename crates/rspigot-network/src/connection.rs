use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use rspigot_versions::{ConfigPlan, ExtraTags, Ids, StaticRegistry, TagEntries};
use uuid::Uuid;

use rspigot_core::events::{Inbound, PreLoginVerdict};
use rspigot_core::plugins::events::ResourcePackStatus;
use rspigot_core::ports::SessionVerifier;
use rspigot_core::status::{PingHook, StatusPing, StatusReply, StatusSnapshot};
use rspigot_data::tags::TagOverlay;
use rspigot_domain::player::{
    ChatVisibility, ClientSettings, GameProfile, MainHand, PlayerId, ProfileProperty,
};
use rspigot_domain::text::Component;
use rspigot_nbt::Tag;
use rspigot_protocol::codec::Encode;
use rspigot_protocol::common::{
    ClientInformation, ClientboundCustomPayload, Identifier, KeepAlive, NetworkTag, RegistryTags,
    UpdateTags,
};
use rspigot_protocol::configuration::{
    ClientboundFinishConfiguration, ClientboundSelectKnownPacks, CodeOfConduct, RegistryData,
    RegistryEntry, ServerboundConfiguration, UpdateEnabledFeatures,
};
use rspigot_protocol::crypto::{KeyExchange, Side};
use rspigot_protocol::frame::{Compression, FrameDecoder, FrameEncoder, FrameError};
use rspigot_protocol::handshake::{ClientIntent, Intention, ServerboundHandshake};
use rspigot_protocol::login::{
    ApplyOptions, ClientboundHello, ClientboundKey, CustomQuery, LoginCompression, LoginDisconnect,
    LoginFinished, OPTION_COMPRESSION, OPTION_ENCRYPTION, ServerboundLogin, SetupCompression,
};
use rspigot_protocol::status::{PongResponse, ServerboundStatus, StatusResponse};
use rspigot_protocol::types::{
    GameProfile as WireProfile, JsonText, KnownPack, ProfileProperty as WireProperty,
};
use rspigot_protocol::{
    AbsentPacket, DecodeError, PacketKind, Protocol, ids, split_packet_id, write_packet_with_id,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

use crate::decode::pack_status;
use crate::keepalive::ConfigAlive;
use crate::link::NetLink;
use crate::listener::Shared;
use crate::play;
use crate::proxy::{self, Forwarded, ProxyForwarding};
use crate::status::{Shown, legacy_status, status_json};
use crate::text::to_json;
use crate::{ACCEPTED_PROTOCOLS, NetworkConfig, accepted, accepted_versions};

const STATUS_PATIENCE: Duration = Duration::from_secs(10);
const LEGACY_DRAIN: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum ConnectionError {
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("frame: {0}")]
    Frame(#[from] FrameError),
    #[error("decode: {0}")]
    Decode(#[from] DecodeError),
    #[error("closed by peer")]
    Closed,
    #[error("read timed out")]
    TimedOut,
    #[error("write timed out")]
    WriteTimedOut,
    #[error("{0}")]
    Rejected(String),
    #[error(transparent)]
    AbsentPacket(#[from] AbsentPacket),
}

pub struct PacketReader {
    pub(crate) protocol: Protocol,
    stream: OwnedReadHalf,
    pub decoder: FrameDecoder,
    buffer: Box<[u8]>,
    timeout: Duration,
}

impl PacketReader {
    pub async fn next(&mut self) -> Result<Vec<u8>, ConnectionError> {
        loop {
            if let Some(packet) = self.decoder.next_packet()? {
                return Ok(packet);
            }
            let read = tokio::time::timeout(self.timeout, self.stream.read(&mut self.buffer))
                .await
                .map_err(|_| ConnectionError::TimedOut)??;
            if read == 0 {
                return Err(ConnectionError::Closed);
            }
            self.decoder.feed(&self.buffer[..read]);
        }
    }
}

pub struct PacketWriter {
    pub(crate) protocol: Protocol,
    stream: OwnedWriteHalf,
    pub encoder: FrameEncoder,
    body: Vec<u8>,
    pub pending: Vec<u8>,
    write_timeout: Duration,
}

impl PacketWriter {
    pub fn queue<P: Encode + ?Sized>(
        &mut self,
        kind: PacketKind,
        packet: &P,
    ) -> Result<(), ConnectionError> {
        self.queue_resolved(crate::wire_id(self.protocol, kind)?, packet)
    }

    pub(crate) fn queue_resolved<P: Encode + ?Sized>(
        &mut self,
        id: i32,
        packet: &P,
    ) -> Result<(), ConnectionError> {
        self.body.clear();
        write_packet_with_id(self.protocol, id, packet, &mut self.body);
        self.encoder.encode_packet(&self.body, &mut self.pending)?;
        Ok(())
    }

    pub fn queue_prebuilt(&mut self, frame: &[u8]) {
        self.encoder.append_prebuilt(frame, &mut self.pending);
    }

    pub async fn flush(&mut self) -> Result<(), ConnectionError> {
        if !self.pending.is_empty() {
            match tokio::time::timeout(self.write_timeout, self.stream.write_all(&self.pending))
                .await
            {
                Ok(written) => written?,
                Err(_) => return Err(ConnectionError::WriteTimedOut),
            }
            self.pending.clear();
        }
        Ok(())
    }

    pub async fn send<P: Encode + ?Sized>(
        &mut self,
        kind: PacketKind,
        packet: &P,
    ) -> Result<(), ConnectionError> {
        self.queue(kind, packet)?;
        self.flush().await
    }

    pub async fn shutdown(&mut self) {
        let _ = self.stream.shutdown().await;
    }
}

pub struct Session {
    pub reader: PacketReader,
    pub writer: PacketWriter,
    pub addr: SocketAddr,
}

impl Session {
    pub(crate) fn new(
        stream: TcpStream,
        addr: SocketAddr,
        read_timeout: Duration,
        write_timeout: Duration,
    ) -> Self {
        let (read, write) = stream.into_split();
        Self {
            reader: PacketReader {
                protocol: rspigot_versions::REFERENCE,
                stream: read,
                decoder: FrameDecoder::new(),
                buffer: vec![0u8; 16 * 1024].into_boxed_slice(),
                timeout: read_timeout,
            },
            writer: PacketWriter {
                protocol: rspigot_versions::REFERENCE,
                stream: write,
                encoder: FrameEncoder::new(),
                body: Vec::with_capacity(256),
                pending: Vec::with_capacity(16 * 1024),
                write_timeout,
            },
            addr,
        }
    }

    pub(crate) fn speak(&mut self, protocol: Protocol) {
        self.reader.protocol = protocol;
        self.writer.protocol = protocol;
    }
}

fn identifier(raw: &str) -> Result<Identifier, ConnectionError> {
    Identifier::parse(raw).map_err(ConnectionError::from)
}

pub async fn handle<V: SessionVerifier>(
    shared: Arc<Shared<V>>,
    stream: TcpStream,
    addr: SocketAddr,
) -> Result<(), ConnectionError> {
    let mut first = [0u8; 1];
    let peeked = stream.peek(&mut first).await?;
    if peeked == 1 && first[0] == 0xFE {
        let mut stream = stream;
        let answer = answer_ping(&shared, addr.ip().to_canonical(), true, String::new).await;
        let bytes = legacy_status(&shared.config, &answer.shown(&shared.config));
        stream.write_all(&bytes).await?;
        stream.shutdown().await?;
        let mut rest = [0u8; 512];
        let drained =
            async { while matches!(stream.read(&mut rest).await, Ok(read) if read > 0) {} };
        let _ = tokio::time::timeout(LEGACY_DRAIN, drained).await;
        return Ok(());
    }
    let mut session = Session::new(
        stream,
        addr,
        shared.config.read_timeout,
        shared.config.write_timeout,
    );
    let packet = session.reader.next().await?;
    let (id, body) = split_packet_id(&packet)?;
    let ServerboundHandshake::Intention(intention) = ServerboundHandshake::decode(id, body)?;
    let spoken = accepted(intention.protocol_version);
    if let Some(protocol) = spoken {
        session.speak(protocol);
    }
    match intention.intent {
        ClientIntent::Status => status(&shared, &mut session, &intention).await,
        ClientIntent::Login | ClientIntent::Transfer => {
            if intention.intent == ClientIntent::Transfer
                && !shared
                    .status
                    .read(|status| status.accepts_transfers)
                    .unwrap_or(shared.config.accepts_transfers)
            {
                return reject(
                    &mut session,
                    Component::translatable(
                        "multiplayer.disconnect.transfers_disabled",
                        Vec::new(),
                    ),
                )
                .await;
            }
            if spoken.is_none() {
                let older = ACCEPTED_PROTOCOLS
                    .iter()
                    .all(|protocol| intention.protocol_version < protocol.number());
                let template = if older {
                    &shared.config.outdated_client_message
                } else {
                    &shared.config.outdated_server_message
                };
                let message = template.replace("{0}", &accepted_versions());
                return reject(&mut session, Component::text(message)).await;
            }
            let transferred = intention.intent == ClientIntent::Transfer;
            let bungee = if shared.config.proxy == ProxyForwarding::BungeeCord {
                match proxy::parse_bungee(&intention.host) {
                    Ok(forwarded) => Some(forwarded),
                    Err(_) => {
                        return reject(&mut session, Component::text(proxy::BUNGEE_MISSING)).await;
                    }
                }
            } else {
                None
            };
            login(shared, session, transferred, bungee).await
        }
    }
}

async fn reject(session: &mut Session, reason: Component) -> Result<(), ConnectionError> {
    let packet = LoginDisconnect {
        reason: JsonText(to_json(&reason)),
    };
    session
        .writer
        .send(ids::login::clientbound::LOGIN_DISCONNECT, &packet)
        .await?;
    session.writer.shutdown().await;
    Ok(())
}

enum Answer {
    Board(StatusSnapshot),
    Replied(StatusReply),
}

impl Answer {
    fn shown<'a>(&'a self, config: &'a NetworkConfig) -> Shown<'a> {
        match self {
            Self::Board(snapshot) => Shown::board(config, snapshot),
            Self::Replied(reply) => Shown::replied(reply),
        }
    }
}

async fn answer_ping<V>(
    shared: &Shared<V>,
    address: IpAddr,
    legacy: bool,
    hostname: impl FnOnce() -> String,
) -> Answer {
    let snapshot = shared.status.snapshot();
    let ping = || StatusPing {
        address,
        hostname: hostname(),
        motd: snapshot
            .motd
            .clone()
            .unwrap_or_else(|| shared.config.motd.clone()),
        legacy,
    };
    match snapshot.ping {
        PingHook::Off => Answer::Board(snapshot),
        PingHook::Notify => {
            let _ = shared.game.send(Inbound::StatusPing {
                ping: ping(),
                reply: None,
            });
            Answer::Board(snapshot)
        }
        PingHook::Ask => match settled_ping(shared, ping()).await {
            Some(reply) => Answer::Replied(reply),
            None => Answer::Board(snapshot),
        },
    }
}

async fn settled_ping<V>(shared: &Shared<V>, ping: StatusPing) -> Option<StatusReply> {
    let (reply, answer) = futures_channel::oneshot::channel();
    shared
        .game
        .send(Inbound::StatusPing {
            ping,
            reply: Some(reply),
        })
        .ok()?;
    tokio::time::timeout(STATUS_PATIENCE, answer)
        .await
        .ok()?
        .ok()
}

async fn status<V: SessionVerifier>(
    shared: &Shared<V>,
    session: &mut Session,
    intention: &Intention,
) -> Result<(), ConnectionError> {
    loop {
        let packet = session.reader.next().await?;
        let (id, body) = split_packet_id(&packet)?;
        match ServerboundStatus::decode(session.reader.protocol, id, body)? {
            ServerboundStatus::StatusRequest(_) => {
                if !shared
                    .status
                    .read(|status| status.enable_status)
                    .unwrap_or(shared.config.enable_status)
                {
                    return Ok(());
                }
                let address = session.addr.ip().to_canonical();
                let hostname = || format!("{}:{}", intention.host, intention.port);
                let answer = answer_ping(shared, address, false, hostname).await;
                let hidden = shared.status.read(|status| status.hide_online_players);
                let json = status_json(
                    &shared.config,
                    &answer.shown(&shared.config).hiding(hidden),
                    session.writer.protocol,
                );
                session
                    .writer
                    .send(
                        ids::status::clientbound::STATUS_RESPONSE,
                        &StatusResponse { json },
                    )
                    .await?;
            }
            ServerboundStatus::PingRequest(ping) => {
                session
                    .writer
                    .send(
                        ids::status::clientbound::PONG_RESPONSE,
                        &PongResponse { time: ping.time },
                    )
                    .await?;
                return Ok(());
            }
        }
    }
}

fn valid_name(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

const KEY_EXCHANGE_SERVER_ID: &str = "server";

fn speaks_key_exchange(protocol: Protocol) -> bool {
    protocol >= Protocol::V26_4
}

fn announce_protocol(name: &str, protocol: Protocol) {
    if protocol == rspigot_versions::REFERENCE {
        return;
    }
    tracing::info!(
        "{name} speaks protocol {} ({})",
        protocol.number(),
        protocol.game_versions().join(", ")
    );
}

async fn next_login(session: &mut Session) -> Result<ServerboundLogin, ConnectionError> {
    let packet = session.reader.next().await?;
    let (id, body) = split_packet_id(&packet)?;
    Ok(ServerboundLogin::decode(session.reader.protocol, id, body)?)
}

async fn login<V: SessionVerifier>(
    shared: Arc<Shared<V>>,
    mut session: Session,
    transferred: bool,
    bungee: Option<Forwarded>,
) -> Result<(), ConnectionError> {
    let limit = shared.config.login_timeout;
    let admitted =
        tokio::time::timeout(limit, admit(&shared, &mut session, transferred, bungee)).await;
    let profile = match admitted {
        Ok(admitted) => match admitted? {
            Some(profile) => profile,
            None => return Ok(()),
        },
        Err(_) => {
            reject(
                &mut session,
                Component::translatable("multiplayer.disconnect.slow_login", Vec::new()),
            )
            .await?;
            return Err(ConnectionError::TimedOut);
        }
    };
    let configured = configure(&shared.config, &mut session).await?;
    play::run(shared, session, profile, configured).await
}

async fn admit<V: SessionVerifier>(
    shared: &Arc<Shared<V>>,
    session: &mut Session,
    transferred: bool,
    bungee: Option<Forwarded>,
) -> Result<Option<GameProfile>, ConnectionError> {
    let ServerboundLogin::Hello(hello) = next_login(session).await? else {
        return Err(ConnectionError::Rejected("expected hello".to_owned()));
    };
    let forwarded = match (&shared.config.proxy, bungee) {
        (ProxyForwarding::Velocity(secret), _) => match velocity(session, secret).await? {
            Some(forwarded) => Some(forwarded),
            None => return Ok(None),
        },
        (_, forwarded) => forwarded,
    };
    if let Some(forwarded) = &forwarded {
        session.addr.set_ip(forwarded.address);
    }
    if !valid_name(&hello.name) {
        reject(
            session,
            Component::translatable("multiplayer.disconnect.invalid_player_data", Vec::new()),
        )
        .await?;
        return Ok(None);
    }
    if shared.throttled(session.addr.ip()) {
        reject(
            session,
            Component::text("Connection throttled! Please wait before reconnecting."),
        )
        .await?;
        return Ok(None);
    }
    let profile = if let Some(forwarded) = forwarded {
        GameProfile {
            id: PlayerId(forwarded.id),
            name: forwarded.name.unwrap_or_else(|| hello.name.clone()),
            properties: forwarded.properties,
        }
    } else if shared.config.online_mode {
        let authenticated = if speaks_key_exchange(session.reader.protocol) {
            exchange_keys(shared, session, &hello.name).await?
        } else {
            authenticate(shared, session, &hello.name).await?
        };
        match authenticated {
            Some(profile) => profile,
            None => return Ok(None),
        }
    } else {
        GameProfile {
            id: PlayerId::offline(&hello.name),
            name: hello.name.clone(),
            properties: Vec::new(),
        }
    };
    tracing::info!("UUID of player {} is {}", profile.name, profile.id);
    announce_protocol(&profile.name, session.reader.protocol);
    if let PreLoginVerdict::Refused(message) =
        pre_login(shared, &profile, session.addr.ip(), transferred).await?
    {
        reject(session, Component::text(message)).await?;
        return Ok(None);
    }
    if speaks_key_exchange(session.reader.protocol) {
        finish_after_setup(shared, session, &profile).await?;
    } else {
        finish_after_compression(shared, session, &profile).await?;
    }
    Ok(Some(profile))
}

async fn finish_after_compression<V>(
    shared: &Shared<V>,
    session: &mut Session,
    profile: &GameProfile,
) -> Result<(), ConnectionError> {
    if let Some(threshold) = shared.config.compression_threshold {
        session
            .writer
            .send(
                ids::login::clientbound::LOGIN_COMPRESSION,
                &LoginCompression {
                    threshold: threshold as i32,
                },
            )
            .await?;
        compress(shared, session, threshold);
    }
    send_login_finished(shared, session, profile, 0).await?;
    acknowledged(session).await
}

async fn finish_after_setup<V>(
    shared: &Shared<V>,
    session: &mut Session,
    profile: &GameProfile,
) -> Result<(), ConnectionError> {
    let threshold = shared.config.compression_threshold;
    if let Some(threshold) = threshold {
        session
            .writer
            .send(
                ids::login::clientbound::SETUP_COMPRESSION,
                &SetupCompression {
                    threshold: threshold as i32,
                },
            )
            .await?;
    }
    let options = threshold.map_or(0, |_| OPTION_COMPRESSION);
    send_login_finished(shared, session, profile, options).await?;
    acknowledged(session).await?;
    if let Some(threshold) = threshold {
        compress(shared, session, threshold);
    }
    Ok(())
}

fn compress<V>(shared: &Shared<V>, session: &mut Session, threshold: usize) {
    session.writer.encoder.set_compression(Some(Compression {
        threshold,
        level: shared.config.compression_level,
    }));
    session.reader.decoder.set_compression(Some(threshold));
}

async fn send_login_finished<V>(
    shared: &Shared<V>,
    session: &mut Session,
    profile: &GameProfile,
    options: u8,
) -> Result<(), ConnectionError> {
    let finished = LoginFinished {
        profile: wire_profile(profile),
        session_id: shared.session_id,
        options,
    };
    session
        .writer
        .send(ids::login::clientbound::LOGIN_FINISHED, &finished)
        .await
}

async fn acknowledged(session: &mut Session) -> Result<(), ConnectionError> {
    loop {
        match next_login(session).await? {
            ServerboundLogin::LoginAcknowledged(_) => return Ok(()),
            ServerboundLogin::CustomQueryAnswer(_) | ServerboundLogin::CookieResponse(_) => {}
            _ => {
                return Err(ConnectionError::Rejected(
                    "unexpected login packet".to_owned(),
                ));
            }
        }
    }
}

async fn velocity(
    session: &mut Session,
    secret: &[u8],
) -> Result<Option<Forwarded>, ConnectionError> {
    const TRANSACTION: i32 = 100;
    let query = CustomQuery {
        transaction_id: TRANSACTION,
        channel: identifier(proxy::VELOCITY_CHANNEL)?,
        data: vec![proxy::MAX_FORWARDING_VERSION],
    };
    session
        .writer
        .send(ids::login::clientbound::CUSTOM_QUERY, &query)
        .await?;
    loop {
        let ServerboundLogin::CustomQueryAnswer(answer) = next_login(session).await? else {
            return Err(ConnectionError::Rejected(
                "expected the forwarding answer".to_owned(),
            ));
        };
        if answer.transaction_id != TRANSACTION {
            continue;
        }
        let Some(payload) = answer.payload else {
            reject(session, Component::text(proxy::VELOCITY_REQUIRED)).await?;
            return Ok(None);
        };
        return match proxy::verify_velocity(secret, &payload, session.reader.protocol) {
            Ok(forwarded) => Ok(Some(forwarded)),
            Err(error) => {
                tracing::warn!("Rejected forwarding data from {}: {error}", session.addr);
                reject(session, Component::text(proxy::VELOCITY_BAD_SIGNATURE)).await?;
                Ok(None)
            }
        };
    }
}

async fn pre_login<V>(
    shared: &Shared<V>,
    profile: &GameProfile,
    address: std::net::IpAddr,
    transferred: bool,
) -> Result<PreLoginVerdict, ConnectionError> {
    let (reply, verdict) = crossbeam_channel::bounded(1);
    shared
        .game
        .send(Inbound::PreLogin {
            name: profile.name.clone(),
            id: profile.id,
            address,
            transferred,
            reply,
        })
        .map_err(|_| ConnectionError::Closed)?;
    tokio::task::spawn_blocking(move || verdict.recv())
        .await
        .map_err(|e| ConnectionError::Rejected(e.to_string()))?
        .map_err(|_| ConnectionError::Closed)
}

async fn authenticate<V: SessionVerifier>(
    shared: &Arc<Shared<V>>,
    session: &mut Session,
    name: &str,
) -> Result<Option<GameProfile>, ConnectionError> {
    let challenge: [u8; 4] = rand::random();
    let hello = ClientboundHello {
        server_id: String::new(),
        public_key: shared.key.public_der().to_vec(),
        challenge: challenge.to_vec(),
        should_authenticate: true,
    };
    session
        .writer
        .send(ids::login::clientbound::HELLO, &hello)
        .await?;
    let ServerboundLogin::Key(key) = next_login(session).await? else {
        return Err(ConnectionError::Rejected("expected key".to_owned()));
    };
    let decrypted_challenge = shared
        .key
        .decrypt(&key.encrypted_challenge)
        .map_err(|e| ConnectionError::Rejected(e.to_string()))?;
    if decrypted_challenge != challenge {
        return Err(ConnectionError::Rejected("challenge mismatch".to_owned()));
    }
    let secret = shared
        .key
        .decrypt(&key.encrypted_secret)
        .map_err(|e| ConnectionError::Rejected(e.to_string()))?;
    let secret: [u8; 16] = secret
        .try_into()
        .map_err(|_| ConnectionError::Rejected("bad shared secret".to_owned()))?;
    session.writer.encoder.enable_encryption(&secret);
    session.reader.decoder.enable_encryption(&secret);
    let hash = rspigot_protocol::crypto::server_hash("", &secret, shared.key.public_der());
    verify_session(shared, session, name, hash).await
}

async fn exchange_keys<V: SessionVerifier>(
    shared: &Arc<Shared<V>>,
    session: &mut Session,
    name: &str,
) -> Result<Option<GameProfile>, ConnectionError> {
    let salt: i64 = rand::random();
    let exchange = KeyExchange::new(
        Side::Server,
        session.reader.protocol,
        salt,
        KEY_EXCHANGE_SERVER_ID,
        shared.exchange_key.private_bytes(),
        true,
    );
    let offer = ClientboundKey {
        salt,
        server_id: KEY_EXCHANGE_SERVER_ID.to_owned(),
        server_key: exchange.public_der().to_vec(),
        should_authenticate: true,
    };
    session
        .writer
        .send(ids::login::clientbound::KEY, &offer)
        .await?;
    let ServerboundLogin::SessionKey(answer) = next_login(session).await? else {
        return Err(ConnectionError::Rejected("expected key".to_owned()));
    };
    let keys = exchange
        .session_keys(&answer.client_key, name)
        .map_err(|e| ConnectionError::Rejected(e.to_string()))?;
    keys.verify_integrity(&answer.signature)
        .map_err(|e| ConnectionError::Rejected(e.to_string()))?;
    let verified = verify_session(shared, session, name, keys.session_id().to_owned()).await?;
    let Some(profile) = verified else {
        return Ok(None);
    };
    session
        .writer
        .send(
            ids::login::clientbound::APPLY_OPTIONS,
            &ApplyOptions {
                options: OPTION_ENCRYPTION,
            },
        )
        .await?;
    let ServerboundLogin::OptionsApplied(_) = next_login(session).await? else {
        return Err(ConnectionError::Rejected(
            "expected options applied".to_owned(),
        ));
    };
    session
        .writer
        .encoder
        .enable_encryption_with_key(keys.outgoing());
    session
        .reader
        .decoder
        .enable_encryption_with_key(keys.incoming());
    Ok(Some(profile))
}

async fn verify_session<V: SessionVerifier>(
    shared: &Arc<Shared<V>>,
    session: &mut Session,
    name: &str,
    hash: String,
) -> Result<Option<GameProfile>, ConnectionError> {
    let verifier = Arc::clone(&shared.verifier);
    let username = name.to_owned();
    let ip = shared
        .config
        .prevent_proxy_connections
        .then(|| session.addr.ip());
    let result = tokio::task::spawn_blocking(move || verifier.verify(&username, &hash, ip))
        .await
        .map_err(|e| ConnectionError::Rejected(e.to_string()))?;
    match result {
        Ok(profile) => Ok(Some(profile)),
        Err(error) => {
            tracing::info!("Disconnecting {name} ({}): {error}", session.addr);
            reject(
                session,
                Component::translatable("multiplayer.disconnect.unverified_username", Vec::new()),
            )
            .await?;
            Ok(None)
        }
    }
}

fn wire_profile(profile: &GameProfile) -> WireProfile {
    WireProfile {
        id: profile.id.0,
        name: profile.name.clone(),
        properties: profile
            .properties
            .iter()
            .map(|p: &ProfileProperty| WireProperty {
                name: p.name.clone(),
                value: p.value.clone(),
                signature: p.signature.clone(),
            })
            .collect(),
    }
}

pub fn client_settings(info: &ClientInformation) -> ClientSettings {
    ClientSettings {
        locale: info.language.clone(),
        view_distance: info.view_distance.clamp(2, 32) as u8,
        chat_colors: info.chat_colors,
        skin_parts: info.model_customisation,
        main_hand: match info.main_hand {
            rspigot_protocol::common::MainHand::Left => MainHand::Left,
            rspigot_protocol::common::MainHand::Right => MainHand::Right,
        },
        chat_visibility: match info.chat_visibility {
            rspigot_protocol::common::ChatVisibility::Full => ChatVisibility::Full,
            rspigot_protocol::common::ChatVisibility::System => ChatVisibility::System,
            rspigot_protocol::common::ChatVisibility::Hidden => ChatVisibility::Hidden,
        },
        allows_listing: info.allows_listing,
    }
}

fn brand_payload(protocol: Protocol, brand: &str) -> Vec<u8> {
    let mut data = Vec::with_capacity(brand.len() + 2);
    brand.encode(protocol, &mut data);
    data
}

pub(crate) fn update_tags(ids: Ids) -> Result<UpdateTags, ConnectionError> {
    update_tags_with(ids, rspigot_data::tags::published().as_deref())
}

fn network_tag(
    ids: Ids,
    registry: &str,
    name: &str,
    entries: &[u32],
) -> Result<NetworkTag, ConnectionError> {
    let entries = entries.iter().map(|entry| *entry as i32);
    Ok(NetworkTag {
        name: identifier(name)?,
        entries: match StaticRegistry::from_name(registry) {
            Some(registry) => entries
                .filter_map(|entry| ids.native_image(registry, entry))
                .collect(),
            None => entries.collect(),
        },
    })
}

fn update_tags_with(ids: Ids, overlay: Option<&TagOverlay>) -> Result<UpdateTags, ConnectionError> {
    let plan = ids.config_plan();
    let sent = if plan.extra_tags.is_empty() {
        Vec::new()
    } else {
        let entries = rspigot_core::pack_data::registry_overlay::published();
        client_registries(ids, entries.as_deref())?
    };
    tags_packet(ids, overlay, &sent)
}

fn add_extra_tags(
    registries: &mut Vec<RegistryTags>,
    extra: &ExtraTags,
    sent: &[RegistryData],
) -> Result<(), ConnectionError> {
    let found = registries
        .iter()
        .position(|tagged| tagged.registry.as_str() == extra.registry);
    let index = match found {
        Some(index) => index,
        None => {
            registries.push(RegistryTags {
                registry: identifier(extra.registry)?,
                tags: Vec::new(),
            });
            registries.len() - 1
        }
    };
    let tags = &mut registries[index].tags;
    let entries_sent = sent
        .iter()
        .find(|data| data.registry.as_str() == extra.registry)
        .map_or(&[][..], |data| &data.entries);
    for added in extra.tags {
        if tags.iter().any(|tag| tag.name.as_str() == added.name) {
            continue;
        }
        let entries = match added.entries {
            TagEntries::Ids(ids) => ids.to_vec(),
            TagEntries::Names(names) => names
                .iter()
                .filter_map(|name| {
                    entries_sent
                        .iter()
                        .position(|entry| entry.id.as_str() == *name)
                })
                .map(|index| index as i32)
                .collect(),
        };
        tags.push(NetworkTag {
            name: identifier(added.name)?,
            entries,
        });
    }
    Ok(())
}

fn tags_packet(
    ids: Ids,
    overlay: Option<&TagOverlay>,
    sent: &[RegistryData],
) -> Result<UpdateTags, ConnectionError> {
    let skipped = ids.registry_gaps().skipped_registries;
    let mut registries = Vec::with_capacity(rspigot_data::tags::TAGS.len());
    for registry in rspigot_data::tags::TAGS
        .iter()
        .filter(|registry| !skipped.contains(&registry.registry))
    {
        let changed = overlay.and_then(|overlay| {
            overlay
                .registries()
                .find(|(name, _)| *name == registry.registry)
                .map(|(_, tags)| tags)
        });
        let mut tags = Vec::with_capacity(registry.tags.len());
        for (name, entries) in registry.tags {
            let entries = changed
                .and_then(|changed| changed.get(*name))
                .map_or(*entries, |merged| *merged);
            tags.push(network_tag(ids, registry.registry, name, entries)?);
        }
        if let Some(changed) = changed {
            for (name, entries) in changed {
                if rspigot_data::tags::static_tag(registry.registry, name).is_none() {
                    tags.push(network_tag(ids, registry.registry, name, entries)?);
                }
            }
        }
        registries.push(RegistryTags {
            registry: identifier(registry.registry)?,
            tags,
        });
    }
    if let Some(overlay) = overlay {
        for (registry, changed) in overlay.registries() {
            let listed = rspigot_data::tags::TAGS
                .iter()
                .any(|known| known.registry == registry);
            let received = rspigot_data::registries::static_entries(registry).is_some()
                || rspigot_data::registries::synced_entries(registry).is_some();
            if listed || !received || skipped.contains(&registry) {
                continue;
            }
            let mut tags = Vec::with_capacity(changed.len());
            for (name, entries) in changed {
                tags.push(network_tag(ids, registry, name, entries)?);
            }
            registries.push(RegistryTags {
                registry: identifier(registry)?,
                tags,
            });
        }
    }
    for extra in ids.config_plan().extra_tags {
        add_extra_tags(&mut registries, extra, sent)?;
    }
    Ok(UpdateTags { registries })
}

pub struct Configured {
    pub settings: ClientSettings,
    pub packs: Vec<(Uuid, ResourcePackStatus)>,
    pub inputs: Vec<rspigot_core::events::PlayerInput>,
}

pub(crate) trait ConfigWire {
    fn protocol(&self) -> Protocol;
    async fn read(&mut self) -> Result<Vec<u8>, ConnectionError>;
    fn queue<P: Encode + ?Sized>(
        &mut self,
        kind: PacketKind,
        packet: &P,
    ) -> Result<(), ConnectionError>;
    async fn flush(&mut self) -> Result<(), ConnectionError>;
    async fn close(&mut self);
}

impl ConfigWire for Session {
    fn protocol(&self) -> Protocol {
        self.writer.protocol
    }

    async fn read(&mut self) -> Result<Vec<u8>, ConnectionError> {
        self.reader.next().await
    }

    fn queue<P: Encode + ?Sized>(
        &mut self,
        kind: PacketKind,
        packet: &P,
    ) -> Result<(), ConnectionError> {
        self.writer.queue(kind, packet)
    }

    async fn flush(&mut self) -> Result<(), ConnectionError> {
        self.writer.flush().await
    }

    async fn close(&mut self) {
        self.writer.shutdown().await;
    }
}

pub(crate) struct Relay<'a> {
    pub reader: &'a mut PacketReader,
    pub link: &'a NetLink,
}

impl ConfigWire for Relay<'_> {
    fn protocol(&self) -> Protocol {
        self.reader.protocol
    }

    async fn read(&mut self) -> Result<Vec<u8>, ConnectionError> {
        self.reader.next().await
    }

    fn queue<P: Encode + ?Sized>(
        &mut self,
        kind: PacketKind,
        packet: &P,
    ) -> Result<(), ConnectionError> {
        let id = crate::wire_id(self.protocol(), kind)?;
        let mut body = Vec::new();
        packet.encode(self.protocol(), &mut body);
        self.link.raw(id, body);
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), ConnectionError> {
        Ok(())
    }

    async fn close(&mut self) {
        self.link.close();
    }
}

pub(crate) struct Raw<'a>(pub &'a [u8]);

impl Encode for Raw<'_> {
    fn encode(&self, _protocol: Protocol, out: &mut Vec<u8>) {
        out.extend_from_slice(self.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Known,
    Conduct,
    Pack,
    Finish,
}

fn terminal(status: ResourcePackStatus) -> bool {
    !matches!(
        status,
        ResourcePackStatus::Accepted | ResourcePackStatus::Downloaded
    )
}

fn pack_failed(status: ResourcePackStatus) -> bool {
    matches!(
        status,
        ResourcePackStatus::Declined
            | ResourcePackStatus::FailedDownload
            | ResourcePackStatus::InvalidUrl
            | ResourcePackStatus::FailedReload
    )
}

async fn enter<W: ConfigWire>(
    config: &NetworkConfig,
    wire: &mut W,
    mut next: Stage,
) -> Result<Stage, ConnectionError> {
    use ids::configuration::clientbound as cb;
    if next == Stage::Conduct {
        if let Some(text) = &config.code_of_conduct {
            wire.queue(cb::CODE_OF_CONDUCT, &CodeOfConduct { text: text.clone() })?;
            wire.flush().await?;
            return Ok(Stage::Conduct);
        }
        next = Stage::Pack;
    }
    if next == Stage::Pack
        && let Some(offer) = &config.resource_pack
    {
        wire.queue(cb::RESOURCE_PACK_PUSH, &crate::extras::wire_pack(offer))?;
        wire.flush().await?;
        return Ok(Stage::Pack);
    }
    wire.queue(cb::FINISH_CONFIGURATION, &ClientboundFinishConfiguration)?;
    wire.flush().await?;
    Ok(Stage::Finish)
}

pub(crate) async fn configure<W: ConfigWire>(
    config: &NetworkConfig,
    wire: &mut W,
) -> Result<Configured, ConnectionError> {
    use ids::configuration::clientbound as cb;
    wire.queue(
        cb::CUSTOM_PAYLOAD,
        &ClientboundCustomPayload {
            channel: identifier("minecraft:brand")?,
            data: brand_payload(wire.protocol(), &config.brand),
        },
    )?;
    if !config.server_links.is_empty() {
        wire.queue(
            cb::SERVER_LINKS,
            &crate::extras::wire_links(&config.server_links),
        )?;
    }
    let features = rspigot_core::functions::enabled_features()
        .iter()
        .map(|feature| identifier(feature))
        .collect::<Result<Vec<_>, _>>()?;
    wire.queue(
        cb::UPDATE_ENABLED_FEATURES,
        &UpdateEnabledFeatures { features },
    )?;
    let core = rspigot_data::KNOWN_PACK;
    let core_versions = Ids::of(wire.protocol()).config_plan().core_pack_versions;
    wire.queue(
        cb::SELECT_KNOWN_PACKS,
        &ClientboundSelectKnownPacks {
            packs: core_versions
                .iter()
                .map(|version| KnownPack {
                    namespace: core.namespace.to_owned(),
                    id: core.id.to_owned(),
                    version: (*version).to_owned(),
                })
                .collect(),
        },
    )?;
    wire.flush().await?;
    let mut settings = ClientSettings::default();
    let mut packs = Vec::new();
    let mut inputs = Vec::new();
    let mut registries_sent = false;
    let mut stage = Stage::Known;
    let mut alive = ConfigAlive::new(config);
    loop {
        alive.pulse(wire).await?;
        let packet = match tokio::time::timeout(alive.wait(), wire.read()).await {
            Ok(packet) => packet?,
            Err(_) => continue,
        };
        let (id, body) = split_packet_id(&packet)?;
        match ServerboundConfiguration::decode(wire.protocol(), id, body)? {
            ServerboundConfiguration::ClientInformation(info) => settings = client_settings(&info),
            ServerboundConfiguration::SelectKnownPacks(selected) if !registries_sent => {
                let knows_core = selected.packs.iter().any(|p| {
                    p.namespace == core.namespace
                        && p.id == core.id
                        && core_versions.contains(&p.version.as_str())
                });
                if !knows_core {
                    let reason = Component::text(format!(
                        "This server requires the vanilla {} data (minecraft:core).",
                        core_versions.join(" or ")
                    ));
                    send_configuration_disconnect(wire, &reason).await?;
                    return Err(ConnectionError::Rejected(
                        "client lacks minecraft:core".to_owned(),
                    ));
                }
                send_registries(wire).await?;
                registries_sent = true;
                stage = enter(config, wire, Stage::Conduct).await?;
            }
            ServerboundConfiguration::AcceptCodeOfConduct(_) if stage == Stage::Conduct => {
                stage = enter(config, wire, Stage::Pack).await?;
            }
            ServerboundConfiguration::ResourcePack(answer) => {
                let status = pack_status(answer.action);
                packs.push((answer.id, status));
                let required = config
                    .resource_pack
                    .as_ref()
                    .is_some_and(|pack| pack.required);
                if stage == Stage::Pack && terminal(status) {
                    if required && pack_failed(status) {
                        let reason = Component::translatable(
                            rspigot_core::client_extras::REQUIRED_PACK_DISCONNECT,
                            Vec::new(),
                        );
                        send_configuration_disconnect(wire, &reason).await?;
                        return Err(ConnectionError::Rejected(
                            "required resource pack refused".to_owned(),
                        ));
                    }
                    stage = enter(config, wire, Stage::Finish).await?;
                }
            }
            ServerboundConfiguration::FinishConfiguration(_) if stage == Stage::Finish => {
                return Ok(Configured {
                    settings,
                    packs,
                    inputs,
                });
            }
            ServerboundConfiguration::KeepAlive(KeepAlive { id }) => alive.answer(wire, id).await?,
            other => inputs.extend(crate::decode::configuration_input(other)),
        }
    }
}

pub(crate) async fn reconfigure<V>(
    shared: &Shared<V>,
    reader: &mut PacketReader,
    link: &NetLink,
) -> Result<Configured, ConnectionError> {
    let mut relay = Relay { reader, link };
    configure(&shared.config, &mut relay).await
}

pub(crate) async fn send_configuration_disconnect<W: ConfigWire>(
    wire: &mut W,
    reason: &Component,
) -> Result<(), ConnectionError> {
    let packet = rspigot_protocol::common::Disconnect {
        reason: rspigot_protocol::types::Text(crate::text::to_nbt(reason)),
    };
    wire.queue(ids::configuration::clientbound::DISCONNECT, &packet)?;
    wire.flush().await?;
    wire.close().await;
    Ok(())
}

fn registry_entries(
    registry: &rspigot_data::registries::SyncedRegistry,
    overlay: Option<&rspigot_core::pack_data::registry_overlay::RegistryOverlay>,
) -> Result<Vec<RegistryEntry>, ConnectionError> {
    let replacement = |entry: &str| {
        overlay
            .and_then(|overlay| overlay.get(registry.id, entry))
            .and_then(|found| found.data.clone())
            .map(Tag::Compound)
    };
    let mut entries = registry
        .entries
        .iter()
        .map(|entry| {
            Ok(RegistryEntry {
                id: identifier(entry)?,
                data: replacement(entry),
            })
        })
        .collect::<Result<Vec<_>, ConnectionError>>()?;
    for added in overlay.map_or(&[][..], |overlay| overlay.entries(registry.id)) {
        if registry.entries.contains(&added.id.as_str()) {
            continue;
        }
        entries.push(RegistryEntry {
            id: identifier(&added.id)?,
            data: added.data.clone().map(Tag::Compound),
        });
    }
    Ok(entries)
}

fn bare_entry(entry: &str) -> Result<RegistryEntry, ConnectionError> {
    Ok(RegistryEntry {
        id: identifier(entry)?,
        data: None,
    })
}

fn sent_registries(
    plan: &ConfigPlan,
    overlay: Option<&rspigot_core::pack_data::registry_overlay::RegistryOverlay>,
) -> Result<Vec<RegistryData>, ConnectionError> {
    let mut registries = Vec::new();
    for registry in rspigot_data::registries::SYNCED {
        let mut entries = registry_entries(registry, overlay)?;
        for added in plan
            .extra_entries
            .iter()
            .filter(|extra| extra.registry == registry.id)
            .flat_map(|extra| extra.entries)
        {
            let added = bare_entry(added)?;
            if entries.iter().all(|entry| entry.id != added.id) {
                entries.push(added);
            }
        }
        registries.push(RegistryData {
            registry: identifier(registry.id)?,
            entries,
        });
    }
    for extra in plan.extra_registries {
        registries.push(RegistryData {
            registry: identifier(extra.registry)?,
            entries: extra
                .entries
                .iter()
                .map(|entry| bare_entry(entry))
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(registries)
}

fn client_registries(
    ids: Ids,
    overlay: Option<&rspigot_core::pack_data::registry_overlay::RegistryOverlay>,
) -> Result<Vec<RegistryData>, ConnectionError> {
    let gaps = ids.registry_gaps();
    let mut registries = sent_registries(ids.config_plan(), overlay)?;
    registries.retain(|data| !gaps.skipped_registries.contains(&data.registry.as_str()));
    for synced in gaps.entries_with_data {
        let missing = registries
            .iter_mut()
            .filter(|data| data.registry.as_str() == synced.registry)
            .flat_map(|data| &mut data.entries)
            .find(|entry| entry.id.as_str() == synced.entry && entry.data.is_none());
        if let Some(entry) = missing {
            entry.data = serde_json::from_str(synced.json)
                .ok()
                .map(|value| rspigot_core::pack_data::registry_overlay::json_to_nbt(&value));
        }
    }
    Ok(registries)
}

async fn send_registries<W: ConfigWire>(wire: &mut W) -> Result<(), ConnectionError> {
    let overlay = rspigot_core::pack_data::registry_overlay::published();
    let ids = Ids::of(wire.protocol());
    let registries = client_registries(ids, overlay.as_deref())?;
    for packet in &registries {
        wire.queue(ids::configuration::clientbound::REGISTRY_DATA, packet)?;
    }
    let tags = tags_packet(ids, rspigot_data::tags::published().as_deref(), &registries)?;
    wire.queue(ids::configuration::clientbound::UPDATE_TAGS, &tags)?;
    wire.flush().await
}

#[cfg(test)]
mod tests {
    use rspigot_protocol::Protocol;

    use super::*;

    #[tokio::test]
    async fn a_session_speaks_the_reference_until_told() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a free port");
        let address = listener.local_addr().expect("bound");
        let _client = tokio::net::TcpStream::connect(address)
            .await
            .expect("connected");
        let (stream, peer) = listener.accept().await.expect("accepted");
        let timeout = Duration::from_secs(1);
        let mut session = Session::new(stream, peer, timeout, timeout);
        assert_eq!(session.reader.protocol, rspigot_versions::REFERENCE);
        assert_eq!(session.writer.protocol, rspigot_versions::REFERENCE);
        session.speak(Protocol::V26_4_1);
        assert_eq!(session.reader.protocol, Protocol::V26_4_1);
        assert_eq!(session.writer.protocol, Protocol::V26_4_1);
    }

    #[tokio::test]
    async fn a_flush_toward_a_client_that_never_reads_times_out() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a free port");
        let address = listener.local_addr().expect("bound");
        let client = tokio::net::TcpStream::connect(address)
            .await
            .expect("connected");
        let (stream, _) = listener.accept().await.expect("accepted");
        let (_, write) = stream.into_split();
        let mut writer = PacketWriter {
            protocol: rspigot_versions::REFERENCE,
            stream: write,
            encoder: FrameEncoder::new(),
            body: Vec::new(),
            pending: vec![0u8; 64 * 1024 * 1024],
            write_timeout: Duration::from_millis(200),
        };
        let started = std::time::Instant::now();
        let result = writer.flush().await;
        assert!(matches!(result, Err(ConnectionError::WriteTimedOut)));
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(client);
    }

    struct Script {
        protocol: Protocol,
        incoming: std::collections::VecDeque<Vec<u8>>,
        sent: Vec<(PacketKind, Vec<u8>)>,
        closed: bool,
        stall: bool,
    }

    impl Script {
        fn new() -> Self {
            Self::speaking(Protocol::V26_3)
        }

        fn speaking(protocol: Protocol) -> Self {
            Self {
                protocol,
                incoming: std::collections::VecDeque::new(),
                sent: Vec::new(),
                closed: false,
                stall: false,
            }
        }

        fn says<P: Encode>(&mut self, kind: PacketKind, packet: &P) {
            let mut bytes = Vec::new();
            let id = kind.id(self.protocol).unwrap();
            rspigot_protocol::write_packet_with_id(self.protocol, id, packet, &mut bytes);
            self.incoming.push_back(bytes);
        }

        fn knows_core(&mut self) {
            self.knows_core_of(rspigot_data::KNOWN_PACK.version);
        }

        fn knows_core_of(&mut self, version: &str) {
            let core = rspigot_data::KNOWN_PACK;
            self.says(
                ids::configuration::serverbound::SELECT_KNOWN_PACKS,
                &rspigot_protocol::configuration::ServerboundSelectKnownPacks {
                    packs: vec![KnownPack {
                        namespace: core.namespace.to_owned(),
                        id: core.id.to_owned(),
                        version: version.to_owned(),
                    }],
                },
            );
        }

        fn answers(&mut self, action: rspigot_protocol::common::ResourcePackAction) {
            self.says(
                ids::configuration::serverbound::RESOURCE_PACK,
                &rspigot_protocol::common::ResourcePackResponse {
                    id: Uuid::from_u128(5),
                    action,
                },
            );
        }

        fn finishes(&mut self) {
            self.says(
                ids::configuration::serverbound::FINISH_CONFIGURATION,
                &rspigot_protocol::configuration::ServerboundFinishConfiguration,
            );
        }

        fn ids(&self) -> Vec<PacketKind> {
            self.sent.iter().map(|(id, _)| *id).collect()
        }
    }

    impl ConfigWire for Script {
        fn protocol(&self) -> Protocol {
            self.protocol
        }

        async fn read(&mut self) -> Result<Vec<u8>, ConnectionError> {
            match self.incoming.pop_front() {
                Some(packet) => Ok(packet),
                None if self.stall => std::future::pending().await,
                None => Err(ConnectionError::Closed),
            }
        }

        fn queue<P: Encode + ?Sized>(
            &mut self,
            kind: PacketKind,
            packet: &P,
        ) -> Result<(), ConnectionError> {
            let mut body = Vec::new();
            packet.encode(self.protocol, &mut body);
            self.sent.push((kind, body));
            Ok(())
        }

        async fn flush(&mut self) -> Result<(), ConnectionError> {
            Ok(())
        }

        async fn close(&mut self) {
            self.closed = true;
        }
    }

    fn pack_config(required: bool) -> crate::NetworkConfig {
        crate::NetworkConfig {
            resource_pack: Some(rspigot_core::client_extras::ResourcePackOffer {
                id: Uuid::from_u128(5),
                url: "https://example.org/p.zip".to_owned(),
                hash: "ab".to_owned(),
                required,
                prompt: None,
            }),
            ..crate::NetworkConfig::default()
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[test]
    fn client_information_keeps_chat_visibility_and_listing() {
        use rspigot_protocol::common as wire;
        let info = wire::ClientInformation {
            language: "fr_fr".to_owned(),
            view_distance: 6,
            chat_visibility: wire::ChatVisibility::Hidden,
            chat_colors: true,
            model_customisation: 0,
            main_hand: wire::MainHand::Right,
            text_filtering_enabled: false,
            allows_listing: false,
            particle_status: wire::ParticleStatus::All,
        };
        let settings = client_settings(&info);
        assert_eq!(settings.chat_visibility, ChatVisibility::Hidden);
        assert!(!settings.allows_listing);
    }

    #[test]
    fn a_stalled_configuration_gets_keep_alives_then_a_timeout_kick() {
        use ids::configuration::clientbound as cb;
        let config = crate::NetworkConfig {
            keep_alive_interval: Duration::from_millis(20),
            keep_alive_timeout: Duration::from_millis(60),
            ..crate::NetworkConfig::default()
        };
        let mut wire = Script::new();
        wire.stall = true;
        wire.knows_core();
        let result = run(configure(&config, &mut wire));
        assert!(matches!(result, Err(ConnectionError::TimedOut)));
        let ids = wire.ids();
        assert!(ids.contains(&cb::KEEP_ALIVE));
        assert_eq!(ids.last(), Some(&cb::DISCONNECT));
        assert!(wire.closed);
    }

    #[test]
    fn a_configuration_keep_alive_answer_keeps_the_client() {
        use ids::configuration::clientbound as cb;
        let config = crate::NetworkConfig {
            keep_alive_interval: Duration::from_millis(20),
            keep_alive_timeout: Duration::from_millis(60),
            ..crate::NetworkConfig::default()
        };
        let mut wire = Script::new();
        wire.stall = true;
        let mut alive = ConfigAlive::new(&config);
        run(async {
            tokio::time::sleep(Duration::from_millis(25)).await;
            alive.pulse(&mut wire).await.unwrap();
            let id = wire
                .sent
                .iter()
                .find(|(id, _)| *id == cb::KEEP_ALIVE)
                .unwrap();
            let id = i64::from_be_bytes(id.1[..8].try_into().unwrap());
            alive.answer(&mut wire, id).await.unwrap();
            tokio::time::sleep(Duration::from_millis(25)).await;
            alive.pulse(&mut wire).await.unwrap();
        });
        assert_eq!(
            wire.ids()
                .iter()
                .filter(|id| **id == cb::KEEP_ALIVE)
                .count(),
            2
        );
        assert!(!wire.closed);
    }

    #[test]
    fn a_required_pack_holds_the_finish_until_it_is_loaded() {
        use ids::configuration::clientbound as cb;
        use rspigot_protocol::common::ResourcePackAction as Action;
        let config = pack_config(true);
        let mut wire = Script::new();
        wire.knows_core();
        wire.answers(Action::Accepted);
        wire.answers(Action::Downloaded);
        wire.answers(Action::SuccessfullyLoaded);
        wire.finishes();
        let configured = run(configure(&config, &mut wire)).unwrap();
        let sent = wire.ids();
        let push = sent
            .iter()
            .position(|id| *id == cb::RESOURCE_PACK_PUSH)
            .unwrap();
        let finish = sent
            .iter()
            .position(|id| *id == cb::FINISH_CONFIGURATION)
            .unwrap();
        assert!(push < finish);
        assert_eq!(
            sent.iter()
                .filter(|id| **id == cb::FINISH_CONFIGURATION)
                .count(),
            1
        );
        assert_eq!(configured.packs.len(), 3);
        assert_eq!(
            configured.packs[2],
            (Uuid::from_u128(5), ResourcePackStatus::SuccessfullyLoaded)
        );
    }

    #[test]
    fn configuration_cookie_click_and_brand_packets_are_kept_for_play() {
        use rspigot_core::events::PlayerInput;
        use rspigot_protocol::common::{
            CookieResponse, CustomClickAction, ServerboundCustomPayload,
        };
        let config = crate::NetworkConfig::default();
        let mut wire = Script::new();
        wire.knows_core();
        let mut brand = vec![6];
        brand.extend_from_slice(b"fabric");
        wire.says(
            ids::configuration::serverbound::CUSTOM_PAYLOAD,
            &ServerboundCustomPayload {
                channel: identifier("minecraft:brand").unwrap(),
                data: brand,
            },
        );
        wire.says(
            ids::configuration::serverbound::CUSTOM_PAYLOAD,
            &ServerboundCustomPayload {
                channel: identifier("mg:lobby").unwrap(),
                data: vec![4, 2],
            },
        );
        wire.says(
            ids::configuration::serverbound::COOKIE_RESPONSE,
            &CookieResponse {
                key: identifier("a:b").unwrap(),
                payload: Some(vec![1, 2]),
            },
        );
        wire.says(
            ids::configuration::serverbound::CUSTOM_CLICK_ACTION,
            &CustomClickAction {
                id: identifier("shop:buy").unwrap(),
                payload: None,
            },
        );
        wire.finishes();
        let configured = run(configure(&config, &mut wire)).unwrap();
        assert_eq!(
            configured.inputs,
            vec![
                PlayerInput::ClientBrand("fabric".to_owned()),
                PlayerInput::CustomPayload {
                    channel: "mg:lobby".to_owned(),
                    data: vec![4, 2],
                },
                PlayerInput::CookieResponse {
                    key: "a:b".to_owned(),
                    payload: Some(vec![1, 2]),
                },
                PlayerInput::CustomClick {
                    id: "shop:buy".to_owned(),
                    data: None,
                },
            ]
        );
    }

    #[test]
    fn the_finish_is_not_sent_while_the_pack_is_only_accepted() {
        use ids::configuration::clientbound as cb;
        use rspigot_protocol::common::ResourcePackAction as Action;
        let config = pack_config(true);
        let mut wire = Script::new();
        wire.knows_core();
        wire.answers(Action::Accepted);
        wire.answers(Action::Downloaded);
        let result = run(configure(&config, &mut wire));
        assert!(matches!(result, Err(ConnectionError::Closed)));
        assert!(!wire.ids().contains(&cb::FINISH_CONFIGURATION));
    }

    #[test]
    fn a_declined_required_pack_is_kicked_with_the_vanilla_message() {
        use ids::configuration::clientbound as cb;
        use rspigot_protocol::common::ResourcePackAction as Action;
        let config = pack_config(true);
        let mut wire = Script::new();
        wire.knows_core();
        wire.answers(Action::Declined);
        let result = run(configure(&config, &mut wire));
        assert!(matches!(result, Err(ConnectionError::Rejected(_))));
        assert!(wire.closed);
        assert!(!wire.ids().contains(&cb::FINISH_CONFIGURATION));
        let (id, body) = wire.sent.last().unwrap();
        assert_eq!(*id, cb::DISCONNECT);
        let text = String::from_utf8_lossy(body);
        assert!(text.contains("multiplayer.requiredTexturePrompt.disconnect"));
    }

    #[test]
    fn a_failed_download_of_a_required_pack_is_kicked() {
        use rspigot_protocol::common::ResourcePackAction as Action;
        let config = pack_config(true);
        let mut wire = Script::new();
        wire.knows_core();
        wire.answers(Action::FailedDownload);
        assert!(matches!(
            run(configure(&config, &mut wire)),
            Err(ConnectionError::Rejected(_))
        ));
    }

    #[test]
    fn a_declined_optional_pack_goes_on_to_play() {
        use ids::configuration::clientbound as cb;
        use rspigot_protocol::common::ResourcePackAction as Action;
        let config = pack_config(false);
        let mut wire = Script::new();
        wire.knows_core();
        wire.answers(Action::Declined);
        wire.finishes();
        let configured = run(configure(&config, &mut wire)).unwrap();
        assert!(wire.ids().contains(&cb::FINISH_CONFIGURATION));
        assert!(!wire.closed);
        assert_eq!(
            configured.packs,
            vec![(Uuid::from_u128(5), ResourcePackStatus::Declined)]
        );
    }

    #[test]
    fn a_datapack_entry_overrides_or_extends_a_synced_registry() {
        use rspigot_core::pack_data::registry_overlay::{OverlayEntry, RegistryOverlay};
        let registry = rspigot_data::registries::SYNCED
            .iter()
            .find(|registry| registry.id == "minecraft:trim_pattern")
            .unwrap();
        let first = registry.entries[0];
        let mut overlay = RegistryOverlay::default();
        let data = |value: i32| Some(rspigot_nbt::Compound::new().with("v", value));
        overlay.insert(
            registry.id,
            OverlayEntry {
                id: first.to_owned(),
                json: String::new(),
                data: data(1),
            },
        );
        overlay.insert(
            registry.id,
            OverlayEntry {
                id: "t:added".to_owned(),
                json: String::new(),
                data: data(2),
            },
        );
        let plain = registry_entries(registry, None).unwrap();
        assert!(plain.iter().all(|entry| entry.data.is_none()));
        let entries = registry_entries(registry, Some(&overlay)).unwrap();
        assert_eq!(entries.len(), registry.entries.len() + 1);
        assert!(entries[0].data.is_some());
        assert!(
            entries[1..entries.len() - 1]
                .iter()
                .all(|e| e.data.is_none())
        );
        let last = entries.last().unwrap();
        assert_eq!(last.id.to_string(), "t:added");
        assert!(last.data.is_some());
    }

    #[test]
    fn without_a_pack_the_finish_follows_the_registries() {
        use ids::configuration::clientbound as cb;
        let config = crate::NetworkConfig::default();
        let mut wire = Script::new();
        wire.knows_core();
        wire.finishes();
        run(configure(&config, &mut wire)).unwrap();
        let sent = wire.ids();
        assert!(!sent.contains(&cb::RESOURCE_PACK_PUSH));
        assert_eq!(*sent.last().unwrap(), cb::FINISH_CONFIGURATION);
    }

    #[test]
    fn the_server_links_are_sent_before_the_features_with_the_bug_report_link() {
        use ids::configuration::clientbound as cb;
        use rspigot_core::client_extras::{KnownLink, LinkLabel, ServerLink};
        let config = crate::NetworkConfig {
            server_links: vec![ServerLink {
                label: LinkLabel::Known(KnownLink::BugReport),
                url: "x".to_owned(),
            }],
            ..crate::NetworkConfig::default()
        };
        let mut wire = Script::new();
        wire.knows_core();
        wire.finishes();
        run(configure(&config, &mut wire)).unwrap();
        let sent = wire.ids();
        let links = sent.iter().position(|id| *id == cb::SERVER_LINKS).unwrap();
        let features = sent
            .iter()
            .position(|id| *id == cb::UPDATE_ENABLED_FEATURES)
            .unwrap();
        assert!(links < features);
        assert_eq!(wire.sent[links].1, vec![1, 1, 0, 1, b'x']);
    }

    #[test]
    fn the_enabled_feature_flags_of_the_packs_are_sent_instead_of_vanilla_alone() {
        use ids::configuration::clientbound as cb;
        rspigot_core::functions::publish_features(vec![
            "minecraft:vanilla".to_owned(),
            "minecraft:trade_rebalance".to_owned(),
        ]);
        let mut wire = Script::new();
        wire.knows_core();
        wire.finishes();
        run(configure(&crate::NetworkConfig::default(), &mut wire)).unwrap();
        rspigot_core::functions::publish_features(Vec::new());
        let at = wire
            .ids()
            .iter()
            .position(|id| *id == cb::UPDATE_ENABLED_FEATURES)
            .unwrap();
        let payload = &wire.sent[at].1;
        assert_eq!(payload[0], 2);
        let text = String::from_utf8_lossy(payload);
        assert!(text.contains("minecraft:vanilla"));
        assert!(text.contains("minecraft:trade_rebalance"));
    }

    #[test]
    fn no_links_packet_is_sent_without_links() {
        use ids::configuration::clientbound as cb;
        let mut wire = Script::new();
        wire.knows_core();
        wire.finishes();
        run(configure(&crate::NetworkConfig::default(), &mut wire)).unwrap();
        assert!(!wire.ids().contains(&cb::SERVER_LINKS));
    }

    #[test]
    fn the_code_of_conduct_comes_before_the_pack() {
        use ids::configuration::clientbound as cb;
        use rspigot_protocol::common::ResourcePackAction as Action;
        let config = crate::NetworkConfig {
            code_of_conduct: Some("be nice".to_owned()),
            ..pack_config(false)
        };
        let mut wire = Script::new();
        wire.knows_core();
        wire.says(
            ids::configuration::serverbound::ACCEPT_CODE_OF_CONDUCT,
            &rspigot_protocol::configuration::AcceptCodeOfConduct,
        );
        wire.answers(Action::SuccessfullyLoaded);
        wire.finishes();
        run(configure(&config, &mut wire)).unwrap();
        let sent = wire.ids();
        let conduct = sent
            .iter()
            .position(|id| *id == cb::CODE_OF_CONDUCT)
            .unwrap();
        let push = sent
            .iter()
            .position(|id| *id == cb::RESOURCE_PACK_PUSH)
            .unwrap();
        assert!(conduct < push);
    }

    #[test]
    fn names_follow_vanilla_rules() {
        assert!(valid_name("Notch"));
        assert!(valid_name("a_b_9"));
        assert!(!valid_name("bad name"));
        assert!(!valid_name("seventeen_chars__"));
    }

    #[test]
    fn default_brand_is_rspigot() {
        let brand = crate::NetworkConfig::default().brand;
        assert_eq!(
            brand_payload(Protocol::V26_3, &brand),
            b"\x07Rspigot".to_vec()
        );
    }

    #[test]
    fn tags_cover_blocks_and_items() {
        let tags = update_tags(Ids::of(Protocol::V26_3)).unwrap();
        let names: Vec<&str> = tags
            .registries
            .iter()
            .map(|r| r.registry.as_str())
            .collect();
        assert!(names.contains(&"minecraft:block"));
        assert!(names.contains(&"minecraft:item"));
    }

    #[test]
    fn datapack_tags_are_sent_only_for_registries_the_client_receives() {
        let mut overlay = TagOverlay::default();
        for registry in [
            "minecraft:wolf_variant",
            "minecraft:worldgen/structure",
            "minecraft:worldgen/world_preset",
            "minecraft:worldgen/feature",
        ] {
            overlay.insert(registry, "t:added", Vec::leak(vec![0]));
        }
        let tags = update_tags_with(Ids::of(Protocol::V26_3), Some(&overlay)).unwrap();
        let sent = |registry: &str| {
            tags.registries
                .iter()
                .any(|r| r.registry.as_str() == registry)
        };
        assert!(sent("minecraft:wolf_variant"));
        assert!(!sent("minecraft:worldgen/structure"));
        assert!(!sent("minecraft:worldgen/world_preset"));
        assert!(!sent("minecraft:worldgen/feature"));
    }

    #[test]
    fn merged_tags_replace_static_ones_and_add_new_ones() {
        let stone =
            rspigot_data::registries::static_index("minecraft:block", "minecraft:stone").unwrap();
        let dirt =
            rspigot_data::registries::static_index("minecraft:block", "minecraft:dirt").unwrap();
        let mut overlay = TagOverlay::default();
        overlay.insert(
            "minecraft:block",
            "minecraft:mineable/pickaxe",
            Vec::leak(vec![dirt]),
        );
        overlay.insert(
            "minecraft:block",
            "t:brand_new",
            Vec::leak(vec![stone, dirt]),
        );
        let tags = update_tags_with(Ids::of(Protocol::V26_3), Some(&overlay)).unwrap();
        let blocks = tags
            .registries
            .iter()
            .find(|r| r.registry.as_str() == "minecraft:block")
            .unwrap();
        let find = |name: &str| blocks.tags.iter().find(|t| t.name.as_str() == name);
        assert_eq!(
            find("minecraft:mineable/pickaxe").unwrap().entries,
            vec![dirt as i32]
        );
        assert_eq!(
            find("t:brand_new").unwrap().entries,
            vec![stone as i32, dirt as i32]
        );
        assert!(find("minecraft:mineable/axe").unwrap().entries.len() > 1);
        let plain = update_tags_with(Ids::of(Protocol::V26_3), None).unwrap();
        let plain_blocks = plain
            .registries
            .iter()
            .find(|r| r.registry.as_str() == "minecraft:block")
            .unwrap();
        assert!(
            plain_blocks
                .tags
                .iter()
                .find(|t| t.name.as_str() == "minecraft:mineable/pickaxe")
                .unwrap()
                .entries
                .len()
                > 1
        );
        assert!(
            plain_blocks
                .tags
                .iter()
                .all(|t| t.name.as_str() != "t:brand_new")
        );
    }

    mod login {
        use std::sync::Mutex;

        use rspigot_core::ports::AuthError;
        use rspigot_core::status::StatusBoard;
        use rspigot_protocol::Packet;
        use rspigot_protocol::codec::{Decode, decode_exact};
        use rspigot_protocol::crypto::{KeyExchange, ServerKey, Side};
        use rspigot_protocol::login::{
            LoginAcknowledged, OptionsApplied, ServerboundHello, SessionKey,
        };

        use super::*;

        const NAME: &str = "Notch";
        const THRESHOLD: usize = 64;

        #[derive(Default)]
        struct Verifier {
            hashes: Mutex<Vec<String>>,
            refuses: bool,
        }

        impl SessionVerifier for Verifier {
            fn verify(
                &self,
                username: &str,
                server_hash: &str,
                _client_ip: Option<IpAddr>,
            ) -> Result<GameProfile, AuthError> {
                self.hashes
                    .lock()
                    .expect("not poisoned")
                    .push(server_hash.to_owned());
                if self.refuses {
                    return Err(AuthError::NotAuthenticated(username.to_owned()));
                }
                Ok(GameProfile {
                    id: PlayerId(Uuid::from_u128(5)),
                    name: username.to_owned(),
                    properties: Vec::new(),
                })
            }
        }

        struct Client {
            protocol: Protocol,
            stream: TcpStream,
            encoder: FrameEncoder,
            decoder: FrameDecoder,
        }

        impl Client {
            async fn send<P: Packet + Encode>(&mut self, packet: &P) {
                let id = crate::wire_id(self.protocol, P::KIND).expect("known packet");
                let mut body = Vec::new();
                write_packet_with_id(self.protocol, id, packet, &mut body);
                let mut frame = Vec::new();
                self.encoder
                    .encode_packet(&body, &mut frame)
                    .expect("framed");
                self.stream.write_all(&frame).await.expect("sent");
            }

            async fn next(&mut self) -> Option<Vec<u8>> {
                let mut chunk = [0u8; 1024];
                loop {
                    if let Some(packet) = self.decoder.next_packet().expect("a valid frame") {
                        return Some(packet);
                    }
                    let read = self.stream.read(&mut chunk).await.unwrap_or(0);
                    if read == 0 {
                        return None;
                    }
                    self.decoder.feed(&chunk[..read]);
                }
            }

            async fn read<P: Packet + Decode>(&mut self) -> P {
                let packet = self.next().await.expect("a packet");
                let (id, body) = split_packet_id(&packet).expect("an id");
                assert_eq!(Some(id), P::KIND.id(self.protocol), "unexpected packet");
                decode_exact(self.protocol, body).expect("decodable")
            }

            async fn hello(&mut self) {
                self.send(&ServerboundHello {
                    name: NAME.to_owned(),
                    profile_id: Uuid::nil(),
                })
                .await;
            }
        }

        type Admitted = tokio::task::JoinHandle<Result<Option<GameProfile>, ConnectionError>>;

        async fn server(
            protocol: Protocol,
            online_mode: bool,
            compression_threshold: Option<usize>,
        ) -> (Client, Admitted, Arc<Shared<Verifier>>) {
            let verifier = Verifier::default();
            server_with(protocol, online_mode, compression_threshold, verifier).await
        }

        async fn server_with(
            protocol: Protocol,
            online_mode: bool,
            compression_threshold: Option<usize>,
            verifier: Verifier,
        ) -> (Client, Admitted, Arc<Shared<Verifier>>) {
            let config = crate::NetworkConfig {
                online_mode,
                compression_threshold,
                ..crate::NetworkConfig::default()
            };
            let (game, inbound) = crossbeam_channel::unbounded::<Inbound<NetLink>>();
            std::thread::spawn(move || {
                while let Ok(Inbound::PreLogin { reply, .. }) = inbound.recv() {
                    let _ = reply.send(PreLoginVerdict::Allowed);
                }
            });
            let shared = Arc::new(Shared::new(
                config,
                Arc::new(verifier),
                StatusBoard::default(),
                game,
                ServerKey::generate().expect("a key"),
            ));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("a free port");
            let address = listener.local_addr().expect("bound");
            let stream = TcpStream::connect(address).await.expect("connected");
            let (accepted, peer) = listener.accept().await.expect("accepted");
            let timeout = Duration::from_secs(5);
            let mut session = Session::new(accepted, peer, timeout, timeout);
            session.speak(protocol);
            let server = Arc::clone(&shared);
            let admitted = tokio::spawn(async move {
                let admitted = admit(&server, &mut session, false, None).await;
                if let Ok(Some(_)) = admitted {
                    session
                        .writer
                        .send(
                            ids::configuration::clientbound::FINISH_CONFIGURATION,
                            &Raw(&[]),
                        )
                        .await?;
                }
                admitted
            });
            let client = Client {
                protocol,
                stream,
                encoder: FrameEncoder::new(),
                decoder: FrameDecoder::new(),
            };
            (client, admitted, shared)
        }

        fn compress(client: &mut Client) {
            client.encoder.set_compression(Some(Compression {
                threshold: THRESHOLD,
                level: 4,
            }));
            client.decoder.set_compression(Some(THRESHOLD));
        }

        async fn expect_configuration(client: &mut Client) {
            let packet = client.next().await.expect("a configuration packet");
            let (id, _) = split_packet_id(&packet).expect("an id");
            assert_eq!(
                Some(id),
                ids::configuration::clientbound::FINISH_CONFIGURATION.id(client.protocol)
            );
        }

        fn exchange(
            client: &Client,
            key: &ClientboundKey,
        ) -> (KeyExchange, rspigot_protocol::crypto::SessionKeys) {
            let exchange =
                KeyExchange::new(Side::Client, client.protocol, key.salt, NAME, [3; 32], true);
            let keys = exchange
                .session_keys(&key.server_key, &key.server_id)
                .expect("agreed");
            (exchange, keys)
        }

        #[tokio::test]
        async fn mv_12_online_login_of_779_follows_the_nine_steps() {
            let (mut client, admitted, shared) =
                server(Protocol::V26_4_1, true, Some(THRESHOLD)).await;
            client.hello().await;
            let key: ClientboundKey = client.read().await;
            assert_eq!(key.server_id, "server");
            assert!(key.should_authenticate);
            let (exchange, keys) = exchange(&client, &key);
            client
                .send(&SessionKey {
                    client_key: exchange.public_der().to_vec(),
                    signature: *keys.integrity(),
                })
                .await;
            let apply: ApplyOptions = client.read().await;
            assert_eq!(apply.options, OPTION_ENCRYPTION);
            assert_eq!(
                *shared.verifier.hashes.lock().expect("not poisoned"),
                [keys.session_id().to_owned()]
            );
            client.send(&OptionsApplied).await;
            client.encoder.enable_encryption_with_key(keys.outgoing());
            client.decoder.enable_encryption_with_key(keys.incoming());
            let setup: SetupCompression = client.read().await;
            assert_eq!(setup.threshold, THRESHOLD as i32);
            let finished: LoginFinished = client.read().await;
            assert_eq!(finished.options, OPTION_COMPRESSION);
            assert_eq!(finished.profile.name, NAME);
            client.send(&LoginAcknowledged).await;
            compress(&mut client);
            expect_configuration(&mut client).await;
            assert!(admitted.await.expect("joined").expect("admitted").is_some());
            assert_eq!(
                *shared.verifier.hashes.lock().expect("not poisoned"),
                [keys.session_id().to_owned()]
            );
        }

        #[tokio::test]
        async fn mv_13_a_wrong_signature_closes_before_the_verifier() {
            let (mut client, admitted, shared) =
                server(Protocol::V26_4_1, true, Some(THRESHOLD)).await;
            client.hello().await;
            let key: ClientboundKey = client.read().await;
            let (exchange, keys) = exchange(&client, &key);
            let mut signature = *keys.integrity();
            signature[0] ^= 1;
            client
                .send(&SessionKey {
                    client_key: exchange.public_der().to_vec(),
                    signature,
                })
                .await;
            assert_eq!(client.next().await, None);
            assert!(admitted.await.expect("joined").is_err());
            assert!(
                shared
                    .verifier
                    .hashes
                    .lock()
                    .expect("not poisoned")
                    .is_empty()
            );
        }

        #[tokio::test]
        async fn mv_13_a_refused_session_is_told_in_clear_before_any_option() {
            let refusing = Verifier {
                refuses: true,
                ..Verifier::default()
            };
            let (mut client, admitted, shared) =
                server_with(Protocol::V26_4_1, true, Some(THRESHOLD), refusing).await;
            client.hello().await;
            let key: ClientboundKey = client.read().await;
            let (exchange, keys) = exchange(&client, &key);
            client
                .send(&SessionKey {
                    client_key: exchange.public_der().to_vec(),
                    signature: *keys.integrity(),
                })
                .await;
            let refusal: LoginDisconnect = client.read().await;
            assert!(
                refusal
                    .reason
                    .0
                    .contains("multiplayer.disconnect.unverified_username")
            );
            assert_eq!(client.next().await, None);
            assert!(matches!(admitted.await.expect("joined"), Ok(None)));
            assert_eq!(
                shared.verifier.hashes.lock().expect("not poisoned").len(),
                1
            );
        }

        #[tokio::test]
        async fn mv_14_offline_login_of_778() {
            for threshold in [Some(THRESHOLD), None] {
                let (mut client, admitted, _shared) =
                    server(Protocol::V26_4, false, threshold).await;
                client.hello().await;
                if threshold.is_some() {
                    let setup: SetupCompression = client.read().await;
                    assert_eq!(setup.threshold, THRESHOLD as i32);
                }
                let finished: LoginFinished = client.read().await;
                let options = threshold.map_or(0, |_| OPTION_COMPRESSION);
                assert_eq!(finished.options, options);
                client.send(&LoginAcknowledged).await;
                if threshold.is_some() {
                    compress(&mut client);
                }
                expect_configuration(&mut client).await;
                assert!(admitted.await.expect("joined").expect("admitted").is_some());
            }
        }

        #[tokio::test]
        async fn mv_3_login_finished_of_775_has_no_session_id() {
            for protocol in [Protocol::V26_1, Protocol::V26_2] {
                let (mut client, admitted, shared) = server(protocol, false, None).await;
                client.hello().await;
                let mut expected = vec![2];
                expected.extend_from_slice(PlayerId::offline(NAME).0.as_bytes());
                expected.push(5);
                expected.extend_from_slice(NAME.as_bytes());
                expected.push(0);
                if protocol == Protocol::V26_2 {
                    expected.extend_from_slice(shared.session_id.as_bytes());
                }
                expected.insert(0, u8::try_from(expected.len()).expect("short"));
                let mut sent = vec![0; expected.len()];
                client.stream.read_exact(&mut sent).await.expect("sent");
                assert_eq!(sent, expected, "{protocol:?}");
                client.send(&LoginAcknowledged).await;
                expect_configuration(&mut client).await;
                assert!(admitted.await.expect("joined").expect("admitted").is_some());
            }
        }

        #[tokio::test]
        async fn a_777_login_is_byte_for_byte_what_it_was() {
            let (mut client, admitted, shared) = server(Protocol::V26_3, false, Some(256)).await;
            client.hello().await;
            let mut expected = vec![3, 3, 0x80, 0x02, 41, 0, 2];
            expected.extend_from_slice(PlayerId::offline(NAME).0.as_bytes());
            expected.push(5);
            expected.extend_from_slice(NAME.as_bytes());
            expected.push(0);
            expected.extend_from_slice(shared.session_id.as_bytes());
            let mut sent = vec![0; expected.len()];
            client.stream.read_exact(&mut sent).await.expect("sent");
            assert_eq!(sent, expected);
            client.encoder.set_compression(Some(Compression {
                threshold: 256,
                level: 4,
            }));
            client.decoder.set_compression(Some(256));
            client.send(&LoginAcknowledged).await;
            expect_configuration(&mut client).await;
            assert!(admitted.await.expect("joined").expect("admitted").is_some());
        }
    }

    fn offered_packs(protocol: Protocol) -> Vec<KnownPack> {
        let mut wire = Script::speaking(protocol);
        let result = run(configure(&crate::NetworkConfig::default(), &mut wire));
        assert!(matches!(result, Err(ConnectionError::Closed)));
        let (_, body) = wire
            .sent
            .iter()
            .find(|(kind, _)| *kind == ids::configuration::clientbound::SELECT_KNOWN_PACKS)
            .unwrap();
        rspigot_protocol::codec::decode_exact::<ClientboundSelectKnownPacks>(protocol, body)
            .unwrap()
            .packs
    }

    fn configured_for(protocol: Protocol, version: &str) -> Script {
        let mut wire = Script::speaking(protocol);
        wire.knows_core_of(version);
        wire.finishes();
        run(configure(&crate::NetworkConfig::default(), &mut wire)).unwrap();
        wire
    }

    fn registries_of(wire: &Script) -> Vec<RegistryData> {
        wire.sent
            .iter()
            .filter(|(kind, _)| *kind == ids::configuration::clientbound::REGISTRY_DATA)
            .map(|(_, body)| rspigot_protocol::codec::decode_exact(wire.protocol, body).unwrap())
            .collect()
    }

    fn entry_names(data: &RegistryData) -> Vec<&str> {
        data.entries.iter().map(|entry| entry.id.as_str()).collect()
    }

    #[test]
    fn a_client_without_its_core_pack_is_told_which_version_it_needs() {
        for (protocol, version) in [(Protocol::V26_3, "26.3"), (Protocol::V26_4_1, "26.4.1")] {
            let mut wire = Script::speaking(protocol);
            wire.knows_core_of("1.0");
            wire.finishes();
            let refused = run(configure(&crate::NetworkConfig::default(), &mut wire));
            assert!(refused.is_err(), "{protocol:?}");
            let needle = format!("requires the vanilla {version} data");
            let told = wire.sent.iter().any(|(kind, body)| {
                *kind == ids::configuration::clientbound::DISCONNECT
                    && body
                        .windows(needle.len())
                        .any(|window| window == needle.as_bytes())
            });
            assert!(told, "{protocol:?}");
        }
    }

    #[test]
    fn mv_15_a_779_client_is_offered_its_own_core_pack() {
        for (protocol, version) in [
            (Protocol::V26_4_1, "26.4.1"),
            (Protocol::V26_4, "26.4"),
            (Protocol::V26_3, "26.3"),
        ] {
            assert_eq!(
                offered_packs(protocol),
                vec![KnownPack {
                    namespace: "minecraft".to_owned(),
                    id: "core".to_owned(),
                    version: version.to_owned(),
                }]
            );
        }
    }

    #[test]
    fn mv_15_registries_of_a_779_client() {
        let reference = registries_of(&configured_for(Protocol::V26_3, "26.3"));
        let newer = registries_of(&configured_for(Protocol::V26_4_1, "26.4.1"));
        let plan = Ids::of(Protocol::V26_4_1).config_plan();
        assert_eq!(newer.len(), reference.len() + 2);
        for (old, new) in reference.iter().zip(&newer) {
            assert_eq!(new.registry, old.registry);
            let mut expected = entry_names(old);
            for extra in plan.extra_entries {
                if extra.registry == old.registry.as_str() {
                    expected.extend_from_slice(extra.entries);
                }
            }
            assert_eq!(entry_names(new), expected, "{}", old.registry);
        }
        let added = &newer[reference.len()..];
        assert_eq!(added[0].registry.as_str(), "minecraft:block_sound_set");
        assert_eq!(added[1].registry.as_str(), "minecraft:dispense_behavior");
        for (data, extra) in added.iter().zip(plan.extra_registries) {
            assert_eq!(entry_names(data), extra.entries);
        }
        let songs = |registries: &[RegistryData]| {
            registries
                .iter()
                .find(|data| data.registry.as_str() == "minecraft:jukebox_song")
                .map(|data| data.entries.len())
                .unwrap()
        };
        assert!(songs(&newer) > songs(&reference));
        assert!(
            newer
                .iter()
                .flat_map(|data| &data.entries)
                .all(|entry| entry.data.is_none())
        );
    }

    #[test]
    fn mv_15_tags_name_only_registries_that_are_sent() {
        for (protocol, version) in [(Protocol::V26_4, "26.4"), (Protocol::V26_4_1, "26.4.1")] {
            let wire = configured_for(protocol, version);
            let registries = registries_of(&wire);
            let (_, body) = wire
                .sent
                .iter()
                .find(|(kind, _)| *kind == ids::configuration::clientbound::UPDATE_TAGS)
                .unwrap();
            let tags: UpdateTags = rspigot_protocol::codec::decode_exact(protocol, body).unwrap();
            for tagged in &tags.registries {
                let name = tagged.registry.as_str();
                assert!(
                    rspigot_data::registries::static_entries(name).is_some()
                        || registries.iter().any(|data| data.registry.as_str() == name),
                    "{name}"
                );
                assert_ne!(name, "minecraft:dispense_behavior");
            }
        }
    }

    #[test]
    fn a_777_configuration_is_byte_for_byte_what_it_was() {
        use ids::configuration::clientbound as cb;
        let wire = configured_for(Protocol::V26_3, "26.3");
        let body = |kind: PacketKind| {
            wire.sent
                .iter()
                .find(|(sent, _)| *sent == kind)
                .map(|(_, body)| body.clone())
                .unwrap()
        };
        assert_eq!(
            body(cb::SELECT_KNOWN_PACKS),
            b"\x01\x09minecraft\x04core\x0426.3"
        );
        let registries: Vec<&Vec<u8>> = wire
            .sent
            .iter()
            .filter(|(kind, _)| *kind == cb::REGISTRY_DATA)
            .map(|(_, body)| body)
            .collect();
        assert_eq!(registries.len(), rspigot_data::registries::SYNCED.len());
        for (sent, registry) in registries.iter().zip(rspigot_data::registries::SYNCED) {
            let mut expected = Vec::new();
            identifier(registry.id)
                .unwrap()
                .encode(Protocol::V26_3, &mut expected);
            rspigot_protocol::codec::VarInt(registry.entries.len() as i32)
                .encode(Protocol::V26_3, &mut expected);
            for entry in registry.entries {
                identifier(entry)
                    .unwrap()
                    .encode(Protocol::V26_3, &mut expected);
                expected.push(0);
            }
            assert_eq!(**sent, expected, "{}", registry.id);
        }
        let mut tags = Vec::new();
        update_tags(Ids::of(Protocol::V26_3))
            .unwrap()
            .encode(Protocol::V26_3, &mut tags);
        assert_eq!(body(cb::UPDATE_TAGS), tags);
    }

    #[test]
    fn a_779_client_gets_the_tags_it_names() {
        let ids = Ids::of(Protocol::V26_4_1);
        let tags = update_tags(ids).unwrap();
        for (registry, tag, table, name) in [
            (
                "minecraft:item",
                "minecraft:sulfur_cube_archetype/cold",
                StaticRegistry::Item,
                "minecraft:blue_ice",
            ),
            (
                "minecraft:fluid",
                "minecraft:swimmable",
                StaticRegistry::Fluid,
                "minecraft:water",
            ),
        ] {
            let reference = rspigot_data::registries::static_index(registry, name).unwrap();
            let expected = ids.to_client(table, reference as i32).unwrap();
            let found = tags
                .registries
                .iter()
                .find(|tagged| tagged.registry.as_str() == registry)
                .and_then(|tagged| tagged.tags.iter().find(|found| found.name.as_str() == tag))
                .unwrap();
            assert_eq!(found.entries, [expected], "{tag}");
        }
    }

    #[test]
    fn no_registry_of_a_new_client_holds_a_tag_name_twice() {
        for protocol in [Protocol::V26_4, Protocol::V26_4_1] {
            let tags = update_tags(Ids::of(protocol)).unwrap();
            let mut registries = std::collections::HashSet::new();
            for tagged in &tags.registries {
                let registry = tagged.registry.as_str();
                assert!(registries.insert(registry), "{registry}");
                let mut names = std::collections::HashSet::new();
                for tag in &tagged.tags {
                    assert!(names.insert(tag.name.as_str()), "{registry} {:?}", tag.name);
                }
            }
        }
    }

    #[test]
    fn a_synchronized_extra_tag_indexes_the_entries_sent() {
        let wire = configured_for(Protocol::V26_4_1, "26.4.1");
        let registries = registries_of(&wire);
        let tags = update_tags(Ids::of(Protocol::V26_4_1)).unwrap();
        for added in Ids::of(Protocol::V26_4_1).config_plan().extra_tags {
            let tagged = tags
                .registries
                .iter()
                .find(|tagged| tagged.registry.as_str() == added.registry)
                .unwrap();
            for tag in added.tags {
                let TagEntries::Names(names) = tag.entries else {
                    continue;
                };
                let sent = registries
                    .iter()
                    .find(|data| data.registry.as_str() == added.registry)
                    .map(entry_names)
                    .unwrap();
                let expected: Vec<i32> = names
                    .iter()
                    .filter_map(|name| sent.iter().position(|entry| entry == name))
                    .map(|index| index as i32)
                    .collect();
                let found = tagged
                    .tags
                    .iter()
                    .find(|found| found.name.as_str() == tag.name)
                    .unwrap();
                assert_eq!(found.entries, expected, "{}", tag.name);
            }
        }
    }

    #[test]
    fn the_extra_tags_sent_to_a_26_4_client_index_the_entries_it_received() {
        for (protocol, version) in [(Protocol::V26_4, "26.4"), (Protocol::V26_4_1, "26.4.1")] {
            let wire = configured_for(protocol, version);
            let registries = registries_of(&wire);
            let tags: UpdateTags = wire
                .sent
                .iter()
                .find(|(kind, _)| *kind == ids::configuration::clientbound::UPDATE_TAGS)
                .map(|(_, body)| {
                    rspigot_protocol::codec::decode_exact(wire.protocol, body).unwrap()
                })
                .unwrap();
            let extra_tags = Ids::of(protocol).config_plan().extra_tags;
            assert!(!extra_tags.is_empty(), "{protocol:?}");
            for extra in extra_tags {
                let tagged = tags
                    .registries
                    .iter()
                    .find(|tagged| tagged.registry.as_str() == extra.registry)
                    .unwrap();
                for tag in extra.tags {
                    let found = tagged
                        .tags
                        .iter()
                        .find(|found| found.name.as_str() == tag.name)
                        .unwrap();
                    let names = match tag.entries {
                        TagEntries::Ids(expected) => {
                            assert_eq!(found.entries, expected, "{protocol:?} {}", tag.name);
                            continue;
                        }
                        TagEntries::Names(names) => names,
                    };
                    let received = registries
                        .iter()
                        .find(|data| data.registry.as_str() == extra.registry)
                        .map(entry_names)
                        .unwrap();
                    let mut indexed: Vec<&str> = found
                        .entries
                        .iter()
                        .map(|index| {
                            *usize::try_from(*index)
                                .ok()
                                .and_then(|index| received.get(index))
                                .unwrap_or_else(|| {
                                    panic!("{protocol:?} {} holds {index}", tag.name)
                                })
                        })
                        .collect();
                    let mut expected = names.to_vec();
                    indexed.sort_unstable();
                    expected.sort_unstable();
                    assert_eq!(indexed, expected, "{protocol:?} {}", tag.name);
                }
            }
        }
    }

    #[test]
    fn an_extra_tag_never_replaces_a_tag_of_the_same_name() {
        let plan = Ids::of(Protocol::V26_4_1).config_plan();
        let sent = sent_registries(plan, None).unwrap();
        for extra in plan.extra_tags {
            let kept = NetworkTag {
                name: identifier(extra.tags[0].name).unwrap(),
                entries: vec![999],
            };
            let mut registries = vec![RegistryTags {
                registry: identifier(extra.registry).unwrap(),
                tags: vec![kept.clone()],
            }];
            add_extra_tags(&mut registries, extra, &sent).unwrap();
            assert_eq!(registries.len(), 1, "{}", extra.registry);
            let named: Vec<&NetworkTag> = registries[0]
                .tags
                .iter()
                .filter(|tag| tag.name == kept.name)
                .collect();
            assert_eq!(named, [&kept], "{}", extra.registry);
            assert_eq!(
                registries[0].tags.len(),
                extra.tags.len(),
                "{}",
                extra.registry
            );
        }
    }

    #[test]
    fn a_26_3_client_gets_no_tag_beyond_the_reference_ones() {
        let tags = update_tags_with(Ids::of(Protocol::V26_3), None).unwrap();
        let sent: Vec<(&str, Vec<&str>)> = tags
            .registries
            .iter()
            .map(|tagged| {
                let names = tagged.tags.iter().map(|tag| tag.name.as_str()).collect();
                (tagged.registry.as_str(), names)
            })
            .collect();
        let reference: Vec<(&str, Vec<&str>)> = rspigot_data::tags::TAGS
            .iter()
            .map(|registry| {
                let names = registry.tags.iter().map(|(name, _)| *name).collect();
                (registry.registry, names)
            })
            .collect();
        assert_eq!(sent, reference);
    }

    #[test]
    fn a_tag_entry_without_image_is_left_out() {
        let count = rspigot_data::registries::static_entries("minecraft:item")
            .unwrap()
            .len() as u32;
        let entries = [0, 1, count, u32::MAX];
        let ids = Ids::of(Protocol::V26_3);
        let items = network_tag(ids, "minecraft:item", "minecraft:some", &entries).unwrap();
        assert_eq!(items.entries, [0, 1]);
        let biomes =
            network_tag(ids, "minecraft:worldgen/biome", "minecraft:some", &entries).unwrap();
        assert_eq!(biomes.entries, [0, 1, count as i32, -1]);
    }

    #[test]
    fn mv_2_a_776_client_gets_no_registry_it_lacks_and_the_data_of_a_new_biome() {
        let skipped = Ids::of(Protocol::V26_2).registry_gaps().skipped_registries;
        assert!(!skipped.is_empty());
        let wire = configured_for(Protocol::V26_2, "26.2");
        let registries = registries_of(&wire);
        assert!(
            registries
                .iter()
                .all(|data| !skipped.contains(&data.registry.as_str()))
        );
        let forest = registries
            .iter()
            .find(|data| data.registry.as_str() == "minecraft:worldgen/biome")
            .and_then(|data| {
                data.entries
                    .iter()
                    .find(|entry| entry.id.as_str() == "minecraft:dappled_forest")
            })
            .unwrap();
        assert!(
            matches!(&forest.data, Some(Tag::Compound(data)) if data.get_compound("effects").is_some())
        );
        let (_, body) = wire
            .sent
            .iter()
            .find(|(kind, _)| *kind == ids::configuration::clientbound::UPDATE_TAGS)
            .unwrap();
        let tags: UpdateTags =
            rspigot_protocol::codec::decode_exact(Protocol::V26_2, body).unwrap();
        assert!(
            tags.registries
                .iter()
                .all(|tagged| !skipped.contains(&tagged.registry.as_str()))
        );
    }

    #[test]
    fn mv_2_no_substitute_enters_a_tag_of_776() {
        let ids = Ids::of(Protocol::V26_2);
        let entry = |name: &str| {
            u32::try_from(crate::registry::reference_index(StaticRegistry::Block, name).unwrap())
                .unwrap()
        };
        let entries = [entry("minecraft:poplar_planks"), entry("minecraft:stone")];
        let tag = network_tag(ids, "minecraft:block", "minecraft:some", &entries).unwrap();
        assert_eq!(tag.entries.len(), 1);
    }

    #[test]
    fn mv_3_a_775_client_is_offered_and_accepted_with_each_26_1_core_pack() {
        let versions = ["26.1", "26.1.1", "26.1.2"];
        let offered: Vec<String> = offered_packs(Protocol::V26_1)
            .into_iter()
            .map(|pack| pack.version)
            .collect();
        assert_eq!(offered, versions);
        for version in versions {
            configured_for(Protocol::V26_1, version);
        }
    }

    #[test]
    fn mv_3_registries_of_a_775_client() {
        let skipped = Ids::of(Protocol::V26_1).registry_gaps().skipped_registries;
        assert_eq!(skipped.len(), 4);
        let wire = configured_for(Protocol::V26_1, "26.1.2");
        let registries = registries_of(&wire);
        assert!(
            registries
                .iter()
                .all(|data| !skipped.contains(&data.registry.as_str()))
        );
        let with_data = |registry: &str, name: &str| {
            registries
                .iter()
                .find(|data| data.registry.as_str() == registry)
                .and_then(|data| data.entries.iter().find(|entry| entry.id.as_str() == name))
                .and_then(|entry| entry.data.clone())
                .unwrap_or_else(|| panic!("{name} has no data"))
        };
        let mut direct = 0;
        for synced in Ids::of(Protocol::V26_1).registry_gaps().entries_with_data {
            let data = with_data(synced.registry, synced.entry);
            direct += usize::from(format!("{data:?}").contains("sound_id"));
        }
        assert_eq!(direct, 2);
        let (_, body) = wire
            .sent
            .iter()
            .find(|(kind, _)| *kind == ids::configuration::clientbound::UPDATE_TAGS)
            .unwrap();
        let tags: UpdateTags =
            rspigot_protocol::codec::decode_exact(Protocol::V26_1, body).unwrap();
        assert!(
            tags.registries
                .iter()
                .all(|tagged| !skipped.contains(&tagged.registry.as_str()))
        );
    }
}
