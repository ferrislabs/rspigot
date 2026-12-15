use rspigot_blocks::{BlockId, BlockKind};
use std::borrow::Cow;

use rspigot_items::{
    BrewingFuel, Consumable, ConsumeAnimation, ConsumeEffect, ConsumeMobEffect, EquipmentSlot,
    Food, ItemId, ItemKind, KineticCondition, Tool,
};
use rspigot_nbt::{Compound, Tag};

use crate::BlockStateId;
use crate::damage::DamageType;
use crate::item::ItemStack;

pub struct Key {
    pub name: &'static str,
    pub removed: &'static str,
}

macro_rules! key {
    ($name:literal) => {
        Key {
            name: concat!("minecraft:", $name),
            removed: concat!("!minecraft:", $name),
        }
    };
}

pub const FOOD: Key = key!("food");
pub const CONSUMABLE: Key = key!("consumable");
pub const TOOL: Key = key!("tool");
pub const EQUIPPABLE: Key = key!("equippable");
pub const GLIDER: Key = key!("glider");
pub const DEATH_PROTECTION: Key = key!("death_protection");
pub const USE_COOLDOWN: Key = key!("use_cooldown");
pub const MAX_DAMAGE: Key = key!("max_damage");
pub const UNBREAKABLE: Key = key!("unbreakable");
pub const INSTRUMENT: Key = key!("instrument");
pub const BUNDLE_CONTENTS: Key = key!("bundle_contents");
pub const WEAPON: Key = key!("weapon");
pub const BLOCKS_ATTACKS: Key = key!("blocks_attacks");
pub const USE_REMAINDER: Key = key!("use_remainder");
pub const ENCHANTABLE: Key = key!("enchantable");
pub const REPAIRABLE: Key = key!("repairable");
pub const CAN_BREAK: Key = key!("can_break");
pub const CAN_PLACE_ON: Key = key!("can_place_on");
pub const BLOCK_TRANSFORMER: Key = key!("block_transformer");
pub const BREWING_FUEL: Key = key!("brewing_fuel");
pub const KINETIC_WEAPON: Key = key!("kinetic_weapon");
pub const MOB_VISIBILITY: Key = key!("mob_visibility");

const DEFAULT_CONSUME_SECONDS: f32 = 1.6;
const DEFAULT_EAT_SOUND: &str = "minecraft:entity.generic.eat";
const DEFAULT_MINING_SPEED: f32 = 1.0;
const DEFAULT_DAMAGE_PER_BLOCK: u32 = 1;
const DEFAULT_TELEPORT_DIAMETER: f32 = 16.0;
const TICKS_PER_SECOND: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slot<'a> {
    Set(&'a Tag),
    Removed,
    Inherited,
}

pub fn slot<'a>(stack: &'a ItemStack, key: &Key) -> Slot<'a> {
    if let Some(tag) = stack.components.get(key.name) {
        Slot::Set(tag)
    } else if stack.components.contains_key(key.removed) {
        Slot::Removed
    } else {
        Slot::Inherited
    }
}

fn kind_of(stack: &ItemStack) -> Option<ItemKind> {
    stack.item.kind()
}

fn float(compound: &Compound, key: &str, default: f32) -> f32 {
    compound.get_f64(key).map_or(default, |value| value as f32)
}

