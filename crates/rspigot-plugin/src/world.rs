use rspigot_plugin_protocol::v1::{self, answer, from_plugin, question, server_order, world_order};
use uuid::Uuid;

use crate::block::{Block, BlockPos, BlockState};
use crate::entity::{Entities, Entity};
use crate::link::Link;
use crate::meta::WorldMetaHandle;
use crate::npc::Npcs;
use crate::wire::parse_uuid;
use crate::{
    BlockType, EntityType, Error, ItemStack, Position, Vector, WorldDifficultyHandle,
    WorldExplosionHandle, WorldGameRuleHandle, WorldParticleHandle, WorldPvpHandle,
    WorldSoundHandle, WorldSpawnPointHandle, WorldStorageHandle, WorldTimeHandle,
    WorldWeatherHandle,
};

type Properties<'a> = &'a [(&'a str, &'a str)];

fn placement(pos: &BlockPos, kind: &BlockType, properties: Properties<'_>) -> v1::BlockPlacement {
    v1::BlockPlacement {
        pos: Some(pos.to_wire()),
        block: Some(v1::SetBlockWith {
            block: kind.key().to_owned(),
            properties: properties
                .iter()
                .map(|(name, value)| v1::Property {
                    name: (*name).to_owned(),
                    value: (*value).to_owned(),
                })
                .collect(),
        }),
    }
}

const DEFAULT_WORLD: &str = "minecraft:overworld";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dimension {
    Overworld,
    Nether,
    End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    pub block: String,
    pub height: u32,
}

