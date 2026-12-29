use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::{Receiver, Sender, select};
use rspigot_domain::player::{ClientSettings, GameMode, GameProfile, PlayerId};
use rspigot_domain::text::Component;
use rspigot_domain::world::{Difficulty, Dimension};
use rspigot_domain::{ChunkPos, EntityId, Identifier, Rotation, Vec3};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::admin::{AdminLists, Ban, MAX_PERMISSION_LEVEL, format_ban_date};
use crate::chunks::{ChunkJob, ChunkManager, ChunkPool, ChunkWorkers, MobGeneration, Priority};
use crate::commands::{CommandTree, build_tree};
use crate::config::{GameConfig, LevelData, hashed_seed};
use rand::SeedableRng;
use rand::rngs::StdRng;

use crate::entities::EntityWorld;
use crate::events::{
    ClientEvent, EntityKind, EquipmentSlot, GameEvent, Inbound, JoinInfo, MetadataEntry,
    MetadataValue, PlayerListEntry, SpawnInfo,
};
use crate::falling::ScheduledFalls;
use crate::heartbeat::TickPhase;
use crate::player::Player;
use crate::player_io::PlayerIo;
use crate::plugins::events::PlayerLoginResult;
use crate::plugins::{
    Arrival, Broadcasts, Decisions, Impacts, Lane, PluginInfo, PluginIntro, PluginInventories,
    Refusal, Registry, ToPlugin, Visibility,
};
use crate::ports::{
    ChunkGenerator, ChunkStore, ClientLink, EntityStore, PlayerStore, PluginOutbox,
};
use crate::spawning::Spawning;
use crate::status::{PingHook, StatusBoard};
use crate::streaming::ChunkStreamer;

const KICK_DATE: &str = "%Y-%m-%d at %H:%M:%S UTC";

pub(crate) enum Audience {
    One(PlayerId),
    All,
    Trackers(EntityId),
    TrackersExcept(EntityId, PlayerId),
    ChunkViewers(ChunkPos),
    Dimension(crate::world_state::DimensionKey),
    Nearby {
        position: Vec3,
        range: f64,
        except: Option<PlayerId>,
    },
}

const OVERWORLD_PATH: &str = "overworld";
const NETHER_PATH: &str = "the_nether";
const END_PATH: &str = "the_end";
const BETWEEN_TICKS: &str = "between_ticks";
const BETWEEN_TICKS_CHUNKS: &str = "between_ticks_chunks";

macro_rules! pass {
    ($server:ident, $method:ident $(, $arg:expr)*) => {{
        let started = Instant::now();
        let result = $server.$method($($arg),*);
        $server.profile.record(stringify!($method), started.elapsed());
        result
    }};
}

pub struct World {
    pub dimension: Arc<Dimension>,
    pub chunks: ChunkManager,
    pub level: LevelData,
    pub spawn: Vec3,
    pub difficulty: Difficulty,
    pub sleep: rspigot_domain::bed::SleepStatus,
    pub border: rspigot_domain::world_border::WorldBorder,
}

struct TpsMeter {
    last_sample: Instant,
    recent: [f64; 3],
}

impl TpsMeter {
    const SAMPLE_TICKS: u64 = 100;
    const DECAY: [f64; 3] = [0.92, 0.9835, 0.9945];

    fn new() -> Self {
        Self {
            last_sample: Instant::now(),
            recent: [20.0; 3],
        }
    }

    fn record(&mut self, tick: u64) {
        if !tick.is_multiple_of(Self::SAMPLE_TICKS) {
            return;
        }
        let now = Instant::now();
        let elapsed = now
            .duration_since(self.last_sample)
            .as_secs_f64()
            .max(f64::EPSILON);
        self.last_sample = now;
        let current = (Self::SAMPLE_TICKS as f64 / elapsed).min(20.0);
        for (avg, decay) in self.recent.iter_mut().zip(Self::DECAY) {
            *avg = *avg * decay + current * (1.0 - decay);
        }
    }
}

pub struct Server<L> {
    pub(crate) config: GameConfig,
    pub(crate) world: World,
    pub(crate) pool: ChunkPool,
    pub(crate) workers: ChunkWorkers,
    pub(crate) pending_eyes: Vec<crate::eye_of_ender::PendingEye>,
    pub(crate) pending_queries: Vec<crate::locate::PendingQuery>,
    pub(crate) pending_trees: Vec<crate::tree_growth::PendingTree>,
    pub(crate) players: FxHashMap<PlayerId, Player<L>>,
    pub(crate) player_by_entity: FxHashMap<EntityId, PlayerId>,
    pub(crate) outbox: Vec<(Audience, ClientEvent)>,
    pub(crate) extras: crate::client_extras::Extras,
    pub(crate) surface: crate::server_surface::SurfaceState,
    pub(crate) admin: AdminLists,
    pub(crate) permissions: crate::permissions::PermissionTable,
    pub(crate) admin_sink: Option<Sender<AdminLists>>,
    pub(crate) management_sink: Option<Sender<crate::management::ManagementNotice>>,
    pub(crate) management_seen: AdminLists,
    pub(crate) management_activity: Option<std::time::Instant>,
    pub(crate) reload_sink: Option<Sender<crate::reload::ReloadRequest>>,
    pub(crate) player_io: Option<PlayerIo>,
    pub(crate) running: bool,
    pub(crate) entities: EntityWorld,
    pub(crate) falls: ScheduledFalls,
    pub(crate) game_events: crate::game_events::GameEvents,
    pub(crate) sign_editors: FxHashMap<PlayerId, rspigot_domain::BlockPos>,
    pub(crate) fluids: crate::fluids::ScheduledFluids,
    pub(crate) rng: StdRng,
    pub(crate) spawning: Spawning,
    pub(crate) raids: crate::raids::RaidRuntime,
    pub(crate) maps: crate::map_items::MapRuntime,
    pub(crate) scoreboard: crate::scoreboard::ScoreboardState,
    pub(crate) custom_bars: rspigot_domain::custom_boss::CustomBossBars,
    pub(crate) plugins: Registry,
    pub(crate) decisions: Decisions,
    pub(crate) broadcasts: Broadcasts,
    pub(crate) visibility: Visibility,
    pub(crate) chat_history:
        std::collections::VecDeque<(PlayerId, rspigot_domain::chat_chain::MessageSignature)>,
    pub(crate) plugin_inventories: PluginInventories,
    pub(crate) impacts: Impacts,
    pub(crate) difficulty_locked: bool,
    pub(crate) dormant: FxHashMap<crate::world_state::DimensionKey, crate::world_state::WorldState>,
    pub(crate) retiring: Vec<(
        crate::world_state::DimensionKey,
        crate::chunks::WorkersRetired,
    )>,
    pub(crate) dimension_provider: Option<crate::travel::DimensionProvider<L>>,
    pub(crate) world_factory: Option<crate::worlds::WorldFactory<L>>,
    pub(crate) worlds_sink: Option<Sender<crate::worlds::WorldsChange>>,
    pub(crate) created_worlds: Vec<crate::worlds::WorldSpec>,
    pub(crate) command_dimension: Option<crate::world_state::DimensionKey>,
    pub(crate) saving_enabled: bool,
    pub(crate) tick_rate: rspigot_domain::tick_rate::TickRate,
    pub(crate) simulating: bool,
    pub(crate) tnt_ticked: (u64, i32),
    pub(crate) restarting: bool,
    pub(crate) timings: crate::timings::Timings,
    pub(crate) timings_sink: Option<Sender<crate::timings::TimingsReport>>,
    pub(crate) restart_signal: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) heartbeat: Option<crate::heartbeat::Heartbeat>,
    pub(crate) profile: crate::tick_profile::TickProfile,
    pub(crate) ticking: crate::ticking::Ticking,
    pub(crate) empty_ticks: u64,
    pub(crate) profiler: Option<(Instant, u64)>,
    pub(crate) command_source: Option<crate::commands::source::Source>,
    pub(crate) command_result: Option<i32>,
    pub(crate) functions: crate::functions::FunctionState,
    pub(crate) plugin_recipes: std::sync::Arc<rspigot_domain::plugin_recipes::PluginRecipes>,
    pub(crate) datapacks: Option<crate::functions::DatapackLoader>,
    pub(crate) command_storage: FxHashMap<Identifier, rspigot_nbt::Compound>,
    pub(crate) pending_pearls: Vec<(ChunkPos, rspigot_nbt::Compound)>,
    pub(crate) command_storage_dirty: std::collections::BTreeSet<String>,
    pub(crate) stopwatches: std::collections::BTreeMap<String, i64>,
    pub(crate) stopwatches_dirty: bool,
    pub(crate) random_sequences: rspigot_domain::random_sequence::RandomSequences,
    pub(crate) spawner_rounds: Option<Vec<crate::plugins::steps::SpawnerRound>>,
    pub(crate) portal_queue: Vec<(
        crate::world_state::DimensionKey,
        crate::end_portal::Traveler,
    )>,
    pub(crate) nether_queue: Vec<crate::nether_portal::NetherTrip>,
    pub(crate) nether_time: FxHashMap<EntityId, i32>,
    arrivals: FxHashMap<u64, Arrival<L>>,
    startup: Option<Receiver<Inbound<L>>>,
    arrival_counter: u64,
    login_counter: u64,
    inventory_counter: u64,
    clock: fn() -> SystemTime,
    next_entity_id: i32,
    pub(crate) status: StatusBoard,
    command_trees: [Arc<CommandTree>; 5],
    pub(crate) tick: u64,
    tps: TpsMeter,
}

