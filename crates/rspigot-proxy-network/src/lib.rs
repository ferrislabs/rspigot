mod accept;
mod backend;
mod bungee;
mod client;
pub mod forwarding;
mod haproxy;
pub mod metrics;
mod session;
mod shared;
mod status;
pub mod text;
mod wire;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use rspigot_core::ports::SessionVerifier;
use rspigot_protocol::codec::DecodeError;
use rspigot_protocol::crypto::CryptoError;
use rspigot_protocol::frame::FrameError;
use rspigot_protocol::ids::{Direction as PacketDirection, State as PacketState};
use rspigot_protocol::types::JsonText;
use rspigot_protocol::{AbsentPacket, PacketKind, Protocol};
use rspigot_proxy_core::{BuiltinCommands, ForcedHosts, ProxyHooks};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::metrics::bump;

pub const DEFAULT_SHUTDOWN_MESSAGE: &str = "The proxy is restarting, come back in a moment.";

pub use crate::shared::{Shared, State};

pub const ACCEPTED_PROTOCOLS: &[Protocol] = &[
    Protocol::V26_1,
    Protocol::V26_2,
    Protocol::V26_3,
    Protocol::V26_4,
    Protocol::V26_4_1,
];
pub(crate) const REFERENCE: Protocol = Protocol::V26_3;

pub(crate) fn accepted(number: i32) -> Option<Protocol> {
    Protocol::from_number(number).filter(|protocol| ACCEPTED_PROTOCOLS.contains(protocol))
}

pub(crate) fn speaks_key_exchange(protocol: Protocol) -> bool {
    protocol >= Protocol::V26_4
}

pub(crate) fn accepted_versions() -> String {
    let first = ACCEPTED_PROTOCOLS
        .iter()
        .min_by_key(|protocol| protocol.number())
        .and_then(|protocol| protocol.game_versions().first());
    let last = ACCEPTED_PROTOCOLS
        .iter()
        .max_by_key(|protocol| protocol.number())
        .and_then(|protocol| protocol.game_versions().last());
    match (first, last) {
        (Some(first), Some(last)) if first == last => (*first).to_owned(),
        (Some(first), Some(last)) => format!("{first}-{last}"),
        _ => String::new(),
    }
}

pub(crate) fn wire_id(protocol: Protocol, kind: PacketKind) -> Result<i32, AbsentPacket> {
    kind.id(protocol).ok_or(AbsentPacket { kind, protocol })
}

pub(crate) fn clientbound_kind(
    protocol: Protocol,
    state: PacketState,
    id: i32,
) -> Option<PacketKind> {
    PacketKind::from_id(protocol, state, PacketDirection::Clientbound, id)
}

pub(crate) fn serverbound_kind(
    protocol: Protocol,
    state: PacketState,
    id: i32,
) -> Option<PacketKind> {
    PacketKind::from_id(protocol, state, PacketDirection::Serverbound, id)
}

