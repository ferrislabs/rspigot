use std::net::SocketAddr;
use std::sync::Arc;

use rspigot_core::ports::SessionVerifier;
use rspigot_domain::player::PlayerId;
use rspigot_protocol::crypto::{KeyExchange, Side};
use rspigot_protocol::frame::Compression;
use rspigot_protocol::handshake::{ClientIntent, ServerboundHandshake};
use rspigot_protocol::login::{
    ApplyOptions, ClientboundHello, ClientboundKey, LoginCompression, LoginDisconnect,
    LoginFinished, OPTION_COMPRESSION, OPTION_ENCRYPTION, ServerboundLogin, SetupCompression,
};
use rspigot_protocol::status::{PongResponse, ServerboundStatus, StatusResponse};
use rspigot_protocol::types::{JsonText, ProfileProperty};
use rspigot_protocol::{Protocol, split_packet_id};
use rspigot_proxy_core::{ConnectCause, PlayerView, ProxyHooks, Verdict};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::backend;
use crate::forwarding::ForwardedPlayer;
use crate::haproxy;
use crate::metrics::bump;
use crate::session::{Link, Session};
use crate::shared::Handle;
use crate::status;
use crate::wire::{self, Reader, Writer};
use crate::{ConnectionSettings, ProxyError, REFERENCE, Shared, accepted, speaks_key_exchange};

const KEY_EXCHANGE_SERVER_ID: &str = "server";

pub async fn handle<V: SessionVerifier, H: ProxyHooks>(
    mut stream: TcpStream,
    mut peer: SocketAddr,
    shared: Arc<Shared<V, H>>,
) -> Result<(), ProxyError> {
    let connection = shared.connection();
    let login_deadline = connection.login_timeout;
    let mut rest = Vec::new();
    if connection.proxy_protocol {
        (peer, rest) = timeout(login_deadline, haproxy::read_header(&mut stream, peer))
            .await
            .map_err(|_| ProxyError::Timeout)??;
    }
    let Some(_admitted) = shared.admit_connection(peer.ip().to_canonical()) else {
        bump(&shared.metrics.connections_refused);
        return Ok(());
    };
    let (mut reader, mut writer) = wire::split(stream, REFERENCE);
    reader.prefill(&rest);
    writer.set_write_timeout(Some(connection.read_timeout));
    let intention = timeout(login_deadline, async {
        let packet = reader.next().await?;
        let (id, body) = split_packet_id(&packet)?;
        let ServerboundHandshake::Intention(intention) = ServerboundHandshake::decode(id, body)?;
        Ok::<_, ProxyError>(intention)
    })
    .await
    .map_err(|_| ProxyError::Timeout)??;
    let protocol = accepted(intention.protocol_version);
    if let Some(protocol) = protocol {
        writer.set_protocol(protocol);
    }
    match intention.intent {
        ClientIntent::Status => timeout(
            login_deadline,
            answer_status(&mut reader, &mut writer, &shared, &intention.host),
        )
        .await
        .map_err(|_| ProxyError::Timeout)?,
        ClientIntent::Login | ClientIntent::Transfer => {
            if protocol.is_none() {
                return disconnect(&mut writer, &status::incompatible()).await;
            }
            if !shared.allow_login(peer.ip().to_canonical()) {
                bump(&shared.metrics.logins_throttled);
                return disconnect(
                    &mut writer,
                    &status::text("You are logging in too fast, try again later."),
                )
                .await;
            }
            let player = timeout(
                login_deadline,
                authenticate(&mut reader, &mut writer, &shared, peer),
            )
            .await
            .map_err(|_| ProxyError::Timeout)??;
            let Some(player) = player else {
                return Ok(());
            };
            let spoken = writer.protocol();
            if speaks_key_exchange(spoken) {
                tracing::info!(
                    "{} logs in with protocol {} ({})",
                    player.name,
                    spoken.number(),
                    spoken.game_versions().join(", ")
                );
            }
            join(reader, writer, &shared, player, &intention.host).await
        }
    }
}

async fn answer_status<V, H: ProxyHooks>(
    reader: &mut Reader,
    writer: &mut Writer,
    shared: &Shared<V, H>,
    host: &str,
) -> Result<(), ProxyError> {
    loop {
        let packet = reader.next().await?;
        let (id, body) = split_packet_id(&packet)?;
        match ServerboundStatus::decode(writer.protocol(), id, body)? {
            ServerboundStatus::StatusRequest(_) => {
                let live = shared.live();
                let passed = if live.ping_passthrough {
                    shared.passthrough_status(host, writer.protocol()).await
                } else {
                    None
                };
                let json = match passed {
                    Some(json) => json,
                    None => {
                        let online =
                            u32::try_from(shared.state().roster.online()).unwrap_or(u32::MAX);
                        let sample = shared.status_sample();
                        let motd = if live.ping_passthrough {
                            status::UNREACHABLE_MOTD
                        } else {
                            status::motd_for(&live, host)
                        };
                        status::response_json_with(&live, motd, online, &sample, writer.protocol())
                    }
                };
                writer.send(&StatusResponse { json }).await?;
            }
            ServerboundStatus::PingRequest(ping) => {
                writer.send(&PongResponse { time: ping.time }).await?;
                return Ok(());
            }
        }
    }
}

