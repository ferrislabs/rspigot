mod help_files;
pub mod launch;
mod offers;
pub mod permissions;
mod plugins;
mod properties;
mod unapplied;
mod yaml;

use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use rspigot_core::admin::AdminLists;
use rspigot_core::chunks::ChunkManagerConfig;
use rspigot_core::commands::help::HelpConfig;
use rspigot_core::config::{
    ActivationRanges, CommandSettings, GameConfig, MobSettings, ServerMessages, SpawningConfig,
    ThreadBudget, WorldSettings, WorldSettingsTable, available_cpus,
};
use rspigot_core::functions::DataPackLists;
use rspigot_core::streaming::StreamConfig;
use rspigot_core::world_keys::{Crop, GrowthModifiers, StructureSeeds, WorldKeys};
use rspigot_core::worlds::GeneratorName;
use rspigot_domain::entity::TrackingRanges;
use rspigot_domain::player::GameMode;
use rspigot_domain::spawn::state::{CategorySettings, SpawnSettings};
use rspigot_domain::world::Difficulty;
use rspigot_management::ManagementConfig;
use rspigot_network::{NetworkConfig, ProxyForwarding, QueryConfig};
use rspigot_plugins::{GeneratorHub, PluginHostConfig};
use rspigot_rcon::RconConfig;

use crate::world_generator::WorldGen;
pub use launch::LaunchSettings;
use plugins::PLUGINS_DEFAULTS;
pub use properties::Properties;
pub use yaml::YamlConfig;
use yaml::{BUKKIT_DEFAULTS, SPIGOT_DEFAULTS};

const DEFAULT_INITIAL_PACK: &str = "vanilla";