impl<L: ClientLink> Server<L> {
    pub fn new<S: ChunkStore + EntityStore, G: ChunkGenerator>(
        mut config: GameConfig,
        mut level: LevelData,
        store: Arc<S>,
        generator: Arc<G>,
        status: StatusBoard,
    ) -> Self {
        if let Some(rules) = level.rules.take() {
            config.rules = rules;
        }
        if let Some(pvp) = level.pvp.take() {
            config.pvp = pvp;
        }
        crate::weather::prepare(&mut level);
        let difficulty_locked = level.difficulty_locked;
        let dimension = Arc::new(Dimension::overworld());
        let spawn = match level.spawn {
            Some(pos) => pos.center(),
            None => generator.spawn_point(&dimension),
        };
        level.spawn = Some(spawn.block());
        let pool = ChunkPool::new(config.chunk_workers);
        let workers = pool.attach(store, generator);
        let mut chunks = ChunkManager::new(Arc::clone(&dimension), config.chunks);
        chunks.set_mob_generation(level.spawn_mobs.then_some(MobGeneration {
            seed: level.seed,
            zoom_seed: hashed_seed(level.seed),
            difficulty: config.difficulty,
        }));
        let admin = config.admin.clone();
        status.update(|s| s.max_players = config.max_players);
        let spawning = Spawning::new(level.seed, config.spawning.slime_seed, &dimension);
        let mut server = Self {
            world: World {
                dimension,
                chunks,
                level,
                spawn,
                difficulty: config.difficulty,
                sleep: Default::default(),
                border: Default::default(),
            },
            pool,
            workers,
            players: FxHashMap::default(),
            player_by_entity: FxHashMap::default(),
            outbox: Vec::new(),
            extras: Default::default(),
            surface: Default::default(),
            admin,
            permissions: crate::permissions::PermissionTable::default(),
            admin_sink: None,
            management_sink: None,
            management_activity: None,
            management_seen: AdminLists::default(),
            reload_sink: None,
            player_io: None,
            running: true,
            entities: EntityWorld::default(),
            falls: ScheduledFalls::default(),
            game_events: crate::game_events::GameEvents::default(),
            sign_editors: FxHashMap::default(),
            fluids: crate::fluids::ScheduledFluids::default(),
            rng: StdRng::from_os_rng(),
            pending_eyes: Vec::new(),
            pending_queries: Vec::new(),
            pending_trees: Vec::new(),
            spawning,
            raids: crate::raids::RaidRuntime::default(),
            maps: crate::map_items::MapRuntime::default(),
            scoreboard: crate::scoreboard::ScoreboardState::default(),
            custom_bars: rspigot_domain::custom_boss::CustomBossBars::default(),
            plugins: Registry::default(),
            decisions: Decisions::default(),
            broadcasts: Broadcasts::default(),
            visibility: Visibility::default(),
            chat_history: std::collections::VecDeque::new(),
            plugin_inventories: PluginInventories::default(),
            impacts: Impacts::default(),
            difficulty_locked,
            dormant: FxHashMap::default(),
            retiring: Vec::new(),
            dimension_provider: None,
            world_factory: None,
            worlds_sink: None,
            created_worlds: Vec::new(),
            command_dimension: None,
            tick_rate: Default::default(),
            simulating: true,
            tnt_ticked: (0, 0),
            restarting: false,
            timings: Default::default(),
            timings_sink: None,
            restart_signal: None,
            heartbeat: None,
            profile: crate::tick_profile::TickProfile::default(),
            ticking: crate::ticking::Ticking::default(),
            empty_ticks: 0,
            profiler: None,
            saving_enabled: true,
            command_source: None,
            command_result: None,
            functions: crate::functions::FunctionState::default(),
            plugin_recipes: std::sync::Arc::default(),
            datapacks: None,
            command_storage: FxHashMap::default(),
            pending_pearls: Vec::new(),
            command_storage_dirty: std::collections::BTreeSet::new(),
            stopwatches: std::collections::BTreeMap::new(),
            stopwatches_dirty: false,
            random_sequences: rspigot_domain::random_sequence::RandomSequences::default(),
            spawner_rounds: None,
            portal_queue: Vec::new(),
            nether_queue: Vec::new(),
            nether_time: FxHashMap::default(),
            arrivals: FxHashMap::default(),
            startup: None,
            arrival_counter: 0,
            login_counter: 0,
            inventory_counter: 0,
            clock: SystemTime::now,
            next_entity_id: 1,
            status,
            command_trees: std::array::from_fn(|level| Arc::new(build_tree(level as u8))),
            tick: 0,
            tps: TpsMeter::new(),
            config,
        };
        server.load_raids();
        server.load_scoreboard();
        server.load_custom_boss_bars();
        server.load_forced_chunks();
        server.load_world_border();
        server.load_scheduled_events();
        server.load_dragon_fight();
        let center = spawn.chunk();
        let radius = server.config.spawn_chunk_radius;
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                server.world.chunks.add_ticket(
                    ChunkPos::new(center.x + dx, center.z + dz),
                    Priority::URGENT,
                    &server.workers,
                );
            }
        }
        server
    }

    pub fn with_player_store<S: PlayerStore>(mut self, store: Arc<S>) -> Self {
        self.player_io = Some(PlayerIo::spawn(store));
        self.load_command_storage();
        self.load_random_sequences();
        self.load_stopwatches();
        self.load_trader_data();
        self
    }

    pub fn with_admin_sink(mut self, sink: Sender<AdminLists>) -> Self {
        self.admin_sink = Some(sink);
        self
    }

    pub fn with_startup_inbox(mut self, inbox: Receiver<Inbound<L>>) -> Self {
        self.startup = Some(inbox);
        self
    }

    pub(crate) fn drain_startup(&mut self) {
        let Some(inbox) = self.startup.take() else {
            return;
        };
        let waiting: Vec<Inbound<L>> = queued(&inbox).collect();
        for message in waiting {
            self.handle(message);
        }
        self.startup = Some(inbox);
    }

    pub fn start(&mut self, timeout: Duration) -> usize {
        self.activate_data();
        self.world_initialised();
        let loaded = self.wait_for_spawn(timeout);
        self.world_loaded();
        self.run_load_functions();
        self.notify_management(crate::management::ManagementNotice::Started);
        loaded
    }

    pub fn with_clock(mut self, clock: fn() -> SystemTime) -> Self {
        self.clock = clock;
        self
    }

    pub fn with_rng_seed(mut self, seed: u64) -> Self {
        self.rng = StdRng::seed_from_u64(seed);
        self
    }

    pub(crate) fn now(&self) -> SystemTime {
        (self.clock)()
    }

    pub(crate) fn prune_expired_bans(&mut self) -> SystemTime {
        let now = self.now();
        if self.admin.prune_expired(now) {
            self.publish_admin();
        }
        now
    }

    pub(crate) fn publish_admin(&mut self) {
        if let Some(sink) = &self.admin_sink {
            let _ = sink.send(self.admin.clone());
        }
        self.diff_management_lists();
    }

    pub fn wait_for_spawn(&mut self, timeout: Duration) -> usize {
        let deadline = Instant::now() + timeout;
        while self.world.chunks.stats().pending > 0 && Instant::now() < deadline {
            if let Ok(result) = self
                .workers
                .results()
                .recv_timeout(Duration::from_millis(50))
            {
                self.world.chunks.accept(result);
            }
        }
        self.handle_chunk_events();
        self.world.chunks.stats().loaded
    }

    pub fn run(mut self, inbound: &Receiver<Inbound<L>>) -> LevelData {
        self.startup = None;
        self.handle_waiting(inbound);
        self.server_loaded();
        let results = self.workers.results().clone();
        let mut next_tick = Instant::now();
        while self.running {
            let now = Instant::now();
            if now >= next_tick || self.tick_rate.is_sprinting() {
                self.mark_phase(TickPhase::Inbox);
                pass!(self, handle_waiting, inbound);
                if !self.running {
                    break;
                }
                let started = Instant::now();
                self.beat_heart();
                self.mark_phase(TickPhase::Tick);
                self.tick();
                self.mark_phase(TickPhase::Deliver);
                self.report_slow_tick(started.elapsed());
                self.finish_tick_timing(started.elapsed());
                self.beat_heart();
                self.mark_phase(TickPhase::Idle);
                if self.tick_rate.is_sprinting() {
                    next_tick = Instant::now();
                    continue;
                }
                let tick_length = Duration::from_nanos(self.tick_rate.nanos_per_tick());
                next_tick += tick_length;
                let behind = Instant::now().saturating_duration_since(next_tick);
                if behind > Duration::from_secs(2) {
                    if self.config.warn_on_overload {
                        tracing::warn!(
                            "Can't keep up! Is the server overloaded? Running {}ms or {} ticks behind",
                            behind.as_millis(),
                            behind.as_millis() / u128::from(tick_length.as_millis().max(1) as u64)
                        );
                    }
                    next_tick = Instant::now();
                }
                continue;
            }
            select! {
                recv(inbound) -> message => match message {
                    Ok(message) => self.handle_between_ticks(message),
                    Err(_) => self.running = false,
                },
                recv(results) -> result => {
                    if let Ok(result) = result {
                        let started = Instant::now();
                        self.world.chunks.accept(result);
                        self.profile
                            .record(BETWEEN_TICKS_CHUNKS, started.elapsed());
                    }
                },
                default(next_tick.saturating_duration_since(now)) => {}
            }
        }
        self.stop_heart();
        self.shutdown(inbound)
    }

    pub fn handle_between_ticks(&mut self, message: Inbound<L>) {
        let started = Instant::now();
        self.handle(message);
        self.deliver();
        self.profile.record(BETWEEN_TICKS, started.elapsed());
    }

    fn handle_waiting(&mut self, inbound: &Receiver<Inbound<L>>) {
        let mut waiting = queued(inbound);
        while self.running
            && let Some(message) = waiting.next()
        {
            self.handle(message);
            self.deliver();
        }
    }

    pub fn handle(&mut self, message: Inbound<L>) {
        self.activate_data();
        if matches!(message, Inbound::Input { .. } | Inbound::Join { .. }) {
            self.note_management_activity();
        }
        match message {
            Inbound::PreLogin {
                name,
                id,
                address,
                transferred,
                reply,
            } => self.pre_login(name, id, address, transferred, reply),
            Inbound::Join {
                profile,
                settings,
                link,
                address,
                session,
            } => self.join(profile, settings, link, address, session),
            Inbound::Input { player, input } => match self.dimension_of(player) {
                Some(key) => self.in_dimension(&key, |server| server.handle_input(player, input)),
                None => self.handle_input(player, input),
            },
            Inbound::Leave { player, session } => {
                if self
                    .players
                    .get(&player)
                    .is_some_and(|current| current.session == session)
                {
                    let key = self.dimension_of(player);
                    match key {
                        Some(key) => self.in_dimension(&key, |server| {
                            server.remove_player(player, true);
                        }),
                        None => self.remove_player(player, true),
                    }
                }
            }
            Inbound::Console(line) => self.console_line(line),
            Inbound::Management(call) => self.handle_management(call),
            Inbound::Rcon(call) => self.rcon_line(call),
            Inbound::Reload(data) => self.apply_reload(*data),
            Inbound::StatusPing { ping, reply } => self.status_ping(ping, reply),
            Inbound::PluginConnected {
                connection,
                intro,
                outbox,
            } => self.plugin_connected(connection, intro, outbox),
            Inbound::PluginMessage {
                connection,
                message,
            } => self.plugin_message(connection, *message),
            Inbound::PluginDisconnected { connection } => self.plugin_disconnected(connection),
            Inbound::Shutdown => self.running = false,
        }
    }

    pub(crate) fn in_player_dimension<R>(
        &mut self,
        player: PlayerId,
        run: impl FnOnce(&mut Self) -> R,
    ) -> R {
        match self.dimension_of(player) {
            Some(key) => self.in_dimension(&key, run),
            None => run(self),
        }
    }

    fn dimension_of(&self, player: PlayerId) -> Option<crate::world_state::DimensionKey> {
        self.players
            .get(&player)
            .map(|p| p.dim.clone())
            .filter(|key| self.dormant.contains_key(key))
    }

    fn plugin_connected(
        &mut self,
        connection: u64,
        intro: PluginIntro,
        outbox: Box<dyn PluginOutbox>,
    ) {
        let tick = self.current_tick();
        let commanding = !intro.commands.is_empty();
        let plugin = PluginInfo {
            name: intro.name.clone(),
            version: intro.version.clone(),
        };
        let replaced = self.plugins.connect(connection, intro, outbox, tick);
        let mut changed = commanding;
        if let Some(replaced) = replaced {
            changed |= replaced.commands;
            replaced.outbox.send(ToPlugin::Replaced);
            self.forget_plugin_inventories(replaced.connection);
            self.forget_plugin_tasks(replaced.connection);
            self.forget_plugin_recipes(&replaced.plugin.name);
            self.release_plugin_chunk_tickets(&replaced.plugin.name);
            changed |= self.plugins.attachments.forget_plugin(replaced.connection);
            self.plugin_disabled(connection, replaced.plugin);
        }
        self.plugins.send(connection, ToPlugin::Accepted);
        if changed {
            self.announce_commands(connection);
        }
        self.refresh_ping_hook();
        self.plugin_enabled(connection, plugin);
        self.release_departed_plugins();
    }

    pub(crate) fn activate_data(&self) {
        self.functions.data.activate();
        crate::enchant_pack::activate(self.functions.data.registries().overlay());
        rspigot_domain::plugin_recipes::activate(&self.plugin_recipes);
    }

    pub(crate) fn current_tick(&self) -> u64 {
        self.tick
    }

    pub(crate) fn allocate_entity_id(&mut self) -> EntityId {
        let id = EntityId(self.next_entity_id);
        self.next_entity_id += 1;
        id
    }

    pub(crate) fn allocate_entity_id_for(
        &mut self,
        kind: rspigot_entities::EntityKind,
    ) -> EntityId {
        let id = self.allocate_entity_id();
        if kind == rspigot_entities::EntityKind::EnderDragon {
            self.next_entity_id += rspigot_domain::dragon::parts::PART_COUNT as i32;
        }
        id
    }

    pub(crate) fn push(&mut self, audience: Audience, event: ClientEvent) {
        self.outbox.push((audience, event));
    }

    pub fn deliver(&mut self) {
        debug_assert!(self.viewers_consistent(), "entity viewers index drifted");
        debug_assert!(self.player_index_consistent(), "player index drifted");
        let active = self.world.dimension.key.clone();
        crate::block_batches::batch_block_updates(&mut self.outbox);
        let mut outbox = std::mem::take(&mut self.outbox);
        for (audience, event) in outbox.drain(..) {
            match audience {
                Audience::One(id) => {
                    if let Some(player) = self.players.get(&id) {
                        crate::chat_visibility::send(player, event);
                    }
                }
                Audience::All => {
                    let event = Arc::new(event);
                    for player in self.players.values() {
                        crate::chat_visibility::send_shared(player, &event);
                    }
                }
                Audience::Dimension(key) => {
                    let event = Arc::new(event);
                    for player in self.players.values().filter(|p| p.dim == key) {
                        crate::chat_visibility::send_shared(player, &event);
                    }
                }
                Audience::Trackers(entity) => {
                    let event = Arc::new(event);
                    for player in self.viewers_of(entity, None) {
                        crate::chat_visibility::send_shared(player, &event);
                    }
                }
                Audience::TrackersExcept(entity, excluded) => {
                    let event = Arc::new(event);
                    for player in self.viewers_of(entity, Some(excluded)) {
                        crate::chat_visibility::send_shared(player, &event);
                    }
                }
                Audience::ChunkViewers(pos) => {
                    let event = Arc::new(event);
                    for player in self
                        .players
                        .values()
                        .filter(|p| p.dim == active && p.streamer.has_sent(pos))
                    {
                        crate::chat_visibility::send_shared(player, &event);
                    }
                }
                Audience::Nearby {
                    position,
                    range,
                    except,
                } => {
                    let event = Arc::new(event);
                    for player in self.players.values().filter(|p| {
                        p.dim == active
                            && Some(p.id) != except
                            && except.is_none_or(|source| !self.visibility.hides(p.id, source))
                            && p.position.distance_squared(position) < range * range
                    }) {
                        crate::chat_visibility::send_shared(player, &event);
                    }
                }
            }
        }
        outbox.append(&mut self.outbox);
        self.outbox = outbox;
    }

    pub(crate) fn player_by_entity(&self, id: EntityId) -> Option<&Player<L>> {
        let owner = self.player_by_entity.get(&id)?;
        self.players
            .get(owner)
            .filter(|player| player.entity_id == id)
    }

    pub(crate) fn player_by_entity_mut(&mut self, id: EntityId) -> Option<&mut Player<L>> {
        let owner = self.player_by_entity.get(&id)?;
        self.players
            .get_mut(owner)
            .filter(|player| player.entity_id == id)
    }

    fn player_index_consistent(&self) -> bool {
        self.players
            .values()
            .all(|player| self.player_by_entity.get(&player.entity_id) == Some(&player.id))
            && self.player_by_entity.iter().all(|(entity, owner)| {
                self.players
                    .get(owner)
                    .is_none_or(|player| player.entity_id == *entity)
            })
    }

    fn viewers_consistent(&self) -> bool {
        let here = &self.world.dimension.key;
        let indexed = self
            .players
            .values()
            .filter(|p| &p.dim == here)
            .all(|player| {
                player.tracked.iter().all(|entity| {
                    self.entities
                        .viewers
                        .get(entity)
                        .is_some_and(|viewers| viewers.contains(&player.id))
                })
            });
        let tracked = self.entities.viewers.iter().all(|(entity, viewers)| {
            viewers.iter().all(|id| {
                self.players
                    .get(id)
                    .is_none_or(|player| player.tracked.contains(entity))
            })
        });
        indexed && tracked
    }

    fn viewers_of(
        &self,
        entity: EntityId,
        excluded: Option<PlayerId>,
    ) -> impl Iterator<Item = &Player<L>> {
        self.entities
            .viewers
            .get(&entity)
            .into_iter()
            .flat_map(|viewers| viewers.iter())
            .filter(move |id| Some(**id) != excluded)
            .filter_map(|id| self.players.get(id))
    }

    pub(crate) fn list_entry(player: &Player<L>) -> PlayerListEntry {
        PlayerListEntry {
            profile: player.profile.clone(),
            game_mode: player.game_mode,
            latency_ms: player.latency,
            listed: true,
            display_name: player.tab_name.clone(),
            list_order: 0,
            show_hat: player.settings.skin_parts & crate::player_movement::HAT_MASK != 0,
        }
    }

    pub(crate) fn spawn_info(&self, player: &Player<L>) -> SpawnInfo {
        SpawnInfo {
            dimension: (*self.world.dimension).clone(),
            hashed_seed: hashed_seed(self.world.level.seed),
            game_mode: player.game_mode,
            previous_game_mode: player.previous_game_mode,
            is_debug: false,
            is_flat: self.config.is_flat,
            death_location: player.vitals.death_location.map(|pos| {
                (
                    player
                        .vitals
                        .death_dimension
                        .clone()
                        .unwrap_or_else(|| self.world.dimension.key.clone()),
                    pos,
                )
            }),
            portal_cooldown: player.portal_cooldown,
        }
    }

    pub(crate) fn command_tree(&self, level: u8) -> Arc<CommandTree> {
        Arc::clone(&self.command_trees[usize::from(level.min(MAX_PERMISSION_LEVEL))])
    }

    pub(crate) fn next_inventory_id(&mut self) -> u64 {
        self.inventory_counter += 1;
        self.inventory_counter
    }

    pub(crate) fn next_login_attempt(&mut self) -> u64 {
        self.login_counter += 1;
        self.login_counter
    }

    pub(crate) fn park_arrival(&mut self, arrival: Arrival<L>) -> u64 {
        self.arrival_counter += 1;
        self.arrivals.insert(self.arrival_counter, arrival);
        self.arrival_counter
    }

    pub(crate) fn take_arrival(&mut self, key: u64) -> Option<Arrival<L>> {
        self.arrivals.remove(&key)
    }

    pub(crate) fn arrival(&self, key: u64) -> Option<&Arrival<L>> {
        self.arrivals.get(&key)
    }

    pub(crate) fn arrival_mut(&mut self, key: u64) -> Option<&mut Arrival<L>> {
        self.arrivals.get_mut(&key)
    }

    fn join(
        &mut self,
        profile: GameProfile,
        settings: ClientSettings,
        link: L,
        address: IpAddr,
        session: u64,
    ) {
        if self.players.contains_key(&profile.id) {
            self.disconnect_player(
                profile.id,
                Component::translatable("multiplayer.disconnect.duplicate_login", Vec::new()),
            );
        }
        self.ask_login(Arrival {
            profile,
            settings,
            link,
            address: address.to_canonical(),
            session,
            refusal: None,
        });
    }

    pub(crate) fn refusal(&mut self, profile: &GameProfile, address: IpAddr) -> Option<Refusal> {
        let now = self.prune_expired_bans();
        if let Some(ban) = self.admin.profile_ban(profile, now) {
            let reason = ban_reason("multiplayer.disconnect.banned", ban);
            if self.admin.learn_uuid(profile) {
                self.publish_admin();
            }
            return Some(Refusal {
                result: PlayerLoginResult::KickBanned,
                reason,
            });
        }
        if !self.admin.may_join(profile) {
            return Some(Refusal {
                result: PlayerLoginResult::KickWhitelist,
                reason: Component::text(self.config.whitelist_message.clone()),
            });
        }
        if let Some(ban) = self.admin.ip_ban(address, now) {
            return Some(Refusal {
                result: PlayerLoginResult::KickBanned,
                reason: ban_reason("multiplayer.disconnect.banned_ip", ban),
            });
        }
        let bypass = self.admin.bypasses_player_limit(profile);
        if self.players.len() as u32 >= self.config.max_players && !bypass {
            return Some(Refusal {
                result: PlayerLoginResult::KickFull,
                reason: match self.config.messages.server_full.as_str() {
                    "" => Component::translatable("multiplayer.disconnect.server_full", Vec::new()),
                    custom => Component::text(custom),
                },
            });
        }
        None
    }

    pub(crate) fn arrive(&mut self, arrival: Arrival<L>) {
        let Arrival {
            profile,
            settings,
            link,
            address,
            session,
            ..
        } = arrival;
        let operator = self.admin.is_operator(&profile);
        let op_level = self
            .admin
            .operator_entry(&profile)
            .and_then(|entry| entry.level)
            .unwrap_or(self.config.op_permission_level);
        let saved = self.load_saved_player(&profile);
        let entity_id = self.allocate_entity_id();
        let inventory_ids = [self.next_inventory_id(), self.next_inventory_id()];
        let position = saved
            .as_ref()
            .filter(|save| !save.is_dead())
            .map_or(self.world.spawn, |save| save.position);
        let view_distance = self.config.view_distance.min(settings.view_distance.max(2));
        let initial = settings.clone();
        let mut player = Player {
            id: profile.id,
            profile,
            link,
            address,
            session,
            entity_id,
            position,
            rotation: Rotation::new(self.world.level.spawn_angle, self.world.level.spawn_pitch),
            on_ground: false,
            dim: self.world.dimension.key.clone(),
            game_mode: self.config.default_game_mode,
            previous_game_mode: None,
            inventory: Default::default(),
            inventory_state: 0,
            menu: Default::default(),
            drops: Default::default(),
            streamer: ChunkStreamer::new(self.config.stream, position.chunk(), view_distance),
            settings,
            pending_teleport: None,
            teleport_counter: 0,
            sneaking: false,
            sprinting: false,
            flying: false,
            allow_flight: None,
            fly_speed: 0.05,
            walk_speed: 0.1,
            latency: 0,
            chat_session: None,
            chat: rspigot_domain::chat_chain::ChatState::default(),
            chat_index: 0,
            client_brand: None,
            channels: std::collections::BTreeSet::new(),
            tracked: FxHashSet::default(),
            view: crate::player_view::PlayerView::default(),
            loaded: false,
            operator,
            last_action: self.tick,
            op_level,
            tags: Vec::new(),
            attribute_edits: Vec::new(),
            effects: Default::default(),
            vitals: Default::default(),
            known_movement: Vec3::ZERO,
            portal_cooldown: 0,
            seen_credits: false,
            recipe_book: Default::default(),
            stats: Default::default(),
            advancements: Default::default(),
            won_game: false,
            moved_this_tick: false,
            using_item: None,
            fishing: None,
            fall_flying: false,
            fall_fly_ticks: 0,
            spin: None,
            open_menu: None,
            plugin_menu: None,
            window_counter: 0,
            inventory_ids,
            ender_items: vec![None; 27],
            cooldowns: rustc_hash::FxHashMap::default(),
            kick_leave_message: None,
            last_input: Default::default(),
            mining: None,
            delayed_destroy: None,
            use_memo: None,
            sleeping: None,
            display_name: None,
            tab_name: None,
            sleep_counter: 0,
            first_played_ms: saved
                .as_ref()
                .and_then(|save| save.first_played_ms)
                .unwrap_or_else(crate::player_data::unix_millis),
            waking: false,
            respawn: None,
            meta: Default::default(),
            volatile_meta: Default::default(),
            motion: Default::default(),
            shoulders: Default::default(),
            rights: Default::default(),
        };
        if let Some(save) = &saved {
            save.restore(
                &mut player,
                self.world.spawn,
                Rotation::new(self.world.level.spawn_angle, self.world.level.spawn_pitch),
            );
            if save.dimension == self.world.dimension.key {
                player.dim = save.dimension.clone();
            }
        }
        if self.config.force_game_mode {
            player.game_mode = self.config.default_game_mode;
        }
        player.stats = self.load_stats(player.id);
        player.advancements = self.load_advancements(player.id);
        tracing::info!(
            "{}[{}] logged in with entity id {} at ([{}]{:.1}, {:.1}, {:.1})",
            player.name(),
            crate::enforcement::login_origin(self.config.log_ips, player.address),
            entity_id.0,
            self.world.level.name,
            position.x,
            position.y,
            position.z
        );
        self.remember_login(&player.profile);
        self.send_join_sequence(&mut player);
        let entries: Vec<PlayerListEntry> = self
            .players
            .values()
            .map(Self::list_entry)
            .chain(std::iter::once(Self::list_entry(&player)))
            .collect();
        player.link.send(ClientEvent::PlayerInfo(entries));
        player.link.send(self.server_data());
        let sessions: Vec<(PlayerId, crate::events::ChatSessionKey)> = self
            .players
            .values()
            .filter_map(|other| Some((other.id, other.chat_session.clone()?)))
            .collect();
        if !sessions.is_empty() {
            player.link.send(ClientEvent::ChatSessions(sessions));
        }
        self.push(
            Audience::All,
            ClientEvent::PlayerInfo(vec![Self::list_entry(&player)]),
        );
        player
            .streamer
            .start(&mut self.world.chunks, &self.workers, &player.link);
        let id = player.id;
        self.player_by_entity.insert(player.entity_id, id);
        self.players.insert(id, player);
        self.update_player_view(id);
        self.send_initial_advancements(id);
        if let Some(save) = &saved {
            self.announce_restored(id, save);
            self.queue_saved_pearls(&save.ender_pearls);
        }
        self.refresh_status();
        self.announce_settings(id, &initial);
        self.send_commands(id);
        self.ask_join(id);
        if let Some(save) = &saved {
            self.restore_login_dimension(id, &save.dimension);
            self.restore_live_state(id, save);
        }
    }

    fn login_dimension_names(&self) -> Vec<Identifier> {
        let provided = self.dimension_provider.is_some();
        let vanilla = [
            (OVERWORLD_PATH, true),
            (NETHER_PATH, provided && self.config.allow_nether),
            (END_PATH, provided && self.config.allow_end),
        ];
        let mut names: Vec<Identifier> = Vec::new();
        for (path, listed) in vanilla {
            let key = Identifier::minecraft(path);
            if listed || self.world.dimension.key == key || self.dormant.contains_key(&key) {
                names.push(key);
            }
        }
        let mut others: Vec<Identifier> = std::iter::once(&self.world.dimension.key)
            .chain(self.dormant.keys())
            .filter(|key| !names.contains(key))
            .cloned()
            .collect();
        others.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        others.dedup();
        names.extend(others);
        names
    }

    pub(crate) fn send_join_sequence(&self, player: &mut Player<L>) {
        let info = JoinInfo {
            entity_id: player.entity_id,
            hardcore: self.config.hardcore,
            dimension_names: self.login_dimension_names(),
            max_players: self.config.max_players,
            view_distance: self.config.view_distance,
            simulation_distance: self.config.simulation_distance,
            reduced_debug_info: self.config.rules.reduced_debug_info,
            enable_respawn_screen: !self.config.rules.immediate_respawn,
            do_limited_crafting: self.config.rules.limited_crafting,
            spawn: self.spawn_info(player),
            enforces_secure_chat: self.config.chat.enforce_secure_profile,
        };
        let link = &player.link;
        link.send(ClientEvent::Join(Box::new(info)));
        link.send(ClientEvent::Difficulty {
            difficulty: self.world.difficulty,
            locked: self.difficulty_locked,
        });
        link.send(ClientEvent::Abilities(player.abilities()));
        link.send(ClientEvent::HeldSlot(player.inventory.selected_hotbar));
        link.send(ClientEvent::RecipeSync);
        for event in crate::recipe_book::initial_events(&player.recipe_book) {
            link.send(event);
        }
        link.send(ClientEvent::OperatorLevel {
            entity: player.entity_id,
            level: player.permission_level(),
        });
        link.send(ClientEvent::SpawnPosition {
            dimension: self.world.dimension.key.clone(),
            pos: self.world.spawn.block(),
            yaw: self.world.level.spawn_angle,
            pitch: self.world.level.spawn_pitch,
        });
        let teleport = player.next_teleport_id();
        player.link.send(ClientEvent::Teleport {
            id: teleport,
            position: player.position,
            rotation: player.rotation,
        });
        let link = &player.link;
        link.send(self.time_event());
        link.send(self.border_event());
        if self.tick_rate.rate() != 20.0 || self.tick_rate.is_frozen() {
            link.send(ClientEvent::TickingState {
                rate: self.tick_rate.rate(),
                frozen: self.tick_rate.is_frozen(),
            });
        }
        if self.world.level.rain_level > 0.2 {
            link.send(ClientEvent::GameEvent(GameEvent::StartRaining));
            link.send(ClientEvent::GameEvent(GameEvent::RainLevelChange(
                self.world.level.rain_level,
            )));
            link.send(ClientEvent::GameEvent(GameEvent::ThunderLevelChange(
                self.world.level.thunder_level,
            )));
        }
        link.send(ClientEvent::GameEvent(GameEvent::LevelChunksLoadStart));
        let (slots, carried) = player.menu.sync_all(&player.inventory);
        link.send(ClientEvent::InventoryContent {
            state_id: 0,
            slots,
            carried,
        });
        link.send(ClientEvent::Health {
            health: player.vitals.health,
            food: player.vitals.food.food,
            saturation: player.vitals.food.saturation,
        });
        link.send(ClientEvent::Experience {
            progress: 0.0,
            level: 0,
            total: 0,
        });
        player.vitals.mark_sent();
        for event in self.scoreboard_join_events() {
            link.send(event);
        }
        for event in self.custom_boss_join_events(player.id) {
            link.send(event);
        }
    }

    pub(crate) fn default_clock_id(&self) -> &'static str {
        rspigot_domain::dimension_type_info::of(self.world.dimension.dimension_type.as_str())
            .default_clock
            .unwrap_or(rspigot_domain::world_clock::OVERWORLD)
    }

    pub(crate) fn time_event(&self) -> ClientEvent {
        ClientEvent::Time {
            game_time: self.world.level.game_time,
            day_time: self.world.level.day_time,
            advance_time: self.world.level.daylight_cycle && !self.world.dimension.has_fixed_time,
            clock: self.default_clock_id(),
            rate: self.world.level.clock.network_rate(),
            partial_tick: self.world.level.clock.partial_tick,
        }
    }

    pub(crate) fn remove_player(&mut self, id: PlayerId, announce: bool) {
        if !self.players.contains_key(&id) {
            return;
        }
        self.award_custom(id, crate::stats::custom::LEAVE_GAME, 1);
        self.settle_lane(Lane::Player(id), false);
        if !self.players.contains_key(&id) {
            return;
        }
        self.close_open_menu(id, false);
        self.forget_scoreboard_player(id);
        self.forget_custom_boss_player(id);
        let riding = self
            .players
            .get(&id)
            .map(|player| (player.entity_id, player.dim.clone()));
        let vehicle = riding.and_then(|(entity, dimension)| {
            self.in_dimension(&dimension, |server| server.leave_vehicle_for_logout(entity))
        });
        let slept_at = self.players.get(&id).and_then(|player| player.sleeping);
        let Some(snapshot) = self.snapshot_of(id) else {
            return;
        };
        let forgotten = self.decisions.forget(id);
        self.notify_undone(forgotten, crate::plugins::Phase::Settled);
        self.visibility.forget(id);
        self.forget_attachments_of(id);
        self.forget_sign_editor(id);
        self.leave_bed_for_good(id);
        self.forget_pending_eyes(id);
        self.forget_pending_queries(id);
        let Some(mut player) = self.players.remove(&id) else {
            return;
        };
        self.player_by_entity.remove(&player.entity_id);
        self.extras.forget(id);
        player.sleeping = slept_at;
        self.persist_player(&player, vehicle);
        player.streamer.release_all(&mut self.world.chunks);
        for watched in &player.tracked {
            if let Some(viewers) = self.entities.viewers.get_mut(watched) {
                viewers.remove(&id);
            }
        }
        self.entities.viewers.remove(&player.entity_id);
        for other in self.players.values_mut() {
            if other.tracked.remove(&player.entity_id) {
                other
                    .link
                    .send(ClientEvent::RemoveEntities(vec![player.entity_id]));
            }
        }
        self.push(Audience::All, ClientEvent::PlayerInfoRemove(vec![id]));
        self.update_sleeping_list();
        self.refresh_status();
        self.leave_event(snapshot, player.kick_leave_message.take(), announce);
    }

    pub(crate) fn refresh_status(&self) {
        let sample = crate::status::shuffled(
            self.players
                .values()
                .take(self.config.status_sample_count)
                .map(|p| {
                    crate::status::sample_entry(p.id, &p.profile.name, p.settings.allows_listing)
                })
                .collect(),
        );
        let names = self
            .players
            .values()
            .map(|p| p.profile.name.clone())
            .collect();
        let online = self.players.len() as u32;
        self.status.update(|s| {
            s.online = online;
            s.sample = sample;
            s.players = names;
        });
    }

    pub fn tick(&mut self) {
        let started = Instant::now();
        self.activate_data();
        self.tick += 1;
        self.tps.record(self.tick);
        pass!(self, broadcast_latency);
        pass!(self, track_emptiness);
        self.simulating = self.tick_rate.runs_simulation() && !self.paused_while_empty();
        if self.simulating {
            pass!(self, tick_functions);
        }
        self.tick_world(true);
        if self.simulating {
            pass!(self, tick_scheduled_events);
        }
        let mut keys: Vec<crate::world_state::DimensionKey> = self
            .dormant
            .keys()
            .filter(|key| self.players.values().any(|p| &p.dim == *key))
            .cloned()
            .collect();
        keys.sort();
        for key in keys {
            self.tick_dormant(&key);
        }
        pass!(self, run_portal_queue);
        pass!(self, run_nether_queue);
        pass!(self, expire_pending_eyes);
        pass!(self, expire_pending_queries);
        pass!(self, sync_waypoints);
        pass!(self, tick_chat_guard);
        self.profile.end_tick(started.elapsed());
        self.finish_perf_run();
    }

    fn tick_dormant(&mut self, key: &crate::world_state::DimensionKey) {
        let Some(mut state) = self.dormant.remove(key) else {
            return;
        };
        self.swap_world(&mut state);
        pass!(self, drain_world_results);
        self.tick_world(false);
        self.swap_world(&mut state);
        self.dormant.insert(key.clone(), state);
    }

    pub(crate) fn drain_world_results(&mut self) {
        while let Ok(result) = self.workers.results().try_recv() {
            self.world.chunks.accept(result);
        }
    }

    fn tick_world(&mut self, primary: bool) {
        let home = self.world.dimension.key.clone();
        let mut away = self.set_aside_players_outside(&home);
        self.tick_world_here(primary, &home, &mut away);
        self.players.extend(away);
        pass!(self, deliver);
    }

    fn set_aside_players_outside(
        &mut self,
        key: &crate::world_state::DimensionKey,
    ) -> Vec<(PlayerId, Player<L>)> {
        let (here, away): (Vec<_>, Vec<_>) = std::mem::take(&mut self.players)
            .into_iter()
            .partition(|(_, player)| &player.dim == key);
        self.players.extend(here);
        away
    }

    fn tick_world_here(
        &mut self,
        primary: bool,
        home: &crate::world_state::DimensionKey,
        away: &mut Vec<(PlayerId, Player<L>)>,
    ) {
        if !self.simulating {
            self.tick_frozen_world(primary, home, away);
            return;
        }
        self.world.level.game_time += 1;
        if self.world.level.daylight_cycle && !self.world.dimension.has_fixed_time {
            self.world.level.day_time += self.world.level.clock.advance();
        }
        for pos in self.world.chunks.tick(true) {
            self.ask_chunk_unload(pos);
        }
        pass!(self, handle_chunk_events);
        pass!(self, refresh_ticking);
        let streaming = Instant::now();
        for player in self.players.values_mut().filter(|player| !player.won_game) {
            player.streamer.tick(&self.world.chunks, &player.link);
        }
        self.profile.record("stream_chunks", streaming.elapsed());
        pass!(self, send_light_updates);
        pass!(self, send_entity_changes);
        pass!(self, tick_border);
        pass!(self, tick_weather);
        pass!(self, tick_idle_players);
        pass!(self, tick_health);
        pass!(self, tick_spin_attacks);
        pass!(self, tick_enchantment_effects);
        pass!(self, tick_fall_flying);
        pass!(self, tick_player_movement);
        pass!(self, tick_stat_clocks);
        pass!(self, tick_scoreboard_criteria);
        pass!(self, tick_advancements);
        pass!(self, tick_sleeping);
        pass!(self, tick_shoulders);
        pass!(self, tick_eating);
        pass!(self, tick_cooldowns);
        pass!(self, tick_delayed_destroys);
        pass!(self, tick_spawning);
        pass!(self, tick_patrol_spawner);
        pass!(self, tick_phantom_spawner);
        pass!(self, tick_trader_spawner);
        pass!(self, tick_cat_spawner);
        pass!(self, tick_creaking_hearts);
        pass!(self, tick_raids);
        pass!(self, tick_dragon_fight);
        pass!(self, tick_pending_eyes);
        pass!(self, tick_pending_queries);
        pass!(self, tick_entities);
        pass!(self, tick_portals);
        pass!(self, tick_nether_portals);
        pass!(self, tick_gateways);
        pass!(self, tick_gateway_travelers);
        pass!(self, tick_ride_players);
        pass!(self, tick_golem_chests);
        pass!(self, collect_items);
        pass!(self, collect_arrows);
        pass!(self, collect_orbs);
        pass!(self, tick_furnaces);
        pass!(self, tick_brewing_stands);
        pass!(self, tick_game_events);
        pass!(self, tick_campfires);
        pass!(self, tick_beehives);
        pass!(self, tick_spawners);
        pass!(self, tick_trial_spawners);
        pass!(self, tick_vaults);
        pass!(self, tick_inventories);
        pass!(self, tick_maps);
        if primary {
            self.players.extend(away.drain(..));
            pass!(self, tick_plugins);
            *away = self.set_aside_players_outside(home);
        }
        pass!(self, tick_open_menus);
        pass!(self, tick_pressure_plates);
        pass!(self, tick_hoppers);
        pass!(self, tick_jukeboxes);
        pass!(self, tick_rails);
        pass!(self, tick_hopper_carts);
        pass!(self, tick_bells);
        pass!(self, tick_daylight_detectors);
        pass!(self, tick_falling_blocks);
        pass!(self, tick_block_events);
        pass!(self, tick_thunder);
        pass!(self, tick_random_blocks);
        pass!(self, tick_fluids);
        pass!(self, update_tracking);
        pass!(self, update_npc_viewers);
        pass!(self, tick_npc_walks);
        pass!(self, tick_npc_gazes);
        pass!(self, notify_poses);
        pass!(self, sync_vitals);
        if self.tick.is_multiple_of(20) {
            pass!(self, sync_world_time);
        }
        let disconnected: Vec<PlayerId> = self
            .players
            .values()
            .filter(|p| !p.link.is_connected())
            .map(|p| p.id)
            .collect();
        for id in disconnected {
            self.remove_player(id, true);
        }
    }

    fn tick_idle_players(&mut self) {
        let minutes = self.config.player_idle_timeout;
        if minutes == 0 {
            return;
        }
        let limit = u64::from(minutes) * 1200;
        let idle: Vec<PlayerId> = self
            .players
            .values()
            .filter(|player| self.tick.saturating_sub(player.last_action) > limit)
            .map(|player| player.id)
            .collect();
        for id in idle {
            self.disconnect_player(
                id,
                Component::translatable("multiplayer.disconnect.idling", Vec::new()),
            );
        }
    }

    fn tick_players_frozen(&mut self) {
        pass!(self, tick_idle_players);
        pass!(self, tick_health);
        pass!(self, tick_spin_attacks);
        pass!(self, tick_enchantment_effects);
        pass!(self, tick_fall_flying);
        pass!(self, tick_player_movement);
        pass!(self, tick_stat_clocks);
        pass!(self, tick_scoreboard_criteria);
        pass!(self, tick_advancements);
        pass!(self, tick_shoulders);
        pass!(self, tick_eating);
        pass!(self, tick_cooldowns);
        pass!(self, tick_ride_players);
    }

    fn tick_frozen_world(
        &mut self,
        primary: bool,
        home: &crate::world_state::DimensionKey,
        away: &mut Vec<(PlayerId, Player<L>)>,
    ) {
        let purge = self.config.world_keys.unload_frozen_chunks && !self.paused_while_empty();
        for pos in self.world.chunks.tick(purge) {
            self.ask_chunk_unload(pos);
        }
        self.handle_chunk_events();
        self.refresh_ticking();
        for player in self.players.values_mut().filter(|player| !player.won_game) {
            player.streamer.tick(&self.world.chunks, &player.link);
        }
        self.send_light_updates();
        self.tick_players_frozen();
        self.tick_frozen_vehicles();
        if primary {
            self.players.extend(away.drain(..));
            self.tick_plugins();
            *away = self.set_aside_players_outside(home);
        }
        self.update_tracking();
        self.update_npc_viewers();
        self.tick_npc_walks();
        self.tick_npc_gazes();
        self.notify_poses();
        self.sync_vitals();
        let disconnected: Vec<PlayerId> = self
            .players
            .values()
            .filter(|p| !p.link.is_connected())
            .map(|p| p.id)
            .collect();
        for id in disconnected {
            self.remove_player(id, true);
        }
    }

    pub(crate) fn finish_tick_timing(&mut self, took: Duration) {
        let nanos = u64::try_from(took.as_nanos()).unwrap_or(u64::MAX);
        let Some(report) = self.tick_rate.finish_tick(nanos) else {
            return;
        };
        crate::commands::CommandContext::broadcast(
            self,
            Component::translatable(
                "commands.tick.sprint.report",
                vec![
                    Component::text(format!("{:.0}", report.ticks_per_second())),
                    Component::text(format!("{:.2}", report.millis_per_tick())),
                ],
            ),
        );
        self.push(
            Audience::All,
            ClientEvent::TickingState {
                rate: self.tick_rate.rate(),
                frozen: self.tick_rate.is_frozen(),
            },
        );
        self.deliver();
    }

    fn paired_attributes(player: &Player<L>) -> Vec<rspigot_domain::effect::AttributeState> {
        let current = crate::health::attributes(player);
        crate::player_movement::PAIRED_ATTRIBUTES
            .iter()
            .copied()
            .filter(|name| rspigot_domain::entity::living::is_client_syncable(name))
            .map(|name| current.state(name))
            .collect()
    }

    pub(crate) fn effect_particle_entries(
        effects: &rspigot_domain::effect::ActiveEffects,
    ) -> Vec<MetadataEntry> {
        let (particles, ambient) = rspigot_domain::effect_particles::synchronized(effects);
        if particles.is_empty() && !ambient {
            return Vec::new();
        }
        vec![
            MetadataEntry {
                index: crate::player_movement::EFFECT_PARTICLES_INDEX,
                value: MetadataValue::Particles(particles),
            },
            MetadataEntry {
                index: crate::player_movement::EFFECT_AMBIENCE_INDEX,
                value: MetadataValue::Boolean(ambient),
            },
        ]
    }

    pub(crate) fn metadata(player: &Player<L>) -> Vec<MetadataEntry> {
        vec![
            MetadataEntry {
                index: 0,
                value: MetadataValue::Byte(player.shared_flags()),
            },
            MetadataEntry {
                index: 6,
                value: MetadataValue::Pose(player.pose()),
            },
        ]
        .into_iter()
        .chain(crate::player_movement::options_entries(&player.settings))
        .chain(Self::effect_particle_entries(&player.effects))
        .chain((player.vitals.arrow_count > 0).then(|| MetadataEntry {
            index: 12,
            value: MetadataValue::VarInt(player.vitals.arrow_count),
        }))
        .chain(
            (player.vitals.air != rspigot_domain::entity::MAX_AIR_SUPPLY).then(|| MetadataEntry {
                index: rspigot_domain::entity::DATA_AIR_SUPPLY,
                value: MetadataValue::VarInt(player.vitals.air),
            }),
        )
        .chain(player.sleeping.map(|pos| MetadataEntry {
            index: 14,
            value: MetadataValue::OptionalBlockPos(Some(pos)),
        }))
        .chain(crate::shoulder::shoulder_entries(&player.shoulders))
        .collect()
    }

    fn update_tracking(&mut self) {
        struct Target {
            id: PlayerId,
            entity: EntityId,
            position: Vec3,
            rotation: Rotation,
            chunk: ChunkPos,
            dim: crate::world_state::DimensionKey,
            metadata: Vec<MetadataEntry>,
            equipment: Vec<(EquipmentSlot, rspigot_domain::item::ItemStack)>,
            attributes: Vec<rspigot_domain::effect::AttributeState>,
            effects: Vec<rspigot_domain::effect::EffectInstance>,
            spectator: bool,
            watching: bool,
        }
        let targets: Vec<Target> = self
            .players
            .values()
            .filter(|p| !p.vitals.removed)
            .map(|p| Target {
                id: p.id,
                entity: p.entity_id,
                position: p.position,
                rotation: p.rotation,
                chunk: p.position.chunk(),
                dim: p.dim.clone(),
                metadata: Self::metadata(p)
                    .into_iter()
                    .chain(Self::health_metadata(p))
                    .collect(),
                equipment: crate::health::equipment(&p.inventory)
                    .into_iter()
                    .map(|(slot, stack)| (crate::entities::wire_slot(slot), stack.clone()))
                    .collect(),
                attributes: Self::paired_attributes(p),
                effects: p.effects.iter().copied().collect(),
                spectator: p.game_mode == GameMode::Spectator,
                watching: p.motion.camera.is_some(),
            })
            .collect();
        let range = self.config.player_tracking_range * self.config.player_tracking_range;
        let visibility = &self.visibility;
        let rides = &self.entities.rides;
        let watchers = &mut self.entities.viewers;
        for viewer in self.players.values_mut() {
            for target in &targets {
                if target.id == viewer.id {
                    continue;
                }
                let seen_by_mode = if viewer.game_mode == GameMode::Spectator {
                    !target.watching
                } else {
                    !target.spectator
                };
                let visible = viewer.dim == target.dim
                    && seen_by_mode
                    && viewer.position.distance_squared(target.position) <= range
                    && viewer.streamer.has_sent(target.chunk)
                    && !visibility.hides(viewer.id, target.id);
                let tracking = viewer.tracked.contains(&target.entity);
                if visible && !tracking {
                    viewer.tracked.insert(target.entity);
                    watchers.entry(target.entity).or_default().insert(viewer.id);
                    viewer.link.send(ClientEvent::SpawnEntity {
                        entity: target.entity,
                        uuid: target.id.0,
                        kind: EntityKind::Player,
                        position: target.position,
                        rotation: target.rotation,
                        head_yaw: target.rotation.yaw,
                        data: 0,
                        velocity: Vec3::ZERO,
                    });
                    viewer.link.send(ClientEvent::EntityHeadRotation {
                        entity: target.entity,
                        yaw: target.rotation.yaw,
                    });
                    viewer.link.send(ClientEvent::EntityMetadata {
                        entity: target.entity,
                        kind: EntityKind::Player,
                        entries: target.metadata.clone(),
                    });
                    if let Some(vehicle) = rides.vehicle_of(target.entity) {
                        viewer.link.send(ClientEvent::Passengers {
                            vehicle,
                            passengers: rides.passengers_of(vehicle).to_vec(),
                        });
                    }
                    if !target.attributes.is_empty() {
                        viewer.link.send(ClientEvent::Attributes {
                            entity: target.entity,
                            attributes: target.attributes.clone(),
                        });
                    }
                    if !target.equipment.is_empty() {
                        viewer.link.send(ClientEvent::EntityEquipment {
                            entity: target.entity,
                            slots: target
                                .equipment
                                .iter()
                                .map(|(slot, stack)| (*slot, Some(stack.clone())))
                                .collect(),
                        });
                    }
                    for effect in &target.effects {
                        viewer.link.send(ClientEvent::EffectApplied {
                            entity: target.entity,
                            effect: *effect,
                            blend: false,
                        });
                    }
                } else if !visible && tracking {
                    viewer.tracked.remove(&target.entity);
                    if let Some(watching) = watchers.get_mut(&target.entity) {
                        watching.remove(&viewer.id);
                    }
                    viewer
                        .link
                        .send(ClientEvent::RemoveEntities(vec![target.entity]));
                }
            }
        }
    }

    pub(crate) fn tps(&self) -> [f64; 3] {
        self.tps.recent
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn players_online(&self) -> usize {
        self.players.len()
    }

    pub fn tick_profile(&self) -> crate::tick_profile::Snapshot {
        self.profile.snapshot()
    }

    pub fn chunk_stats(&self) -> crate::chunks::ChunkManagerStats {
        self.world.chunks.stats()
    }

    fn shutdown(mut self, inbound: &Receiver<Inbound<L>>) -> LevelData {
        tracing::info!("Stopping server");
        self.notify_management(crate::management::ManagementNotice::Stopping);
        self.status.update(|status| status.ping = PingHook::Off);
        queued(inbound).for_each(drop);
        self.settle_every_lane();
        let ids: Vec<PlayerId> = self.players.keys().copied().collect();
        for id in ids {
            if let Some(player) = self.players.get(&id) {
                player.link.disconnect(self.shutdown_reason());
            }
            self.remove_player(id, false);
        }
        self.world_saving_at_shutdown();
        self.disable_plugins_at_shutdown();
        self.outbox.clear();
        tracing::info!(
            "Saving chunks for level '{}'/{}",
            self.world.level.name,
            self.world.dimension.key
        );
        self.handle_chunk_events();
        self.save_all_entities();
        self.save_maps();
        self.save_command_storage();
        self.save_random_sequences();
        self.save_stopwatches();
        self.save_trader_data();
        self.save_raids();
        self.save_scoreboard();
        self.save_custom_boss_bars();
        self.save_forced_chunks();
        self.save_world_border();
        self.save_dragon_fight();
        self.save_scheduled_events();
        self.store_scheduled_ticks();
        let saved = self.world.chunks.save_dirty(&self.workers);
        self.workers.submit(Priority::BACKGROUND, ChunkJob::Flush);
        let keys: Vec<crate::world_state::DimensionKey> = self.dormant.keys().cloned().collect();
        for key in keys {
            let Some(mut state) = self.dormant.remove(&key) else {
                continue;
            };
            self.swap_world(&mut state);
            self.save_all_entities();
            self.save_world_data();
            self.store_scheduled_ticks();
            self.world.chunks.save_dirty(&self.workers);
            self.workers.submit(Priority::BACKGROUND, ChunkJob::Flush);
            self.swap_world(&mut state);
            state.workers.shutdown();
        }
        self.workers.shutdown();
        for (_, retired) in self.retiring.drain(..) {
            retired.wait();
        }
        self.pool.shutdown();
        if let Some(io) = self.player_io.take() {
            io.shutdown();
        }
        let stats = self.world.chunks.stats();
        tracing::info!(
            "Saved {saved} chunks ({} loaded from disk, {} generated, {} unloaded, {} cancelled, average load {:.2} ms)",
            stats.loaded_from_disk,
            stats.generated,
            stats.unloaded,
            stats.cancelled,
            stats.average_load_time().as_secs_f64() * 1000.0
        );
        self.world.level
    }
}

