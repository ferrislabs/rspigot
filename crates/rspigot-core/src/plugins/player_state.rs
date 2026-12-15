use rspigot_domain::EntityId;
use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::text::Component;

use crate::commands::{CommandContext, Target};
use crate::events::ClientEvent;
use crate::plugins::ExtraAnswer;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

impl<L: ClientLink> Server<L> {
    pub(super) fn set_spectator_target(
        &mut self,
        id: PlayerId,
        target: Option<EntityId>,
    ) -> Result<(), String> {
        let mode = self
            .players
            .get(&id)
            .map(|player| player.game_mode)
            .ok_or("the player is gone")?;
        let target = match target {
            None => None,
            Some(entity) => {
                if mode != GameMode::Spectator {
                    return Err("the player is not a spectator".to_owned());
                }
                match self.player_by_entity(entity) {
                    Some(other) => Some(Target::Player(other.id)),
                    None if self.entities.store.get(entity).is_some() => {
                        Some(Target::Entity(entity))
                    }
                    None => return Err("the entity is gone".to_owned()),
                }
            }
        };
        CommandContext::set_camera_of(self, id, target);
        Ok(())
    }

    pub(super) fn spectator_target_of(&self, id: PlayerId) -> Option<Option<EntityId>> {
        let player = self.players.get(&id)?;
        Some(player.motion.camera)
    }

    pub(super) fn set_display_name(&mut self, id: PlayerId, name: Option<String>) {
        if let Some(player) = self.players.get_mut(&id) {
            player.display_name = name;
        }
    }

    pub(super) fn set_tab_list_name(&mut self, id: PlayerId, name: Option<String>) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let name = name.map(|name| Component::from_legacy(&name));
        if player.tab_name == name {
            return;
        }
        player.tab_name = name;
        let entry = Self::list_entry(player);
        self.push(Audience::All, ClientEvent::PlayerInfo(vec![entry]));
    }

    pub(super) fn player_names_of(&self, id: PlayerId) -> Option<ExtraAnswer> {
        let player = self.players.get(&id)?;
        Some(ExtraAnswer::PlayerNames {
            display_name: player.display_name.clone(),
            tab_list_name: player.tab_name.as_ref().map(Component::to_legacy),
        })
    }
}