pub fn food(stack: &ItemStack) -> Option<Food> {
    match slot(stack, &FOOD) {
        Slot::Set(tag) => {
            let compound = tag.as_compound()?;
            Some(Food {
                nutrition: u32::try_from(compound.get_i32("nutrition")?).ok()?,
                saturation: float(compound, "saturation", 0.0),
                can_always_eat: compound.get_bool("can_always_eat").unwrap_or(false),
            })
        }
        Slot::Removed => None,
        Slot::Inherited => kind_of(stack).and_then(ItemKind::food),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StackMobEffect {
    pub effect: String,
    pub amplifier: u8,
    pub duration: i32,
    pub show_icon: bool,
}

impl From<&ConsumeMobEffect> for StackMobEffect {
    fn from(spec: &ConsumeMobEffect) -> Self {
        Self {
            effect: spec.effect.to_owned(),
            amplifier: spec.amplifier,
            duration: spec.duration,
            show_icon: spec.show_icon,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StackConsumeEffect {
    ApplyEffects {
        effects: Vec<StackMobEffect>,
        probability: f32,
    },
    RemoveEffects(Vec<String>),
    ClearAllEffects,
    TeleportRandomly {
        diameter: f32,
    },
    PlaySound(String),
}

impl From<&ConsumeEffect> for StackConsumeEffect {
    fn from(effect: &ConsumeEffect) -> Self {
        match effect {
            ConsumeEffect::ApplyEffects {
                effects,
                probability,
            } => Self::ApplyEffects {
                effects: effects.iter().map(StackMobEffect::from).collect(),
                probability: *probability,
            },
            ConsumeEffect::RemoveEffects(names) => {
                Self::RemoveEffects(names.iter().map(|name| (*name).to_owned()).collect())
            }
            ConsumeEffect::ClearAllEffects => Self::ClearAllEffects,
            ConsumeEffect::TeleportRandomly { diameter } => Self::TeleportRandomly {
                diameter: *diameter,
            },
            ConsumeEffect::PlaySound(sound) => Self::PlaySound((*sound).to_owned()),
        }
    }
}

fn parse_mob_effect(tag: &Tag) -> Option<StackMobEffect> {
    let compound = tag.as_compound()?;
    let particles = compound.get_bool("show_particles").unwrap_or(true);
    Some(StackMobEffect {
        effect: compound.get_str("id")?.to_owned(),
        amplifier: u8::try_from(compound.get_i32("amplifier").unwrap_or(0)).ok()?,
        duration: compound.get_i32("duration").unwrap_or(600),
        show_icon: compound.get_bool("show_icon").unwrap_or(particles),
    })
}

fn names_of(tag: &Tag) -> Vec<String> {
    match tag {
        Tag::String(name) => vec![name.clone()],
        Tag::List(entries) => entries
            .iter()
            .filter_map(|entry| entry.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_consume_effect(tag: &Tag) -> Option<StackConsumeEffect> {
    let compound = tag.as_compound()?;
    let name = compound.get_str("type")?;
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    Some(match name {
        "apply_effects" => StackConsumeEffect::ApplyEffects {
            effects: compound
                .get_list("effects")?
                .iter()
                .filter_map(parse_mob_effect)
                .collect(),
            probability: float(compound, "probability", 1.0),
        },
        "remove_effects" => StackConsumeEffect::RemoveEffects(names_of(compound.get("effects")?)),
        "clear_all_effects" => StackConsumeEffect::ClearAllEffects,
        "teleport_randomly" => StackConsumeEffect::TeleportRandomly {
            diameter: float(compound, "diameter", DEFAULT_TELEPORT_DIAMETER),
        },
        "play_sound" => StackConsumeEffect::PlaySound(compound.get_str("sound")?.to_owned()),
        _ => return None,
    })
}

fn parse_consume_effects(compound: &Compound, key: &str) -> Vec<StackConsumeEffect> {
    compound
        .get_list(key)
        .map(|list| list.iter().filter_map(parse_consume_effect).collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub struct StackConsumable {
    pub consume_seconds: f32,
    pub animation: ConsumeAnimation,
    pub sound: String,
    pub has_consume_particles: bool,
    pub on_consume_effects: Vec<StackConsumeEffect>,
}

impl StackConsumable {
    pub fn consume_ticks(&self) -> u64 {
        (self.consume_seconds * TICKS_PER_SECOND) as u64
    }
}

impl From<&Consumable> for StackConsumable {
    fn from(consumable: &Consumable) -> Self {
        Self {
            consume_seconds: consumable.consume_seconds,
            animation: consumable.animation,
            sound: consumable.sound.to_owned(),
            has_consume_particles: consumable.has_consume_particles,
            on_consume_effects: consumable
                .on_consume_effects
                .iter()
                .map(StackConsumeEffect::from)
                .collect(),
        }
    }
}

pub fn consumable(stack: &ItemStack) -> Option<StackConsumable> {
    match slot(stack, &CONSUMABLE) {
        Slot::Set(tag) => {
            let compound = tag.as_compound()?;
            Some(StackConsumable {
                consume_seconds: float(compound, "consume_seconds", DEFAULT_CONSUME_SECONDS),
                animation: match compound.get_str("animation") {
                    Some("drink" | "minecraft:drink") => ConsumeAnimation::Drink,
                    _ => ConsumeAnimation::Eat,
                },
                sound: compound
                    .get_str("sound")
                    .unwrap_or(DEFAULT_EAT_SOUND)
                    .to_owned(),
                has_consume_particles: compound.get_bool("has_consume_particles").unwrap_or(true),
                on_consume_effects: parse_consume_effects(compound, "on_consume_effects"),
            })
        }
        Slot::Removed => None,
        Slot::Inherited => kind_of(stack)
            .and_then(ItemKind::consumable)
            .map(|consumable| StackConsumable::from(&consumable)),
    }
}

#[derive(Debug, Clone, PartialEq)]
enum StackBlocks {
    Tag(&'static [u32]),
    Direct(Vec<BlockId>),
}

impl StackBlocks {
    fn parse(tag: &Tag) -> Self {
        if let Tag::String(name) = tag
            && let Some(tag_name) = name.strip_prefix('#')
        {
            let qualified = if tag_name.contains(':') {
                tag_name.to_owned()
            } else {
                format!("minecraft:{tag_name}")
            };
            return Self::Tag(
                rspigot_data::tags::tag("minecraft:block", &qualified).unwrap_or(&[]),
            );
        }
        Self::Direct(
            names_of(tag)
                .iter()
                .filter_map(|name| BlockKind::from_name(name))
                .map(BlockKind::id)
                .collect(),
        )
    }

    fn contains(&self, block: BlockId) -> bool {
        match self {
            Self::Tag(ids) => ids.binary_search(&u32::from(block.0)).is_ok(),
            Self::Direct(ids) => ids.contains(&block),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StackToolRule {
    blocks: StackBlocks,
    speed: Option<f32>,
    correct_for_drops: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StackTool {
    rules: Vec<StackToolRule>,
    default_mining_speed: f32,
    damage_per_block: u32,
    can_destroy_blocks_in_creative: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EffectiveTool {
    Item(Tool),
    Stack(StackTool),
}

impl EffectiveTool {
    pub fn mining_speed(&self, block: BlockId) -> f32 {
        match self {
            Self::Item(tool) => tool.mining_speed(block),
            Self::Stack(tool) => tool
                .rules
                .iter()
                .find_map(|rule| rule.speed.filter(|_| rule.blocks.contains(block)))
                .unwrap_or(tool.default_mining_speed),
        }
    }

    pub fn is_correct_for_drops(&self, block: BlockId) -> bool {
        match self {
            Self::Item(tool) => tool.is_correct_for_drops(block),
            Self::Stack(tool) => tool
                .rules
                .iter()
                .find_map(|rule| {
                    rule.correct_for_drops
                        .filter(|_| rule.blocks.contains(block))
                })
                .unwrap_or(false),
        }
    }

    pub fn damage_per_block(&self) -> u32 {
        match self {
            Self::Item(tool) => tool.damage_per_block,
            Self::Stack(tool) => tool.damage_per_block,
        }
    }

    pub fn can_destroy_blocks_in_creative(&self) -> bool {
        match self {
            Self::Item(tool) => tool.can_destroy_blocks_in_creative,
            Self::Stack(tool) => tool.can_destroy_blocks_in_creative,
        }
    }
}

fn parse_tool(compound: &Compound) -> StackTool {
    let rules = compound
        .get_list("rules")
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .filter_map(|rule| {
            Some(StackToolRule {
                blocks: StackBlocks::parse(rule.get("blocks")?),
                speed: rule.get_f64("speed").map(|speed| speed as f32),
                correct_for_drops: rule.get_bool("correct_for_drops"),
            })
        })
        .collect();
    StackTool {
        rules,
        default_mining_speed: float(compound, "default_mining_speed", DEFAULT_MINING_SPEED),
        damage_per_block: compound
            .get_i32("damage_per_block")
            .and_then(|amount| u32::try_from(amount).ok())
            .unwrap_or(DEFAULT_DAMAGE_PER_BLOCK),
        can_destroy_blocks_in_creative: compound
            .get_bool("can_destroy_blocks_in_creative")
            .unwrap_or(true),
    }
}

pub fn tool(stack: &ItemStack) -> Option<EffectiveTool> {
    match slot(stack, &TOOL) {
        Slot::Set(tag) => Some(EffectiveTool::Stack(parse_tool(tag.as_compound()?))),
        Slot::Removed => None,
        Slot::Inherited => kind_of(stack)
            .and_then(ItemKind::tool)
            .map(EffectiveTool::Item),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Equippable<'a> {
    pub slot: EquipmentSlot,
    pub swappable: bool,
    pub equip_sound: &'a str,
    pub equip_on_interact: bool,
}

fn slot_named(name: &str) -> Option<EquipmentSlot> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    [
        EquipmentSlot::Mainhand,
        EquipmentSlot::Offhand,
        EquipmentSlot::Feet,
        EquipmentSlot::Legs,
        EquipmentSlot::Chest,
        EquipmentSlot::Head,
        EquipmentSlot::Body,
        EquipmentSlot::Saddle,
    ]
    .into_iter()
    .find(|slot| slot.name() == name)
}

pub fn equippable(stack: &ItemStack) -> Option<Equippable<'_>> {
    match slot(stack, &EQUIPPABLE) {
        Slot::Set(tag) => {
            let compound = tag.as_compound()?;
            Some(Equippable {
                slot: slot_named(compound.get_str("slot")?)?,
                swappable: compound.get_bool("swappable").unwrap_or(true),
                equip_sound: compound
                    .get_str("equip_sound")
                    .unwrap_or("minecraft:item.armor.equip_generic"),
                equip_on_interact: compound.get_bool("equip_on_interact").unwrap_or(false),
            })
        }
        Slot::Removed => None,
        Slot::Inherited => {
            let kind = kind_of(stack)?;
            Some(Equippable {
                slot: kind.equippable()?,
                swappable: kind.equippable_swappable(),
                equip_sound: kind.equip_sound(),
                equip_on_interact: false,
            })
        }
    }
}

pub fn is_glider(stack: &ItemStack) -> bool {
    match slot(stack, &GLIDER) {
        Slot::Set(_) => true,
        Slot::Removed => false,
        Slot::Inherited => kind_of(stack).is_some_and(ItemKind::is_glider),
    }
}

pub fn death_effects(stack: &ItemStack) -> Option<Vec<StackConsumeEffect>> {
    match slot(stack, &DEATH_PROTECTION) {
        Slot::Set(tag) => Some(parse_consume_effects(tag.as_compound()?, "death_effects")),
        Slot::Removed => None,
        Slot::Inherited => kind_of(stack)
            .and_then(ItemKind::death_effects)
            .map(|effects| effects.iter().map(StackConsumeEffect::from).collect()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UseCooldown<'a> {
    pub seconds: f32,
    pub group: &'a str,
}

impl UseCooldown<'_> {
    pub fn ticks(&self) -> i32 {
        (self.seconds * TICKS_PER_SECOND) as i32
    }
}

pub fn use_cooldown(stack: &ItemStack) -> Option<UseCooldown<'_>> {
    match slot(stack, &USE_COOLDOWN) {
        Slot::Set(tag) => {
            let compound = tag.as_compound()?;
            let seconds = float(compound, "seconds", 0.0);
            (seconds > 0.0).then(|| UseCooldown {
                seconds,
                group: compound
                    .get_str("cooldown_group")
                    .or_else(|| kind_of(stack).map(ItemKind::name))
                    .unwrap_or(""),
            })
        }
        Slot::Removed => None,
        Slot::Inherited => {
            let kind = kind_of(stack)?;
            Some(UseCooldown {
                seconds: kind.use_cooldown_seconds()?,
                group: kind.name(),
            })
        }
    }
}

pub fn cooldown_group(stack: &ItemStack) -> Option<&str> {
    use_cooldown(stack)
        .map(|cooldown| cooldown.group)
        .or_else(|| kind_of(stack).map(ItemKind::name))
}

fn property_matches(wanted: &Tag, actual: &str) -> bool {
    match wanted {
        Tag::String(text) => text == actual,
        Tag::Compound(range) => {
            let above = |bound: Option<&str>| {
                bound.is_none_or(|bound| compare(actual, bound) != std::cmp::Ordering::Less)
            };
            let below = |bound: Option<&str>| {
                bound.is_none_or(|bound| compare(actual, bound) != std::cmp::Ordering::Greater)
            };
            above(range.get_str("min")) && below(range.get_str("max"))
        }
        other => other
            .as_i64()
            .is_some_and(|flag| (flag != 0).to_string() == actual),
    }
}

fn compare(left: &str, right: &str) -> std::cmp::Ordering {
    match (left.parse::<i64>(), right.parse::<i64>()) {
        (Ok(left), Ok(right)) => left.cmp(&right),
        _ => left.cmp(right),
    }
}

fn block_predicate_matches(entry: &Compound, state: BlockStateId) -> bool {
    let Some(kind) = state.kind() else {
        return false;
    };
    if entry.contains_key("nbt") {
        return false;
    }
    let block_ok = entry
        .get("blocks")
        .is_none_or(|blocks| StackBlocks::parse(blocks).contains(kind.id()));
    let state_ok = entry.get_compound("state").is_none_or(|wanted| {
        wanted.iter().all(|(name, value)| {
            state
                .property(name)
                .is_some_and(|actual| property_matches(value, actual))
        })
    });
    block_ok && state_ok
}

pub fn adventure_allows(stack: &ItemStack, key: &Key, state: BlockStateId) -> bool {
    match slot(stack, key) {
        Slot::Set(Tag::List(entries)) => entries
            .iter()
            .filter_map(Tag::as_compound)
            .any(|entry| block_predicate_matches(entry, state)),
        Slot::Set(Tag::Compound(entry)) => block_predicate_matches(entry, state),
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Instrument {
    pub sound: String,
    pub use_seconds: f32,
    pub range: f32,
}

const GOAT_HORN: &str = "minecraft:goat_horn";
const DEFAULT_HORN: &str = "minecraft:ponder_goat_horn";
const HORN_SECONDS: f32 = 7.0;
const HORN_RANGE: f32 = 256.0;
const GOAT_HORNS: [(&str, &str); 8] = [
    (
        "minecraft:ponder_goat_horn",
        "minecraft:item.goat_horn.sound.0",
    ),
    (
        "minecraft:sing_goat_horn",
        "minecraft:item.goat_horn.sound.1",
    ),
    (
        "minecraft:seek_goat_horn",
        "minecraft:item.goat_horn.sound.2",
    ),
    (
        "minecraft:feel_goat_horn",
        "minecraft:item.goat_horn.sound.3",
    ),
    (
        "minecraft:admire_goat_horn",
        "minecraft:item.goat_horn.sound.4",
    ),
    (
        "minecraft:call_goat_horn",
        "minecraft:item.goat_horn.sound.5",
    ),
    (
        "minecraft:yearn_goat_horn",
        "minecraft:item.goat_horn.sound.6",
    ),
    (
        "minecraft:dream_goat_horn",
        "minecraft:item.goat_horn.sound.7",
    ),
];

fn horn(id: &str) -> Option<Instrument> {
    GOAT_HORNS
        .iter()
        .find(|(name, _)| *name == id)
        .map(|(_, sound)| Instrument {
            sound: (*sound).to_owned(),
            use_seconds: HORN_SECONDS,
            range: HORN_RANGE,
        })
}

pub fn instrument(stack: &ItemStack) -> Option<Instrument> {
    match slot(stack, &INSTRUMENT) {
        Slot::Set(Tag::String(id)) => horn(id),
        Slot::Set(Tag::Compound(inline)) => Some(Instrument {
            sound: inline.get_str("sound_event")?.to_owned(),
            use_seconds: float(inline, "use_duration", HORN_SECONDS),
            range: float(inline, "range", HORN_RANGE),
        }),
        Slot::Set(_) | Slot::Removed => None,
        Slot::Inherited => (kind_of(stack)?.name() == GOAT_HORN)
            .then(|| horn(DEFAULT_HORN))
            .flatten(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weapon {
    pub item_damage_per_attack: u32,
    pub disable_blocking_seconds: f32,
}

const AXE_DISABLE_SECONDS: f32 = 5.0;

pub fn weapon(stack: &ItemStack) -> Option<Weapon> {
    match slot(stack, &WEAPON) {
        Slot::Set(tag) => {
            let compound = tag.as_compound()?;
            Some(Weapon {
                item_damage_per_attack: compound
                    .get_i32("item_damage_per_attack")
                    .and_then(|amount| u32::try_from(amount).ok())
                    .unwrap_or(1),
                disable_blocking_seconds: float(compound, "disable_blocking_for_seconds", 0.0),
            })
        }
        Slot::Removed => None,
        Slot::Inherited => {
            let kind = kind_of(stack)?;
            Some(Weapon {
                item_damage_per_attack: kind.weapon_damage()?,
                disable_blocking_seconds: if kind.name().ends_with("_axe") {
                    AXE_DISABLE_SECONDS
                } else {
                    0.0
                },
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DamageFilter {
    Tag(String),
    Types(Vec<String>),
}

impl DamageFilter {
    fn read(tag: &Tag) -> Option<Self> {
        match tag {
            Tag::String(name) => Some(match name.strip_prefix('#') {
                Some(tag) => Self::Tag(tag.to_owned()),
                None => Self::Types(vec![name.clone()]),
            }),
            Tag::List(names) => Some(Self::Types(
                names
                    .iter()
                    .filter_map(|name| match name {
                        Tag::String(name) => Some(name.clone()),
                        _ => None,
                    })
                    .collect(),
            )),
            _ => None,
        }
    }

    fn contains(&self, kind: DamageType) -> bool {
        match self {
            Self::Tag(tag) => kind.in_tag(tag),
            Self::Types(names) => names.iter().any(|name| name == kind.name()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DamageReduction {
    pub horizontal_angle: f32,
    pub types: Option<DamageFilter>,
    pub base: f32,
    pub factor: f32,
}

impl DamageReduction {
    pub fn resolve(&self, kind: DamageType, amount: f32, angle: f64) -> f32 {
        if angle > f64::from(DEGREES_TO_RADIANS * self.horizontal_angle) {
            return 0.0;
        }
        if self
            .types
            .as_ref()
            .is_some_and(|filter| !filter.contains(kind))
        {
            return 0.0;
        }
        (self.base + self.factor * amount).clamp(0.0, amount)
    }

    fn default_front() -> Self {
        Self {
            horizontal_angle: DEFAULT_BLOCKING_ANGLE,
            types: None,
            base: 0.0,
            factor: 1.0,
        }
    }

    fn read(compound: &Compound) -> Self {
        Self {
            horizontal_angle: float(
                compound,
                "horizontal_blocking_angle",
                DEFAULT_BLOCKING_ANGLE,
            ),
            types: compound.get("type").and_then(DamageFilter::read),
            base: float(compound, "base", 0.0),
            factor: float(compound, "factor", 1.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlocksAttacks {
    pub block_delay_ticks: u64,
    pub disable_cooldown_scale: f32,
    pub reductions: Vec<DamageReduction>,
    pub block_sound: Option<String>,
    pub disabled_sound: Option<String>,
    pub damage_threshold: f32,
    pub damage_base: f32,
    pub damage_factor: f32,
    pub bypassed_by: Option<String>,
}

impl BlocksAttacks {
    pub fn blocked_amount(&self, kind: DamageType, amount: f32, angle: f64) -> f32 {
        let total: f32 = self
            .reductions
            .iter()
            .map(|reduction| reduction.resolve(kind, amount, angle))
            .sum();
        total.clamp(0.0, amount)
    }

    pub fn item_damage(&self, blocked: f32) -> i32 {
        if blocked < self.damage_threshold {
            0
        } else {
            (self.damage_base + self.damage_factor * blocked).floor() as i32
        }
    }

    pub fn disable_ticks(&self, seconds: f32) -> i32 {
        let scaled = seconds * self.disable_cooldown_scale;
        if scaled > 0.0 {
            (scaled * TICKS_PER_SECOND).round() as i32
        } else {
            0
        }
    }
}

const SHIELD_BLOCK_SOUND: &str = "minecraft:item.shield.block";
const SHIELD_BREAK_SOUND: &str = "minecraft:item.shield.break";
const SHIELD_BYPASSED_BY: &str = "minecraft:bypasses_shield";
const DEFAULT_BLOCKING_ANGLE: f32 = 90.0;
const DEGREES_TO_RADIANS: f32 = 0.017_453_292;

pub fn blocks_attacks(stack: &ItemStack) -> Option<BlocksAttacks> {
    match slot(stack, &BLOCKS_ATTACKS) {
        Slot::Set(tag) => {
            let compound = tag.as_compound()?;
            let damage = compound.get_compound("item_damage");
            let read = |key: &str, default: f32| damage.map_or(default, |d| float(d, key, default));
            let reductions = match compound.get_list("damage_reductions") {
                Some(list) => list
                    .iter()
                    .filter_map(Tag::as_compound)
                    .map(DamageReduction::read)
                    .collect(),
                None => vec![DamageReduction::default_front()],
            };
            Some(BlocksAttacks {
                block_delay_ticks: (float(compound, "block_delay_seconds", 0.0) * TICKS_PER_SECOND)
                    .round() as u64,
                disable_cooldown_scale: float(compound, "disable_cooldown_scale", 1.0),
                reductions,
                block_sound: compound.get_str("block_sound").map(str::to_owned),
                disabled_sound: compound.get_str("disabled_sound").map(str::to_owned),
                damage_threshold: read("threshold", 1.0),
                damage_base: read("base", 0.0),
                damage_factor: read("factor", 1.0),
                bypassed_by: compound
                    .get_str("bypassed_by")
                    .map(|name| name.trim_start_matches('#').to_owned()),
            })
        }
        Slot::Removed => None,
        Slot::Inherited => (kind_of(stack) == Some(ItemKind::Shield)).then(|| BlocksAttacks {
            block_delay_ticks: 5,
            disable_cooldown_scale: 1.0,
            reductions: vec![DamageReduction::default_front()],
            block_sound: Some(SHIELD_BLOCK_SOUND.to_owned()),
            disabled_sound: Some(SHIELD_BREAK_SOUND.to_owned()),
            damage_threshold: 3.0,
            damage_base: 1.0,
            damage_factor: 1.0,
            bypassed_by: Some(SHIELD_BYPASSED_BY.to_owned()),
        }),
    }
}

pub fn use_remainder(stack: &ItemStack) -> Option<ItemId> {
    match slot(stack, &USE_REMAINDER) {
        Slot::Set(tag) => {
            let name = match tag {
                Tag::String(name) => name.as_str(),
                other => other.as_compound()?.get_str("id")?,
            };
            ItemKind::from_name(name).map(ItemKind::id)
        }
        Slot::Removed => None,
        Slot::Inherited => kind_of(stack).and_then(ItemKind::use_remainder),
    }
}

pub fn enchantable(stack: &ItemStack) -> Option<u32> {
    match slot(stack, &ENCHANTABLE) {
        Slot::Set(tag) => u32::try_from(tag.as_compound()?.get_i32("value")?).ok(),
        Slot::Removed => None,
        Slot::Inherited => kind_of(stack).and_then(ItemKind::enchantable),
    }
}

pub fn repairs_with(stack: &ItemStack, material: ItemId) -> bool {
    match slot(stack, &REPAIRABLE) {
        Slot::Set(tag) => tag
            .as_compound()
            .and_then(|compound| compound.get("items"))
            .is_some_and(|items| item_set_contains(items, material)),
        Slot::Removed => false,
        Slot::Inherited => kind_of(stack)
            .and_then(ItemKind::repairable)
            .is_some_and(|set| set.contains(material)),
    }
}

fn item_set_contains(set: &Tag, item: ItemId) -> bool {
    if let Tag::String(name) = set
        && let Some(tag_name) = name.strip_prefix('#')
    {
        let qualified = if tag_name.contains(':') {
            tag_name.to_owned()
        } else {
            format!("minecraft:{tag_name}")
        };
        return rspigot_data::tags::tag("minecraft:item", &qualified)
            .is_some_and(|ids| ids.binary_search(&u32::from(item.0)).is_ok());
    }
    names_of(set)
        .iter()
        .any(|name| ItemKind::from_name(name).is_some_and(|kind| kind.id() == item))
}

pub fn durability(stack: &ItemStack) -> Option<i32> {
    durability_of(stack.item, &stack.components)
}

pub fn durability_of(item: ItemId, components: &Compound) -> Option<i32> {
    if let Some(tag) = components.get(MAX_DAMAGE.name) {
        return tag.as_i64().and_then(|max| i32::try_from(max).ok());
    }
    if components.contains_key(MAX_DAMAGE.removed) {
        return None;
    }
    item.kind()
        .and_then(ItemKind::max_damage)
        .and_then(|max| i32::try_from(max).ok())
}

pub fn max_damage(stack: &ItemStack) -> Option<i32> {
    if matches!(slot(stack, &UNBREAKABLE), Slot::Set(_)) {
        return None;
    }
    durability(stack)
}

pub fn block_transformer(stack: &ItemStack) -> Option<Cow<'_, str>> {
    match slot(stack, &BLOCK_TRANSFORMER) {
        Slot::Set(tag) => tag.as_str().map(Cow::Borrowed),
        Slot::Removed => None,
        Slot::Inherited => kind_of(stack)
            .and_then(ItemKind::block_transformer)
            .map(Cow::Borrowed),
    }
}

const DEFAULT_BREWING_USES: i32 = 20;
const DEFAULT_BREWING_SPEED: f32 = 1.0;
const BREWING_USES_DEFAULT: &str = "minecraft:brewing/uses_default";
const BREWING_SPEED_DEFAULT: &str = "minecraft:brewing/speed_default";

fn resolved_int(tag: &Tag) -> Option<i32> {
    match tag.as_str() {
        Some(BREWING_USES_DEFAULT) => Some(DEFAULT_BREWING_USES),
        Some(_) => None,
        None => i32::try_from(tag.as_i64()?).ok(),
    }
}

fn resolved_float(tag: &Tag) -> Option<f32> {
    match tag.as_str() {
        Some(BREWING_SPEED_DEFAULT) => Some(DEFAULT_BREWING_SPEED),
        Some(_) => None,
        None => tag.as_f64().map(|value| value as f32),
    }
}

pub fn brewing_fuel(stack: &ItemStack) -> Option<BrewingFuel> {
    match slot(stack, &BREWING_FUEL) {
        Slot::Set(tag) => {
            let compound = tag.as_compound()?;
            Some(BrewingFuel {
                uses: compound
                    .get("uses")
                    .and_then(resolved_int)
                    .unwrap_or(DEFAULT_BREWING_USES),
                speed: compound
                    .get("speed_multiplier")
                    .and_then(resolved_float)
                    .unwrap_or(DEFAULT_BREWING_SPEED),
            })
        }
        Slot::Removed => None,
        Slot::Inherited => kind_of(stack).and_then(ItemKind::brewing_fuel),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StackKineticWeapon<'a> {
    pub contact_cooldown_ticks: i32,
    pub delay_ticks: i32,
    pub damage_multiplier: f32,
    pub forward_movement: f32,
    pub damage: Option<KineticCondition>,
    pub knockback: Option<KineticCondition>,
    pub dismount: Option<KineticCondition>,
    pub sound: Option<&'a str>,
    pub hit_sound: Option<&'a str>,
}

fn kinetic_condition(compound: &Compound, key: &str) -> Option<KineticCondition> {
    let condition = compound.get_compound(key)?;
    Some(KineticCondition {
        max_duration_ticks: condition.get_i32("max_duration_ticks")?,
        min_speed: condition.get_f64("min_speed").unwrap_or(0.0),
        min_relative_speed: condition.get_f64("min_relative_speed").unwrap_or(0.0),
    })
}

pub fn kinetic_weapon(stack: &ItemStack) -> Option<StackKineticWeapon<'_>> {
    match slot(stack, &KINETIC_WEAPON) {
        Slot::Set(tag) => {
            let compound = tag.as_compound()?;
            Some(StackKineticWeapon {
                contact_cooldown_ticks: compound.get_i32("contact_cooldown_ticks").unwrap_or(10),
                delay_ticks: compound.get_i32("delay_ticks").unwrap_or(0),
                damage_multiplier: float(compound, "damage_multiplier", 1.0),
                forward_movement: float(compound, "forward_movement", 0.0),
                damage: kinetic_condition(compound, "damage_conditions"),
                knockback: kinetic_condition(compound, "knockback_conditions"),
                dismount: kinetic_condition(compound, "dismount_conditions"),
                sound: compound.get_str("sound"),
                hit_sound: compound.get_str("hit_sound"),
            })
        }
        Slot::Removed => None,
        Slot::Inherited => {
            let weapon = kind_of(stack)?.kinetic_weapon()?;
            Some(StackKineticWeapon {
                contact_cooldown_ticks: weapon.contact_cooldown_ticks,
                delay_ticks: weapon.delay_ticks,
                damage_multiplier: weapon.damage_multiplier,
                forward_movement: weapon.forward_movement,
                damage: weapon.damage,
                knockback: weapon.knockback,
                dismount: weapon.dismount,
                sound: weapon.sound,
                hit_sound: weapon.hit_sound,
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum EntityTypes {
    Ids(Vec<String>),
    Tag(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct StackVisibility {
    pub targets: EntityTypes,
    pub visibility: f32,
}

fn entity_types(tag: &Tag) -> Option<EntityTypes> {
    if let Some(name) = tag.as_str() {
        return Some(match name.strip_prefix('#') {
            Some(tag) => EntityTypes::Tag(tag.to_owned()),
            None => EntityTypes::Ids(vec![name.to_owned()]),
        });
    }
    let ids = tag
        .as_list()?
        .iter()
        .map(|entry| entry.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    Some(EntityTypes::Ids(ids))
}

pub fn mob_visibility(stack: &ItemStack) -> Option<StackVisibility> {
    match slot(stack, &MOB_VISIBILITY) {
        Slot::Set(tag) => {
            let compound = tag.as_compound()?;
            Some(StackVisibility {
                targets: entity_types(compound.get("targeting_entity_types")?)?,
                visibility: compound.get_f64("visibility")? as f32,
            })
        }
        Slot::Removed => None,
        Slot::Inherited => {
            let found = kind_of(stack)?.mob_visibility()?;
            let targets = match found.tag {
                Some(tag) => EntityTypes::Tag(tag.to_owned()),
                None => EntityTypes::Ids(found.targets.iter().map(|id| (*id).to_owned()).collect()),
            };
            Some(StackVisibility {
                targets,
                visibility: found.visibility,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use super::*;

    fn stack(kind: ItemKind) -> ItemStack {
        ItemStack::new(kind.id(), NonZeroU8::MIN)
    }

    #[test]
    fn a_stack_without_overrides_inherits_the_item_defaults() {
        let apple = stack(ItemKind::Apple);
        assert_eq!(food(&apple), ItemKind::Apple.food());
        assert!(consumable(&apple).is_some());
        assert!(is_glider(&stack(ItemKind::Elytra)));
        assert_eq!(
            max_damage(&stack(ItemKind::DiamondPickaxe)),
            ItemKind::DiamondPickaxe.max_damage().map(|max| max as i32)
        );
    }

    #[test]
    fn a_food_component_on_the_stack_wins_over_the_item() {
        let mut stick = stack(ItemKind::Stick);
        assert!(food(&stick).is_none());
        stick.components.insert(
            FOOD.name,
            Compound::new()
                .with("nutrition", 6)
                .with("saturation", 2.0f32)
                .with("can_always_eat", true),
        );
        let eaten = food(&stick).unwrap();
        assert_eq!(eaten.nutrition, 6);
        assert!(eaten.can_always_eat);
    }

    #[test]
    fn a_removed_component_hides_the_item_default() {
        let mut apple = stack(ItemKind::Apple);
        apple.components.insert(FOOD.removed, Compound::new());
        apple.components.insert(CONSUMABLE.removed, Compound::new());
        assert!(food(&apple).is_none());
        assert!(consumable(&apple).is_none());
        let mut elytra = stack(ItemKind::Elytra);
        elytra.components.insert(GLIDER.removed, Compound::new());
        assert!(!is_glider(&elytra));
        let mut totem = stack(ItemKind::TotemOfUndying);
        assert!(death_effects(&totem).is_some());
        totem
            .components
            .insert(DEATH_PROTECTION.removed, Compound::new());
        assert!(death_effects(&totem).is_none());
    }

    #[test]
    fn a_glider_or_death_protection_component_makes_any_item_one() {
        let mut stick = stack(ItemKind::Stick);
        assert!(!is_glider(&stick));
        stick.components.insert(GLIDER.name, Compound::new());
        assert!(is_glider(&stick));
        stick.components.insert(
            DEATH_PROTECTION.name,
            Compound::new().with(
                "death_effects",
                Tag::List(vec![Tag::Compound(
                    Compound::new().with("type", "minecraft:clear_all_effects"),
                )]),
            ),
        );
        assert_eq!(
            death_effects(&stick),
            Some(vec![StackConsumeEffect::ClearAllEffects])
        );
    }

    #[test]
    fn the_consumable_component_sets_time_and_effects() {
        let mut stick = stack(ItemKind::Stick);
        stick.components.insert(
            CONSUMABLE.name,
            Compound::new()
                .with("consume_seconds", 0.5f32)
                .with("animation", "drink"),
        );
        let found = consumable(&stick).unwrap();
        assert_eq!(found.consume_ticks(), 10);
        assert_eq!(found.animation, ConsumeAnimation::Drink);
    }

    #[test]
    fn the_tool_component_replaces_the_item_tool() {
        let mut stick = stack(ItemKind::Stick);
        assert!(tool(&stick).is_none());
        let rule = Compound::new()
            .with("blocks", "#minecraft:mineable/pickaxe")
            .with("speed", 9.0f32)
            .with("correct_for_drops", true);
        stick.components.insert(
            TOOL.name,
            Compound::new()
                .with("rules", Tag::List(vec![Tag::Compound(rule)]))
                .with("damage_per_block", 2),
        );
        let found = tool(&stick).unwrap();
        let stone = BlockKind::from_name("stone").unwrap().id();
        let dirt = BlockKind::from_name("dirt").unwrap().id();
        assert_eq!(found.mining_speed(stone), 9.0);
        assert_eq!(found.mining_speed(dirt), 1.0);
        assert!(found.is_correct_for_drops(stone));
        assert_eq!(found.damage_per_block(), 2);
        let mut pickaxe = stack(ItemKind::DiamondPickaxe);
        pickaxe.components.insert(TOOL.removed, Compound::new());
        assert!(tool(&pickaxe).is_none());
    }

    #[test]
    fn equippable_swappable_and_slot_come_from_the_stack_first() {
        let helmet = stack(ItemKind::DiamondHelmet);
        let found = equippable(&helmet).unwrap();
        assert_eq!(found.slot, EquipmentSlot::Head);
        assert!(found.swappable);
        assert!(
            !equippable(&stack(ItemKind::CarvedPumpkin))
                .unwrap()
                .swappable
        );
        let mut stick = stack(ItemKind::Stick);
        assert!(equippable(&stick).is_none());
        stick.components.insert(
            EQUIPPABLE.name,
            Compound::new()
                .with("slot", "chest")
                .with("swappable", false),
        );
        let found = equippable(&stick).unwrap();
        assert_eq!(found.slot, EquipmentSlot::Chest);
        assert!(!found.swappable);
    }

    #[test]
    fn use_cooldown_reads_seconds_and_group_with_the_item_name_as_fallback() {
        let pearl = stack(ItemKind::EnderPearl);
        let default = use_cooldown(&pearl).unwrap();
        assert_eq!(default.ticks(), 20);
        assert_eq!(default.group, ItemKind::EnderPearl.name());
        let mut stick = stack(ItemKind::Stick);
        assert!(use_cooldown(&stick).is_none());
        stick.components.insert(
            USE_COOLDOWN.name,
            Compound::new()
                .with("seconds", 2.5f32)
                .with("cooldown_group", "minecraft:custom"),
        );
        let found = use_cooldown(&stick).unwrap();
        assert_eq!(found.ticks(), 50);
        assert_eq!(cooldown_group(&stick), Some("minecraft:custom"));
        let mut pearl = pearl;
        pearl
            .components
            .insert(USE_COOLDOWN.removed, Compound::new());
        assert!(use_cooldown(&pearl).is_none());
    }

    #[test]
    fn adventure_state_predicates_match_block_properties() {
        let slab = BlockKind::from_name("oak_slab").unwrap();
        let top = slab.state_with(&[("type", "top")]).unwrap();
        let bottom = slab.state_with(&[("type", "bottom")]).unwrap();
        let mut stick = stack(ItemKind::Stick);
        stick.components.insert(
            CAN_BREAK.name,
            Tag::List(vec![Tag::Compound(
                Compound::new()
                    .with("blocks", "minecraft:oak_slab")
                    .with("state", Compound::new().with("type", "top")),
            )]),
        );
        assert!(adventure_allows(&stick, &CAN_BREAK, top));
        assert!(!adventure_allows(&stick, &CAN_BREAK, bottom));
        let door = BlockKind::from_name("oak_stairs").unwrap().default_state();
        assert!(!adventure_allows(&stick, &CAN_BREAK, door));
    }

    #[test]
    fn adventure_state_predicates_accept_ranges_and_reject_unknown_properties() {
        let wheat = BlockKind::from_name("wheat").unwrap();
        let young = wheat.state_with(&[("age", "2")]).unwrap();
        let ripe = wheat.state_with(&[("age", "7")]).unwrap();
        let mut stick = stack(ItemKind::Stick);
        let range = Compound::new().with("min", "5").with("max", "7");
        stick.components.insert(
            CAN_BREAK.name,
            Compound::new().with("state", Compound::new().with("age", range)),
        );
        assert!(adventure_allows(&stick, &CAN_BREAK, ripe));
        assert!(!adventure_allows(&stick, &CAN_BREAK, young));
        stick.components.insert(
            CAN_BREAK.name,
            Compound::new().with("state", Compound::new().with("nonsense", "1")),
        );
        assert!(!adventure_allows(&stick, &CAN_BREAK, ripe));
    }

    #[test]
    fn adventure_predicates_match_listed_blocks_and_tags() {
        let stone = BlockKind::from_name("stone").unwrap().default_state();
        let dirt = BlockKind::from_name("dirt").unwrap().default_state();
        let mut stick = stack(ItemKind::Stick);
        assert!(!adventure_allows(&stick, &CAN_BREAK, stone));
        stick.components.insert(
            CAN_BREAK.name,
            Tag::List(vec![Tag::Compound(
                Compound::new().with("blocks", "minecraft:stone"),
            )]),
        );
        assert!(adventure_allows(&stick, &CAN_BREAK, stone));
        assert!(!adventure_allows(&stick, &CAN_BREAK, dirt));
        assert!(!adventure_allows(&stick, &CAN_PLACE_ON, stone));
        stick.components.insert(
            CAN_PLACE_ON.name,
            Compound::new().with("blocks", "#minecraft:mineable/pickaxe"),
        );
        assert!(adventure_allows(&stick, &CAN_PLACE_ON, stone));
        assert!(!adventure_allows(&stick, &CAN_PLACE_ON, dirt));
        stick.components.insert(
            CAN_BREAK.name,
            Tag::List(vec![Tag::Compound(Compound::new())]),
        );
        assert!(adventure_allows(&stick, &CAN_BREAK, dirt));
    }

    #[test]
    fn a_goat_horn_plays_its_instrument_sound_for_seven_seconds() {
        let mut horn = stack(ItemKind::GoatHorn);
        let default = instrument(&horn).unwrap();
        assert_eq!(default.sound, "minecraft:item.goat_horn.sound.0");
        assert_eq!(default.use_seconds, 7.0);
        assert_eq!(default.range, 256.0);
        horn.components
            .insert(INSTRUMENT.name, "minecraft:dream_goat_horn");
        assert_eq!(
            instrument(&horn).unwrap().sound,
            "minecraft:item.goat_horn.sound.7"
        );
        assert!(instrument(&stack(ItemKind::Stick)).is_none());
    }

    #[test]
    fn use_remainder_enchantable_and_repairable_follow_the_stack() {
        let mut stick = stack(ItemKind::Stick);
        assert!(use_remainder(&stick).is_none());
        stick.components.insert(
            USE_REMAINDER.name,
            Compound::new().with("id", "minecraft:bowl"),
        );
        assert_eq!(use_remainder(&stick), Some(ItemKind::Bowl.id()));
        assert_eq!(enchantable(&stick), None);
        stick
            .components
            .insert(ENCHANTABLE.name, Compound::new().with("value", 15));
        assert_eq!(enchantable(&stick), Some(15));
        assert!(!repairs_with(&stick, ItemKind::Diamond.id()));
        stick.components.insert(
            REPAIRABLE.name,
            Compound::new().with("items", "minecraft:diamond"),
        );
        assert!(repairs_with(&stick, ItemKind::Diamond.id()));
        assert!(!repairs_with(&stick, ItemKind::Emerald.id()));
        let mut stew = stack(ItemKind::MushroomStew);
        assert_eq!(use_remainder(&stew), ItemKind::MushroomStew.use_remainder());
        stew.components
            .insert(USE_REMAINDER.removed, Compound::new());
        assert!(use_remainder(&stew).is_none());
    }

    #[test]
    fn durability_of_reads_a_loose_component_map() {
        let mut components = Compound::new();
        assert_eq!(durability_of(ItemKind::Stick.id(), &components), None);
        components.insert(MAX_DAMAGE.name, 12);
        assert_eq!(durability_of(ItemKind::Stick.id(), &components), Some(12));
        let mut removed = Compound::new();
        removed.insert(MAX_DAMAGE.removed, Compound::new());
        assert_eq!(durability_of(ItemKind::DiamondSword.id(), &removed), None);
    }

    #[test]
    fn weapon_and_blocks_attacks_follow_the_stack() {
        let axe = stack(ItemKind::IronAxe);
        let found = weapon(&axe).unwrap();
        assert_eq!(found.item_damage_per_attack, 2);
        assert_eq!(found.disable_blocking_seconds, 5.0);
        assert_eq!(weapon(&stack(ItemKind::Stick)), None);
        let shield = blocks_attacks(&stack(ItemKind::Shield)).unwrap();
        assert_eq!(shield.block_delay_ticks, 5);
        assert_eq!(shield.damage_threshold, 3.0);
        assert!(blocks_attacks(&stack(ItemKind::Stick)).is_none());
    }

    fn reduced(reductions: Tag) -> BlocksAttacks {
        let mut item = stack(ItemKind::Stick);
        item.components.insert(
            BLOCKS_ATTACKS.name,
            Compound::new().with("damage_reductions", reductions),
        );
        blocks_attacks(&item).unwrap()
    }

    fn reduction(angle: f32, base: f32, factor: f32) -> Compound {
        Compound::new()
            .with("horizontal_blocking_angle", angle)
            .with("base", base)
            .with("factor", factor)
    }

    #[test]
    fn the_default_reduction_blocks_everything_within_ninety_degrees() {
        let shield = blocks_attacks(&stack(ItemKind::Shield)).unwrap();
        let quarter = std::f64::consts::FRAC_PI_2;
        assert_eq!(shield.blocked_amount(DamageType::MobAttack, 4.0, 0.0), 4.0);
        assert_eq!(
            shield.blocked_amount(DamageType::MobAttack, 4.0, quarter),
            4.0
        );
        assert_eq!(
            shield.blocked_amount(DamageType::MobAttack, 4.0, quarter + 0.01),
            0.0
        );
        let plain = blocks_attacks(&{
            let mut item = stack(ItemKind::Stick);
            item.components.insert(BLOCKS_ATTACKS.name, Compound::new());
            item
        })
        .unwrap();
        assert_eq!(plain.reductions.len(), 1);
        assert_eq!(plain.disable_cooldown_scale, 1.0);
        assert_eq!(plain.damage_threshold, 1.0);
    }

    #[test]
    fn a_reduction_takes_base_plus_factor_times_damage_clamped_to_the_damage() {
        let blocks = reduced(Tag::List(vec![Tag::Compound(reduction(90.0, 1.0, 0.5))]));
        assert_eq!(blocks.blocked_amount(DamageType::MobAttack, 4.0, 0.0), 3.0);
        assert_eq!(blocks.blocked_amount(DamageType::MobAttack, 1.0, 0.0), 1.0);
        let negative = reduced(Tag::List(vec![Tag::Compound(reduction(90.0, -5.0, 0.5))]));
        assert_eq!(
            negative.blocked_amount(DamageType::MobAttack, 4.0, 0.0),
            0.0
        );
    }

    #[test]
    fn several_reductions_add_up_and_the_sum_is_clamped_to_the_damage() {
        let blocks = reduced(Tag::List(vec![
            Tag::Compound(reduction(90.0, 0.0, 0.25)),
            Tag::Compound(reduction(180.0, 0.0, 0.25)),
        ]));
        assert_eq!(blocks.blocked_amount(DamageType::MobAttack, 8.0, 0.0), 4.0);
        assert_eq!(
            blocks.blocked_amount(DamageType::MobAttack, 8.0, std::f64::consts::PI),
            2.0
        );
        let over = reduced(Tag::List(vec![
            Tag::Compound(reduction(90.0, 0.0, 0.75)),
            Tag::Compound(reduction(90.0, 0.0, 0.75)),
        ]));
        assert_eq!(over.blocked_amount(DamageType::MobAttack, 8.0, 0.0), 8.0);
    }

    #[test]
    fn a_reduction_filtered_by_damage_type_ignores_the_others() {
        let by_tag = reduced(Tag::List(vec![Tag::Compound(
            reduction(90.0, 0.0, 1.0).with("type", "#minecraft:is_projectile"),
        )]));
        assert_eq!(by_tag.blocked_amount(DamageType::Arrow, 4.0, 0.0), 4.0);
        assert_eq!(by_tag.blocked_amount(DamageType::MobAttack, 4.0, 0.0), 0.0);
        let by_id = reduced(Tag::List(vec![Tag::Compound(
            reduction(90.0, 0.0, 1.0).with("type", "minecraft:mob_attack"),
        )]));
        assert_eq!(by_id.blocked_amount(DamageType::MobAttack, 4.0, 0.0), 4.0);
        assert_eq!(by_id.blocked_amount(DamageType::Arrow, 4.0, 0.0), 0.0);
        let by_list = reduced(Tag::List(vec![Tag::Compound(
            reduction(90.0, 0.0, 1.0).with(
                "type",
                Tag::List(vec![Tag::String("minecraft:arrow".to_owned())]),
            ),
        )]));
        assert_eq!(by_list.blocked_amount(DamageType::Arrow, 4.0, 0.0), 4.0);
    }

    #[test]
    fn item_damage_follows_the_threshold_and_the_disable_scale_rounds_ticks() {
        let mut item = stack(ItemKind::Stick);
        item.components.insert(
            BLOCKS_ATTACKS.name,
            Compound::new()
                .with("disable_cooldown_scale", 0.5f32)
                .with("block_delay_seconds", 0.125f32)
                .with(
                    "item_damage",
                    Compound::new()
                        .with("threshold", 3.0f32)
                        .with("base", 1.0f32)
                        .with("factor", 0.5f32),
                ),
        );
        let blocks = blocks_attacks(&item).unwrap();
        assert_eq!(blocks.item_damage(2.9), 0);
        assert_eq!(blocks.item_damage(3.0), 2);
        assert_eq!(blocks.item_damage(5.0), 3);
        assert_eq!(blocks.disable_ticks(5.0), 50);
        assert_eq!(blocks.disable_ticks(0.0), 0);
        assert_eq!(blocks.block_delay_ticks, 3);
        let off = reduced(Tag::List(Vec::new()));
        assert_eq!(off.blocked_amount(DamageType::MobAttack, 4.0, 0.0), 0.0);
    }

    #[test]
    fn max_damage_honours_the_component_and_unbreakable() {
        let mut stick = stack(ItemKind::Stick);
        assert_eq!(max_damage(&stick), None);
        stick.components.insert(MAX_DAMAGE.name, 40);
        assert_eq!(max_damage(&stick), Some(40));
        stick.components.insert(UNBREAKABLE.name, Compound::new());
        assert_eq!(max_damage(&stick), None);
    }

    #[test]
    fn block_transformer_reads_set_removed_and_inherited() {
        let mut axe = stack(ItemKind::IronAxe);
        assert_eq!(block_transformer(&axe).as_deref(), Some("minecraft:axe"));
        axe.components
            .insert(BLOCK_TRANSFORMER.name, "minecraft:hoe");
        assert_eq!(block_transformer(&axe).as_deref(), Some("minecraft:hoe"));
        axe.components.remove(BLOCK_TRANSFORMER.name);
        axe.components
            .insert(BLOCK_TRANSFORMER.removed, Compound::new());
        assert!(block_transformer(&axe).is_none());
        let mut stick = stack(ItemKind::Stick);
        assert!(block_transformer(&stick).is_none());
        stick
            .components
            .insert(BLOCK_TRANSFORMER.name, "minecraft:axe");
        assert_eq!(block_transformer(&stick).as_deref(), Some("minecraft:axe"));
        stick.components.insert(BLOCK_TRANSFORMER.name, 5);
        assert!(block_transformer(&stick).is_none());
    }

    #[test]
    fn brewing_fuel_inherits_blaze_powder_and_reads_overrides() {
        let blaze = stack(ItemKind::BlazePowder);
        assert_eq!(
            brewing_fuel(&blaze),
            Some(BrewingFuel {
                uses: 20,
                speed: 1.0
            })
        );
        let mut stick = stack(ItemKind::Stick);
        assert!(brewing_fuel(&stick).is_none());
        stick.components.insert(
            BREWING_FUEL.name,
            Compound::new()
                .with("uses", 7)
                .with("speed_multiplier", 2.5f32),
        );
        assert_eq!(
            brewing_fuel(&stick),
            Some(BrewingFuel {
                uses: 7,
                speed: 2.5
            })
        );
        stick.components.insert(
            BREWING_FUEL.name,
            Compound::new().with("uses", "minecraft:brewing/uses_default"),
        );
        assert_eq!(
            brewing_fuel(&stick),
            Some(BrewingFuel {
                uses: 20,
                speed: 1.0
            })
        );
        stick.components.insert(BREWING_FUEL.name, Compound::new());
        assert_eq!(
            brewing_fuel(&stick),
            Some(BrewingFuel {
                uses: 20,
                speed: 1.0
            })
        );
        stick.components.insert(BREWING_FUEL.name, "garbage");
        assert!(brewing_fuel(&stick).is_none());
        let mut removed = stack(ItemKind::BlazePowder);
        removed
            .components
            .insert(BREWING_FUEL.removed, Compound::new());
        assert!(brewing_fuel(&removed).is_none());
    }

    #[test]
    fn kinetic_weapon_inherits_spear_and_reads_overrides() {
        let spear = stack(ItemKind::IronSpear);
        let inherited = kinetic_weapon(&spear).unwrap();
        let item = ItemKind::IronSpear.kinetic_weapon().unwrap();
        assert_eq!(inherited.delay_ticks, item.delay_ticks);
        assert_eq!(inherited.damage_multiplier, item.damage_multiplier);
        assert_eq!(inherited.sound, item.sound);
        assert_eq!(inherited.damage, item.damage);
        let mut stick = stack(ItemKind::Stick);
        assert!(kinetic_weapon(&stick).is_none());
        stick.components.insert(
            KINETIC_WEAPON.name,
            Compound::new()
                .with("delay_ticks", 5)
                .with("damage_multiplier", 2.0f32)
                .with("sound", "minecraft:x")
                .with(
                    "damage_conditions",
                    Compound::new()
                        .with("max_duration_ticks", 40)
                        .with("min_speed", 1.5f64),
                ),
        );
        let set = kinetic_weapon(&stick).unwrap();
        assert_eq!(set.delay_ticks, 5);
        assert_eq!(set.contact_cooldown_ticks, 10);
        assert_eq!(set.damage_multiplier, 2.0);
        assert_eq!(set.forward_movement, 0.0);
        assert_eq!(set.sound, Some("minecraft:x"));
        assert_eq!(set.hit_sound, None);
        assert_eq!(
            set.damage,
            Some(KineticCondition {
                max_duration_ticks: 40,
                min_speed: 1.5,
                min_relative_speed: 0.0
            })
        );
        assert!(set.knockback.is_none());
        stick.components.insert(KINETIC_WEAPON.name, 3);
        assert!(kinetic_weapon(&stick).is_none());
        let mut removed = stack(ItemKind::IronSpear);
        removed
            .components
            .insert(KINETIC_WEAPON.removed, Compound::new());
        assert!(kinetic_weapon(&removed).is_none());
    }

    #[test]
    fn mob_visibility_inherits_heads_and_reads_ids_lists_and_tags() {
        let zombie = mob_visibility(&stack(ItemKind::ZombieHead)).unwrap();
        assert_eq!(zombie.visibility, 0.5);
        assert_eq!(
            zombie.targets,
            EntityTypes::Ids(vec!["minecraft:zombie".to_owned()])
        );
        let mut stick = stack(ItemKind::Stick);
        assert!(mob_visibility(&stick).is_none());
        stick.components.insert(
            MOB_VISIBILITY.name,
            Compound::new()
                .with("targeting_entity_types", "#minecraft:skeletons")
                .with("visibility", 0.25f32),
        );
        let tagged = mob_visibility(&stick).unwrap();
        assert_eq!(
            tagged.targets,
            EntityTypes::Tag("minecraft:skeletons".to_owned())
        );
        assert_eq!(tagged.visibility, 0.25);
        stick.components.insert(
            MOB_VISIBILITY.name,
            Compound::new()
                .with(
                    "targeting_entity_types",
                    Tag::List(vec![Tag::from("minecraft:a"), Tag::from("minecraft:b")]),
                )
                .with("visibility", 0.1f32),
        );
        assert_eq!(
            mob_visibility(&stick).unwrap().targets,
            EntityTypes::Ids(vec!["minecraft:a".to_owned(), "minecraft:b".to_owned()])
        );
        stick
            .components
            .insert(MOB_VISIBILITY.name, Compound::new());
        assert!(mob_visibility(&stick).is_none());
        let mut removed = stack(ItemKind::ZombieHead);
        removed
            .components
            .insert(MOB_VISIBILITY.removed, Compound::new());
        assert!(mob_visibility(&removed).is_none());
    }
}
