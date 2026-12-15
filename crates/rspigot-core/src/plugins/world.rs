use std::net::IpAddr;

use rspigot_domain::damage::DamageType;

use crate::commands::{self, CommandContext, CommandSender};
use crate::config::{GameRules, RuleValue};
use crate::events::{ClientEvent, GameEvent, SoundSource};
use crate::explosion::BlockInteraction;
use crate::health::DamageSource;
use crate::plugins::events::TimeSkipReason;
use crate::plugins::resolve::{self, expiry_of, finite_not_negative, name_of};
use crate::plugins::{
    ActionError, ActionErrorKind, GameRule, ServerOrder, ServerState, WorldOrder, WorldState,
};
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

const PARTICLE_RANGE: f64 = 32.0;
const DAY_TICKS: i64 = 24_000;

impl<L: ClientLink> Server<L> {
    pub(super) fn apply_server_order(
        &mut self,
        connection: u64,
        origin: Option<u64>,
        order: ServerOrder,
    ) {
        let name = order.name();
        if let Err(reason) = self.server_order(connection, origin, order) {
            self.warn_plugin(connection, name, reason);
        }
    }

    fn server_order(
        &mut self,
        connection: u64,
        origin: Option<u64>,
        order: ServerOrder,
    ) -> Result<(), String> {
        match order {
            ServerOrder::Broadcast(message) => self.broadcast_order(origin, message),
            ServerOrder::DispatchCommand(line) => {
                commands::execute(self, CommandSender::Console, &line);
            }
            ServerOrder::Shutdown => CommandContext::stop(self),
            ServerOrder::Save => {
                CommandContext::save_all(self, false);
            }
            ServerOrder::SetWhitelistEnabled(enabled) => {
                CommandContext::set_whitelist_enabled(self, enabled);
            }
            ServerOrder::WhitelistAdd(name) => {
                CommandContext::whitelist_add(self, name_of(&name)?);
            }
            ServerOrder::WhitelistRemove(name) => {
                CommandContext::whitelist_remove(self, name_of(&name)?);
            }
            ServerOrder::OperatorAdd(name) => {
                CommandContext::set_operator(self, name_of(&name)?, true);
            }
            ServerOrder::OperatorRemove(name) => {
                CommandContext::set_operator(self, name_of(&name)?, false);
            }
            ServerOrder::BanAdd {
                name,
                reason,
                expires,
            } => {
                let target = CommandContext::profile_entry(self, name_of(&name)?);
                let expires = expiry_of(expires)?;
                let source = self.plugin_name(connection);
                CommandContext::ban_profile(self, target, &source, reason, expires);
            }
            ServerOrder::BanRemove(name) => {
                let target = CommandContext::profile_entry(self, name_of(&name)?);
                CommandContext::pardon_profile(self, &target);
            }
            ServerOrder::IpBanAdd {
                address,
                reason,
                expires,
            } => {
                let address = address_of(&address)?;
                let expires = expiry_of(expires)?;
                let source = self.plugin_name(connection);
                CommandContext::ban_address(self, address, &source, reason, expires);
            }
            ServerOrder::IpBanRemove(address) => {
                CommandContext::pardon_address(self, address_of(&address)?);
            }
            ServerOrder::CreateInventory {
                id,
                rows,
                title,
                locked,
            } => self
                .create_plugin_inventory(connection, id, rows, &title, locked)
                .map_err(|error| error.reason)?,
            ServerOrder::CreateTypedInventory { id, spec } => self
                .create_typed_inventory(connection, id, &spec)
                .map_err(|error| error.reason)?,
            ServerOrder::Schedule(order) => self.scheduler_order(connection, order),
            ServerOrder::CreateWorld(_) => {
                return Err("server.create_world reports a result".to_owned());
            }
            ServerOrder::AddRecipe(_) => {
                return Err("server.recipes.add reports a result".to_owned());
            }
            ServerOrder::RemoveRecipe(id) => self.remove_plugin_recipe(connection, &id)?,
            ServerOrder::SetMotd(motd) => self.set_motd(motd)?,
            ServerOrder::SetMaxPlayers(count) => self.set_max_players(count)?,
            order @ (ServerOrder::RegisterIncomingChannel(_)
            | ServerOrder::UnregisterIncomingChannel(_)
            | ServerOrder::RegisterOutgoingChannel(_)
            | ServerOrder::UnregisterOutgoingChannel(_)) => self
                .plugin_channel_order(connection, order)
                .map_err(|error| error.reason)?,
        }
        Ok(())
    }