fn ban_reason<T>(key: &str, ban: &Ban<T>) -> Component {
    let mut reason = Component::translatable(format!("{key}.reason"), vec![ban.reason_message()]);
    if let Some(date) = ban
        .expires
        .and_then(|expires| format_ban_date(expires, KICK_DATE))
    {
        reason = reason.append(Component::translatable(
            format!("{key}.expiration"),
            vec![Component::text(date)],
        ));
    }
    reason
}

fn queued<T>(inbound: &Receiver<T>) -> impl Iterator<Item = T> {
    let waiting = inbound.len();
    inbound.try_iter().take(waiting)
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::unbounded;

    use std::sync::Arc;
    use std::time::Duration;

    use rspigot_domain::ChunkPos;
    use rspigot_domain::player::{ClientSettings, GameProfile, PlayerId};

    use super::{Server, queued};
    use crate::commands::{CommandSender, execute};
    use crate::config::{GameConfig, LevelData};
    use crate::events::Inbound;
    use crate::status::StatusBoard;
    use crate::world_state::tests::Quiet;

    const HELD: ChunkPos = ChunkPos::new(5, 5);

    fn frozen_with_ticket(unload_frozen_chunks: bool) -> Server<Quiet> {
        let mut config = GameConfig {
            chunk_workers: 1,
            spawn_chunk_radius: 1,
            ..GameConfig::default()
        };
        config.world_keys.unload_frozen_chunks = unload_frozen_chunks;
        let mut server = Server::new(
            config,
            LevelData::default(),
            Arc::new(Quiet),
            Arc::new(Quiet),
            StatusBoard::new(1),
        );
        server.wait_for_spawn(Duration::from_secs(10));
        server
            .world
            .chunks
            .hold_timed(HELD, 5, true, &server.workers);
        execute(&mut server, CommandSender::Console, "tick freeze");
        server.deliver();
        server
    }

    fn joined(names: &[&str]) -> Server<Quiet> {
        let mut server = Server::new(
            GameConfig {
                chunk_workers: 1,
                spawn_chunk_radius: 1,
                ..GameConfig::default()
            },
            LevelData::default(),
            Arc::new(Quiet),
            Arc::new(Quiet),
            StatusBoard::new(1),
        );
        server.wait_for_spawn(Duration::from_secs(10));
        for (session, name) in names.iter().enumerate() {
            server.handle(Inbound::Join {
                profile: GameProfile {
                    id: PlayerId::offline(name),
                    name: (*name).to_owned(),
                    properties: Vec::new(),
                },
                settings: ClientSettings::default(),
                link: Quiet,
                address: "127.0.0.1".parse().expect("ip"),
                session: session as u64,
            });
        }
        server
    }

    #[test]
    fn player_by_entity_finds_each_connected_player_and_forgets_the_one_who_left() {
        let mut server = joined(&["alpha", "beta"]);
        let alpha = PlayerId::offline("alpha");
        let beta = PlayerId::offline("beta");
        let alpha_entity = server.players[&alpha].entity_id;
        let beta_entity = server.players[&beta].entity_id;
        assert_eq!(
            server.player_by_entity(alpha_entity).map(|p| p.id),
            Some(alpha)
        );
        assert_eq!(
            server.player_by_entity(beta_entity).map(|p| p.id),
            Some(beta)
        );
        assert_eq!(server.player_of_entity(beta_entity), Some(beta));
        assert_eq!(server.player_by_entity.len(), 2);
        server.deliver();
        server.remove_player(alpha, true);
        assert!(server.player_by_entity(alpha_entity).is_none());
        assert!(!server.player_by_entity.contains_key(&alpha_entity));
        assert_eq!(server.player_by_entity.len(), 1);
        assert_eq!(
            server.player_by_entity(beta_entity).map(|p| p.id),
            Some(beta)
        );
        server.deliver();
    }

    #[test]
    fn player_by_entity_survives_a_reconfiguration() {
        let mut server = joined(&["alpha"]);
        let alpha = PlayerId::offline("alpha");
        let entity = server.players[&alpha].entity_id;
        server.reconfigure(alpha).expect("reconfigure");
        server.finish_reconfiguration(alpha);
        assert_eq!(server.player_by_entity(entity).map(|p| p.id), Some(alpha));
        assert_eq!(server.player_by_entity.get(&entity), Some(&alpha));
        server.deliver();
    }

    #[test]
    fn living_entity_alive_reads_the_player_through_the_index() {
        let mut server = joined(&["alpha"]);
        let alpha = PlayerId::offline("alpha");
        let entity = server.players[&alpha].entity_id;
        assert!(server.living_entity_alive(entity));
        server
            .players
            .get_mut(&alpha)
            .expect("player")
            .vitals
            .health = 0.0;
        assert!(!server.living_entity_alive(entity));
    }

    #[test]
    fn a_frozen_world_keeps_timed_tickets_when_unload_frozen_chunks_is_false() {
        let mut server = frozen_with_ticket(false);
        for _ in 0..20 {
            server.tick();
        }
        assert!(server.world.chunks.is_held(HELD));
    }

    #[test]
    fn a_frozen_world_expires_timed_tickets_when_unload_frozen_chunks_is_true() {
        let mut server = frozen_with_ticket(true);
        for _ in 0..20 {
            server.tick();
        }
        assert!(!server.world.chunks.is_held(HELD));
    }

    #[test]
    fn a_running_world_expires_timed_tickets_on_the_fifth_tick_either_way() {
        for flag in [false, true] {
            let mut server = frozen_with_ticket(flag);
            execute(&mut server, CommandSender::Console, "tick unfreeze");
            server.deliver();
            for _ in 0..4 {
                server.tick();
            }
            assert!(server.world.chunks.is_held(HELD));
            server.tick();
            assert!(!server.world.chunks.is_held(HELD));
        }
    }

    #[test]
    fn queued_takes_the_waiting_messages_in_order_and_no_more() {
        let (sender, receiver) = unbounded();
        for message in 1..=3 {
            sender.send(message).expect("open");
        }
        let mut batch = queued(&receiver);
        assert_eq!(batch.next(), Some(1));
        sender.send(4).expect("open");
        assert_eq!(batch.collect::<Vec<_>>(), [2, 3]);
        assert_eq!(queued(&receiver).collect::<Vec<_>>(), [4]);
        assert_eq!(queued(&receiver).count(), 0);
    }
}
