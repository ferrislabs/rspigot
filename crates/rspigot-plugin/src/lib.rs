mod advancements;
mod attribute;
mod block;
mod color;
mod commands;
mod component;
#[doc(hidden)]
pub mod compose;
mod config;
mod connection;
mod contract;
mod custom_inventory;
mod dialog;
mod diff;
mod displays;
mod effect;
mod entity;
mod entity_groups;
mod error;
mod events;
mod extras;
#[rustfmt::skip]
mod generated;
mod generator;
mod inventory;
mod item;
mod item_api;
mod item_meta;
mod location;
mod messaging;
mod meta;
#[rustfmt::skip]
pub mod keys;
mod boss_bar;
mod client_changes;
mod link;
mod listener;
mod living;
mod lookups;
mod npc;
mod objects;
mod payload;
mod pdc;
mod permissions;
mod player;
mod player_extras;
mod rays;
mod recipes;
mod rich;
mod runtime;
mod scheduler;
mod scoreboard;
mod server;
mod target;
mod tasks;
mod text;
mod tile;
mod typed;
mod typed_config;
mod wire;
mod world;
mod world_info;

#[cfg(test)]
mod sdk_chain;

pub use advancements::AdvancementProgress;
pub use attribute::{
    Attribute, AttributeInstance, EntityAttributesHandle, ModifierOperation, ModifierSpec,
};
pub use block::{Block, BlockPos, BlockState};
pub use boss_bar::{BarColor, BarFlag, BarStyle, BossBar, BossBarState, BossBars};
pub use client_changes::{PlayerClientHandle, ResourcePack};
pub use color::Color;
pub use commands::{
    Argument, ArgumentKind, Arguments, ChoiceArgument, CommandArgument, CommandSpec, Context,
    GreedyText, Invocation, Typing,
};
pub use component::ComponentValue;
pub use compose::CommandModule;
pub use config::{Config, ConfigError, ConfigValue};
pub use contract::{
    BlockSnapshot, BookMeta, BoundingBox, ChunkRef, CommandSender, DamageSource, DroppedItem,
    EnchantOffer, HolderRef, Input, InventoryOwner, InventoryRef, InventoryView, LecternData,
    Location, LootContext, MerchantRef, OwnerRef, PluginInfo, RaidRef, ServerLinkEntry,
    ServerLinks, SignData, SpawnerData, Trade, TrialSpawnerData,
};
pub use custom_inventory::{
    CustomInventory, CustomInventoryState, InventoryType, MerchantProgress,
};
pub use dialog::{Dialog, DialogButton, DialogInput};
pub use displays::{
    Billboard, BlockDisplay, DisplayHandle, DisplayProps, DisplaySpec, InteractionBox, ItemDisplay,
    ItemDisplayContext, TextAlignment, TextDisplay, Transformation,
};
pub use effect::Effect;
pub use entity::{DamageOrder, Entities, Entity, EntityState};
pub use entity_groups::{
    EntityAgeHandle, EntityAiHandle, EntityEquipmentHandle, EntityFlagsHandle, EntityLeashHandle,
    EntityNameHandle, EntityOwnerHandle, EntityPassengersHandle, EntityTagsHandle,
    EntityVitalsHandle, EquipmentState, LivingState,
};
pub use error::{ActionError, ActionErrorKind, Error};
pub use events::*;
pub use extras::{
    BedSpawn, Chunk, ChunkState, PlayerBedHandle, PlayerBookHandle, PlayerClock, PlayerClockHandle,
    PlayerCompassHandle, PlayerCooldownHandle, PlayerStatisticsHandle, PlayerTime, SoundCategory,
    StatisticKind, WorldBorderHandle, WorldChunksHandle, WorldLightningHandle,
};
pub use generated::*;
pub use generator::{
    ChunkData, ChunkGenerator, GeneratorSet, GeneratorWorld, MAX_GENERATOR_NAME_LENGTH, Provided,
    is_generator_name, provide,
};
pub use inventory::{ArmorSlot, InventorySlot, InventoryState};
pub use item::{CustomModelData, ItemStack};
pub use item_api::ItemMeta;
pub use item_meta::{
    AttributeModifier, BannerLayer, Equippable, FireworkExplosion, FireworkShape, Fireworks,
    ItemFlag, LodestoneTarget, LodestoneTracker, Operation, PotionContents, PotionEffect, Profile,
    ProfileProperty, Rarity, SlotGroup, Tool, ToolRule, Trim, UseCooldown, WrittenBook,
};
pub use keys::{BlockType, EffectType, Enchantment, EntityType, Material, Particle, Sound};
pub use listener::{Access, HandlerSpec, Listeners, Outcome, Plugin, Priority, Verdict};
pub use living::{ArmorStand, Arrow, DamageState, PickupStatus, PlayerNames, StandPart};
pub use location::PlayerLocationHandle;
pub use lookups::{
    LootRequest, PlaceOptions, PlayerProfile, ServerLootHandle, ServerProfilesHandle,
    ServerRegistriesHandle, StructureMirror, StructureRotation, StructureSize, TreeKind,
    WorldStructuresHandle,
};
pub use messaging::{PlayerMessaging, PluginMessage, ServerMessaging};
pub use meta::{MetaHandle, MetaValue, WorldMetaHandle};
pub use npc::{DEFAULT_SKIN_LAYERS, Npc, NpcPose, NpcSkin, NpcSlot, NpcSpec, NpcState, Npcs};
pub use objects::{
    FireworkHandle, FireworkLaunch, FrameHandle, HangingFace, HangingKind, HangingState,
    MapDecoration, MapHandle, MapMarker, MapView, MerchantHandle, PlayerObjectsHandle,
    VehicleHandle, WorldObjectsHandle,
};
pub use payload::{Ban, BanTerms, Facing, ItemRemoval, ParticleBurst, SlotItem, SoundCue, TabList};
pub use pdc::{NamespacedKey, PdcHandle, PdcValue};
pub use permissions::{PermissionGroup, PlayerPermissionsHandle, ServerPermissionsHandle};
pub use player::{GameMode, Player, PlayerState, Position, Rotation, Vector};
pub use player_extras::{
    PlayerCookieHandle, PlayerCriteriaHandle, PlayerLinksHandle, PlayerViewHandle,
};
pub use rays::{FluidCollisionMode, RayHit, RayTraceOptions};
pub use recipes::{CookingKind, Ingredient, Recipe, RecipeCategory, RecipeInfo, RecipeKind};
pub use rich::{Click, Part, RichMessage};
pub use rspigot_plugin_macros::{Module, Plugin, command, config, listeners, task};
pub use runtime::{run, run_generating, run_with, run_with_generators};
pub use scheduler::{Scheduler, Task, Ticker};
pub use scoreboard::{
    CollisionRule, Criteria, DisplaySlot, Objective, ObjectiveState, RenderType, Score, ScoreEntry,
    Scoreboard, ScoreboardManager, ScoreboardState, Team, TeamColor, TeamState, Visibility,
};
pub use server::{BanEntry, IpBanEntry, ListedPlayer, Server, ServerState};
pub use target::{BlockTarget, Target};
pub use tasks::{TASK_RESOLUTION, TaskClock};
pub use text::{ChatColor, Title};
pub use tile::{
    BeaconState, BlockBannerHandle, BlockBeaconHandle, BlockCommandHandle, BlockData,
    BlockDataHandle, BlockEndGatewayHandle, BlockFurnaceHandle, BlockInventoryHandle,
    BlockJukeboxHandle, BlockLecternHandle, BlockPotHandle, BlockSignHandle, BlockSkullHandle,
    BlockSpawnerHandle, CommandBlockState, FurnaceState, SignContents, SkullOwner, SpawnerState,
};
pub use typed::{
    Cat, Creeper, Profession, Rabbit, RabbitVariant, Sheep, Slime, Villager, Wolf, Zombie,
};
pub use typed_config::{FromConfig, FromValue, load_typed, load_typed_for, read_field};
pub use uuid::Uuid;
pub use world::{
    Difficulty, Dimension, Explosion, GameRule, GameRuleSetting, Generator, Layer, RuleSetting,
    Weather, World, WorldOptions, WorldState,
};
pub use world_info::{
    BorderState, HeightMap, OfflineListing, OfflineRecord, RaidState, ServerConfig,
    TrialConfigState, TrialSpawnerState, WorldChunkTicketsHandle, WorldInfo, WorldInfoHandle,
};