fn pack_names(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

fn initial_enabled_packs(value: &str) -> Vec<String> {
    let names = pack_names(value);
    if names.is_empty() {
        vec![DEFAULT_INITIAL_PACK.to_owned()]
    } else {
        names
    }
}

fn spigot_flag(y: &YamlConfig, path: &str, fallback: bool) -> bool {
    y.string(path, if fallback { "true" } else { "false" })
        .eq_ignore_ascii_case("true")
}

pub struct ServerFiles {
    pub properties: Properties,
    pub spigot: YamlConfig,
    pub bukkit: YamlConfig,
    pub plugins: YamlConfig,
    pub command_settings: CommandSettings,
    pub help: HelpConfig,
}

static LAUNCH: OnceLock<LaunchSettings> = OnceLock::new();

pub fn install_launch(settings: LaunchSettings) {
    let _ = LAUNCH.set(settings);
}

impl ServerFiles {
    pub fn load(root: &Path) -> anyhow::Result<Self> {
        Self::load_with(root, LAUNCH.get().unwrap_or(&LaunchSettings::default()))
    }

    pub fn load_with(root: &Path, launch: &LaunchSettings) -> anyhow::Result<Self> {
        let at = |chosen: &Option<std::path::PathBuf>, name: &str| {
            chosen.clone().unwrap_or_else(|| root.join(name))
        };
        let mut properties =
            Properties::load_or_create(&at(&launch.properties_file, "server.properties"))?;
        for (key, value) in &launch.overrides {
            properties.set(key, value);
        }
        let level = properties.string("level-name").to_owned();
        let level = if level.is_empty() { "world" } else { &level };
        let spigot =
            YamlConfig::load_or_create(&at(&launch.spigot_file, "spigot.yml"), SPIGOT_DEFAULTS)?
                .for_world(level);
        Ok(Self {
            properties,
            spigot,
            bukkit: YamlConfig::load_or_create(
                &at(&launch.bukkit_file, "bukkit.yml"),
                BUKKIT_DEFAULTS,
            )?,
            plugins: YamlConfig::load_or_create(&root.join("plugins.yml"), PLUGINS_DEFAULTS)?,
            command_settings: help_files::parse_commands(&help_files::load_or_create(
                &at(&launch.commands_file, "commands.yml"),
                help_files::COMMANDS_DEFAULTS,
            )?)?,
            help: help_files::parse_help(&help_files::load_or_create(
                &root.join("help.yml"),
                help_files::HELP_DEFAULTS,
            )?)?,
        })
    }

    fn distance(&self, spigot_key: &str, property: &str) -> u8 {
        let base = self.properties.int(property, 10);
        let value = match self.spigot.string(spigot_key, "default").parse::<i64>() {
            Ok(v) if v > 0 => v,
            _ => base,
        };
        value.clamp(2, 32) as u8
    }

    pub fn secure_profile_requested(&self) -> bool {
        self.properties.bool("enforce-secure-profile") && self.properties.bool("online-mode")
    }

    pub fn thread_budget(&self, cpus: usize) -> ThreadBudget {
        ThreadBudget::resolve(
            cpus,
            self.spigot.int("settings.chunk-workers", 0),
            self.spigot.int("settings.netty-threads", 0),
        )
    }

    pub fn game_config(&self, admin: AdminLists) -> GameConfig {
        let p = &self.properties;
        let mut config = GameConfig {
            initial_data_packs: DataPackLists {
                enabled: initial_enabled_packs(p.string("initial-enabled-packs")),
                disabled: pack_names(p.string("initial-disabled-packs")),
            },
            max_players: p.int("max-players", 20).clamp(0, i64::from(i32::MAX)) as u32,
            player_idle_timeout: p
                .int("player-idle-timeout", 0)
                .clamp(0, i64::from(i32::MAX)) as u32,
            view_distance: self.distance("world-settings.default.view-distance", "view-distance"),
            simulation_distance: self.distance(
                "world-settings.default.simulation-distance",
                "simulation-distance",
            ),
            default_game_mode: GameMode::from_name(p.string("gamemode"))
                .unwrap_or(GameMode::Survival),
            force_game_mode: p.bool("force-gamemode"),
            difficulty: Difficulty::from_name(p.string("difficulty")).unwrap_or(Difficulty::Easy),
            hardcore: p.bool("hardcore"),
            pvp: true,
            allow_flight: p.bool("allow-flight"),
            allow_nether: p.string("allow-nether") != "false"
                && self.bukkit.string("settings.allow-nether", "true") != "false",
            spawn_protection: p.int("spawn-protection", 16).max(0) as u32,
            op_permission_level: p.int("op-permission-level", 4).clamp(0, 4) as u8,
            function_permission_level: p.int("function-permission-level", 2).clamp(1, 4) as u8,
            stream: StreamConfig::default(),
            chunks: ChunkManagerConfig {
                autosave_interval_ticks: self.bukkit.int("ticks-per.autosave", 6000).max(0) as u64,
                ..ChunkManagerConfig::default()
            },
            admin,
            whitelist_message: self.spigot.string(
                "messages.whitelist",
                "You are not whitelisted on this server!",
            ),
            is_flat: p.string("level-type").ends_with("flat"),
            spawning: self.spawning(),
            plugins: plugins::settings(&self.plugins),
            enforce_whitelist: p.bool("enforce-whitelist"),
            log_ips: p.bool("log-ips"),
            log_commands: self.spigot.string("commands.log", "true") != "false",
            max_tick_time_ms: p.int("max-tick-time", 60_000),
            max_chained_neighbor_updates: p.int("max-chained-neighbor-updates", 1_000_000),
            pause_when_empty_seconds: p
                .int("pause-when-empty-seconds", 60)
                .clamp(0, i64::from(u32::MAX)) as u32,
            command_settings: self.command_settings.clone(),
            help: self.help.clone(),
            messages: self.messages(),
            motd: p.string("motd").to_owned(),
            hide_online_players: p.bool("hide-online-players"),
            accepts_transfers: p.bool("accepts-transfers"),
            entity_broadcast_range_percentage: p
                .int("entity-broadcast-range-percentage", 100)
                .clamp(0, i64::from(u32::MAX))
                as u32,
            status_heartbeat_interval: p
                .int("status-heartbeat-interval", 0)
                .clamp(0, i64::from(u32::MAX)) as u32,
            enable_status: p.bool("enable-status"),
            save_players: !self.spigot_flag("players.disable-saving", false),
            save_advancements: !self.spigot_flag("advancements.disable-saving", false),
            save_stats: !self.spigot_flag("stats.disable-saving", false),
            forced_stats: self
                .spigot
                .entries("stats.forced-stats")
                .into_iter()
                .filter_map(|(key, value)| Some((key, value.parse().ok()?)))
                .collect(),
            disabled_advancements: self.spigot.strings("advancements.disabled"),
            allow_end: self.bukkit.string("settings.allow-end", "true") != "false",
            warn_on_overload: self.bukkit.string("settings.warn-on-overload", "true") != "false",
            status_sample_count: self.spigot.int("settings.sample-count", 12).clamp(0, 1000)
                as usize,
            moved_too_quickly_multiplier: self
                .spigot
                .float("settings.moved-too-quickly-multiplier", 10.0)
                .max(0.0),
            server_port: p.int("server-port", 25565).clamp(1, 65535) as u16,
            chat: rspigot_core::config::ChatSecurity {
                spam_threshold_ticks: (p.int("chat-spam-threshold-seconds", 10).clamp(0, 3600) * 20)
                    as u32,
                command_spam_threshold_ticks: (p
                    .int("command-spam-threshold-seconds", 10)
                    .clamp(0, 3600)
                    * 20) as u32,
                ..Default::default()
            },
            chunk_workers: self.thread_budget(available_cpus()).chunk_workers,
            ..GameConfig::default()
        };
        config.world_settings = self.world_settings_table();
        let overworld = config
            .world_settings
            .resolve(&rspigot_domain::Identifier::minecraft("overworld"));
        config.apply_world_settings(overworld);
        config
    }

    fn level_name(&self) -> String {
        let level = self.properties.string("level-name");
        if level.is_empty() { "world" } else { level }.to_owned()
    }

    fn world_settings_table(&self) -> WorldSettingsTable {
        WorldSettingsTable {
            level_name: self.level_name(),
            default: self.world_settings_for("default"),
            named: self
                .spigot
                .world_names()
                .into_iter()
                .map(|name| {
                    let settings = self.world_settings_for(&name);
                    (name, settings)
                })
                .collect(),
        }
    }

    pub fn world_settings_for(&self, world: &str) -> WorldSettings {
        let y = self.spigot.for_world(world);
        let int = |path: &str, fallback: i64, low: i64, high: i64| {
            y.int(&format!("world-settings.default.{path}"), fallback)
                .clamp(low, high)
        };
        WorldSettings {
            player_tracking_range: y
                .float("world-settings.default.entity-tracking-range.players", 48.0)
                * self.broadcast_scale(),
            tracking: self.tracking_ranges(&y),
            activation: Self::activation_ranges(&y),
            item_despawn_ticks: int("item-despawn-rate", 6000, 1, i64::from(u32::MAX)) as u32,
            item_merge_radius: y
                .float("world-settings.default.merge-radius.item", 0.5)
                .max(0.0),
            hopper_transfer_ticks: int("ticks-per.hopper-transfer", 8, 1, i64::from(i32::MAX))
                as i32,
            max_tnt_per_tick: int("max-tnt-per-tick", 100, 0, i64::from(i32::MAX)) as i32,
            combat_exhaustion: y
                .float("world-settings.default.hunger.combat-exhaustion", 0.1)
                .max(0.0) as f32,
            hunger: Self::hunger(&y),
            thunder_chance: int("thunder-chance", 100_000, 0, i64::from(i32::MAX)) as i32,
            world_keys: Self::world_keys(&y),
            mobs: Self::mob_settings(&y),
            mob_spawn_range: i32::from(y.int(
                "world-settings.default.mob-spawn-range",
                i64::from(SpawningConfig::default().mob_spawn_range),
            ) as i32 as i8),
            slime_seed: y.int(
                "world-settings.default.seed-slime",
                SpawningConfig::default().slime_seed,
            ),
        }
    }

    fn world_keys(y: &YamlConfig) -> WorldKeys {
        let defaults = WorldKeys::default();
        let int = |key: &str, fallback: i32| {
            y.int(
                &format!("world-settings.default.{key}"),
                i64::from(fallback),
            )
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        };
        let flag = |key: &str, fallback: bool| {
            spigot_flag(y, &format!("world-settings.default.{key}"), fallback)
        };
        let mut growth = GrowthModifiers::default();
        for crop in Crop::ALL {
            growth.set(crop, int(crop.key(), 100));
        }
        let seeds = StructureSeeds::default();
        WorldKeys {
            growth,
            nerf_spawner_mobs: flag("nerf-spawner-mobs", defaults.nerf_spawner_mobs),
            hopper_amount: int("hopper-amount", defaults.hopper_amount).max(1),
            hopper_check: int("ticks-per.hopper-check", defaults.hopper_check).max(1),
            hopper_can_load_chunks: flag("hopper-can-load-chunks", false),
            seeds: StructureSeeds {
                village: int("seed-village", seeds.village),
                desert: int("seed-desert", seeds.desert),
                igloo: int("seed-igloo", seeds.igloo),
                jungle: int("seed-jungle", seeds.jungle),
                swamp: int("seed-swamp", seeds.swamp),
                monument: int("seed-monument", seeds.monument),
                shipwreck: int("seed-shipwreck", seeds.shipwreck),
                ocean: int("seed-ocean", seeds.ocean),
                outpost: int("seed-outpost", seeds.outpost),
                endcity: int("seed-endcity", seeds.endcity),
                slime: int("seed-slime", seeds.slime),
                nether: int("seed-nether", seeds.nether),
                mansion: int("seed-mansion", seeds.mansion),
                fossil: int("seed-fossil", seeds.fossil),
                portal: int("seed-portal", seeds.portal),
            },
            hanging_tick_frequency: int("hanging-tick-frequency", defaults.hanging_tick_frequency)
                .max(0),
            unload_frozen_chunks: flag("unload-frozen-chunks", false),
            zombie_pigmen_portal_spawns: flag("enable-zombie-pigmen-portal-spawns", true),
            wither_spawn_sound_radius: int("wither-spawn-sound-radius", 0),
            end_portal_sound_radius: int("end-portal-sound-radius", 0),
            dragon_death_sound_radius: int("dragon-death-sound-radius", 0),
            tick_inactive_villagers: flag("entity-activation-range.tick-inactive-villagers", true),
            trident_despawn_rate: int("trident-despawn-rate", defaults.trident_despawn_rate),
            merge_radius_exp: y.float(
                "world-settings.default.merge-radius.exp",
                defaults.merge_radius_exp,
            ),
        }
    }

    fn hunger(y: &YamlConfig) -> rspigot_domain::movement::HungerRates {
        let defaults = rspigot_domain::movement::HungerRates::default();
        let key = |name: &str, fallback: f32| {
            y.float(
                &format!("world-settings.default.hunger.{name}"),
                f64::from(fallback),
            )
            .max(0.0) as f32
        };
        rspigot_domain::movement::HungerRates {
            jump_walk: key("jump-walk-exhaustion", defaults.jump_walk),
            jump_sprint: key("jump-sprint-exhaustion", defaults.jump_sprint),
            swim_multiplier: key("swim-multiplier", defaults.swim_multiplier),
            sprint_multiplier: key("sprint-multiplier", defaults.sprint_multiplier),
            other_multiplier: key("other-multiplier", defaults.other_multiplier),
            regen: key("regen-exhaustion", defaults.regen),
        }
    }

    fn messages(&self) -> ServerMessages {
        let defaults = ServerMessages::default();
        let custom = |text: String, vanilla: &str| {
            if text == vanilla { String::new() } else { text }
        };
        ServerMessages {
            unknown_command: custom(
                self.spigot
                    .string("messages.unknown-command", unapplied::UNKNOWN_COMMAND),
                unapplied::UNKNOWN_COMMAND,
            ),
            server_full: custom(
                self.spigot
                    .string("messages.server-full", unapplied::SERVER_FULL),
                unapplied::SERVER_FULL,
            ),
            restart: self.spigot.string("messages.restart", &defaults.restart),
            shutdown: self
                .bukkit
                .string("settings.shutdown-message", &defaults.shutdown),
            restart_script: self.spigot.string("settings.restart-script", ""),
        }
    }

    pub fn watchdog(&self) -> Option<crate::watchdog::WatchdogSettings> {
        crate::watchdog::WatchdogSettings::new(
            self.spigot.int("settings.timeout-time", 60),
            self.spigot_flag("settings.restart-on-crash", true),
        )
    }

    pub fn permissions_file(&self) -> String {
        self.bukkit
            .string("settings.permissions-file", "permissions.yml")
    }

    pub fn unapplied_keys(&self) -> Vec<String> {
        unapplied::warnings(self)
    }

    fn spawning(&self) -> SpawningConfig {
        let defaults = SpawningConfig::default();
        let category = |limit: &str, ticks: &str, fallback: CategorySettings| CategorySettings {
            limit: self
                .bukkit
                .int(&format!("spawn-limits.{limit}"), i64::from(fallback.limit))
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            ticks_per: self
                .bukkit
                .int(&format!("ticks-per.{ticks}"), fallback.ticks_per)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)),
        };
        let vanilla = defaults.categories;
        SpawningConfig {
            categories: SpawnSettings {
                monster: category("monsters", "monster-spawns", vanilla.monster),
                creature: category("animals", "animal-spawns", vanilla.creature),
                ambient: category("ambient", "ambient-spawns", vanilla.ambient),
                axolotls: category("axolotls", "axolotl-spawns", vanilla.axolotls),
                underground_water_creature: category(
                    "water-underground-creature",
                    "water-underground-creature-spawns",
                    vanilla.underground_water_creature,
                ),
                water_creature: category("water-animals", "water-spawns", vanilla.water_creature),
                water_ambient: category(
                    "water-ambient",
                    "water-ambient-spawns",
                    vanilla.water_ambient,
                ),
            },
            mob_spawn_range: defaults.mob_spawn_range,
            slime_seed: defaults.slime_seed,
        }
    }

    pub fn code_of_conduct(&self, root: &std::path::Path) -> Option<String> {
        if !self.properties.bool("enable-code-of-conduct") {
            return None;
        }
        let path = root.join("codeofconduct").join("en_us.txt");
        match std::fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(error) => {
                tracing::warn!(
                    "enable-code-of-conduct is on but {} cannot be read: {error}",
                    path.display()
                );
                None
            }
        }
    }

    pub fn world_generator(&self, seed: i64) -> rspigot_worldgen::WorldGenerator {
        let generator = rspigot_worldgen::WorldGenerator::from_level_type(
            self.properties.string("level-type"),
            seed,
            self.properties.string("generator-settings"),
        );
        let table = self.world_settings_table();
        let salts = |dimension: &str| {
            table
                .resolve(&rspigot_domain::Identifier::minecraft(dimension))
                .world_keys
                .seeds
                .structure_salts()
        };
        let generator = generator.with_structure_salts(
            &salts("overworld"),
            &salts("the_nether"),
            &salts("the_end"),
        );
        match generator {
            rspigot_worldgen::WorldGenerator::Noise(noise)
                if !self.properties.bool("generate-structures") =>
            {
                rspigot_worldgen::WorldGenerator::Noise(noise.without_structures())
            }
            other => other,
        }
    }

    pub fn world_plugin_generator(&self, world: &str) -> anyhow::Result<Option<GeneratorName>> {
        let raw = self.bukkit.string(&format!("worlds.{world}.generator"), "");
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(None);
        }
        let id = raw.split_once(':').map_or(raw, |(_, id)| id);
        GeneratorName::parse(id).map(Some).ok_or_else(|| {
            anyhow::anyhow!(
                "bukkit.yml worlds.{world}.generator \"{raw}\" does not name a generator"
            )
        })
    }

    pub fn overworld_generator(
        &self,
        world: &str,
        seed: i64,
        native: &rspigot_worldgen::WorldGenerator,
        hub: &GeneratorHub,
        plugins_enabled: bool,
    ) -> (WorldGen, Option<String>) {
        let native = || WorldGen::Native(Box::new(native.clone()));
        match self.world_plugin_generator(world) {
            Ok(None) => (native(), None),
            Err(error) => (native(), Some(error.to_string())),
            Ok(Some(_)) if !plugins_enabled => (
                native(),
                Some(format!(
                    "bukkit.yml worlds.{world}.generator needs a plugin but the plugin host is disabled, the vanilla generator is used"
                )),
            ),
            Ok(Some(name)) => {
                let waiting = (!hub.provides(name.as_str())).then(|| {
                    format!(
                        "The world generator {} is not provided yet: world \"{world}\" serves empty chunks, never saved, until its plugin connects",
                        name.as_str()
                    )
                });
                (
                    WorldGen::Plugin(hub.generator(name.as_str(), seed)),
                    waiting,
                )
            }
        }
    }

    fn spigot_flag(&self, path: &str, fallback: bool) -> bool {
        spigot_flag(&self.spigot, path, fallback)
    }

    fn broadcast_scale(&self) -> f64 {
        self.properties
            .int("entity-broadcast-range-percentage", 100)
            .clamp(10, 1000) as f64
            / 100.0
    }

    fn tracking_ranges(&self, y: &YamlConfig) -> TrackingRanges {
        let defaults = TrackingRanges::default();
        let percentage = self
            .properties
            .int("entity-broadcast-range-percentage", 100)
            .clamp(10, 1000);
        let range = |key: &str, fallback: i32| {
            let base = y
                .int(
                    &format!("world-settings.default.{key}"),
                    i64::from(fallback),
                )
                .clamp(0, i64::from(i32::MAX));
            (base * percentage / 100).min(i64::from(i32::MAX)) as i32
        };
        TrackingRanges {
            players: range("entity-tracking-range.players", defaults.players),
            animals: range("entity-tracking-range.animals", defaults.animals),
            monsters: range("entity-tracking-range.monsters", defaults.monsters),
            misc: range("entity-tracking-range.misc", defaults.misc),
            display: range("entity-tracking-range.display", defaults.display),
            other: range("entity-tracking-range.other", defaults.other),
            monster_activation: y
                .int(
                    "world-settings.default.entity-activation-range.monsters",
                    i64::from(defaults.monster_activation),
                )
                .clamp(0, i64::from(i32::MAX)) as i32,
        }
    }

    fn mob_settings(y: &YamlConfig) -> MobSettings {
        let defaults = MobSettings::default();
        MobSettings {
            zombie_aggressive_towards_villager: y
                .string(
                    "world-settings.default.zombie-aggressive-towards-villager",
                    "true",
                )
                .eq_ignore_ascii_case("true"),
            arrow_despawn_rate: y
                .int(
                    "world-settings.default.arrow-despawn-rate",
                    i64::from(defaults.arrow_despawn_rate),
                )
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                as i32,
        }
    }

    fn activation_ranges(y: &YamlConfig) -> ActivationRanges {
        let defaults = ActivationRanges::default();
        let range = |key: &str, fallback: i32| {
            y.int(
                &format!("world-settings.default.entity-activation-range.{key}"),
                i64::from(fallback),
            )
            .clamp(0, i64::from(i32::MAX)) as i32
        };
        ActivationRanges {
            animals: range("animals", defaults.animals),
            monsters: range("monsters", defaults.monsters),
            raiders: range("raiders", defaults.raiders),
            misc: range("misc", defaults.misc),
            ignore_spectators: y.string(
                "world-settings.default.entity-activation-range.ignore-spectators",
                &defaults.ignore_spectators.to_string(),
            ) == "true",
        }
    }

    pub fn plugin_host_config(
        &self,
        environment_token: Option<String>,
    ) -> anyhow::Result<PluginHostConfig> {
        plugins::host_config(&self.plugins, environment_token)
    }

    pub fn plugins_enabled(&self) -> bool {
        plugins::enabled(&self.plugins)
    }

    pub fn expected_plugins(&self) -> Vec<rspigot_plugins::ExpectedPlugin> {
        plugins::expected(&self.plugins)
    }

    pub fn management_config(&self) -> Option<ManagementConfig> {
        let p = &self.properties;
        if !p.bool("management-server-enabled") {
            return None;
        }
        Some(ManagementConfig {
            host: Some(p.string("management-server-host"))
                .filter(|h| !h.is_empty())
                .unwrap_or("localhost")
                .to_owned(),
            port: p.int("management-server-port", 0).clamp(0, 65535) as u16,
            secret: p.string("management-server-secret").to_owned(),
            tls_enabled: p.bool("management-server-tls-enabled"),
            tls_keystore: p.string("management-server-tls-keystore").to_owned(),
            tls_keystore_password: p
                .string("management-server-tls-keystore-password")
                .to_owned(),
            allowed_origins: p
                .string("management-server-allowed-origins")
                .split(',')
                .map(str::trim)
                .filter(|o| !o.is_empty())
                .map(str::to_owned)
                .collect(),
        })
    }

    pub fn rcon_config(&self) -> Option<RconConfig> {
        let p = &self.properties;
        if !p.bool("enable-rcon") {
            return None;
        }
        Some(RconConfig {
            host: p.string("server-ip").to_owned(),
            port: p.int("rcon.port", 25575).clamp(1, 65535) as u16,
            password: p.string("rcon.password").to_owned(),
        })
    }

    pub fn query_config(&self) -> Option<QueryConfig> {
        let p = &self.properties;
        if !p.bool("enable-query") {
            return None;
        }
        let ip = p.string("server-ip");
        let host = if ip.is_empty() { "0.0.0.0" } else { ip };
        let port = p.int("query.port", 25565).clamp(1, 65535) as u16;
        let bind = format!("{host}:{port}")
            .parse()
            .or_else(|_| format!("[{host}]:{port}").parse())
            .ok()?;
        Some(QueryConfig {
            bind,
            motd: p.string("motd").to_owned(),
            map: p.string("level-name").to_owned(),
            version: rspigot_data::VERSION_NAME.to_owned(),
            server_port: p.int("server-port", 25565).clamp(1, 65535) as u16,
            server_ip: ip.to_owned(),
        })
    }

    fn proxy_forwarding(&self) -> anyhow::Result<ProxyForwarding> {
        if self.spigot.string("settings.velocity.enabled", "false") == "true" {
            let secret = self.spigot.string("settings.velocity.secret", "");
            anyhow::ensure!(
                !secret.is_empty(),
                "settings.velocity.secret in spigot.yml is empty while Velocity forwarding is enabled"
            );
            return Ok(ProxyForwarding::Velocity(secret.into_bytes()));
        }
        if self.spigot.string("settings.bungeecord", "false") == "true" {
            return Ok(ProxyForwarding::BungeeCord);
        }
        Ok(ProxyForwarding::Off)
    }

    pub fn network_config(&self, favicon: Option<String>) -> anyhow::Result<NetworkConfig> {
        let p = &self.properties;
        let proxy = self.proxy_forwarding()?;
        let ip = p.string("server-ip");
        let port = p.int("server-port", 25565).clamp(1, 65535) as u16;
        let host = if ip.is_empty() { "0.0.0.0" } else { ip };
        let bind = format!("{host}:{port}")
            .parse()
            .or_else(|_| format!("[{host}]:{port}").parse())?;
        let threshold = p.int("network-compression-threshold", 256);
        Ok(NetworkConfig {
            bind,
            online_mode: p.bool("online-mode"),
            prevent_proxy_connections: p.bool("prevent-proxy-connections"),
            compression_threshold: usize::try_from(threshold).ok(),
            motd: p.string("motd").to_owned(),
            favicon,
            resource_pack: offers::resource_pack(p),
            server_links: offers::server_links(p, &self.spigot),
            hide_online_players: p.bool("hide-online-players"),
            enable_status: p.bool("enable-status"),
            proxy,
            enforce_secure_profile: false,
            accepts_transfers: p.bool("accepts-transfers"),
            keep_alive_timeout: Duration::from_secs(30),
            rate_limit: p.int("rate-limit", 0).clamp(0, i64::from(u32::MAX)) as u32,
            connection_throttle: Duration::from_millis(
                self.bukkit.int("settings.connection-throttle", 4000).max(0) as u64,
            ),
            outdated_client_message: self.spigot.string(
                "messages.outdated-client",
                "Outdated client! Please use {0}",
            ),
            outdated_server_message: self.spigot.string(
                "messages.outdated-server",
                "Outdated server! I'm still on {0}",
            ),
            ..NetworkConfig::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rspigot_domain::Identifier;

    fn files(spigot: &str, bukkit: &str) -> ServerFiles {
        let merged = |text: &str, defaults: &str| {
            let mut root: serde_yaml_ng::Value = serde_yaml_ng::from_str(defaults).unwrap();
            let user: serde_yaml_ng::Value = serde_yaml_ng::from_str(text).unwrap();
            if let (serde_yaml_ng::Value::Mapping(root), serde_yaml_ng::Value::Mapping(user)) =
                (&mut root, user)
            {
                for (key, value) in user {
                    root.insert(key, value);
                }
            }
            YamlConfig::from_str(&serde_yaml_ng::to_string(&root).unwrap()).unwrap()
        };
        ServerFiles {
            properties: Properties::parse(""),
            spigot: merged(spigot, SPIGOT_DEFAULTS),
            bukkit: merged(bukkit, BUKKIT_DEFAULTS),
            plugins: YamlConfig::from_str(PLUGINS_DEFAULTS).unwrap(),
            command_settings: CommandSettings::default(),
            help: HelpConfig::default(),
        }
    }

    #[test]
    fn thread_budget_reads_explicit_spigot_keys() {
        let files = files("settings:\n  chunk-workers: 3\n  netty-threads: 6\n", "");
        let budget = files.thread_budget(8);
        assert_eq!(budget.chunk_workers, 3);
        assert_eq!(budget.netty_threads, 6);
    }

    #[test]
    fn game_config_reads_the_spigot_chunk_workers_key() {
        let files = files("settings:\n  chunk-workers: 1\n", "");
        assert_eq!(files.game_config(AdminLists::default()).chunk_workers, 1);
    }

    #[test]
    fn the_initial_pack_keys_default_to_vanilla() {
        let config = files("", "").game_config(AdminLists::default());
        assert_eq!(config.initial_data_packs.enabled, ["vanilla"]);
        assert!(config.initial_data_packs.disabled.is_empty());
    }

    #[test]
    fn the_initial_pack_keys_split_on_commas_and_trim() {
        let mut files = files("", "");
        files
            .properties
            .set("initial-enabled-packs", "vanilla, trade_rebalance ,");
        files.properties.set("initial-disabled-packs", "a,b");
        let config = files.game_config(AdminLists::default());
        assert_eq!(
            config.initial_data_packs.enabled,
            ["vanilla", "trade_rebalance"]
        );
        assert_eq!(config.initial_data_packs.disabled, ["a", "b"]);
    }

    #[test]
    fn thread_budget_defaults_to_auto_on_two_cpus() {
        let files = files("", "");
        let budget = files.thread_budget(2);
        assert_eq!(budget.chunk_workers, 1);
        assert_eq!(budget.netty_threads, 1);
    }

    fn in_world(mut files: ServerFiles, world: &str) -> ServerFiles {
        files.spigot = files.spigot.for_world(world);
        files.properties.set("level-name", world);
        files
    }

    #[test]
    fn tracking_range_defaults_are_the_spigot_ones() {
        let config = files("{}", "{}").game_config(AdminLists::default());
        assert_eq!(config.tracking.players, 48);
        assert_eq!(config.tracking.animals, 48);
        assert_eq!(config.tracking.monsters, 48);
        assert_eq!(config.tracking.misc, 32);
        assert_eq!(config.tracking.display, 128);
        assert_eq!(config.tracking.other, 64);
        assert_eq!(config.player_tracking_range, 48.0);
    }

    #[test]
    fn a_world_section_overrides_the_default_section_key_by_key() {
        let spigot = "world-settings:\n  default:\n    view-distance: 8\n    mob-spawn-range: 5\n    entity-tracking-range:\n      players: 48\n      animals: 48\n  nether:\n    view-distance: 4\n    entity-tracking-range:\n      players: 20\n";
        let nether = in_world(files(spigot, "{}"), "nether").game_config(AdminLists::default());
        assert_eq!(nether.view_distance, 4);
        assert_eq!(nether.spawning.mob_spawn_range, 5);
        assert_eq!(nether.tracking.players, 20);
        assert_eq!(nether.tracking.animals, 48);
        let other = in_world(files(spigot, "{}"), "world").game_config(AdminLists::default());
        assert_eq!(other.view_distance, 8);
        assert_eq!(other.tracking.players, 48);
    }

    #[test]
    fn the_world_keys_default_to_the_spigot_values() {
        let config = files("{}", "{}").game_config(AdminLists::default());
        assert_eq!(config.world_keys, WorldKeys::default());
        assert_eq!(config.thunder_chance, 100_000);
    }

    #[test]
    fn the_world_keys_are_read_and_fall_back_per_world() {
        let spigot = "world-settings:\n  default:\n    thunder-chance: 500\n    hopper-amount: 3\n    ticks-per:\n      hopper-check: 4\n    nerf-spawner-mobs: true\n    growth:\n      cactus-modifier: 300\n      wheat-modifier: 0\n    seed-village: 77\n    max-tick-time:\n      tile: 20\n      entity: 30\n    entity-activation-range:\n      tick-inactive-villagers: false\n  world_nether:\n    hopper-amount: 9\n    growth:\n      cactus-modifier: 50\n";
        let main = files(spigot, "{}").game_config(AdminLists::default());
        let keys = main.world_keys;
        assert_eq!(main.thunder_chance, 500);
        assert_eq!(keys.hopper_amount, 3);
        assert_eq!(keys.hopper_check, 4);
        assert!(keys.nerf_spawner_mobs);
        assert_eq!(keys.growth.get(Crop::Cactus), 300);
        assert_eq!(keys.growth.get(Crop::Wheat), 100);
        assert_eq!(keys.seeds.village, 77);
        assert!(!keys.tick_inactive_villagers);
        let nether = main
            .world_settings
            .resolve(&Identifier::minecraft("the_nether"))
            .world_keys;
        assert_eq!(nether.hopper_amount, 9);
        assert_eq!(nether.hopper_check, 4);
        assert_eq!(nether.growth.get(Crop::Cactus), 50);
        assert!(nether.nerf_spawner_mobs);
    }

    #[test]
    fn a_zero_hanging_tick_frequency_is_kept_and_the_default_is_one_hundred() {
        let zero = files(
            "world-settings:\n  default:\n    hanging-tick-frequency: 0\n",
            "{}",
        )
        .game_config(AdminLists::default());
        assert_eq!(zero.world_keys.hanging_tick_frequency, 0);
        let default = files("{}", "{}").game_config(AdminLists::default());
        assert_eq!(default.world_keys.hanging_tick_frequency, 100);
    }

    #[test]
    fn the_table_carries_the_default_the_named_sections_and_the_level_name() {
        let spigot = "world-settings:\n  default:\n    item-despawn-rate: 500\n    seed-slime: 11\n  arena:\n    item-despawn-rate: 100\n    seed-slime: 22\n  lobby:\n    thunder-chance: 5\n";
        let mut server_files = files(spigot, "{}");
        server_files.properties.set("level-name", "survival");
        let config = server_files.game_config(AdminLists::default());
        let table = &config.world_settings;
        assert_eq!(table.level_name, "survival");
        assert_eq!(table.default.item_despawn_ticks, 500);
        assert_eq!(table.default.slime_seed, 11);
        let names: Vec<&str> = table.named.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["arena", "lobby"]);
        let arena = table.resolve(&Identifier::parse("rspigot:arena").unwrap());
        assert_eq!((arena.item_despawn_ticks, arena.slime_seed), (100, 22));
        let lobby = table.resolve(&Identifier::parse("rspigot:lobby").unwrap());
        assert_eq!((lobby.thunder_chance, lobby.item_despawn_ticks), (5, 500));
        assert_eq!(
            table
                .resolve(&Identifier::minecraft("the_end"))
                .item_despawn_ticks,
            500
        );
        assert_eq!(config.item_despawn_ticks, 500);
    }

    #[test]
    fn the_overworld_reads_the_level_name_section_like_before() {
        let spigot = "world-settings:\n  default:\n    hopper-amount: 3\n  survival:\n    hopper-amount: 6\n";
        let mut server_files = files(spigot, "{}");
        server_files.properties.set("level-name", "survival");
        let config = server_files.game_config(AdminLists::default());
        assert_eq!(config.world_keys.hopper_amount, 6);
        assert_eq!(config.world_settings.default.world_keys.hopper_amount, 3);
    }

    #[test]
    fn the_watchdog_follows_timeout_time_and_restart_on_crash() {
        let on = files("{}", "{}").watchdog().unwrap();
        assert_eq!(on.timeout, Duration::from_secs(60));
        assert!(on.restart);
        let spigot = "settings:\n  timeout-time: 5\n  restart-on-crash: false\n";
        let custom = files(spigot, "{}").watchdog().unwrap();
        assert_eq!(custom.timeout, Duration::from_secs(5));
        assert!(!custom.restart);
        assert!(
            files("settings:\n  timeout-time: 0\n", "{}")
                .watchdog()
                .is_none()
        );
    }

    #[test]
    fn secure_profiles_are_requested_only_in_online_mode_with_the_property_on() {
        let mut server_files = files("{}", "{}");
        server_files
            .properties
            .set("enforce-secure-profile", "true");
        server_files.properties.set("online-mode", "true");
        assert!(server_files.secure_profile_requested());
        server_files
            .properties
            .set("enforce-secure-profile", "false");
        assert!(!server_files.secure_profile_requested());
        server_files
            .properties
            .set("enforce-secure-profile", "true");
        server_files.properties.set("online-mode", "false");
        assert!(!server_files.secure_profile_requested());
    }

    #[test]
    fn spawning_defaults_match_bukkit_and_spigot() {
        let config = files("{}", "{}").game_config(AdminLists::default());
        assert_eq!(config.spawning, SpawningConfig::default());
        assert_eq!(config.spawning.mob_spawn_range, 6);
        assert_eq!(config.spawning.categories.creature.ticks_per, 400);
        assert_eq!(config.spawning.categories.water_ambient.limit, 20);
    }

    #[test]
    fn spawn_limits_and_ticks_per_are_read_per_category() {
        let bukkit = "spawn-limits:\n  monsters: 12\n  water-animals: 0\nticks-per:\n  animal-spawns: 1\n  ambient-spawns: 0\n";
        let config = files("{}", bukkit).game_config(AdminLists::default());
        let categories = config.spawning.categories;
        assert_eq!(categories.monster.limit, 12);
        assert_eq!(categories.water_creature.limit, 0);
        assert_eq!(categories.creature.ticks_per, 1);
        assert_eq!(categories.ambient.ticks_per, 0);
        assert_eq!(categories.axolotls.limit, 5);
        let spigot = "world-settings:\n  default:\n    mob-spawn-range: 300\n";
        assert_eq!(
            files(spigot, "{}")
                .game_config(AdminLists::default())
                .spawning
                .mob_spawn_range,
            44
        );
    }

    #[test]
    fn the_broadcast_percentage_scales_the_player_tracking_range() {
        let mut files = files("{}", "{}");
        files
            .properties
            .set("entity-broadcast-range-percentage", "50");
        let config = files.game_config(AdminLists::default());
        assert_eq!(config.player_tracking_range, 24.0);
    }

    #[test]
    fn the_broadcast_percentage_scales_tracking_ranges() {
        let mut files = files("{}", "{}");
        files
            .properties
            .set("entity-broadcast-range-percentage", "50");
        let ranges = files.tracking_ranges(&files.spigot);
        assert_eq!(ranges.animals, 24);
        assert_eq!(ranges.players, 24);
        assert_eq!(ranges.monster_activation, 32);
        files
            .properties
            .set("entity-broadcast-range-percentage", "1");
        assert_eq!(files.tracking_ranges(&files.spigot).animals, 4);
    }

    #[test]
    fn the_management_server_is_off_by_default_and_reads_its_keys() {
        let mut files = files("{}", "{}");
        assert_eq!(files.management_config(), None);
        files.properties.set("management-server-enabled", "true");
        files
            .properties
            .set("management-server-tls-enabled", "false");
        files
            .properties
            .set("management-server-allowed-origins", "http://a, http://b");
        files.properties.set("management-server-port", "25585");
        let config = files.management_config().expect("enabled");
        assert_eq!(config.host, "localhost");
        assert_eq!(config.port, 25585);
        assert_eq!(config.allowed_origins, ["http://a", "http://b"]);
        assert!(!config.tls_enabled);
    }

    #[test]
    fn rcon_is_off_by_default_and_reads_its_keys() {
        let mut files = files("{}", "{}");
        assert_eq!(files.rcon_config(), None);
        files.properties.set("enable-rcon", "true");
        files.properties.set("rcon.password", "pw");
        files.properties.set("rcon.port", "25576");
        files.properties.set("server-ip", "10.0.0.2");
        let config = files.rcon_config().expect("enabled");
        assert_eq!(config.port, 25576);
        assert_eq!(config.password, "pw");
        assert_eq!(config.host, "10.0.0.2");
    }

    #[test]
    fn the_management_keystore_keys_are_read() {
        let mut files = files("{}", "{}");
        files.properties.set("management-server-enabled", "true");
        files
            .properties
            .set("management-server-tls-enabled", "true");
        files
            .properties
            .set("management-server-tls-keystore", "identity.pem");
        let config = files.management_config().expect("enabled");
        assert!(config.tls_enabled);
        assert_eq!(config.tls_keystore, "identity.pem");
    }

    #[test]
    fn proxy_forwarding_is_off_until_a_key_turns_it_on() {
        let off = files("{}", "{}");
        assert_eq!(off.proxy_forwarding().unwrap(), ProxyForwarding::Off);
        let bungee = files("settings:\n  bungeecord: true\n", "{}");
        assert_eq!(
            bungee.proxy_forwarding().unwrap(),
            ProxyForwarding::BungeeCord
        );
        let velocity = files(
            "settings:\n  bungeecord: true\n  velocity:\n    enabled: true\n    secret: abc\n",
            "{}",
        );
        assert_eq!(
            velocity.proxy_forwarding().unwrap(),
            ProxyForwarding::Velocity(b"abc".to_vec())
        );
    }

    #[test]
    fn velocity_without_a_secret_is_a_configuration_error() {
        let velocity = files("settings:\n  velocity:\n    enabled: true\n", "{}");
        assert!(velocity.proxy_forwarding().is_err());
    }

    #[test]
    fn the_query_listener_is_off_by_default_and_uses_its_own_port() {
        let mut files = files("{}", "{}");
        assert!(files.query_config().is_none());
        files.properties.set("enable-query", "true");
        files.properties.set("query.port", "25570");
        files.properties.set("level-name", "lobby");
        let config = files.query_config().expect("enabled");
        assert_eq!(config.bind.port(), 25570);
        assert_eq!(config.map, "lobby");
        assert_eq!(config.server_port, 25565);
    }

    #[test]
    fn the_applied_properties_reach_the_game_config() {
        let mut files = files("{}", "{}");
        for (key, value) in [
            ("enforce-whitelist", "true"),
            ("log-ips", "false"),
            ("max-tick-time", "-1"),
            ("max-chained-neighbor-updates", "7"),
            ("pause-when-empty-seconds", "5"),
        ] {
            files.properties.set(key, value);
        }
        let config = files.game_config(AdminLists::default());
        assert!(config.enforce_whitelist);
        assert!(!config.log_ips);
        assert_eq!(config.max_tick_time_ms, -1);
        assert_eq!(config.max_chained_neighbor_updates, 7);
        assert_eq!(config.pause_when_empty_seconds, 5);
        let mut shipped = super::ServerFiles {
            properties: Properties::parse(""),
            ..files
        };
        for (key, value) in properties::DEFAULTS {
            shipped.properties.set(key, value);
        }
        let shipped = shipped.game_config(AdminLists::default());
        assert!(!shipped.enforce_whitelist);
        assert!(shipped.log_ips);
        assert_eq!(shipped.max_tick_time_ms, 60_000);
        assert_eq!(shipped.max_chained_neighbor_updates, 1_000_000);
        assert_eq!(shipped.pause_when_empty_seconds, 60);
    }

    #[test]
    fn generate_structures_false_removes_the_structures_from_the_noise_generator() {
        use rspigot_core::ports::ChunkGenerator;
        let find = |value: &str| {
            let mut files = files("{}", "{}");
            files.properties.set("level-type", "minecraft:normal");
            files.properties.set("generate-structures", value);
            files.world_generator(1).nearest_structure(
                &rspigot_domain::world::Dimension::overworld(),
                rspigot_domain::Vec3::ZERO,
                "minecraft:village_plains",
            )
        };
        assert!(find("true").is_some());
        assert!(find("false").is_none());
    }

    #[test]
    fn a_seed_key_moves_the_nearest_village() {
        use rspigot_core::ports::ChunkGenerator;
        let nearest = |spigot: &str| {
            let mut files = files(spigot, "{}");
            files.properties.set("level-type", "minecraft:normal");
            files.properties.set("generate-structures", "true");
            files.world_generator(1).nearest_structure(
                &rspigot_domain::world::Dimension::overworld(),
                rspigot_domain::Vec3::ZERO,
                "minecraft:village_plains",
            )
        };
        let plain = nearest("{}");
        assert_eq!(
            plain,
            nearest("{world-settings: {default: {seed-village: 10387312}}}")
        );
        assert_ne!(
            plain,
            nearest("{world-settings: {default: {seed-village: 5}}}")
        );
    }

    #[test]
    fn launch_settings_choose_the_files_and_override_server_properties() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("mine.properties"),
            "max-players=5\nlevel-name=alpha\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("mine-bukkit.yml"),
            "settings:\n  allow-end: false\n",
        )
        .unwrap();
        let launch = LaunchSettings {
            properties_file: Some(dir.path().join("mine.properties")),
            bukkit_file: Some(dir.path().join("mine-bukkit.yml")),
            overrides: vec![
                ("max-players", "9".to_owned()),
                ("server-port", "1234".to_owned()),
            ],
            ..LaunchSettings::default()
        };
        let files = ServerFiles::load_with(dir.path(), &launch).unwrap();
        assert_eq!(files.properties.int("max-players", 0), 9);
        assert_eq!(files.properties.int("server-port", 0), 1234);
        assert_eq!(files.properties.string("level-name"), "alpha");
        assert_eq!(files.bukkit.string("settings.allow-end", "true"), "false");
        assert!(!dir.path().join("server.properties").exists());
        assert!(dir.path().join("spigot.yml").exists());
    }

    #[test]
    fn the_level_name_override_picks_the_spigot_world_section() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("spigot.yml"),
            "world-settings:\n  default:\n    view-distance: 8\n  arena:\n    view-distance: 4\n",
        )
        .unwrap();
        let launch = LaunchSettings {
            overrides: vec![("level-name", "arena".to_owned())],
            ..LaunchSettings::default()
        };
        let files = ServerFiles::load_with(dir.path(), &launch).unwrap();
        assert_eq!(
            files.spigot.int("world-settings.default.view-distance", 0),
            4
        );
    }

    fn bukkit_with(text: &str) -> ServerFiles {
        files("{}", text)
    }

    #[test]
    fn a_world_generator_key_names_the_generator_after_the_colon() {
        let files = bukkit_with(
            "worlds:\n  world:\n    generator: Islands:islands.v2\n  other:\n    generator: plain-id\n",
        );
        assert_eq!(
            files.world_plugin_generator("world").unwrap(),
            GeneratorName::parse("islands.v2")
        );
        assert_eq!(
            files.world_plugin_generator("other").unwrap(),
            GeneratorName::parse("plain-id")
        );
        assert_eq!(files.world_plugin_generator("missing").unwrap(), None);
    }

    #[test]
    fn a_generator_key_that_names_nothing_valid_is_an_error() {
        let files = bukkit_with("worlds:\n  world:\n    generator: \"Islands:\"\n");
        assert!(files.world_plugin_generator("world").is_err());
        assert!(files.world_plugin_generator("nowhere").unwrap().is_none());
    }

    fn kind_of(generator: &WorldGen) -> &'static str {
        match generator {
            WorldGen::Native(_) => "native",
            WorldGen::Plugin(_) => "plugin",
        }
    }

    #[test]
    fn the_overworld_uses_the_plugin_generator_the_key_selects_and_says_it_is_not_there_yet() {
        let files = bukkit_with("worlds:\n  world:\n    generator: Islands:islands\n");
        let native = rspigot_worldgen::WorldGenerator::from_level_type("void", 1, "");
        let hub = GeneratorHub::default();
        let (chosen, note) = files.overworld_generator("world", 1, &native, &hub, true);
        assert_eq!(kind_of(&chosen), "plugin");
        assert!(note.is_some_and(|text| text.contains("islands")));
        let (other, note) = files.overworld_generator("elsewhere", 1, &native, &hub, true);
        assert_eq!(kind_of(&other), "native");
        assert_eq!(note, None);
    }

    #[test]
    fn a_plugin_generator_falls_back_to_the_native_one_when_plugins_are_off_or_the_key_is_bad() {
        let native = rspigot_worldgen::WorldGenerator::from_level_type("void", 1, "");
        let hub = GeneratorHub::default();
        let files = bukkit_with("worlds:\n  world:\n    generator: Islands:islands\n");
        let (off, note) = files.overworld_generator("world", 1, &native, &hub, false);
        assert_eq!(kind_of(&off), "native");
        assert!(note.is_some());
        let bad = bukkit_with("worlds:\n  world:\n    generator: \"X:\"\n");
        let (chosen, note) = bad.overworld_generator("world", 1, &native, &hub, true);
        assert_eq!(kind_of(&chosen), "native");
        assert!(note.is_some());
    }

    #[test]
    fn rate_limit_reaches_the_network_config() {
        let mut files = files("{}", "{}");
        assert_eq!(files.network_config(None).unwrap().rate_limit, 0);
        files.properties.set("rate-limit", "500");
        assert_eq!(files.network_config(None).unwrap().rate_limit, 500);
    }

    #[test]
    fn the_code_of_conduct_is_read_from_its_folder_only_when_enabled() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("codeofconduct")).unwrap();
        std::fs::write(dir.path().join("codeofconduct/en_us.txt"), "be nice").unwrap();
        let mut files = files("{}", "{}");
        assert_eq!(files.code_of_conduct(dir.path()), None);
        files.properties.set("enable-code-of-conduct", "true");
        assert_eq!(
            files.code_of_conduct(dir.path()).as_deref(),
            Some("be nice")
        );
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(files.code_of_conduct(empty.path()), None);
    }

    #[test]
    fn the_yaml_keys_reach_the_game_config() {
        let spigot = "settings:\n  sample-count: 3\n  moved-too-quickly-multiplier: 20.0\nadvancements:\n  disable-saving: true\n  disabled:\n  - minecraft:story/root\nplayers:\n  disable-saving: true\nstats:\n  disable-saving: true\n  forced-stats:\n    minecraft:leave_game: 4\n";
        let bukkit = "settings:\n  allow-end: false\n  warn-on-overload: false\n";
        let config = files(spigot, bukkit).game_config(AdminLists::default());
        assert_eq!(config.status_sample_count, 3);
        assert_eq!(config.moved_too_quickly_multiplier, 20.0);
        assert!(!config.save_advancements && !config.save_players && !config.save_stats);
        assert_eq!(config.disabled_advancements, ["minecraft:story/root"]);
        assert_eq!(
            config.forced_stats,
            [("minecraft:leave_game".to_owned(), 4)]
        );
        assert!(!config.allow_end);
        assert!(!config.warn_on_overload);
        let vanilla = files("{}", "{}").game_config(AdminLists::default());
        assert!(vanilla.save_players && vanilla.allow_end && vanilla.warn_on_overload);
        assert_eq!(vanilla.status_sample_count, 12);
    }

    #[test]
    fn the_hunger_keys_reach_the_game_config() {
        let spigot = "world-settings:\n  default:\n    hunger:\n      jump-walk-exhaustion: 0.5\n      jump-sprint-exhaustion: 0.75\n      regen-exhaustion: 3.0\n      swim-multiplier: 0.02\n      sprint-multiplier: 0.3\n      other-multiplier: 0.04\n";
        let hunger = files(spigot, "{}")
            .game_config(AdminLists::default())
            .hunger;
        assert_eq!(hunger.jump_walk, 0.5);
        assert_eq!(hunger.jump_sprint, 0.75);
        assert_eq!(hunger.regen, 3.0);
        assert_eq!(hunger.swim_multiplier, 0.02);
        assert_eq!(hunger.sprint_multiplier, 0.3);
        assert_eq!(hunger.other_multiplier, 0.04);
        let vanilla = files("{}", "{}").game_config(AdminLists::default()).hunger;
        assert_eq!(vanilla, rspigot_domain::movement::HungerRates::default());
    }

    #[test]
    fn the_applied_spigot_keys_reach_the_game_config() {
        let spigot = "world-settings:\n  default:\n    item-despawn-rate: 300\n    merge-radius:\n      item: 3.5\n    ticks-per:\n      hopper-transfer: 2\n    max-tnt-per-tick: 4\n    hunger:\n      combat-exhaustion: 0.25\n";
        let config = files(spigot, "{}").game_config(AdminLists::default());
        assert_eq!(config.item_despawn_ticks, 300);
        assert_eq!(config.item_merge_radius, 3.5);
        assert_eq!(config.hopper_transfer_ticks, 2);
        assert_eq!(config.max_tnt_per_tick, 4);
        assert!((config.combat_exhaustion - 0.25).abs() < 1e-6);
        let vanilla = files("{}", "{}").game_config(AdminLists::default());
        assert_eq!(vanilla.item_despawn_ticks, 6000);
        assert_eq!(vanilla.item_merge_radius, 0.5);
        assert_eq!(vanilla.hopper_transfer_ticks, 8);
        assert_eq!(vanilla.max_tnt_per_tick, 100);
        assert!((vanilla.combat_exhaustion - 0.1).abs() < 1e-6);
    }

    #[test]
    fn the_messages_keep_the_vanilla_text_until_they_are_customised() {
        let vanilla = files("{}", "{}").game_config(AdminLists::default());
        assert_eq!(vanilla.messages.unknown_command, "");
        assert_eq!(vanilla.messages.server_full, "");
        assert_eq!(vanilla.messages.restart, "Server is restarting");
        assert_eq!(vanilla.messages.shutdown, "Server closed");
        let spigot = "messages:\n  unknown-command: Nope\n  server-full: Full up\n  restart: Back soon\nsettings:\n  restart-script: ./again.sh\n";
        let bukkit = "settings:\n  shutdown-message: Bye now\n  permissions-file: perms.yml\n";
        let configured = files(spigot, bukkit);
        let config = configured.game_config(AdminLists::default());
        assert_eq!(config.messages.unknown_command, "Nope");
        assert_eq!(config.messages.server_full, "Full up");
        assert_eq!(config.messages.restart, "Back soon");
        assert_eq!(config.messages.shutdown, "Bye now");
        assert_eq!(config.messages.restart_script, "./again.sh");
        assert!(config.log_commands);
        let quiet = files("commands:\n  log: false\n", "{}").game_config(AdminLists::default());
        assert!(!quiet.log_commands);
        assert_eq!(configured.permissions_file(), "perms.yml");
    }
}