async fn next_login(
    reader: &mut Reader,
    protocol: Protocol,
) -> Result<ServerboundLogin, ProxyError> {
    let packet = reader.next().await?;
    let (id, body) = split_packet_id(&packet)?;
    Ok(ServerboundLogin::decode(protocol, id, body)?)
}

async fn authenticate<V: SessionVerifier, H: ProxyHooks>(
    reader: &mut Reader,
    writer: &mut Writer,
    shared: &Arc<Shared<V, H>>,
    peer: SocketAddr,
) -> Result<Option<ForwardedPlayer>, ProxyError> {
    let ServerboundLogin::Hello(hello) = next_login(reader, writer.protocol()).await? else {
        return Err(ProxyError::Rejected("expected hello".to_owned()));
    };
    if !valid_name(&hello.name) {
        disconnect(
            writer,
            &status::translatable("multiplayer.disconnect.invalid_player_data"),
        )
        .await?;
        return Ok(None);
    }
    if !shared.connection().online_mode {
        return Ok(Some(ForwardedPlayer {
            address: peer.ip().to_canonical(),
            port: peer.port(),
            id: PlayerId::offline(&hello.name).0,
            name: hello.name,
            properties: Vec::new(),
        }));
    }
    if speaks_key_exchange(writer.protocol()) {
        exchange_keys(reader, writer, shared, peer, hello.name).await
    } else {
        encrypt(reader, writer, shared, peer, hello.name).await
    }
}

async fn encrypt<V: SessionVerifier, H: ProxyHooks>(
    reader: &mut Reader,
    writer: &mut Writer,
    shared: &Arc<Shared<V, H>>,
    peer: SocketAddr,
    name: String,
) -> Result<Option<ForwardedPlayer>, ProxyError> {
    let challenge: [u8; 4] = rand::random();
    writer
        .send(&ClientboundHello {
            server_id: String::new(),
            public_key: shared.key.public_der().to_vec(),
            challenge: challenge.to_vec(),
            should_authenticate: true,
        })
        .await?;
    let ServerboundLogin::Key(key) = next_login(reader, writer.protocol()).await? else {
        return Err(ProxyError::Rejected("expected key".to_owned()));
    };
    if shared.key.decrypt(&key.encrypted_challenge)? != challenge {
        return Err(ProxyError::Rejected("challenge mismatch".to_owned()));
    }
    let secret: [u8; 16] = shared
        .key
        .decrypt(&key.encrypted_secret)?
        .try_into()
        .map_err(|_| ProxyError::Rejected("bad shared secret".to_owned()))?;
    reader.enable_encryption(&secret);
    writer.enable_encryption(&secret);
    let hash = rspigot_protocol::crypto::server_hash("", &secret, shared.key.public_der());
    verify_session(writer, shared, peer, name, hash).await
}

async fn exchange_keys<V: SessionVerifier, H: ProxyHooks>(
    reader: &mut Reader,
    writer: &mut Writer,
    shared: &Arc<Shared<V, H>>,
    peer: SocketAddr,
    name: String,
) -> Result<Option<ForwardedPlayer>, ProxyError> {
    let salt: i64 = rand::random();
    let exchange = KeyExchange::new(
        Side::Server,
        writer.protocol(),
        salt,
        KEY_EXCHANGE_SERVER_ID,
        shared.exchange_key.private_bytes(),
        true,
    );
    writer
        .send(&ClientboundKey {
            salt,
            server_id: KEY_EXCHANGE_SERVER_ID.to_owned(),
            server_key: exchange.public_der().to_vec(),
            should_authenticate: true,
        })
        .await?;
    let ServerboundLogin::SessionKey(answer) = next_login(reader, writer.protocol()).await? else {
        return Err(ProxyError::Rejected("expected key".to_owned()));
    };
    let keys = exchange.session_keys(&answer.client_key, &name)?;
    keys.verify_integrity(&answer.signature)?;
    let hash = keys.session_id().to_owned();
    let Some(player) = verify_session(writer, shared, peer, name, hash).await? else {
        return Ok(None);
    };
    writer
        .send(&ApplyOptions {
            options: OPTION_ENCRYPTION,
        })
        .await?;
    let ServerboundLogin::OptionsApplied(_) = next_login(reader, writer.protocol()).await? else {
        return Err(ProxyError::Rejected("expected options applied".to_owned()));
    };
    writer.enable_encryption_with_key(keys.outgoing());
    reader.enable_encryption_with_key(keys.incoming());
    Ok(Some(player))
}

