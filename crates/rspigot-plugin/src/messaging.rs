use std::sync::Arc;

use rspigot_plugin_protocol::v1;
use tokio::sync::mpsc;

use crate::generated::{PlayerMessagingHandle, ServerMessagingHandle};
use crate::link::Link;
use crate::{Error, Player, Server};

const BUNGEE: &str = "BungeeCord";
const BUNGEE_MAIN: &str = "bungeecord:main";

#[derive(Debug, Clone)]
pub struct PluginMessage {
    pub channel: String,
    pub player: Player,
    pub data: Vec<u8>,
}

impl PluginMessage {
    pub(crate) fn from_wire(message: v1::PluginMessage, link: &Link) -> Result<Self, Error> {
        Ok(Self {
            channel: message.channel,
            player: Player::from_wire(message.player, link)?,
            data: message.data,
        })
    }
}

pub(crate) fn routing_key(channel: &str) -> String {
    if channel == BUNGEE {
        BUNGEE_MAIN.to_owned()
    } else if channel.contains(':') {
        channel.to_owned()
    } else {
        format!("minecraft:{channel}")
    }
}

#[derive(Debug, Clone)]
pub struct ServerMessaging {
    handle: ServerMessagingHandle,
}

impl ServerMessaging {
    pub fn subscribe(&self, channel: impl Into<String>) -> mpsc::UnboundedReceiver<PluginMessage> {
        let channel = channel.into();
        let receiver = self.handle.link.subscribe_channel(routing_key(&channel));
        self.handle.register_incoming(channel);
        receiver
    }

    pub fn register_incoming(&self, channel: impl Into<String>) {
        self.handle.register_incoming(channel);
    }

    pub fn unregister_incoming(&self, channel: impl Into<String>) {
        self.handle.unregister_incoming(channel);
    }

    pub fn register_outgoing(&self, channel: impl Into<String>) {
        self.handle.register_outgoing(channel);
    }

    pub fn unregister_outgoing(&self, channel: impl Into<String>) {
        self.handle.unregister_outgoing(channel);
    }
}

#[derive(Debug, Clone)]
pub struct PlayerMessaging {
    handle: PlayerMessagingHandle,
}

impl PlayerMessaging {
    pub fn send(&self, channel: impl Into<String>, data: impl Into<Vec<u8>>) {
        self.handle.send(v1::PluginMessageOut {
            channel: channel.into(),
            data: data.into(),
        });
    }
}

impl Server {
    pub fn messaging(&self) -> ServerMessaging {
        ServerMessaging {
            handle: ServerMessagingHandle::new(self.message.link.clone()),
        }
    }
}

impl Player {
    pub fn messaging(&self) -> PlayerMessaging {
        PlayerMessaging {
            handle: PlayerMessagingHandle::new(
                Arc::clone(&self.message.target),
                self.message.link.clone(),
            ),
        }
    }
}
