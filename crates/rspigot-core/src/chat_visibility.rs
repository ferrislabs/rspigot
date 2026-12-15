use rspigot_domain::player::ClientSettings;
use rspigot_domain::text::{Component, NamedColor};

use crate::events::ClientEvent;
use crate::player::Player;
use crate::ports::ClientLink;
use crate::server::Server;

pub(crate) const DISABLED_BY_OPTIONS: &str = "chat.disabled.options";

pub(crate) fn delivers(settings: &ClientSettings, event: &ClientEvent) -> bool {
    match event {
        ClientEvent::PlayerChat { .. }
        | ClientEvent::SignedChat(_)
        | ClientEvent::ChatMessage { .. } => settings.chat_visibility.accepts_chat(),
        ClientEvent::SystemChat { overlay, .. } => {
            settings.chat_visibility.accepts_system(*overlay)
        }
        _ => true,
    }
}

pub(crate) fn send<L: ClientLink>(player: &Player<L>, event: ClientEvent) {
    if delivers(&player.settings, &event) {
        player.link.send(event);
    }
}

pub(crate) fn send_shared<L: ClientLink>(player: &Player<L>, event: &std::sync::Arc<ClientEvent>) {
    if delivers(&player.settings, event) {
        player.link.send_shared(std::sync::Arc::clone(event));
    }
}

pub(crate) const CANNOT_SEND: &str = "chat.cannotSend";

impl<L: ClientLink> Server<L> {
    pub(crate) fn refuse_hidden_chat(&mut self, id: rspigot_domain::player::PlayerId) -> bool {
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        let key = if !player.settings.chat_visibility.accepts_system(false) {
            DISABLED_BY_OPTIONS
        } else if !player.settings.chat_visibility.accepts_chat() {
            CANNOT_SEND
        } else {
            return false;
        };
        player.link.send(ClientEvent::SystemChat {
            message: Component::translatable(key, Vec::new()).color(NamedColor::Red),
            overlay: false,
        });
        true
    }
}
