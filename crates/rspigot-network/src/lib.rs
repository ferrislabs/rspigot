mod absence;
mod book;
mod cache;
mod components;
mod connection;
mod decode;
mod encode;
mod extras;
mod keepalive;
mod lag;
mod link;
mod listener;
mod play;
mod proxy;
mod query;
mod rate_limit;
mod registry;
mod signature_cache;
mod status;
mod text;

use std::net::SocketAddr;
use std::time::Duration;

use rspigot_protocol::{AbsentPacket, PacketKind, Protocol};

pub use cache::{ChunkPacketCache, SharedFrameCache};
pub use link::NetLink;
pub use listener::{run, serve};
pub use proxy::{Forwarded, ProxyForwarding, hmac_sha256, verify_velocity};
pub use query::{QueryConfig, serve_query};

pub(crate) struct ExchangeKey([u8; 32]);

impl ExchangeKey {
    pub(crate) fn draw() -> Self {
        Self(rand::random())
    }

    pub(crate) fn private_bytes(&self) -> [u8; 32] {
        self.0
    }
}

pub const ACCEPTED_PROTOCOLS: &[Protocol] = &[
    Protocol::V26_1,
    Protocol::V26_2,
    Protocol::V26_3,
    Protocol::V26_4,
    Protocol::V26_4_1,
];

pub(crate) fn accepted(number: i32) -> Option<Protocol> {
    Protocol::from_number(number).filter(|protocol| ACCEPTED_PROTOCOLS.contains(protocol))
}

pub(crate) fn version_range(first: &str, last: &str) -> String {
    if first == last {
        first.to_owned()
    } else {
        format!("{first}-{last}")
    }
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
        (Some(first), Some(last)) => version_range(first, last),
        _ => String::new(),
    }
}

pub(crate) fn wire_id(protocol: Protocol, kind: PacketKind) -> Result<i32, AbsentPacket> {
    kind.id(protocol).ok_or(AbsentPacket { kind, protocol })
}

#[derive(Debug, Clone)]
pub struct NetworkConfig {
    pub bind: SocketAddr,
    pub online_mode: bool,
    pub prevent_proxy_connections: bool,
    pub compression_threshold: Option<usize>,
    pub compression_level: u32,
    pub motd: String,
    pub favicon: Option<String>,
    pub version_name: String,
    pub hide_online_players: bool,
    pub enable_status: bool,
    pub enforce_secure_profile: bool,
    pub accepts_transfers: bool,
    pub brand: String,
    pub keep_alive_interval: Duration,
    pub keep_alive_timeout: Duration,
    pub read_timeout: Duration,
    pub write_timeout: Duration,
    pub login_timeout: Duration,
    pub connection_throttle: Duration,
    pub outdated_client_message: String,
    pub outdated_server_message: String,
    pub code_of_conduct: Option<String>,
    pub rate_limit: u32,
    pub resource_pack: Option<rspigot_core::client_extras::ResourcePackOffer>,
    pub server_links: Vec<rspigot_core::client_extras::ServerLink>,
    pub chunk_cache_bytes: u64,
    pub chunk_cache_idle: Duration,
    pub proxy: ProxyForwarding,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            bind: SocketAddr::from(([0, 0, 0, 0], 25565)),
            online_mode: true,
            prevent_proxy_connections: false,
            compression_threshold: Some(256),
            compression_level: 4,
            motd: "A Minecraft Server".to_owned(),
            favicon: None,
            version_name: format!("rspigot {}", accepted_versions()),
            hide_online_players: false,
            enable_status: true,
            enforce_secure_profile: false,
            accepts_transfers: false,
            brand: "Rspigot".to_owned(),
            keep_alive_interval: Duration::from_secs(15),
            keep_alive_timeout: Duration::from_secs(30),
            read_timeout: Duration::from_secs(30),
            write_timeout: Duration::from_secs(30),
            login_timeout: Duration::from_secs(30),
            connection_throttle: Duration::from_millis(4000),
            outdated_client_message: "Outdated client! Please use {0}".to_owned(),
            outdated_server_message: "Outdated server! I'm still on {0}".to_owned(),
            code_of_conduct: None,
            rate_limit: 0,
            resource_pack: None,
            server_links: Vec::new(),
            chunk_cache_bytes: 64 * 1024 * 1024,
            chunk_cache_idle: Duration::from_secs(10),
            proxy: ProxyForwarding::Off,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_keeps_only_listed_protocols() {
        assert_eq!(accepted(775), Some(Protocol::V26_1));
        assert_eq!(accepted(776), Some(Protocol::V26_2));
        assert_eq!(accepted(777), Some(Protocol::V26_3));
        assert_eq!(accepted(778), Some(Protocol::V26_4));
        assert_eq!(accepted(779), Some(Protocol::V26_4_1));
        for number in [773, 774, 780, -1, i32::MAX] {
            assert_eq!(accepted(number), None, "{number}");
        }
    }

    #[test]
    fn the_version_range_names_one_or_two_versions() {
        assert_eq!(version_range("26.3", "26.3"), "26.3");
        assert_eq!(version_range("26.3", "26.4.1"), "26.3-26.4.1");
        assert_eq!(accepted_versions(), "26.1-26.4.1");
    }

    #[test]
    fn accepted_protocols_are_sorted_and_hold_the_reference() {
        assert!(
            ACCEPTED_PROTOCOLS
                .windows(2)
                .all(|pair| pair[0].number() < pair[1].number())
        );
        assert!(ACCEPTED_PROTOCOLS.contains(&rspigot_versions::REFERENCE));
        assert!(
            ACCEPTED_PROTOCOLS
                .iter()
                .all(|protocol| !protocol.game_versions().is_empty())
        );
    }
}
