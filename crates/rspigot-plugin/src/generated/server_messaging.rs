use rspigot_plugin_protocol::v1::{self, from_plugin};

use crate::link::Link;

#[derive(Debug, Clone)]
pub struct ServerMessagingHandle {
    pub(crate) link: Link,
}

impl ServerMessagingHandle {
    #[allow(dead_code)]
    pub(crate) fn new(link: Link) -> Self {
        Self { link }
    }

    pub fn register_incoming(&self, value: impl Into<String>) {
        self.link.order(from_plugin::Body::Server(v1::ServerOrder {
            order: Some(v1::server_order::Order::RegisterIncomingChannel(value.into())),
        }));
    }

    pub fn unregister_incoming(&self, value: impl Into<String>) {
        self.link.order(from_plugin::Body::Server(v1::ServerOrder {
            order: Some(v1::server_order::Order::UnregisterIncomingChannel(value.into())),
        }));
    }

    pub fn register_outgoing(&self, value: impl Into<String>) {
        self.link.order(from_plugin::Body::Server(v1::ServerOrder {
            order: Some(v1::server_order::Order::RegisterOutgoingChannel(value.into())),
        }));
    }

    pub fn unregister_outgoing(&self, value: impl Into<String>) {
        self.link.order(from_plugin::Body::Server(v1::ServerOrder {
            order: Some(v1::server_order::Order::UnregisterOutgoingChannel(value.into())),
        }));
    }
}