    pub(super) fn apply_world_order(&mut self, connection: u64, order: WorldOrder) {
        let name = order.name();
        if let Err(reason) = self.world_order(connection, order) {
            self.warn_plugin(connection, name, reason);
        }
    }

    fn world_order(&mut self, connection: u64, order: WorldOrder) -> Result<(), String> {
        match order {
            WorldOrder::SetTime(time) => {
                let full_time = self.world.level.day_time;
                let margin = time.wrapping_sub(full_time).rem_euclid(DAY_TICKS);
                self.change_day_time(full_time.wrapping_add(margin), Some(TimeSkipReason::Custom));
            }
            WorldOrder::SetWeather(weather) => CommandContext::set_weather(self, weather, None),
            WorldOrder::SetDifficulty(difficulty) => {
                CommandContext::set_difficulty(self, difficulty);
            }
            WorldOrder::SetSpawn(pos) => CommandContext::set_world_spawn(self, pos),
            WorldOrder::SetPvp(pvp) => self.config.pvp = pvp,
            WorldOrder::SetGameRule(rule, value) => {
                self.set_plugin_game_rule(rule, value)
                    .map_err(|error| error.reason)?;
            }
            WorldOrder::Save => {
                CommandContext::save_all(self, false);
            }
            WorldOrder::PlaySound { sound, position } => {
                let key = resolve::sound_of(&sound)?;
                self.play_sound(
                    None,
                    position,
                    key,
                    SoundSource::Master,
                    sound.volume,
                    sound.pitch,
                );
            }
            WorldOrder::SpawnParticle(spec) => {
                let particle = resolve::particle_of(&spec)?;
                self.push(
                    Audience::Nearby {
                        position: spec.position,
                        range: PARTICLE_RANGE,
                        except: None,
                    },
                    ClientEvent::Particle(particle),
                );
            }
            WorldOrder::Delete { .. } => {
                return Err("world.delete reports a result".to_owned());
            }
            WorldOrder::Action(action) => self.world_action(connection, action)?,
            WorldOrder::Object(order) => self.world_object_order(order)?,
            WorldOrder::SetBlocks(placements) => self.apply_placements(&placements)?,
            WorldOrder::Explode {
                position,
                power,
                breaks_blocks,
            } => {
                let position = resolve::position_of(position)?;
                finite_not_negative("power", f64::from(power))?;
                let interaction = if breaks_blocks {
                    BlockInteraction::Destroy
                } else {
                    BlockInteraction::Keep
                };
                let damage = DamageSource::new(DamageType::Explosion);
                self.explode(None, &damage, position, power, interaction, false, None);
            }
        }
        Ok(())
    }

    pub(crate) fn set_plugin_game_rule(
        &mut self,
        rule: GameRule,
        value: RuleValue,
    ) -> Result<(), ActionError> {
        let key = rule.key();
        let current = self.game_rule_text(key).unwrap_or_default();
        let is_flag = matches!(current.as_str(), "true" | "false");
        let text = match value {
            RuleValue::Flag(flag) if is_flag => flag.to_string(),
            RuleValue::Number(number) if !is_flag => number.to_string(),
            RuleValue::Flag(_) => {
                return Err(ActionError::new(
                    ActionErrorKind::InvalidArgument,
                    format!("the game rule {key} takes a number"),
                ));
            }
            RuleValue::Number(_) => {
                return Err(ActionError::new(
                    ActionErrorKind::InvalidArgument,
                    format!("the game rule {key} takes true or false"),
                ));
            }
        };
        self.apply_game_rule(key, &text).map_err(|code| {
            ActionError::new(
                ActionErrorKind::InvalidArgument,
                format!("the game rule {key} refuses {text}: {code}"),
            )
        })
    }