async fn verify_session<V: SessionVerifier, H: ProxyHooks>(
    writer: &mut Writer,
    shared: &Arc<Shared<V, H>>,
    peer: SocketAddr,
    name: String,
    hash: String,
) -> Result<Option<ForwardedPlayer>, ProxyError> {
    let verifier = Arc::clone(shared);
    let username = name.clone();
    let verified =
        tokio::task::spawn_blocking(move || verifier.verifier.verify(&username, &hash, None))
            .await
            .map_err(|error| ProxyError::Rejected(error.to_string()))?;
    match verified {
        Ok(profile) => Ok(Some(ForwardedPlayer {
            address: peer.ip().to_canonical(),
            port: peer.port(),
            id: profile.id.0,
            name: profile.name,
            properties: profile
                .properties
                .into_iter()
                .map(|property| ProfileProperty {
                    name: property.name,
                    value: property.value,
                    signature: property.signature,
                })
                .collect(),
        })),
        Err(error) => {
            tracing::info!("Disconnecting {name} ({peer}): {error}");
            disconnect(
                writer,
                &status::translatable("multiplayer.disconnect.unverified_username"),
            )
            .await?;
            Ok(None)
        }
    }
}

async fn join<V, H: ProxyHooks>(
    mut client_reader: Reader,
    mut client_writer: Writer,
    shared: &Shared<V, H>,
    player: ForwardedPlayer,
    host: &str,
) -> Result<(), ProxyError> {
    if shared.is_shutting_down() {
        bump(&shared.metrics.logins_refused);
        return disconnect(
            &mut client_writer,
            &status::text("The proxy is restarting, try again in a moment."),
        )
        .await;
    }
    let max_players = usize::try_from(shared.live().max_players).unwrap_or(usize::MAX);
    let login = {
        let mut state = shared.state();
        if state.roster.online() >= max_players {
            Err(None)
        } else {
            state.roster.login(player.id, &player.name).map_err(Some)
        }
    };
    match login {
        Ok(()) => {}
        Err(None) => {
            bump(&shared.metrics.logins_refused);
            return disconnect(
                &mut client_writer,
                &status::translatable("multiplayer.disconnect.server_full"),
            )
            .await;
        }
        Err(Some(error)) => {
            bump(&shared.metrics.logins_refused);
            tracing::info!("Refusing {}: {error}", player.name);
            return disconnect(
                &mut client_writer,
                &status::text("You are already connected to this proxy!"),
            )
            .await;
        }
    }
    let view = PlayerView {
        id: player.id,
        name: player.name.clone(),
        address: player.address,
        server: None,
    };
    shared.hooks.login(&view);
    let result = play(
        &mut client_reader,
        &mut client_writer,
        shared,
        &player,
        &view,
        host,
    )
    .await;
    {
        let mut state = shared.state();
        state.roster.logout(player.id);
        state.sessions.remove(&player.id);
        state.permissions.remove(&player.id);
    }
    shared.hooks.disconnect(&view);
    tracing::info!("{} left the proxy", player.name);
    match result {
        Err(ProxyError::Closed) => Ok(()),
        other => other,
    }
}

