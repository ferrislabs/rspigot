use rspigot_plugin_protocol::v1::{self, extra_answer, extra_question, from_plugin, world_order};

use crate::extras::{ask_extra, expect_extra};
use crate::link::Link;
use crate::wire::parse_uuid;
use crate::{BlockPos, Error, GameMode, RaidRef, Uuid};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeightMap {
    MotionBlocking,
    MotionBlockingNoLeaves,
    OceanFloor,
    OceanFloorWorldGen,
    WorldSurface,
    WorldSurfaceWorldGen,
}

impl HeightMap {
    const fn to_wire(self) -> v1::Heightmap {
        match self {
            Self::MotionBlocking => v1::Heightmap::MotionBlocking,
            Self::MotionBlockingNoLeaves => v1::Heightmap::MotionBlockingNoLeaves,
            Self::OceanFloor => v1::Heightmap::OceanFloor,
            Self::OceanFloorWorldGen => v1::Heightmap::OceanFloorWg,
            Self::WorldSurface => v1::Heightmap::WorldSurface,
            Self::WorldSurfaceWorldGen => v1::Heightmap::WorldSurfaceWg,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderState {
    pub center_x: f64,
    pub center_z: f64,
    pub size: f64,
    pub damage_amount: f64,
    pub damage_buffer: f64,
    pub warning_distance: i32,
    pub warning_time_ticks: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldInfo {
    pub min_height: i32,
    pub max_height: i32,
    pub sea_level: i32,
    pub weather_duration: i32,
    pub thunder_duration: i32,
    pub clear_weather_duration: i32,
    pub border: BorderState,
}

impl WorldInfo {
    fn from_wire(info: v1::WorldInfo) -> Result<Self, Error> {
        let border = info
            .border
            .ok_or_else(|| Error::Malformed("a world info without a border".to_owned()))?;
        Ok(Self {
            min_height: info.min_height,
            max_height: info.max_height,
            sea_level: info.sea_level,
            weather_duration: info.weather_duration,
            thunder_duration: info.thunder_duration,
            clear_weather_duration: info.clear_weather_duration,
            border: BorderState {
                center_x: border.center_x,
                center_z: border.center_z,
                size: border.size,
                damage_amount: border.damage_amount,
                damage_buffer: border.damage_buffer,
                warning_distance: border.warning_distance,
                warning_time_ticks: border.warning_time_ticks,
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub motd: String,
    pub allow_flight: bool,
    pub allow_nether: bool,
    pub allow_end: bool,
    pub default_game_mode: GameMode,
    pub spawn_radius: i32,
    pub hardcore: bool,
    pub port: i32,
}

impl ServerConfig {
    pub(crate) fn from_wire(config: v1::ServerConfig) -> Result<Self, Error> {
        Ok(Self {
            view_distance: config.view_distance,
            simulation_distance: config.simulation_distance,
            motd: config.motd,
            allow_flight: config.allow_flight,
            allow_nether: config.allow_nether,
            allow_end: config.allow_end,
            default_game_mode: GameMode::from_wire(config.default_game_mode)?,
            spawn_radius: config.spawn_radius,
            hardcore: config.hardcore,
            port: config.port,
        })
    }
}

#[derive(Debug, Clone)]
pub struct WorldInfoHandle {
    link: Link,
}

impl WorldInfoHandle {
    pub(crate) fn new(link: Link) -> Self {
        Self { link }
    }

    fn order(&self, order: world_order::Order) {
        self.link.order(from_plugin::Body::World(v1::WorldOrder {
            order: Some(order),
        }));
    }

    pub async fn get_state(&self) -> Result<WorldInfo, Error> {
        let answer = ask_extra(&self.link, extra_question::Query::WorldInfo(v1::Empty {})).await?;
        let info = expect_extra(answer, |answer| match answer {
            extra_answer::Answer::WorldInfo(info) => Some(info),
            _ => None,
        })?;
        WorldInfo::from_wire(info)
    }

    pub async fn get_highest_block_y(&self, x: i32, z: i32, map: HeightMap) -> Result<i32, Error> {
        let answer = ask_extra(
            &self.link,
            extra_question::Query::Height(v1::HeightQuery {
                x,
                z,
                heightmap: map.to_wire() as i32,
            }),
        )
        .await?;
        expect_extra(answer, |answer| match answer {
            extra_answer::Answer::Count(y) => Some(y),
            _ => None,
        })
    }

    pub fn set_weather_duration(&self, ticks: i32) {
        self.order(world_order::Order::SetWeatherDuration(ticks));
    }

    pub fn set_thunder_duration(&self, ticks: i32) {
        self.order(world_order::Order::SetThunderDuration(ticks));
    }

    pub fn set_clear_weather_duration(&self, ticks: i32) {
        self.order(world_order::Order::SetClearWeatherDuration(ticks));
    }
}

#[derive(Debug, Clone)]
pub struct WorldChunkTicketsHandle {
    link: Link,
}

impl WorldChunkTicketsHandle {
    pub(crate) fn new(link: Link) -> Self {
        Self { link }
    }

    fn order(&self, order: world_order::Order) {
        self.link.order(from_plugin::Body::World(v1::WorldOrder {
            order: Some(order),
        }));
    }

    pub fn add(&self, x: i32, z: i32) {
        self.order(world_order::Order::AddChunkTicket(v1::ChunkCoords { x, z }));
    }

    pub fn remove(&self, x: i32, z: i32) {
        self.order(world_order::Order::RemoveChunkTicket(v1::ChunkCoords {
            x,
            z,
        }));
    }

    pub fn remove_all(&self) {
        self.order(world_order::Order::RemoveChunkTickets(v1::Empty {}));
    }

    pub async fn get(&self) -> Result<Vec<(i32, i32)>, Error> {
        let answer = ask_extra(
            &self.link,
            extra_question::Query::ChunkTickets(v1::Empty {}),
        )
        .await?;
        expect_extra(answer, |answer| match answer {
            extra_answer::Answer::ChunkTickets(list) => Some(
                list.chunks
                    .into_iter()
                    .map(|chunk| (chunk.x, chunk.z))
                    .collect(),
            ),
            _ => None,
        })
    }
}

impl crate::WorldBorderHandle {
    pub async fn get_state(&self) -> Result<BorderState, Error> {
        WorldInfoHandle::new(self.link().clone())
            .get_state()
            .await
            .map(|info| info.border)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RaidState {
    pub raid: RaidRef,
    pub heroes: Vec<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrialConfigState {
    pub spawn_range: i32,
    pub total_mobs: f32,
    pub simultaneous_mobs: f32,
    pub total_mobs_per_player: f32,
    pub simultaneous_mobs_per_player: f32,
    pub ticks_between_spawn: i32,
}

impl From<v1::TrialConfigInfo> for TrialConfigState {
    fn from(config: v1::TrialConfigInfo) -> Self {
        Self {
            spawn_range: config.spawn_range,
            total_mobs: config.total_mobs,
            simultaneous_mobs: config.simultaneous_mobs,
            total_mobs_per_player: config.total_mobs_per_player,
            simultaneous_mobs_per_player: config.simultaneous_mobs_per_player,
            ticks_between_spawn: config.ticks_between_spawn,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrialSpawnerState {
    pub state: String,
    pub ominous: bool,
    pub cooldown_length: i32,
    pub required_player_range: i32,
    pub remaining_cooldown: i64,
    pub tracked_players: Vec<Uuid>,
    pub tracked_entities: Vec<Uuid>,
    pub normal: TrialConfigState,
    pub ominous_config: TrialConfigState,
}

impl WorldInfoHandle {
    pub async fn get_raids(&self) -> Result<Vec<RaidState>, Error> {
        let answer = ask_extra(&self.link, extra_question::Query::Raids(v1::Empty {})).await?;
        let list = expect_extra(answer, |answer| match answer {
            extra_answer::Answer::Raids(list) => Some(list),
            _ => None,
        })?;
        list.raids
            .into_iter()
            .map(|info| {
                let raid = info
                    .raid
                    .ok_or_else(|| Error::Malformed("a raid without its data".to_owned()))?;
                Ok(RaidState {
                    raid: RaidRef::from_wire(raid, &self.link)?,
                    heroes: info
                        .heroes
                        .iter()
                        .map(|text| parse_uuid(text, "a hero"))
                        .collect::<Result<_, Error>>()?,
                })
            })
            .collect()
    }

    pub fn set_raid_bad_omen_level(&self, raid: i32, level: i32) {
        self.order(world_order::Order::SetRaidOmenLevel(v1::RaidOmenLevel {
            raid,
            level,
        }));
    }

    pub async fn get_trial_spawner(&self, pos: BlockPos) -> Result<TrialSpawnerState, Error> {
        let answer = ask_extra(
            &self.link,
            extra_question::Query::TrialSpawner(pos.to_wire()),
        )
        .await?;
        let info = expect_extra(answer, |answer| match answer {
            extra_answer::Answer::TrialSpawner(info) => Some(info),
            _ => None,
        })?;
        let configuration = |config: Option<v1::TrialConfigInfo>| {
            config.map(TrialConfigState::from).ok_or_else(|| {
                Error::Malformed("a trial spawner without a configuration".to_owned())
            })
        };
        let uuids = |texts: &[String]| {
            texts
                .iter()
                .map(|text| parse_uuid(text, "a tracked uuid"))
                .collect::<Result<Vec<_>, Error>>()
        };
        Ok(TrialSpawnerState {
            tracked_players: uuids(&info.tracked_players)?,
            tracked_entities: uuids(&info.tracked_entities)?,
            normal: configuration(info.normal)?,
            ominous_config: configuration(info.ominous_config)?,
            state: info.state,
            ominous: info.ominous,
            cooldown_length: info.cooldown_length,
            required_player_range: info.required_player_range,
            remaining_cooldown: info.remaining_cooldown,
        })
    }

    pub fn set_trial_spawner_cooldown_length(&self, pos: BlockPos, ticks: i32) {
        self.edit_trial_spawner(pos, Some(ticks), None);
    }

    pub fn set_trial_spawner_required_player_range(&self, pos: BlockPos, range: i32) {
        self.edit_trial_spawner(pos, None, Some(range));
    }

    fn edit_trial_spawner(&self, pos: BlockPos, cooldown: Option<i32>, range: Option<i32>) {
        self.order(world_order::Order::EditTrialSpawner(v1::TrialSpawnerEdit {
            pos: Some(pos.to_wire()),
            cooldown_length: cooldown,
            required_player_range: range,
        }));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineRecord {
    pub uuid: Uuid,
    pub name: Option<String>,
    pub first_played_ms: i64,
    pub last_played_ms: i64,
    pub has_played_before: bool,
    pub online: bool,
}

impl OfflineRecord {
    pub(crate) fn from_wire(info: v1::OfflineInfo) -> Result<Self, Error> {
        Ok(Self {
            uuid: parse_uuid(&info.uuid, "an offline player")?,
            name: info.name,
            first_played_ms: info.first_played_ms,
            last_played_ms: info.last_played_ms,
            has_played_before: info.has_played_before,
            online: info.online,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineListing {
    pub uuid: Uuid,
    pub name: String,
    pub online: bool,
}

impl OfflineListing {
    pub(crate) fn from_wire(entry: v1::OfflineEntry) -> Result<Self, Error> {
        Ok(Self {
            uuid: parse_uuid(&entry.uuid, "an offline player")?,
            name: entry.name,
            online: entry.online,
        })
    }
}
