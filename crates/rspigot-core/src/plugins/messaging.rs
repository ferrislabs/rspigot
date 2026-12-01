use std::collections::{BTreeMap, BTreeSet};

use rspigot_domain::Identifier;
use rspigot_domain::player::PlayerId;

use crate::events::ClientEvent;
use crate::plugins::events::{PlayerRegisterChannel, PlayerUnregisterChannel};
use crate::plugins::{ActionError, ActionErrorKind, EventPayload, ServerOrder, ToPlugin};
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

pub(crate) const MAX_CHANNELS: usize = 128;
const MAX_CHANNEL_LENGTH: usize = 64;
const MAX_MESSAGE_SIZE: usize = 32_766;
const REGISTER: &str = "minecraft:register";
const UNREGISTER: &str = "minecraft:unregister";
const BUNGEE: &str = "BungeeCord";
const BUNGEE_MAIN: &str = "bungeecord:main";

#[derive(Debug, Default)]
pub(crate) struct PluginChannels {
    incoming: BTreeMap<String, BTreeSet<u64>>,
    outgoing: BTreeMap<String, BTreeSet<u64>>,
}

fn drop_connection(channels: &mut BTreeMap<String, BTreeSet<u64>>, keep: impl Fn(u64) -> bool) {
    for connections in channels.values_mut() {
        connections.retain(|connection| keep(*connection));
    }
    channels.retain(|_, connections| !connections.is_empty());
}

impl PluginChannels {
    pub(crate) fn release(&mut self, connection: u64) {
        self.retain(|other| other != connection);
    }

    pub(crate) fn retain(&mut self, keep: impl Fn(u64) -> bool) {
        drop_connection(&mut self.incoming, &keep);
        drop_connection(&mut self.outgoing, &keep);
    }

    fn tidy(&mut self) {
        self.retain(|_| true);
    }

    fn listeners(&self, channel: &str) -> Vec<u64> {
        self.incoming
            .get(channel)
            .map(|connections| connections.iter().copied().collect())
            .unwrap_or_default()
    }

    fn sends(&self, channel: &str, connection: u64) -> bool {
        self.outgoing
            .get(channel)
            .is_some_and(|connections| connections.contains(&connection))
    }

    fn supported(&self) -> Vec<u8> {
        let mut data = Vec::new();
        for channel in self.incoming.keys() {
            data.extend_from_slice(channel.as_bytes());
            data.push(0);
        }
        data
    }
}

pub(crate) fn correct_channel(raw: &str) -> Result<String, String> {
    if raw.chars().count() > MAX_CHANNEL_LENGTH {
        return Err(format!(
            "the channel {raw} is longer than {MAX_CHANNEL_LENGTH} characters"
        ));
    }
    let corrected = if raw == BUNGEE {
        BUNGEE_MAIN.to_owned()
    } else {
        Identifier::parse(raw)
            .map_err(|_| format!("{raw} is not a valid channel"))?
            .to_string()
    };
    if corrected == REGISTER || corrected == UNREGISTER {
        return Err(format!("the channel {corrected} is reserved"));
    }
    if corrected.chars().count() > MAX_CHANNEL_LENGTH {
        return Err(format!(
            "the channel {corrected} is longer than {MAX_CHANNEL_LENGTH} characters"
        ));
    }
    Ok(corrected)
}

fn names(data: &[u8]) -> Vec<String> {
    data.split(|byte| *byte == 0)
        .filter(|piece| !piece.is_empty())
        .filter_map(|piece| std::str::from_utf8(piece).ok())
        .filter_map(|piece| Identifier::parse(piece).ok())
        .map(|channel| channel.to_string())
        .collect()
}