async fn play<V, H: ProxyHooks>(
    client_reader: &mut Reader,
    client_writer: &mut Writer,
    shared: &Shared<V, H>,
    player: &ForwardedPlayer,
    view: &PlayerView,
    host: &str,
) -> Result<(), ProxyError> {
    let settings = shared.connection();
    let live = shared.live();
    let forced = live.forced_hosts.servers_for(host).unwrap_or(&[]);
    let mut candidates = shared.state().registry.join_candidates_with(forced);
    let names = candidates
        .iter()
        .map(|server| server.name.clone())
        .collect();
    match shared.hooks.initial_server(view.clone(), names).await {
        Verdict::Allow => {}
        Verdict::Deny(message) => {
            bump(&shared.metrics.logins_refused);
            return disconnect(client_writer, &status::text(&message)).await;
        }
        Verdict::Redirect { server, .. } => {
            let chosen = shared.state().registry.get(&server);
            if let Some(chosen) = chosen {
                candidates.retain(|candidate| candidate.name != chosen.name);
                candidates.insert(0, chosen);
            }
        }
    }
    let mut reached = None;
    for candidate in candidates {
        let verdict = shared
            .hooks
            .pre_connect(view.clone(), candidate.name.clone(), ConnectCause::Join)
            .await;
        let server = match verdict {
            Verdict::Allow => candidate,
            Verdict::Deny(message) => {
                bump(&shared.metrics.logins_refused);
                return disconnect(client_writer, &status::text(&message)).await;
            }
            Verdict::Redirect { server, .. } => {
                let target = shared.state().registry.get(&server);
                match target {
                    Some(target) => target,
                    None => continue,
                }
            }
        };
        let attempt = timeout(
            settings.connect_timeout,
            backend::login(
                &server.address,
                player,
                &settings.forwarding_secret,
                settings.compression_level,
                client_writer.protocol(),
            ),
        )
        .await
        .unwrap_or(Err(ProxyError::Timeout));
        match attempt {
            Ok(link) => {
                reached = Some((server, link));
                break;
            }
            Err(ProxyError::BackendRefused(reason)) => {
                bump(&shared.metrics.logins_refused);
                tracing::info!(
                    "{} was refused by {}: {}",
                    player.name,
                    server.name,
                    reason.0
                );
                return disconnect(client_writer, &reason).await;
            }
            Err(error) => {
                bump(&shared.metrics.backend_unreachable);
                tracing::warn!("{} could not reach {}: {error}", player.name, server.name);
            }
        }
    }
    let Some((server, link)) = reached else {
        bump(&shared.metrics.logins_refused);
        return disconnect(
            client_writer,
            &status::text("Could not connect to a default or fallback server."),
        )
        .await;
    };
    let mut link = link;
    finish_client_login(
        client_reader,
        client_writer,
        &settings,
        link.finished.clone(),
    )
    .await?;
    link.acknowledge()?;
    link.writer.flush().await?;
    let backend::BackendLink {
        reader: backend_reader,
        writer: backend_writer,
        ..
    } = link;
    let (sender, commands) = mpsc::unbounded_channel();
    {
        let mut state = shared.state();
        state.roster.connected(player.id, &server.name);
        state.sessions.insert(
            player.id,
            Handle {
                address: player.address,
                port: player.port,
                name: player.name.clone(),
                sender,
                listed: false,
            },
        );
    }
    shared.release_login(player.address);
    bump(&shared.metrics.logins);
    tracing::info!("{} ({}) joined {}", player.name, player.id, server.name);
    let mut connected = view.clone();
    connected.server = Some(server.name.clone());
    shared.hooks.connected(&connected, &server.name, None);
    let link = Link {
        server,
        reader: backend_reader,
        writer: backend_writer,
    };
    Session::new(shared, player, client_reader, client_writer, link, commands)
        .run()
        .await
}

async fn finish_client_login(
    reader: &mut Reader,
    writer: &mut Writer,
    settings: &ConnectionSettings,
    mut finished: LoginFinished,
) -> Result<(), ProxyError> {
    let compression = settings.compression_threshold.map(|threshold| Compression {
        threshold,
        level: settings.compression_level,
    });
    let announced =
        compression.map(|compression| i32::try_from(compression.threshold).unwrap_or(i32::MAX));
    if speaks_key_exchange(writer.protocol()) {
        if let Some(threshold) = announced {
            writer.send(&SetupCompression { threshold }).await?;
        }
        finished.options = compression.map_or(0, |_| OPTION_COMPRESSION);
        writer.send(&finished).await?;
        acknowledged(reader, writer.protocol()).await?;
        compress(reader, writer, compression);
    } else {
        if let Some(threshold) = announced {
            writer.send(&LoginCompression { threshold }).await?;
            compress(reader, writer, compression);
        }
        writer.send(&finished).await?;
        acknowledged(reader, writer.protocol()).await?;
    }
    Ok(())
}

fn compress(reader: &mut Reader, writer: &mut Writer, compression: Option<Compression>) {
    if let Some(compression) = compression {
        reader.set_compression(Some(compression.threshold));
        writer.set_compression(Some(compression));
    }
}

async fn acknowledged(reader: &mut Reader, protocol: Protocol) -> Result<(), ProxyError> {
    loop {
        match next_login(reader, protocol).await? {
            ServerboundLogin::LoginAcknowledged(_) => return Ok(()),
            ServerboundLogin::CustomQueryAnswer(_) | ServerboundLogin::CookieResponse(_) => {}
            _ => return Err(ProxyError::Rejected("unexpected login packet".to_owned())),
        }
    }
}

async fn disconnect(writer: &mut Writer, reason: &JsonText) -> Result<(), ProxyError> {
    writer
        .send(&LoginDisconnect {
            reason: reason.clone(),
        })
        .await
}

fn valid_name(name: &str) -> bool {
    (1..=16).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

#[cfg(test)]
mod mv_2;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_names_follow_the_vanilla_rules() {
        assert!(valid_name("Steve"));
        assert!(valid_name("a_b_9"));
        assert!(!valid_name(""));
        assert!(!valid_name("seventeen_chars__"));
        assert!(!valid_name("bad name"));
        assert!(!valid_name("é"));
    }
}