pub mod prelude {
    pub use crate::events::*;
    pub use crate::{
        ActionError, ActionErrorKind, ArmorSlot, Attribute, Block, BlockPos, BlockSnapshot,
        BlockState, BlockTarget, BlockType, ChatColor, Color, CommandSender, Context,
        CustomInventory, CustomInventoryState, CustomModelData, DamageSource, Difficulty, Effect,
        EffectType, Enchantment, Entity, EntityState, EntityType, Error, GameMode, GameRule,
        InventoryOwner, InventoryRef, InventorySlot, InventoryState, InventoryView, ItemStack,
        Listeners, Location, Material, MetaHandle, MetaValue, Module, Particle, Player,
        PlayerState, Plugin, Position, Priority, Rotation, Server, ServerState, Sound, SoundCue,
        Target, Title, Vector, Weather, World, WorldState, command, config, listeners, run,
        run_with, task,
    };
    pub use crate::{
        AttributeModifier, BannerLayer, ComponentValue, Equippable, FireworkExplosion,
        FireworkShape, Fireworks, ItemFlag, ItemMeta, LodestoneTarget, LodestoneTracker, Operation,
        PotionContents, PotionEffect, Profile, ProfileProperty, Rarity, SlotGroup, SlotItem, Tool,
        ToolRule, Trim, UseCooldown, WrittenBook,
    };
    pub use crate::{BarColor, BarFlag, BarStyle, BossBar, BossBars};
    pub use crate::{Click, Part, RichMessage};
    pub use crate::{Config, ConfigValue};
    pub use crate::{CookingKind, Ingredient, Recipe, RecipeCategory, RecipeInfo, RecipeKind};
    pub use crate::{Criteria, DisplaySlot, Objective, Scoreboard, ScoreboardManager, Team};
    pub use crate::{Dialog, DialogButton, DialogInput};
    pub use crate::{Npc, NpcPose, NpcSkin, NpcSlot, NpcSpec, Npcs};
}