    pub(crate) fn set_game_rule(&mut self, rule: FlagRule, value: bool) {
        *rule_flag(
            &mut self.config.rules,
            &mut self.world.level.daylight_cycle,
            rule,
        ) = value;
        match rule {
            FlagRule::DaylightCycle => {
                let event = self.time_event();
                self.push(Audience::Dimension(self.world.dimension.key.clone()), event);
            }
            FlagRule::ImmediateRespawn => self.push(
                Audience::Dimension(self.world.dimension.key.clone()),
                ClientEvent::GameEvent(GameEvent::ImmediateRespawn(value)),
            ),
            _ => {}
        }
    }

    pub(super) fn server_state(&self) -> ServerState {
        ServerState {
            max_players: self.config.max_players,
            online: u32::try_from(self.players.len()).unwrap_or(u32::MAX),
            tps: self.tps(),
            whitelist_enabled: self.admin.whitelist_enabled,
        }
    }

    pub(super) fn world_states(&mut self) -> Vec<WorldState> {
        let mut keys: Vec<_> = self.dormant.keys().cloned().collect();
        keys.sort_unstable_by(|a, b| a.as_str().cmp(b.as_str()));
        let mut states = vec![self.world_state()];
        states.extend(
            keys.iter()
                .filter_map(|key| self.within_world(key, |server| server.world_state())),
        );
        states
    }

    pub(super) fn world_state(&self) -> WorldState {
        let level = &self.world.level;
        WorldState {
            name: level.name.clone(),
            uuid: level.uuid,
            seed: level.seed,
            day_time: level.day_time,
            game_time: level.game_time,
            raining: level.raining,
            thundering: level.thundering,
            difficulty: self.world.difficulty,
            spawn: self.world.spawn.block(),
            pvp: self.config.pvp,
            key: self.world.dimension.key.clone(),
            persist: self.workers.persists(),
            rules: GameRule::ALL
                .iter()
                .map(|&rule| {
                    let text = self.game_rule_text(rule.key()).expect("rule");
                    let value = match text.as_str() {
                        "true" => RuleValue::Flag(true),
                        "false" => RuleValue::Flag(false),
                        number => RuleValue::Number(number.parse().expect("number")),
                    };
                    (rule, value)
                })
                .collect(),
        }
    }
}

fn address_of(raw: &str) -> Result<IpAddr, String> {
    raw.parse()
        .map_err(|_| format!("{raw} is not an IP address"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlagRule {
    DaylightCycle,
    NaturalRegeneration,
    KeepInventory,
    ShowDeathMessages,
    ImmediateRespawn,
    FallDamage,
    MobDrops,
    MobGriefing,
    MobExplosionDropDecay,
    BlockDrops,
    UniversalAnger,
}

pub(crate) const fn rule_flag<'a>(
    rules: &'a mut GameRules,
    daylight: &'a mut bool,
    rule: FlagRule,
) -> &'a mut bool {
    match rule {
        FlagRule::DaylightCycle => daylight,
        FlagRule::NaturalRegeneration => &mut rules.natural_regeneration,
        FlagRule::KeepInventory => &mut rules.keep_inventory,
        FlagRule::ShowDeathMessages => &mut rules.show_death_messages,
        FlagRule::ImmediateRespawn => &mut rules.immediate_respawn,
        FlagRule::FallDamage => &mut rules.fall_damage,
        FlagRule::MobDrops => &mut rules.mob_drops,
        FlagRule::MobGriefing => &mut rules.mob_griefing,
        FlagRule::MobExplosionDropDecay => &mut rules.mob_explosion_drop_decay,
        FlagRule::BlockDrops => &mut rules.block_drops,
        FlagRule::UniversalAnger => &mut rules.universal_anger,
    }
}
