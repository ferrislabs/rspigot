use std::fmt;

use rspigot_data::loot::EquipmentSlotName;
use rspigot_domain::item::ItemStack;
use rspigot_domain::{BlockPos, BlockStateId, EntityId, Vec3};
use rspigot_nbt::Compound;

use super::LootEntity;
use crate::advancements::PlayerAdvancements;
use crate::events::InputState;
use crate::stats::PlayerStats;

#[derive(Debug, Clone, PartialEq)]
pub struct LiveEffect {
    pub effect: &'static str,
    pub amplifier: i32,
    pub duration: i32,
    pub ambient: bool,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerFacts {
    pub gamemode: &'static str,
    pub level: i32,
    pub food_level: i32,
    pub food_saturation: f32,
    pub stats: PlayerStats,
    pub recipes: Vec<&'static str>,
    pub advancements: PlayerAdvancements,
    pub input: InputState,
    pub looking_at: Option<EntityId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LightningFacts {
    pub blocks_set_on_fire: i32,
    pub struck: Vec<EntityId>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LiveEntity {
    pub position: Vec3,
    pub velocity: Vec3,
    pub fall_distance: f64,
    pub on_ground: bool,
    pub crouching: bool,
    pub sprinting: bool,
    pub swimming: bool,
    pub flying: bool,
    pub fall_flying: bool,
    pub in_water: bool,
    pub tick_count: i32,
    pub team: Option<String>,
    pub tags: Vec<String>,
    pub effects: Vec<LiveEffect>,
    pub equipment: Vec<(EquipmentSlotName, ItemStack)>,
    pub vehicle: Option<EntityId>,
    pub passengers: Vec<EntityId>,
    pub target: Option<EntityId>,
    pub on_pos: BlockPos,
    pub movement_pos: BlockPos,
    pub inventory: Vec<(i32, ItemStack)>,
    pub player: Option<PlayerFacts>,
    pub lightning: Option<LightningFacts>,
}

pub trait LootLevel {
    fn dimension(&self) -> &str;
    fn is_loaded(&self, pos: BlockPos) -> bool;
    fn block(&self, pos: BlockPos) -> Option<BlockStateId>;
    fn block_entity(&self, pos: BlockPos) -> Option<Compound>;
    fn biome(&self, pos: BlockPos) -> Option<&'static str>;
    fn structures(&self, pos: BlockPos) -> Vec<String>;
    fn smokey(&self, pos: BlockPos) -> bool;
    fn light(&self, pos: BlockPos) -> i32;
    fn can_see_sky(&self, pos: BlockPos) -> bool;
    fn live(&self, id: EntityId) -> Option<LiveEntity>;
    fn nbt(&self, id: EntityId) -> Option<Compound>;
    fn loot_facts(&self, id: EntityId) -> Option<LootEntity>;

    fn player(&self, id: EntityId) -> Option<PlayerFacts> {
        self.live(id)?.player
    }

    fn looking_at(&self, id: EntityId) -> Option<EntityId> {
        self.player(id)?.looking_at
    }
}

#[derive(Clone, Copy)]
pub struct LevelRef<'a>(pub &'a dyn LootLevel);

impl fmt::Debug for LevelRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LevelRef")
    }
}
