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

use std::sync::Arc;
use std::time::Duration;

use rspigot_core::ports::SessionVerifier;
use rspigot_protocol::codec::DecodeError;
use rspigot_protocol::crypto::CryptoError;
use rspigot_protocol::frame::FrameError;
use rspigot_protocol::types::JsonText;
use rspigot_proxy_core::{BuiltinCommands, ForcedHosts, ProxyHooks};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::metrics::bump;

pub use crate::shared::{Shared, State};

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
pub struct LiveSettings {
    pub motd: String,
    pub max_players: u32,
    pub favicon: Option<String>,
    pub login_ratelimit: Duration,
    pub failover_on_kick: bool,
    pub failover_on_unexpected_disconnect: bool,
    pub forced_hosts: ForcedHosts,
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
            failover_on_kick: true,
            failover_on_unexpected_disconnect: true,
            forced_hosts: ForcedHosts::default(),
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
}
