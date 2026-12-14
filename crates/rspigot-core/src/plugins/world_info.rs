use rspigot_domain::chunk::HeightmapKind;
use rspigot_domain::{BlockPos, BlockStateId, ChunkPos};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::chunks::Priority;
use crate::plugins::extras::{BorderView, ServerConfigView, WorldInfoView};
use crate::ports::ClientLink;
use crate::server::Server;
use crate::world_state::DimensionKey;

#[derive(Debug, Default)]
pub(crate) struct ChunkTickets(FxHashMap<String, FxHashSet<(DimensionKey, ChunkPos)>>);

impl ChunkTickets {
    fn insert(&mut self, plugin: &str, world: &DimensionKey, pos: ChunkPos) -> bool {
        self.0
            .entry(plugin.to_owned())
            .or_default()
            .insert((world.clone(), pos))
    }

    fn remove(&mut self, plugin: &str, world: &DimensionKey, pos: ChunkPos) -> bool {
        self.0
            .get_mut(plugin)
            .is_some_and(|held| held.remove(&(world.clone(), pos)))
    }

    fn take_world(&mut self, plugin: &str, world: &DimensionKey) -> Vec<ChunkPos> {
        let Some(held) = self.0.get_mut(plugin) else {
            return Vec::new();
        };
        let taken: Vec<ChunkPos> = held
            .iter()
            .filter(|(key, _)| key == world)
            .map(|(_, pos)| *pos)
            .collect();
        held.retain(|(key, _)| key != world);
        taken
    }

    fn take_all(&mut self, plugin: &str) -> Vec<(DimensionKey, ChunkPos)> {
        self.0
            .remove(plugin)
            .map(|held| held.into_iter().collect())
            .unwrap_or_default()
    }

    fn held(&self, plugin: &str, world: &DimensionKey) -> Vec<ChunkPos> {
        let mut found: Vec<ChunkPos> = self
            .0
            .get(plugin)
            .into_iter()
            .flatten()
            .filter(|(key, _)| key == world)
            .map(|(_, pos)| *pos)
            .collect();
        found.sort_by_key(|pos| (pos.z, pos.x));
        found
    }
}

impl<L: ClientLink> Server<L> {
    pub(super) fn add_plugin_chunk_ticket(&mut self, connection: u64, pos: ChunkPos) {
        let plugin = self.plugin_name(connection);
        let world = self.world.dimension.key.clone();
        if self.plugins.chunk_tickets.insert(&plugin, &world, pos) {
            self.world
                .chunks
                .add_ticket(pos, Priority::URGENT, &self.workers);
        }
    }

    pub(super) fn remove_plugin_chunk_ticket(&mut self, connection: u64, pos: ChunkPos) {
        let plugin = self.plugin_name(connection);
        let world = self.world.dimension.key.clone();
        if self.plugins.chunk_tickets.remove(&plugin, &world, pos) {
            self.world.chunks.remove_ticket(pos);
        }
    }

    pub(super) fn remove_plugin_chunk_tickets(&mut self, connection: u64) {
        let plugin = self.plugin_name(connection);
        let world = self.world.dimension.key.clone();
        for pos in self.plugins.chunk_tickets.take_world(&plugin, &world) {
            self.world.chunks.remove_ticket(pos);
        }
    }

    pub(crate) fn release_plugin_chunk_tickets(&mut self, plugin: &str) {
        for (world, pos) in self.plugins.chunk_tickets.take_all(plugin) {
            self.within_world(&world, |server| server.world.chunks.remove_ticket(pos));
        }
    }

    pub(super) fn chunk_tickets_answer(&self, connection: u64) -> Vec<ChunkPos> {
        let plugin = self.plugin_name(connection);
        self.plugins
            .chunk_tickets
            .held(&plugin, &self.world.dimension.key)
    }

    pub(super) fn highest_block_y(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        let height = self.world.dimension.height;
        let blocks = |state: BlockStateId| match kind {
            HeightmapKind::WorldSurface | HeightmapKind::WorldSurfaceWg => !state.is_air(),
            HeightmapKind::OceanFloor | HeightmapKind::OceanFloorWg => {
                !state.collision_shape().is_empty()
            }
            HeightmapKind::MotionBlocking => {
                !state.collision_shape().is_empty() || state.flags().has_fluid()
            }
            HeightmapKind::MotionBlockingNoLeaves => {
                (!state.collision_shape().is_empty() || state.flags().has_fluid())
                    && !state.kind().is_some_and(crate::ground::is_leaves)
            }
        };
        (height.min_y..=height.max_y())
            .rev()
            .find(|y| blocks(self.block_or_air(BlockPos::new(x, *y, z))))
            .unwrap_or(height.min_y - 1)
    }

    pub(super) fn world_info_view(&self) -> WorldInfoView {
        let level = &self.world.level;
        let height = self.world.dimension.height;
        let now = level.game_time;
        let border = &self.world.border;
        WorldInfoView {
            min_height: height.min_y,
            max_height: height.max_y() + 1,
            sea_level: self.world.dimension.sea_level,
            weather_duration: level.rain_time,
            thunder_duration: level.thunder_time,
            clear_weather_duration: level.clear_weather_time,
            border: BorderView {
                center: border.center(),
                size: border.size(now),
                damage_amount: border.damage_per_block(),
                damage_buffer: border.safe_zone(),
                warning_distance: border.warning_blocks(),
                warning_time: border.warning_time(),
            },
        }
    }

    pub(super) fn server_config_view(&self) -> ServerConfigView {
        let config = &self.config;
        ServerConfigView {
            view_distance: i32::from(config.view_distance),
            simulation_distance: i32::from(config.simulation_distance),
            motd: config.motd.clone(),
            allow_flight: config.allow_flight,
            allow_nether: config.allow_nether,
            allow_end: config.allow_end,
            default_game_mode: config.default_game_mode,
            spawn_radius: i32::try_from(config.spawn_protection).unwrap_or(i32::MAX),
            hardcore: config.hardcore,
            port: i32::from(config.server_port),
        }
    }
}