fn invalid(reason: String) -> ActionError {
    ActionError::new(ActionErrorKind::InvalidArgument, reason)
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn hear_custom_payload(&mut self, id: PlayerId, channel: String, data: Vec<u8>) {
        match channel.as_str() {
            REGISTER => {
                for name in names(&data) {
                    self.add_player_channel(id, name);
                }
            }
            UNREGISTER => {
                for name in names(&data) {
                    self.remove_player_channel(id, name);
                }
            }
            _ => self.deliver_plugin_message(id, channel, data),
        }
    }

    fn add_player_channel(&mut self, id: PlayerId, channel: String) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if player.channels.len() >= MAX_CHANNELS || !player.channels.insert(channel.clone()) {
            return;
        }
        if let Some(player) = self.snapshot_of(id) {
            self.notify_now(EventPayload::PlayerRegisterChannel(PlayerRegisterChannel {
                channel,
                player,
            }));
        }
    }

    fn remove_player_channel(&mut self, id: PlayerId, channel: String) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if !player.channels.remove(&channel) {
            return;
        }
        if let Some(player) = self.snapshot_of(id) {
            self.notify_now(EventPayload::PlayerUnregisterChannel(
                PlayerUnregisterChannel { channel, player },
            ));
        }
    }

    fn deliver_plugin_message(&self, id: PlayerId, channel: String, data: Vec<u8>) {
        let listeners = self.plugins.channels.listeners(&channel);
        if listeners.is_empty() {
            return;
        }
        let Some(player) = self.snapshot_of(id) else {
            return;
        };
        for connection in listeners {
            self.plugins.send(
                connection,
                ToPlugin::PluginMessage {
                    channel: channel.clone(),
                    player: player.clone(),
                    data: data.clone(),
                },
            );
        }
    }

    pub(crate) fn plugin_channel_order(
        &mut self,
        connection: u64,
        order: ServerOrder,
    ) -> Result<(), ActionError> {
        self.plugins.prune_channels();
        let channels = &mut self.plugins.channels;
        match order {
            ServerOrder::RegisterIncomingChannel(raw) => {
                let channel = correct_channel(&raw).map_err(invalid)?;
                channels
                    .incoming
                    .entry(channel)
                    .or_default()
                    .insert(connection);
            }
            ServerOrder::UnregisterIncomingChannel(raw) => {
                let channel = correct_channel(&raw).map_err(invalid)?;
                if let Some(connections) = channels.incoming.get_mut(&channel) {
                    connections.remove(&connection);
                }
            }
            ServerOrder::RegisterOutgoingChannel(raw) => {
                let channel = correct_channel(&raw).map_err(invalid)?;
                channels
                    .outgoing
                    .entry(channel)
                    .or_default()
                    .insert(connection);
            }
            ServerOrder::UnregisterOutgoingChannel(raw) => {
                let channel = correct_channel(&raw).map_err(invalid)?;
                if let Some(connections) = channels.outgoing.get_mut(&channel) {
                    connections.remove(&connection);
                }
            }
            other => {
                return Err(invalid(format!("{} is not a channel order", other.name())));
            }
        }
        channels.tidy();
        Ok(())
    }

    pub(crate) fn send_plugin_message(
        &mut self,
        connection: u64,
        id: PlayerId,
        raw: &str,
        data: Vec<u8>,
    ) -> Result<(), ActionError> {
        let channel = correct_channel(raw).map_err(invalid)?;
        if data.len() > MAX_MESSAGE_SIZE {
            return Err(invalid(format!(
                "a plugin message holds at most {MAX_MESSAGE_SIZE} bytes, not {}",
                data.len()
            )));
        }
        let Some(player) = self.players.get(&id) else {
            return Err(ActionError::player_gone());
        };
        if !self.plugins.channels.sends(&channel, connection) {
            return Err(ActionError::new(
                ActionErrorKind::IncompatibleState,
                format!("the channel {channel} is not registered for sending"),
            ));
        }
        if player.channels.contains(&channel) {
            self.push(
                Audience::One(id),
                ClientEvent::CustomPayload { channel, data },
            );
        }
        Ok(())
    }

    pub(crate) fn tell_supported_channels(&mut self, id: PlayerId) {
        let data = self.plugins.channels.supported();
        if data.is_empty() {
            return;
        }
        self.push(
            Audience::One(id),
            ClientEvent::CustomPayload {
                channel: REGISTER.to_owned(),
                data,
            },
        );
    }

    pub(crate) fn forget_plugin_channels(&mut self, connection: u64) {
        self.plugins.channels.release(connection);
    }
}