impl Layer {
    pub fn new(block: impl Into<String>, height: u32) -> Self {
        Self {
            block: block.into(),
            height,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Generator {
    Vanilla,
    Flat(Vec<Layer>),
    FlatBiome { layers: Vec<Layer>, biome: String },
    LargeBiomes,
    Amplified,
    Void,
    Datapack(String),
    Plugin(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldOptions {
    pub name: String,
    pub dimension: Dimension,
    pub seed: i64,
    pub generator: Generator,
    pub structures: bool,
    pub persist: bool,
}

impl WorldOptions {
    fn into_wire(self) -> v1::CreateWorld {
        let dimension = match self.dimension {
            Dimension::Overworld => v1::WorldDimension::Overworld,
            Dimension::Nether => v1::WorldDimension::Nether,
            Dimension::End => v1::WorldDimension::End,
        };
        let kind = match self.generator {
            Generator::Vanilla => v1::world_generator::Kind::Vanilla(v1::Empty {}),
            Generator::Flat(layers) => v1::world_generator::Kind::Flat(v1::FlatLayers {
                layers: layers
                    .into_iter()
                    .map(|layer| v1::WorldLayer {
                        block: layer.block,
                        height: layer.height,
                    })
                    .collect(),
                biome: None,
            }),
            Generator::FlatBiome { layers, biome } => {
                v1::world_generator::Kind::Flat(v1::FlatLayers {
                    layers: layers
                        .into_iter()
                        .map(|layer| v1::WorldLayer {
                            block: layer.block,
                            height: layer.height,
                        })
                        .collect(),
                    biome: Some(biome),
                })
            }
            Generator::LargeBiomes => {
                v1::world_generator::Kind::Preset(v1::LevelPreset::LargeBiomes as i32)
            }
            Generator::Amplified => {
                v1::world_generator::Kind::Preset(v1::LevelPreset::Amplified as i32)
            }
            Generator::Void => v1::world_generator::Kind::Void(v1::Empty {}),
            Generator::Datapack(id) => v1::world_generator::Kind::Datapack(id),
            Generator::Plugin(name) => v1::world_generator::Kind::Plugin(name),
        };
        v1::CreateWorld {
            name: self.name,
            dimension: dimension as i32,
            seed: self.seed,
            generator: Some(v1::WorldGenerator { kind: Some(kind) }),
            structures: self.structures,
            persist: Some(self.persist),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weather {
    Clear,
    Rain,
    Thunder,
}

impl From<Weather> for v1::Weather {
    fn from(weather: Weather) -> Self {
        weather.to_wire()
    }
}

impl From<Difficulty> for v1::Difficulty {
    fn from(difficulty: Difficulty) -> Self {
        difficulty.to_wire()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuleSetting {
    Flag(bool),
    Number(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameRuleSetting {
    pub rule: GameRule,
    pub value: RuleSetting,
}

impl GameRuleSetting {
    pub const fn new(rule: GameRule, value: bool) -> Self {
        Self {
            rule,
            value: RuleSetting::Flag(value),
        }
    }

    pub const fn number(rule: GameRule, value: i32) -> Self {
        Self {
            rule,
            value: RuleSetting::Number(value),
        }
    }
}

impl From<GameRuleSetting> for v1::SetGameRule {
    fn from(setting: GameRuleSetting) -> Self {
        let rule = setting.rule.to_wire() as i32;
        match setting.value {
            RuleSetting::Flag(value) => Self {
                rule,
                value,
                number: None,
            },
            RuleSetting::Number(number) => Self {
                rule,
                value: false,
                number: Some(number),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Explosion {
    pub position: Position,
    pub power: f32,
    pub breaks_blocks: bool,
}

impl Explosion {
    pub const fn new(position: Position, power: f32, breaks_blocks: bool) -> Self {
        Self {
            position,
            power,
            breaks_blocks,
        }
    }
}

impl From<Explosion> for v1::Explode {
    fn from(explosion: Explosion) -> Self {
        Self {
            position: Some(explosion.position.to_wire()),
            power: explosion.power,
            breaks_blocks: explosion.breaks_blocks,
        }
    }
}

impl From<BlockPos> for v1::BlockPos {
    fn from(pos: BlockPos) -> Self {
        pos.to_wire()
    }
}

impl Weather {
    const fn to_wire(self) -> v1::Weather {
        match self {
            Self::Clear => v1::Weather::Clear,
            Self::Rain => v1::Weather::Rain,
            Self::Thunder => v1::Weather::Thunder,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Difficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    fn from_wire(difficulty: i32) -> Result<Self, Error> {
        match v1::Difficulty::try_from(difficulty) {
            Ok(v1::Difficulty::Peaceful) => Ok(Self::Peaceful),
            Ok(v1::Difficulty::Easy) => Ok(Self::Easy),
            Ok(v1::Difficulty::Normal) => Ok(Self::Normal),
            Ok(v1::Difficulty::Hard) => Ok(Self::Hard),
            Ok(v1::Difficulty::Unspecified) | Err(_) => Err(Error::Malformed(format!(
                "an unknown difficulty {difficulty}"
            ))),
        }
    }

    const fn to_wire(self) -> v1::Difficulty {
        match self {
            Self::Peaceful => v1::Difficulty::Peaceful,
            Self::Easy => v1::Difficulty::Easy,
            Self::Normal => v1::Difficulty::Normal,
            Self::Hard => v1::Difficulty::Hard,
        }
    }
}

macro_rules! game_rules {
    ($($name:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum GameRule {
            $($name),+
        }

        impl GameRule {
            pub const ALL: [Self; 59] = [$(Self::$name),+];

            fn from_wire(rule: i32) -> Result<Self, Error> {
                match v1::GameRule::try_from(rule) {
                    $(Ok(v1::GameRule::$name) => Ok(Self::$name),)+
                    Ok(v1::GameRule::Unspecified) | Err(_) => {
                        Err(Error::Malformed(format!("an unknown game rule {rule}")))
                    }
                }
            }

            const fn to_wire(self) -> v1::GameRule {
                match self {
                    $(Self::$name => v1::GameRule::$name,)+
                }
            }
        }
    };
}

game_rules!(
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
    AdvanceWeather,
    AllowEnteringNetherUsingPortals,
    BlockExplosionDropDecay,
    CommandBlockOutput,
    CommandBlocksWork,
    DrowningDamage,
    ElytraMovementCheck,
    EnderPearlsVanishOnDeath,
    EntityDrops,
    FireDamage,
    FireSpreadRadiusAroundPlayer,
    ForgiveDeadPlayers,
    FreezeDamage,
    GlobalSoundEvents,
    LavaSourceConversion,
    LimitedCrafting,
    LocatorBar,
    LogAdminCommands,
    MaxBlockModifications,
    MaxCommandForks,
    MaxCommandSequenceLength,
    MaxEntityCramming,
    MaxMinecartSpeed,
    MaxSnowAccumulationHeight,
    PlayerMovementCheck,
    PlayersNetherPortalCreativeDelay,
    PlayersNetherPortalDefaultDelay,
    PlayersSleepingPercentage,
    ProjectilesCanBreakBlocks,
    Pvp,
    Raids,
    RandomTickSpeed,
    ReducedDebugInfo,
    RespawnRadius,
    SendCommandFeedback,
    ShowAdvancementMessages,
    SpawnMobs,
    SpawnMonsters,
    SpawnPatrols,
    SpawnPhantoms,
    SpawnWanderingTraders,
    SpawnWardens,
    SpawnerBlocksWork,
    SpectatorsGenerateChunks,
    SpreadVines,
    TntExplodes,
    TntExplosionDropDecay,
    WaterSourceConversion,
);

#[derive(Debug, Clone, PartialEq)]
pub struct WorldState {
    pub name: String,
    pub uuid: Option<Uuid>,
    pub seed: i64,
    pub day_time: i64,
    pub game_time: i64,
    pub raining: bool,
    pub thundering: bool,
    pub difficulty: Difficulty,
    pub spawn: BlockPos,
    pub pvp: bool,
    pub rules: Vec<(GameRule, RuleSetting)>,
    pub key: String,
    pub persist: bool,
}

impl WorldState {
    fn from_wire(state: v1::WorldState) -> Result<Self, Error> {
        Ok(Self {
            uuid: state
                .uuid
                .as_deref()
                .map(|text| parse_uuid(text, "a world"))
                .transpose()?,
            seed: state.seed,
            day_time: state.day_time,
            game_time: state.game_time,
            raining: state.raining,
            thundering: state.thundering,
            difficulty: Difficulty::from_wire(state.difficulty)?,
            spawn: BlockPos::from_wire(state.spawn, "spawn")?,
            pvp: state.pvp,
            persist: state.persist.unwrap_or(true),
            rules: state
                .rules
                .into_iter()
                .map(|rule| {
                    let value = rule
                        .number
                        .map_or(RuleSetting::Flag(rule.value), RuleSetting::Number);
                    Ok((GameRule::from_wire(rule.rule)?, value))
                })
                .collect::<Result<_, Error>>()?,
            name: state.name,
            key: state.key,
        })
    }
}

#[derive(Debug, Clone)]
pub struct World {
    pub entities: Entities,
    pub meta: WorldMetaHandle,
    pub volatile_meta: WorldMetaHandle,
    pub difficulty: WorldDifficultyHandle,
    pub explosion: WorldExplosionHandle,
    pub npcs: Npcs,
    pub game_rule: WorldGameRuleHandle,
    pub particle: WorldParticleHandle,
    pub pvp: WorldPvpHandle,
    pub sound: WorldSoundHandle,
    pub spawn_point: WorldSpawnPointHandle,
    pub storage: WorldStorageHandle,
    pub time: WorldTimeHandle,
    pub weather: WorldWeatherHandle,
    pub border: crate::WorldBorderHandle,
    pub chunks: crate::WorldChunksHandle,
    pub lightning: crate::WorldLightningHandle,
    pub structures: crate::WorldStructuresHandle,
    pub objects: crate::WorldObjectsHandle,
    pub name: Option<String>,
    link: Link,
}

impl World {
    pub(crate) fn new(link: Link) -> Self {
        Self {
            entities: Entities::new(link.clone()),
            meta: WorldMetaHandle::new(false, link.clone()),
            volatile_meta: WorldMetaHandle::new(true, link.clone()),
            difficulty: WorldDifficultyHandle::new(link.clone()),
            explosion: WorldExplosionHandle::new(link.clone()),
            npcs: Npcs::new(link.clone()),
            game_rule: WorldGameRuleHandle::new(link.clone()),
            particle: WorldParticleHandle::new(link.clone()),
            pvp: WorldPvpHandle::new(link.clone()),
            sound: WorldSoundHandle::new(link.clone()),
            spawn_point: WorldSpawnPointHandle::new(link.clone()),
            storage: WorldStorageHandle::new(link.clone()),
            time: WorldTimeHandle::new(link.clone()),
            weather: WorldWeatherHandle::new(link.clone()),
            border: crate::WorldBorderHandle::new(link.clone()),
            chunks: crate::WorldChunksHandle::new(link.clone()),
            lightning: crate::WorldLightningHandle::new(link.clone()),
            structures: crate::WorldStructuresHandle::new(link.clone()),
            objects: crate::WorldObjectsHandle::new(link.clone()),
            name: None,
            link,
        }
    }

    pub fn info(&self) -> crate::WorldInfoHandle {
        crate::WorldInfoHandle::new(self.link.clone())
    }

    pub fn chunk_tickets(&self) -> crate::WorldChunkTicketsHandle {
        crate::WorldChunkTicketsHandle::new(self.link.clone())
    }

    pub fn pdc(&self) -> crate::PdcHandle {
        crate::PdcHandle::of_world(self.link.clone())
    }

    pub async fn ray_trace(
        &self,
        origin: Position,
        direction: Vector,
        options: &crate::RayTraceOptions,
    ) -> Result<crate::RayHit, Error> {
        crate::rays::trace(&self.link, origin, direction, options).await
    }

    pub(crate) fn named(name: String, link: Link) -> Self {
        let link = link.in_world(&name);
        Self {
            name: Some(name),
            ..Self::new(link)
        }
    }

    pub(crate) fn resolved(name: String, link: &Link) -> Self {
        if name == DEFAULT_WORLD {
            Self::new(link.clone())
        } else {
            Self::named(name, link.clone())
        }
    }

    pub fn id(&self) -> &str {
        self.name.as_deref().unwrap_or(DEFAULT_WORLD)
    }

    pub fn by_id(&self, id: impl Into<String>) -> World {
        Self::resolved(id.into(), &self.link)
    }

    pub async fn create(&self, options: WorldOptions) -> Result<World, Error> {
        let created = self
            .link
            .act_for(
                from_plugin::Body::Server(v1::ServerOrder {
                    order: Some(server_order::Order::CreateWorld(options.into_wire())),
                }),
                "a created world",
                |body| match body {
                    answer::Body::WorldCreated(id) => Some(id),
                    _ => None,
                },
            )
            .await?;
        Ok(World::named(created, self.link.clone()))
    }

    pub async fn delete(&self, files: bool) -> Result<(), Error> {
        self.link
            .act(from_plugin::Body::World(v1::WorldOrder {
                order: Some(world_order::Order::DeleteWorld(v1::DeleteWorld { files })),
            }))
            .await
    }

    pub fn set_blocks(&self, blocks: &[(BlockPos, BlockType)]) {
        self.place(
            blocks
                .iter()
                .map(|(pos, kind)| placement(pos, kind, &[]))
                .collect(),
        );
    }

    pub fn set_blocks_with(&self, blocks: &[(BlockPos, BlockType, Properties<'_>)]) {
        self.place(
            blocks
                .iter()
                .map(|(pos, kind, properties)| placement(pos, kind, properties))
                .collect(),
        );
    }

    fn place(&self, placements: Vec<v1::BlockPlacement>) {
        self.link.order(from_plugin::Body::World(v1::WorldOrder {
            order: Some(world_order::Order::SetBlocks(v1::SetBlocks { placements })),
        }));
    }

    pub fn block(&self, pos: BlockPos) -> Block {
        Block::new(pos, self.link.clone())
    }

    pub async fn get_block(&self, pos: BlockPos) -> Result<BlockState, Error> {
        self.block(pos).get_state().await
    }

    pub async fn spawn(&self, kind: EntityType, position: Position) -> Result<Entity, Error> {
        self.created(question::Question::Spawn(v1::Spawn {
            kind: kind.key().to_owned(),
            position: Some(position.to_wire()),
            ..v1::Spawn::default()
        }))
        .await
    }

    pub async fn spawn_falling_block(
        &self,
        block: BlockType,
        position: Position,
        velocity: Vector,
    ) -> Result<Entity, Error> {
        self.created(question::Question::Spawn(v1::Spawn {
            kind: EntityType::FallingBlock.key().to_owned(),
            position: Some(position.to_wire()),
            block: Some(block.key().to_owned()),
            velocity: Some(velocity.to_wire()),
        }))
        .await
    }

    pub async fn drop_item(&self, position: Position, item: ItemStack) -> Result<Entity, Error> {
        self.created(question::Question::DropItem(v1::DropItem {
            position: Some(position.to_wire()),
            item: Some(item.into_wire()),
        }))
        .await
    }

    pub async fn get_state(&self) -> Result<WorldState, Error> {
        let state = self
            .link
            .ask(
                question::Question::World(v1::Empty {}),
                "a world state",
                |body| match body {
                    answer::Body::World(state) => Some(state),
                    _ => None,
                },
            )
            .await?;
        WorldState::from_wire(state)
    }

    pub async fn list(&self) -> Result<Vec<WorldState>, Error> {
        let list = self
            .link
            .ask(
                question::Question::Worlds(v1::Empty {}),
                "the worlds",
                |body| match body {
                    answer::Body::Worlds(list) => Some(list),
                    _ => None,
                },
            )
            .await?;
        list.worlds.into_iter().map(WorldState::from_wire).collect()
    }

    async fn created(&self, question: question::Question) -> Result<Entity, Error> {
        let snapshot = self
            .link
            .ask(question, "a created entity", |body| match body {
                answer::Body::Spawned(snapshot) => Some(snapshot),
                _ => None,
            })
            .await?;
        Entity::from_wire(snapshot, &self.link)
    }
}
