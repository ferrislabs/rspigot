use std::time::Duration;

use rspigot_protocol::codec::decode_exact;
use rspigot_protocol::frame::Compression;
use rspigot_protocol::handshake::{ClientIntent, Intention};
use rspigot_protocol::ids::State as PacketState;
use rspigot_protocol::ids::login::clientbound;
use rspigot_protocol::login::{
    CustomQuery, CustomQueryAnswer, LoginAcknowledged, LoginCompression, LoginDisconnect,
    LoginFinished, ServerboundHello, SetupCompression,
};
use rspigot_protocol::status::{StatusRequest, StatusResponse};
use rspigot_protocol::{Packet, Protocol, split_packet_id};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::forwarding::{self, ForwardedPlayer};
use crate::wire::{self, Reader, Writer};
use crate::{ProxyError, clientbound_kind};

pub struct BackendLink {
    pub reader: Reader,
    pub writer: Writer,
    pub finished: LoginFinished,
    pub compression_on_acknowledge: Option<Compression>,
}

impl BackendLink {
    pub fn acknowledge(&mut self) -> Result<(), ProxyError> {
        self.writer.queue_packet(&LoginAcknowledged)?;
        if let Some(compression) = self.compression_on_acknowledge.take() {
            self.reader.set_compression(Some(compression.threshold));
            self.writer.set_compression(Some(compression));
        }
        Ok(())
    }
}

pub async fn login(
    address: &str,
    player: &ForwardedPlayer,
    secret: &[u8],
    compression_level: u32,
    protocol: Protocol,
) -> Result<BackendLink, ProxyError> {
    let stream = TcpStream::connect(address).await?;
    let (mut reader, mut writer) = wire::split(stream, protocol);
    let (host, port) = host_and_port(address);
    writer.queue_packet(&Intention {
        protocol_version: protocol.number(),
        host,
        port,
        intent: ClientIntent::Login,
    })?;
    writer.queue_packet(&ServerboundHello {
        name: player.name.clone(),
        profile_id: player.id,
    })?;
    writer.flush().await?;
    let mut compression_on_acknowledge = None;
    loop {
        let packet = reader.next().await?;
        let (id, body) = split_packet_id(&packet)?;
        match clientbound_kind(protocol, PacketState::Login, id) {
            Some(clientbound::CUSTOM_QUERY) => {
                let query: CustomQuery = decode_exact(protocol, body)?;
                let payload = (query.channel.as_str() == forwarding::CHANNEL).then(|| {
                    let version = forwarding::negotiate(query.data.first().copied());
                    forwarding::signed_payload(secret, version, player, protocol)
                });
                writer
                    .send(&CustomQueryAnswer {
                        transaction_id: query.transaction_id,
                        payload,
                    })
                    .await?;
            }
            Some(clientbound::LOGIN_COMPRESSION) => {
                let LoginCompression { threshold } = decode_exact(protocol, body)?;
                let threshold = usize::try_from(threshold).ok();
                reader.set_compression(threshold);
                writer.set_compression(threshold.map(|threshold| Compression {
                    threshold,
                    level: compression_level,
                }));
            }
            Some(clientbound::SETUP_COMPRESSION) => {
                let SetupCompression { threshold } = decode_exact(protocol, body)?;
                compression_on_acknowledge =
                    usize::try_from(threshold)
                        .ok()
                        .map(|threshold| Compression {
                            threshold,
                            level: compression_level,
                        });
            }
            Some(clientbound::LOGIN_FINISHED) => {
                return Ok(BackendLink {
                    reader,
                    writer,
                    finished: decode_exact(protocol, body)?,
                    compression_on_acknowledge,
                });
            }
            Some(clientbound::LOGIN_DISCONNECT) => {
                let LoginDisconnect { reason } = decode_exact(protocol, body)?;
                return Err(ProxyError::BackendRefused(reason));
            }
            Some(clientbound::HELLO | clientbound::KEY | clientbound::APPLY_OPTIONS) => {
                return Err(ProxyError::Rejected(
                    "the backend asks for encryption; run it in offline mode behind the proxy"
                        .to_owned(),
                ));
            }
            _ => {
                return Err(ProxyError::Rejected(format!(
                    "unexpected backend login packet {id}"
                )));
            }
        }
    }
}

pub async fn ping(
    address: &str,
    limit: Duration,
    protocol: Protocol,
) -> Result<String, ProxyError> {
    timeout(limit, async {
        let stream = TcpStream::connect(address).await?;
        let (mut reader, mut writer) = wire::split(stream, protocol);
        let (host, port) = host_and_port(address);
        writer.queue_packet(&Intention {
            protocol_version: protocol.number(),
            host,
            port,
            intent: ClientIntent::Status,
        })?;
        writer.queue_packet(&StatusRequest)?;
        writer.flush().await?;
        let packet = reader.next().await?;
        let (id, body) = split_packet_id(&packet)?;
        if clientbound_kind(protocol, PacketState::Status, id) != Some(StatusResponse::KIND) {
            return Err(ProxyError::Rejected(format!(
                "unexpected backend status packet {id}"
            )));
        }
        let response: StatusResponse = decode_exact(protocol, body)?;
        Ok(response.json)
    })
    .await
    .map_err(|_| ProxyError::Timeout)?
}

fn host_and_port(address: &str) -> (String, u16) {
    match address.rsplit_once(':') {
        Some((host, port)) => (
            host.trim_start_matches('[')
                .trim_end_matches(']')
                .to_owned(),
            port.parse().unwrap_or(25565),
        ),
        None => (address.to_owned(), 25565),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handshake_names_the_backend_host_and_port() {
        assert_eq!(host_and_port("lobby:25566"), ("lobby".to_owned(), 25566));
        assert_eq!(host_and_port("[::1]:25565"), ("::1".to_owned(), 25565));
        assert_eq!(host_and_port("lobby"), ("lobby".to_owned(), 25565));
    }
}