#[derive(Debug, thiserror::Error)]
pub enum ProxyError {
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("frame: {0}")]
    Frame(#[from] FrameError),
    #[error("decode: {0}")]
    Decode(#[from] DecodeError),
    #[error("crypto: {0}")]
    Crypto(#[from] CryptoError),
    #[error("connection closed")]
    Closed,
    #[error("the connection to the backend was lost")]
    BackendLost,
    #[error("timed out")]
    Timeout,
    #[error("{0}")]
    Rejected(String),
    #[error("the backend refused the player: {}", .0.0)]
    BackendRefused(JsonText),
    #[error(transparent)]
    AbsentPacket(#[from] AbsentPacket),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxySettings {
    pub online_mode: bool,
    pub compression_threshold: Option<usize>,
    pub compression_level: u32,
    pub forwarding_secret: Vec<u8>,
    pub login_timeout: Duration,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub proxy_protocol: bool,
    pub max_connections: usize,
    pub builtin_commands: BuiltinCommands,
    pub live: LiveSettings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionSettings {
    pub online_mode: bool,
    pub compression_threshold: Option<usize>,
    pub compression_level: u32,
    pub forwarding_secret: Vec<u8>,
    pub login_timeout: Duration,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub proxy_protocol: bool,
}

impl From<&ProxySettings> for ConnectionSettings {
    fn from(settings: &ProxySettings) -> Self {
        Self {
            online_mode: settings.online_mode,
            compression_threshold: settings.compression_threshold,
            compression_level: settings.compression_level,
            forwarding_secret: settings.forwarding_secret.clone(),
            login_timeout: settings.login_timeout,
            connect_timeout: settings.connect_timeout,
            read_timeout: settings.read_timeout,
            proxy_protocol: settings.proxy_protocol,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferTarget {
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSettings {
    pub motd: String,
    pub max_players: u32,
    pub favicon: Option<String>,
    pub login_ratelimit: Duration,
    pub login_throttle_limit: u32,
    pub max_connections_per_ip: u32,
    pub failover_on_kick: bool,
    pub failover_on_unexpected_disconnect: bool,
    pub forced_hosts: ForcedHosts,
    pub ping_passthrough: bool,
    pub host_motds: BTreeMap<String, String>,
    pub connection: Option<Arc<ConnectionSettings>>,
    pub shutdown_message: String,
    pub shutdown_timeout: Duration,
    pub shutdown_transfer: Option<TransferTarget>,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            online_mode: true,
            compression_threshold: Some(256),
            compression_level: 6,
            forwarding_secret: Vec::new(),
            login_timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(5),
            read_timeout: Duration::from_secs(30),
            proxy_protocol: false,
            max_connections: 4096,
            builtin_commands: BuiltinCommands::all(),
            live: LiveSettings::default(),
        }
    }
}

impl Default for LiveSettings {
    fn default() -> Self {
        Self {
            motd: "An rspigot proxy".to_owned(),
            max_players: 100,
            favicon: None,
            login_ratelimit: Duration::ZERO,
            login_throttle_limit: 1,
            max_connections_per_ip: 0,
            failover_on_kick: true,
            failover_on_unexpected_disconnect: true,
            forced_hosts: ForcedHosts::default(),
            ping_passthrough: false,
            host_motds: BTreeMap::new(),
            connection: None,
            shutdown_message: DEFAULT_SHUTDOWN_MESSAGE.to_owned(),
            shutdown_timeout: Duration::from_secs(10),
            shutdown_transfer: None,
        }
    }
}

pub async fn serve<V: SessionVerifier, H: ProxyHooks>(
    listener: TcpListener,
    shared: Arc<Shared<V, H>>,
) -> Result<(), ProxyError> {
    let permits = (shared.settings.max_connections > 0)
        .then(|| Arc::new(Semaphore::new(shared.settings.max_connections)));
    accept::accept_loop(
        || listener.accept(),
        |stream, peer| {
            let permit = match &permits {
                Some(permits) => match Arc::clone(permits).try_acquire_owned() {
                    Ok(permit) => Some(permit),
                    Err(_) => {
                        drop(stream);
                        bump(&shared.metrics.connections_refused);
                        return;
                    }
                },
                None => None,
            };
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                let _permit = permit;
                if let Err(error) = client::handle(stream, peer, shared).await {
                    tracing::debug!("connection from {peer} ended: {error}");
                }
            });
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn settings() -> ProxySettings {
        ProxySettings {
            online_mode: false,
            compression_threshold: Some(64),
            forwarding_secret: b"secret".to_vec(),
            builtin_commands: BuiltinCommands::none(),
            live: LiveSettings {
                motd: "A proxy".to_owned(),
                login_ratelimit: Duration::ZERO,
                ..LiveSettings::default()
            },
            ..ProxySettings::default()
        }
    }

    #[test]
    fn the_reference_protocol_is_the_data_protocol() {
        assert_eq!(REFERENCE.number(), rspigot_data::PROTOCOL_VERSION);
        assert!(ACCEPTED_PROTOCOLS.contains(&REFERENCE));
    }

    #[test]
    fn accepted_keeps_only_listed_protocols() {
        assert_eq!(accepted(775), Some(Protocol::V26_1));
        assert_eq!(accepted(776), Some(Protocol::V26_2));
        assert_eq!(accepted(777), Some(Protocol::V26_3));
        for number in [774, 780, 0, -1, i32::MIN, i32::MAX] {
            assert_eq!(accepted(number), None, "{number}");
        }
    }
}
