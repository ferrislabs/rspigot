use crossbeam_channel::Sender;

use crate::admin::AdminLists;
use crate::config::GameConfig;
use crate::events::ClientEvent;
use crate::permissions::{Permissions, Rights};
use crate::ports::ClientLink;
use crate::server::Server;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReloadRequest {
    pub whitelist_only: bool,
}

pub struct ReloadData {
    pub admin: AdminLists,
    pub config: Option<GameConfig>,
    pub permissions: Option<Permissions>,
}

impl<L: ClientLink> Server<L> {
    pub fn with_reload_sink(mut self, sink: Sender<ReloadRequest>) -> Self {
        self.reload_sink = Some(sink);
        self
    }

    pub fn with_permissions(mut self, permissions: Permissions) -> Self {
        self.permissions.replace(permissions);
        self
    }

    pub fn rights_of(&self, id: rspigot_domain::player::PlayerId) -> Option<Rights> {
        self.players.get(&id).map(|player| self.rights_for(player))
    }

    pub(crate) fn ask_reload(&mut self, whitelist_only: bool) -> bool {
        self.reload_sink
            .as_ref()
            .is_some_and(|sink| sink.send(ReloadRequest { whitelist_only }).is_ok())
    }

    pub(crate) fn apply_reload(&mut self, data: ReloadData) {
        let ReloadData {
            admin,
            config,
            permissions,
        } = data;
        if let Some(permissions) = permissions {
            self.permissions.replace(permissions);
        }
        let full = config.is_some();
        match config {
            Some(config) => {
                self.config.max_players = config.max_players;
                self.config.player_idle_timeout = config.player_idle_timeout;
                self.config.default_game_mode = config.default_game_mode;
                self.config.force_game_mode = config.force_game_mode;
                self.config.allow_flight = config.allow_flight;
                self.config.spawn_protection = config.spawn_protection;
                self.config.op_permission_level = config.op_permission_level;
                self.config.function_permission_level = config.function_permission_level;
                self.config.enforce_whitelist = config.enforce_whitelist;
                self.config.log_ips = config.log_ips;
                self.config.log_commands = config.log_commands;
                self.config.max_tick_time_ms = config.max_tick_time_ms;
                self.config.pause_when_empty_seconds = config.pause_when_empty_seconds;
                self.config.command_settings = config.command_settings;
                self.config.help = config.help;
                self.config.messages = config.messages;
                self.config.save_players = config.save_players;
                self.config.save_advancements = config.save_advancements;
                self.config.save_stats = config.save_stats;
                self.config.forced_stats = config.forced_stats;
                self.config.disabled_advancements = config.disabled_advancements;
                self.config.allow_end = config.allow_end;
                self.config.warn_on_overload = config.warn_on_overload;
                self.config.status_sample_count = config.status_sample_count;
                self.config.moved_too_quickly_multiplier = config.moved_too_quickly_multiplier;
                self.config.whitelist_message = config.whitelist_message;
                self.config.world_settings = config.world_settings;
                let active = self
                    .config
                    .world_settings
                    .resolve(&self.world.dimension.key);
                self.config.apply_world_settings(active);
                for (key, state) in &mut self.dormant {
                    state.settings = self.config.world_settings.resolve(key);
                }
                self.admin = admin;
            }
            None => self.admin.whitelist = admin.whitelist,
        }
        self.publish_admin();
        self.refresh_operators();
        self.enforce_whitelist();
        tracing::info!("Reloaded the server configuration and the player lists");
        if full {
            self.server_reloaded();
        }
    }

    fn refresh_operators(&mut self) {
        let ids: Vec<_> = self.players.keys().copied().collect();
        for id in ids {
            let Some(player) = self.players.get_mut(&id) else {
                continue;
            };
            let operator = self.admin.is_operator(&player.profile);
            let level = self
                .admin
                .operator_entry(&player.profile)
                .and_then(|entry| entry.level)
                .unwrap_or(self.config.op_permission_level);
            if player.operator == operator && player.op_level == level {
                continue;
            }
            player.operator = operator;
            player.op_level = level;
            player.link.send(ClientEvent::OperatorLevel {
                entity: player.entity_id,
                level: player.permission_level(),
            });
            self.send_commands(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ServerMessages;
    use crate::end_tests::arrive;

    #[test]
    fn a_reload_re_applies_the_keys_that_can_change_live() {
        let (mut server, _, _) = arrive();
        let config = GameConfig {
            enforce_whitelist: true,
            world_settings: crate::config::WorldSettingsTable {
                level_name: "world".to_owned(),
                default: crate::config::WorldSettings {
                    item_despawn_ticks: 100,
                    item_merge_radius: 2.5,
                    hopper_transfer_ticks: 3,
                    max_tnt_per_tick: 7,
                    combat_exhaustion: 0.3,
                    ..crate::config::WorldSettings::default()
                },
                named: Vec::new(),
            },
            max_tick_time_ms: 500,
            pause_when_empty_seconds: 9,
            log_ips: false,
            log_commands: false,
            messages: ServerMessages {
                unknown_command: "What?".to_owned(),
                ..ServerMessages::default()
            },
            ..GameConfig::default()
        };
        server.apply_reload(ReloadData {
            admin: AdminLists::default(),
            config: Some(config),
            permissions: None,
        });
        let applied = &server.config;
        assert!(applied.enforce_whitelist && !applied.log_ips && !applied.log_commands);
        assert_eq!(applied.item_despawn_ticks, 100);
        assert_eq!(applied.item_merge_radius, 2.5);
        assert_eq!(applied.hopper_transfer_ticks, 3);
        assert_eq!(applied.max_tnt_per_tick, 7);
        assert_eq!(applied.combat_exhaustion, 0.3);
        assert_eq!(applied.max_tick_time_ms, 500);
        assert_eq!(applied.pause_when_empty_seconds, 9);
        assert_eq!(applied.messages.unknown_command, "What?");
    }

    #[test]
    fn a_reload_recomputes_the_active_and_every_dormant_world_from_its_section() {
        use crate::config::{WorldSettings, WorldSettingsTable};
        use rspigot_domain::Identifier;
        let (mut server, _, _) = arrive();
        let nether = Identifier::minecraft("the_nether");
        server.load_dimension(
            nether.clone(),
            rspigot_domain::world::Dimension::nether(),
            std::sync::Arc::new(crate::world_state::tests::Quiet),
            std::sync::Arc::new(crate::world_state::tests::Quiet),
        );
        let active = WorldSettings {
            item_despawn_ticks: 100,
            ..WorldSettings::default()
        };
        let mut hell = WorldSettings::default();
        hell.world_keys.hopper_amount = 9;
        let table = WorldSettingsTable {
            level_name: "world".to_owned(),
            default: WorldSettings::default(),
            named: vec![
                ("world".to_owned(), active),
                ("world_nether".to_owned(), hell),
            ],
        };
        let config = GameConfig {
            world_settings: table,
            ..GameConfig::default()
        };
        server.apply_reload(ReloadData {
            admin: AdminLists::default(),
            config: Some(config),
            permissions: None,
        });
        assert_eq!(server.config.item_despawn_ticks, 100);
        let seen = server.in_dimension(&nether, |server| {
            (
                server.config.world_keys.hopper_amount,
                server.config.item_despawn_ticks,
            )
        });
        assert_eq!(seen, (9, 6000));
        assert_eq!(server.config.item_despawn_ticks, 100);
    }
}
