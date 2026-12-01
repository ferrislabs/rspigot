use std::borrow::Cow;
use std::num::NonZeroU8;

use rspigot_entities::EntityKind;
use rspigot_items::{EquipmentSlot, ItemKind};

use super::ageable;
use super::base::EntityBase;
use super::living::{self, FOLLOW_RANGE, LivingState, MAX_HEALTH, RANDOM_SPAWN_BONUS, slot_index};
use super::species::{self, Species};
use super::variants::{StructureProbe, VariantContext};
use super::{Entity, EntityState};
use crate::BiomeId;
use crate::difficulty::DifficultyInstance;
use crate::effect::{
    AttributeModifier, AttributeOperation, EffectDuration, EffectId, EffectInstance,
};
use crate::enchantment_provider::enchant_from_provider;
use crate::item::ItemStack;
use crate::random::RandomSource;
use crate::spawn::{SpawnGroupData, SpawnReason};
use crate::world::Difficulty;

pub const WITHER_SKELETON_ATTACK_DAMAGE: f64 = 4.0;
const SPAWN_BONUS_SPREAD: f64 = 0.114_850_000_000_000_01;
const LEFT_HANDED_CHANCE: f32 = 0.05;
const PICK_UP_LOOT_CHANCE: f32 = 0.55;
const ARMOR_CHANCE: f32 = 0.15;
const ARMOR_UPGRADE_CHANCE: f32 = 0.1087;
const ARMOR_UPGRADES: i32 = 3;
const HARD_ARMOR_STOP: f32 = 0.1;
const ARMOR_STOP: f32 = 0.25;
const WEAPON_ENCHANT_CHANCE: f32 = 0.25;
const ARMOR_ENCHANT_CHANCE: f32 = 0.5;
const MOB_SPAWN_EQUIPMENT: &str = "minecraft:mob_spawn_equipment";
const ARMOR_ENCHANT_SLOTS: [EquipmentSlot; 4] = [
    EquipmentSlot::Feet,
    EquipmentSlot::Legs,
    EquipmentSlot::Chest,
    EquipmentSlot::Head,
];
const HALLOWEEN_CHANCE: f32 = 0.25;
const JACK_O_LANTERN_CHANCE: f32 = 0.1;
pub(crate) const ZOMBIE_BABY_CHANCE: f32 = 0.05;
const JOCKEY_CHANCE: f64 = 0.05;
const BREAK_DOORS_FACTOR: f32 = 0.1;
const HARD_WEAPON_CHANCE: f32 = 0.05;
const WEAPON_CHANCE: f32 = 0.01;
const KNOCKBACK_BONUS: f64 = 0.050_000_000_745_058_06;
const FOLLOW_BONUS_FACTOR: f64 = 1.5;
const LEADER_CHANCE: f32 = 0.05;
const REINFORCEMENT_SPREAD: f64 = 0.100_000_001_490_116_12;
const SKELETON_JOCKEY_ROLL: i32 = 100;
const SPIDER_EFFECT_CHANCE: f32 = 0.1;
pub const SPAWN_REINFORCEMENTS: &str = "minecraft:spawn_reinforcements";
const KNOCKBACK_RESISTANCE: &str = "minecraft:knockback_resistance";
const ZOMBIE_SPAWN_BONUS: &str = "minecraft:zombie_random_spawn_bonus";
const LEADER_BONUS: &str = "minecraft:leader_zombie_bonus";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnEnvironment {
    pub biome: BiomeId,
    pub difficulty: DifficultyInstance,
    pub halloween: bool,
    pub moon_brightness: f32,
    pub structures: StructureProbe,
}

pub(crate) fn stack(kind: ItemKind) -> ItemStack {
    ItemStack::new(kind.id(), NonZeroU8::MIN)
}

pub fn set_item_slot(living: &mut LivingState, slot: EquipmentSlot, item: Option<ItemStack>) {
    living.equipment[slot_index(slot)] = item;
}

pub(crate) fn mob_finalize(
    base: &mut EntityBase,
    living: &mut LivingState,
    group: Option<SpawnGroupData>,
    level: &mut impl RandomSource,
) -> Option<SpawnGroupData> {
    if !living
        .attributes
        .has_modifier(FOLLOW_RANGE, RANDOM_SPAWN_BONUS)
    {
        let bonus = level.triangle(0.0, SPAWN_BONUS_SPREAD);
        living.attributes.add_modifier(
            FOLLOW_RANGE,
            AttributeModifier {
                id: Cow::Borrowed(RANDOM_SPAWN_BONUS),
                amount: bonus,
                operation: AttributeOperation::AddMultipliedBase,
            },
        );
    }
    living::set_left_handed(base, level.next_float() < LEFT_HANDED_CHANCE);
    group
}

pub(crate) fn ageable_finalize(
    base: &mut EntityBase,
    living: &mut LivingState,
    group: Option<SpawnGroupData>,
    level: &mut impl RandomSource,
) -> Option<SpawnGroupData> {
    let mut group = group.unwrap_or(SpawnGroupData::ageable(true));
    if let SpawnGroupData::Ageable {
        group_size,
        should_spawn_baby,
        baby_chance,
    } = &mut group
    {
        if *should_spawn_baby
            && *group_size > 0
            && level.next_float() <= *baby_chance
            && let Some(ageable) = living.mob.as_mut().and_then(|mob| mob.ageable.as_mut())
        {
            ageable::set_age(base, ageable, ageable::baby_start_age(base.kind));
        }
        *group_size += 1;
    }
    mob_finalize(base, living, Some(group), level)
}

pub fn equip_from_table(
    living: &mut LivingState,
    stacks: Vec<ItemStack>,
    drop_chance: Option<f32>,
) {
    for stack in stacks {
        let slot = crate::stack_components::equippable(&stack)
            .map_or(EquipmentSlot::Mainhand, |found| found.slot);
        let index = slot_index(slot);
        living.equipment[index] = Some(stack);
        if let (Some(mob), Some(chance)) = (living.mob.as_mut(), drop_chance) {
            mob.drop_chances[index] = chance;
        }
    }
}

pub fn equipment_for_slot(slot: EquipmentSlot, tier: i32) -> Option<ItemKind> {
    let row = match slot {
        EquipmentSlot::Head => [
            ItemKind::LeatherHelmet,
            ItemKind::CopperHelmet,
            ItemKind::GoldenHelmet,
            ItemKind::ChainmailHelmet,
            ItemKind::IronHelmet,
            ItemKind::DiamondHelmet,
        ],
        EquipmentSlot::Chest => [
            ItemKind::LeatherChestplate,
            ItemKind::CopperChestplate,
            ItemKind::GoldenChestplate,
            ItemKind::ChainmailChestplate,
            ItemKind::IronChestplate,
            ItemKind::DiamondChestplate,
        ],
        EquipmentSlot::Legs => [
            ItemKind::LeatherLeggings,
            ItemKind::CopperLeggings,
            ItemKind::GoldenLeggings,
            ItemKind::ChainmailLeggings,
            ItemKind::IronLeggings,
            ItemKind::DiamondLeggings,
        ],
        EquipmentSlot::Feet => [
            ItemKind::LeatherBoots,
            ItemKind::CopperBoots,
            ItemKind::GoldenBoots,
            ItemKind::ChainmailBoots,
            ItemKind::IronBoots,
            ItemKind::DiamondBoots,
        ],
        _ => return None,
    };
    usize::try_from(tier)
        .ok()
        .and_then(|tier| row.get(tier).copied())
}

pub fn populate_armor(
    living: &mut LivingState,
    difficulty: &DifficultyInstance,
    random: &mut impl RandomSource,
) {
    if random.next_float() >= ARMOR_CHANCE * difficulty.special_multiplier() {
        return;
    }
    let mut tier = random.next_int(3);
    for _ in 0..ARMOR_UPGRADES {
        if random.next_float() < ARMOR_UPGRADE_CHANCE {
            tier += 1;
        }
    }
    let stop = if difficulty.base == Difficulty::Hard {
        HARD_ARMOR_STOP
    } else {
        ARMOR_STOP
    };
    let mut first = true;
    for slot in [
        EquipmentSlot::Head,
        EquipmentSlot::Chest,
        EquipmentSlot::Legs,
        EquipmentSlot::Feet,
    ] {
        if !first && random.next_float() < stop {
            break;
        }
        first = false;
        if living.equipment(slot).is_none()
            && let Some(item) = equipment_for_slot(slot, tier)
        {
            set_item_slot(living, slot, Some(stack(item)));
        }
    }
}

pub fn enchant_spawned_equipment(
    living: &mut LivingState,
    slot: EquipmentSlot,
    chance: f32,
    difficulty: &DifficultyInstance,
    random: &mut impl RandomSource,
) {
    let special = difficulty.special_multiplier();
    if let Some(stack) = living.equipment[slot_index(slot)].as_mut()
        && random.next_float() < chance * special
    {
        enchant_from_provider(stack, MOB_SPAWN_EQUIPMENT, difficulty, random);
    }
}

pub fn enchant_spawned_weapon(
    living: &mut LivingState,
    difficulty: &DifficultyInstance,
    random: &mut impl RandomSource,
) {
    enchant_spawned_equipment(
        living,
        EquipmentSlot::Mainhand,
        WEAPON_ENCHANT_CHANCE,
        difficulty,
        random,
    );
}

pub fn enchant_spawned_armor(
    living: &mut LivingState,
    difficulty: &DifficultyInstance,
    random: &mut impl RandomSource,
) {
    for slot in ARMOR_ENCHANT_SLOTS {
        enchant_spawned_equipment(living, slot, ARMOR_ENCHANT_CHANCE, difficulty, random);
    }
}

pub fn enchantment_rolls(
    living: &mut LivingState,
    difficulty: &DifficultyInstance,
    random: &mut impl RandomSource,
) {
    enchant_spawned_weapon(living, difficulty, random);
    enchant_spawned_armor(living, difficulty, random);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JockeyRoll {
    Existing,
    New,
}

pub fn chicken_jockey_roll(random: &mut impl RandomSource) -> Option<JockeyRoll> {
    if f64::from(random.next_float()) < JOCKEY_CHANCE {
        Some(JockeyRoll::Existing)
    } else if f64::from(random.next_float()) < JOCKEY_CHANCE {
        Some(JockeyRoll::New)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jockey {
    NewChicken,
    ExistingChicken,
    SkeletonRider,
    StriderPiglin { baby: bool },
    StriderBaby,
    ZombieHorseRider,
    CamelHuskRider,
    NautilusRider,
}

pub fn skeleton_jockey_roll(random: &mut impl RandomSource) -> bool {
    random.next_int(SKELETON_JOCKEY_ROLL) == 0
}

fn halloween_head(
    living: &mut LivingState,
    environment: &SpawnEnvironment,
    random: &mut impl RandomSource,
) {
    if living.equipment(EquipmentSlot::Head).is_some()
        || !environment.halloween
        || random.next_float() >= HALLOWEEN_CHANCE
    {
        return;
    }
    let head = if random.next_float() < JACK_O_LANTERN_CHANCE {
        ItemKind::JackOLantern
    } else {
        ItemKind::CarvedPumpkin
    };
    set_item_slot(living, EquipmentSlot::Head, Some(stack(head)));
    if let Some(mob) = &mut living.mob {
        mob.drop_chances[slot_index(EquipmentSlot::Head)] = 0.0;
    }
}

fn add_or_replace(
    living: &mut LivingState,
    attribute: &str,
    id: &'static str,
    amount: f64,
    operation: AttributeOperation,
) {
    living.attributes.add_or_replace_modifier(
        attribute,
        AttributeModifier {
            id: Cow::Borrowed(id),
            amount,
            operation,
        },
    );
}

pub fn zombie_handle_attributes(
    base: &mut EntityBase,
    living: &mut LivingState,
    special: f32,
    reason: SpawnReason,
    own: &mut impl RandomSource,
) {
    let reinforcements = if base.kind == EntityKind::ZombifiedPiglin {
        0.0
    } else {
        own.next_double() * REINFORCEMENT_SPREAD
    };
    living
        .attributes
        .set_base(SPAWN_REINFORCEMENTS, reinforcements);
    let knockback = own.next_double() * KNOCKBACK_BONUS;
    add_or_replace(
        living,
        KNOCKBACK_RESISTANCE,
        RANDOM_SPAWN_BONUS,
        knockback,
        AttributeOperation::AddValue,
    );
    let follow = own.next_double() * FOLLOW_BONUS_FACTOR * f64::from(special);
    if follow > 1.0 {
        add_or_replace(
            living,
            FOLLOW_RANGE,
            ZOMBIE_SPAWN_BONUS,
            follow,
            AttributeOperation::AddMultipliedTotal,
        );
    }
    if own.next_float() < special * LEADER_CHANCE {
        let reinforcements = own.next_double() * 0.25 + 0.5;
        add_or_replace(
            living,
            SPAWN_REINFORCEMENTS,
            LEADER_BONUS,
            reinforcements,
            AttributeOperation::AddValue,
        );
        let health = own.next_double() * 3.0 + 1.0;
        add_or_replace(
            living,
            MAX_HEALTH,
            LEADER_BONUS,
            health,
            AttributeOperation::AddMultipliedTotal,
        );
        if !matches!(
            reason,
            SpawnReason::Conversion | SpawnReason::Load | SpawnReason::DimensionTravel
        ) {
            let max = living.max_health() as f32;
            living::set_health(base, living, max);
        }
        if base.kind != EntityKind::Drowned
            && let Some(Species::Zombie(zombie)) = living.mob.as_mut().map(|mob| &mut mob.species)
        {
            zombie.can_break_doors = true;
        }
    }
}

fn set_can_pick_up_loot(living: &mut LivingState, value: bool) {
    if let Some(mob) = &mut living.mob {
        mob.can_pick_up_loot = value;
    }
}

fn zombie_finalize(
    base: &mut EntityBase,
    living: &mut LivingState,
    environment: &SpawnEnvironment,
    reason: SpawnReason,
    group: Option<SpawnGroupData>,
    level: &mut impl RandomSource,
    own: &mut impl RandomSource,
) -> Option<SpawnGroupData> {
    if base.kind == EntityKind::ZombieVillager {
        species::zombie_villager::randomize_profession(base, own, environment.biome);
    }
    let group = mob_finalize(base, living, group, level);
    let difficulty = environment.difficulty;
    let special = difficulty.special_multiplier();
    if reason != SpawnReason::Conversion {
        set_can_pick_up_loot(living, level.next_float() < PICK_UP_LOOT_CHANCE * special);
    }
    let group = group.unwrap_or(SpawnGroupData::Zombie {
        baby: level.next_float() < ZOMBIE_BABY_CHANCE,
        can_spawn_jockey: true,
    });
    if let SpawnGroupData::Zombie {
        baby,
        can_spawn_jockey,
    } = group
    {
        if baby {
            species::set_zombie_baby(base, &mut living.attributes, true);
            if can_spawn_jockey
                && let Some(roll) = chicken_jockey_roll(level)
                && let Some(mob) = living.mob.as_mut()
            {
                mob.jockey = Some(match roll {
                    JockeyRoll::Existing => Jockey::ExistingChicken,
                    JockeyRoll::New => Jockey::NewChicken,
                });
            }
        }
        let doors = level.next_float() < special * BREAK_DOORS_FACTOR;
        if base.kind != EntityKind::Drowned
            && let Some(Species::Zombie(zombie)) = living.mob.as_mut().map(|mob| &mut mob.species)
        {
            zombie.can_break_doors = doors;
        }
        if reason != SpawnReason::Conversion {
            if base.kind == EntityKind::ZombifiedPiglin {
                let weapon = species::zombified_piglin::default_weapon(level);
                set_item_slot(living, EquipmentSlot::Mainhand, Some(stack(weapon)));
            } else if base.kind == EntityKind::Drowned {
                species::drowned::populate_equipment(living, level);
            } else {
                populate_armor(living, &difficulty, level);
                let chance = if difficulty.base == Difficulty::Hard {
                    HARD_WEAPON_CHANCE
                } else {
                    WEAPON_CHANCE
                };
                if level.next_float() < chance {
                    let weapon = match level.next_int(6) {
                        0 => ItemKind::IronSword,
                        1 => ItemKind::IronSpear,
                        _ => ItemKind::IronShovel,
                    };
                    set_item_slot(living, EquipmentSlot::Mainhand, Some(stack(weapon)));
                }
            }
            enchantment_rolls(living, &difficulty, level);
        }
    }
    halloween_head(living, environment, level);
    zombie_handle_attributes(base, living, special, reason, own);
    if base.kind == EntityKind::Drowned {
        species::drowned::roll_nautilus_shell(living, level);
        if matches!(reason, SpawnReason::Natural | SpawnReason::Structure)
            && species::drowned::rolls_nautilus_jockey(
                living,
                matches!(group, SpawnGroupData::Zombie { baby: true, .. }),
                species::drowned::is_frequent_drowned_biome(environment.biome),
                level,
            )
            && let Some(mob) = living.mob.as_mut()
        {
            mob.jockey = Some(Jockey::NautilusRider);
        }
    }
    if base.kind == EntityKind::Husk && reason != SpawnReason::Conversion {
        set_can_pick_up_loot(living, level.next_float() < PICK_UP_LOOT_CHANCE * special);
    }
    if base.kind == EntityKind::Husk
        && reason == SpawnReason::Natural
        && let Some(mob) = living.mob.as_mut()
        && mob.jockey.is_none()
    {
        mob.jockey = Some(Jockey::CamelHuskRider);
    }
    Some(group)
}

fn skeleton_finalize(
    base: &mut EntityBase,
    living: &mut LivingState,
    environment: &SpawnEnvironment,
    group: Option<SpawnGroupData>,
    level: &mut impl RandomSource,
) -> Option<SpawnGroupData> {
    let group = mob_finalize(base, living, group, level);
    let difficulty = environment.difficulty;
    let wither = base.kind == EntityKind::WitherSkeleton;
    if wither {
        set_item_slot(
            living,
            EquipmentSlot::Mainhand,
            Some(stack(ItemKind::StoneSword)),
        );
    } else {
        populate_armor(living, &difficulty, level);
        set_item_slot(living, EquipmentSlot::Mainhand, Some(stack(ItemKind::Bow)));
        enchantment_rolls(living, &difficulty, level);
    }
    set_can_pick_up_loot(
        living,
        level.next_float() < PICK_UP_LOOT_CHANCE * difficulty.special_multiplier(),
    );
    halloween_head(living, environment, level);
    if wither {
        living
            .attributes
            .set_base(living::ATTACK_DAMAGE, WITHER_SKELETON_ATTACK_DAMAGE);
    }
    group
}

fn spider_finalize(
    base: &mut EntityBase,
    living: &mut LivingState,
    environment: &SpawnEnvironment,
    group: Option<SpawnGroupData>,
    level: &mut impl RandomSource,
) -> Option<SpawnGroupData> {
    let group = mob_finalize(base, living, group, level);
    if skeleton_jockey_roll(level)
        && let Some(mob) = living.mob.as_mut()
    {
        mob.jockey = Some(Jockey::SkeletonRider);
    }
    let difficulty = environment.difficulty;
    let group = group.unwrap_or_else(|| {
        let mut effect = None;
        if difficulty.base == Difficulty::Hard
            && level.next_float() < SPIDER_EFFECT_CHANCE * difficulty.special_multiplier()
        {
            let name = match level.next_int(5) {
                0 | 1 => "minecraft:speed",
                2 => "minecraft:strength",
                3 => "minecraft:regeneration",
                _ => "minecraft:invisibility",
            };
            effect = EffectId::from_name(name);
        }
        SpawnGroupData::SpiderEffects { effect }
    });
    if let SpawnGroupData::SpiderEffects {
        effect: Some(effect),
    } = group
    {
        let _ = living.effects.apply(EffectInstance::new(
            effect,
            EffectDuration::Infinite,
            0,
            true,
        ));
    }
    Some(group)
}

pub fn finalize_spawn(
    entity: &mut Entity,
    environment: &SpawnEnvironment,
    reason: SpawnReason,
    group: Option<SpawnGroupData>,
    level: &mut impl RandomSource,
    own: &mut impl RandomSource,
) -> Option<SpawnGroupData> {
    let EntityState::Living(living) = &mut entity.state else {
        return group;
    };
    let base = &mut entity.base;
    if living.mob.is_none() {
        return group;
    }
    let kind = base.kind;
    let species = living.mob.as_ref().map(|mob| mob.species);
    match species {
        Some(Species::Cow | Species::Pig | Species::Chicken(_)) => {
            if let Some(farm) = species.and_then(|s| s.farm()) {
                if let Some(id) = species::select_variant(
                    farm,
                    &VariantContext::in_biome(environment.biome),
                    level,
                ) {
                    species::set_variant(base, farm, id);
                }
                let sound = species::pick_sound_variant(farm, level);
                species::set_sound_variant(base, farm, sound);
            }
            ageable_finalize(base, living, group, level)
        }
        Some(Species::Sheep(_)) => {
            let color = species::sheep_spawn_color(environment.biome, level);
            species::set_wool_color(base, color);
            ageable_finalize(base, living, group, level)
        }
        Some(Species::Zombie(_))
            if matches!(
                kind,
                EntityKind::Zombie
                    | EntityKind::Husk
                    | EntityKind::Drowned
                    | EntityKind::ZombieVillager
                    | EntityKind::ZombifiedPiglin
            ) =>
        {
            zombie_finalize(base, living, environment, reason, group, level, own)
        }
        Some(Species::Skeleton(_)) => skeleton_finalize(base, living, environment, group, level),
        Some(Species::Wolf(_)) => species::wolf::finalize(base, living, environment, group, level),
        Some(Species::Cat(_)) => species::cat::finalize(base, living, environment, group, level),
        Some(Species::Fox(_)) => species::fox::finalize(base, living, environment, group, level),
        Some(Species::Panda(_)) => {
            species::panda::finalize(base, living, environment, group, level)
        }
        Some(Species::PolarBear(_)) => {
            species::polar_bear::finalize(base, living, environment, group, level)
        }
        Some(Species::Enderman(_)) => {
            species::enderman::finalize(base, living, environment, group, level)
        }
        Some(Species::Endermite(_)) => {
            species::endermite::finalize(base, living, environment, group, level)
        }
        Some(Species::Silverfish(_)) => {
            species::silverfish::finalize(base, living, environment, group, level)
        }
        Some(Species::IronGolem(_)) => {
            species::iron_golem::finalize(base, living, environment, group, level)
        }
        Some(Species::SnowGolem(_)) => {
            species::snow_golem::finalize(base, living, environment, group, level)
        }
        Some(Species::Blaze(_)) => {
            species::blaze::finalize(base, living, environment, group, level)
        }
        Some(Species::Ghast(_)) => {
            species::ghast::finalize(base, living, environment, group, level)
        }
        Some(Species::Vex(_)) => species::vex::finalize(base, living, environment, group, level),
        Some(Species::Allay(_)) => {
            species::allay::finalize(base, living, environment, group, level)
        }
        Some(Species::Bat(_)) => species::bat::finalize(base, living, environment, group, level),
        Some(Species::Squid(_)) => {
            species::squid::finalize(base, living, environment, group, level)
        }
        Some(Species::Dolphin(_)) => {
            species::dolphin::finalize(base, living, environment, group, level)
        }
        Some(Species::Axolotl(_)) => {
            species::axolotl::finalize(base, living, environment, reason, group, level)
        }
        Some(Species::Nautilus(_)) => {
            species::nautilus::finalize(base, living, environment, group, level)
        }
        Some(Species::Turtle(_)) => {
            species::turtle::finalize(base, living, environment, group, level)
        }
        Some(Species::Fish(_)) => {
            species::fish::finalize(base, living, environment, group, level, own)
        }
        Some(Species::Parrot) => species::parrot::finalize(base, living, environment, group, level),
        Some(Species::Phantom(_)) => {
            species::phantom::finalize(base, living, environment, group, level)
        }
        Some(Species::Shulker(_)) => {
            species::shulker::finalize(base, living, environment, group, level)
        }
        Some(Species::Rabbit(_)) => {
            species::rabbit::finalize(base, living, environment, group, level)
        }
        Some(Species::Ocelot(_)) => {
            species::ocelot::finalize(base, living, environment, group, level)
        }
        Some(Species::Witch(_)) => species::witch::finalize(base, living, reason, group, level),
        Some(Species::Llama(_)) => species::llama::finalize(base, living, reason, group, level),
        Some(Species::Camel(_)) => species::camel::finalize(base, living, reason, group, level),
        _ if living.mob.as_ref().is_some_and(|mob| mob.mount.is_some()) => {
            species::equine::finalize(base, living, reason, group, level)
        }
        Some(Species::Strider(_)) => {
            species::strider::finalize(base, living, environment, group, level)
        }
        Some(Species::Hoglin(_)) if kind == EntityKind::Hoglin => {
            species::hoglin::finalize_hoglin(base, living, group, level)
        }
        Some(Species::Hoglin(_)) => species::hoglin::finalize_zoglin(base, living, group, level),
        Some(Species::Piglin(_)) if kind == EntityKind::Piglin => {
            species::piglin::finalize_piglin(base, living, environment, reason, group, level, own)
        }
        Some(Species::Piglin(_)) => species::piglin::finalize_brute(base, living, group, level),
        Some(Species::Pillager(_)) => {
            species::pillager::finalize(base, living, environment, reason, group, level)
        }
        Some(Species::Vindicator(_)) => {
            species::vindicator::finalize(base, living, environment, reason, group, level)
        }
        Some(Species::Ravager(_)) => species::ravager::finalize(base, living, reason, group, level),
        Some(Species::Evoker(_)) => species::evoker::finalize(base, living, reason, group, level),
        Some(Species::Illusioner(_)) => {
            species::illusioner::finalize(base, living, reason, group, level)
        }
        Some(Species::Goat(_)) => species::goat::finalize(base, living, environment, group, level),
        Some(Species::Frog(_)) => species::frog::finalize(base, living, environment, group, level),
        Some(Species::WanderingTrader(_)) => {
            species::villager::finalize_trader(base, living, group, level)
        }
        Some(Species::Villager(_)) => {
            species::villager::finalize(base, living, environment, reason, group, level)
        }
        Some(Species::Warden(_)) => {
            species::warden::finalize(base, living, reason);
            mob_finalize(base, living, group, level)
        }
        Some(Species::CopperGolem(_)) => {
            species::copper_golem::finalize(base, living, group, level)
        }
        Some(Species::Cube(_)) => species::cube::finalize(base, living, environment, group, level),
        _ if kind.extends("AbstractSkeleton") => {
            skeleton_finalize(base, living, environment, group, level)
        }
        _ if kind == EntityKind::Spider => spider_finalize(base, living, environment, group, level),
        _ if kind.extends("AgeableMob") => ageable_finalize(base, living, group, level),
        _ => mob_finalize(base, living, group, level),
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::EntityId;
    use crate::entity::EntityBase;
    use crate::entity::ageable::DEFAULT_BABY_CHANCE;
    use crate::random::LegacyRandom;

    fn mob(kind: EntityKind) -> Entity {
        let mut base = EntityBase::new(EntityId(1), Uuid::from_u128(1), kind);
        let living = LivingState::new(&mut base, 0.0);
        Entity::new(base, EntityState::Living(Box::new(living)))
    }

    fn environment(biome: &str, difficulty: Difficulty) -> SpawnEnvironment {
        SpawnEnvironment {
            biome: BiomeId(rspigot_data::registries::biome_id(biome).unwrap()),
            difficulty: DifficultyInstance::new(difficulty, 0, 0, 1.0),
            halloween: false,
            moon_brightness: 0.0,
            structures: StructureProbe::Unknown,
        }
    }

    fn scrambled(seed: i64) -> i64 {
        seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    #[test]
    fn weapon_and_armor_enchantments_come_from_the_spawn_equipment_provider() {
        let difficulty = DifficultyInstance::new(Difficulty::Hard, 2_000_000, 4_000_000, 1.0);
        let tag =
            rspigot_data::tags::tag("minecraft:enchantment", "minecraft:on_mob_spawn_equipment")
                .unwrap();
        let (mut weapons, mut armors) = (0, 0);
        for seed in 0..300 {
            let mut zombie = mob(EntityKind::Zombie);
            let EntityState::Living(living) = &mut zombie.state else {
                panic!("living");
            };
            set_item_slot(
                living,
                EquipmentSlot::Mainhand,
                Some(stack(ItemKind::IronSword)),
            );
            set_item_slot(
                living,
                EquipmentSlot::Chest,
                Some(stack(ItemKind::IronChestplate)),
            );
            enchantment_rolls(living, &difficulty, &mut LegacyRandom::new(scrambled(seed)));
            for slot in [EquipmentSlot::Mainhand, EquipmentSlot::Chest] {
                let held = living.equipment(slot).unwrap().enchantments();
                for (name, _) in &held {
                    let index =
                        rspigot_data::registries::synced_index("minecraft:enchantment", name)
                            .unwrap();
                    assert!(tag.contains(&index));
                }
                if !held.is_empty() {
                    if slot == EquipmentSlot::Mainhand {
                        weapons += 1;
                    } else {
                        armors += 1;
                    }
                }
            }
        }
        assert!(weapons > 0);
        assert!(armors > weapons);
    }

    #[test]
    fn nothing_is_enchanted_without_special_difficulty() {
        let difficulty = DifficultyInstance::new(Difficulty::Easy, 0, 0, 1.0);
        for seed in 0..50 {
            let mut zombie = mob(EntityKind::Zombie);
            let EntityState::Living(living) = &mut zombie.state else {
                panic!("living");
            };
            set_item_slot(
                living,
                EquipmentSlot::Mainhand,
                Some(stack(ItemKind::IronSword)),
            );
            enchantment_rolls(living, &difficulty, &mut LegacyRandom::new(seed));
            assert!(
                living
                    .equipment(EquipmentSlot::Mainhand)
                    .unwrap()
                    .enchantments()
                    .is_empty()
            );
        }
    }

    #[test]
    fn table_items_land_in_their_equippable_slot_with_the_requested_drop_chance() {
        let mut zombie = mob(EntityKind::Zombie);
        let EntityState::Living(living) = &mut zombie.state else {
            panic!("living");
        };
        equip_from_table(
            living,
            vec![stack(ItemKind::IronSword), stack(ItemKind::ChainmailHelmet)],
            Some(0.0),
        );
        assert_eq!(
            living.equipment(EquipmentSlot::Mainhand).map(|s| s.item),
            Some(ItemKind::IronSword.id())
        );
        assert_eq!(
            living.equipment(EquipmentSlot::Head).map(|s| s.item),
            Some(ItemKind::ChainmailHelmet.id())
        );
        let chances = living.mob.as_ref().map(|m| m.drop_chances);
        assert_eq!(
            chances.map(|c| c[slot_index(EquipmentSlot::Head)]),
            Some(0.0)
        );
    }

    #[test]
    fn cows_in_snow_get_the_cold_variant_and_the_first_never_rolls_baby() {
        let mut cow = mob(EntityKind::Cow);
        let env = environment("minecraft:snowy_plains", Difficulty::Normal);
        let mut level = LegacyRandom::new(1);
        let mut own = LegacyRandom::new(2);
        let group = finalize_spawn(
            &mut cow,
            &env,
            SpawnReason::Natural,
            None,
            &mut level,
            &mut own,
        );
        assert_eq!(
            species::variant(&cow.base, rspigot_data::variants::VariantFamily::Cow),
            0
        );
        assert_eq!(
            group,
            Some(SpawnGroupData::Ageable {
                group_size: 1,
                should_spawn_baby: true,
                baby_chance: DEFAULT_BABY_CHANCE
            })
        );
        assert!(!cow.is_baby());
        let living = cow.living().unwrap();
        assert!(
            living
                .attributes
                .has_modifier(FOLLOW_RANGE, RANDOM_SPAWN_BONUS)
        );
    }

    #[test]
    fn a_cat_finalized_inside_a_swamp_hut_is_all_black_for_any_seed() {
        use rspigot_data::variants::VariantFamily::Cat;
        let all_black = Cat.variant_index("minecraft:all_black");
        let mut inside = environment("minecraft:plains", Difficulty::Normal);
        inside.structures = StructureProbe::Inside {
            tags: 1,
            index: |tag| (tag == "minecraft:cats_spawn_as_black").then_some(0),
        };
        for seed in 0..40 {
            let mut cat = mob(EntityKind::Cat);
            let mut level = LegacyRandom::new(seed);
            let mut own = LegacyRandom::new(seed + 1000);
            finalize_spawn(
                &mut cat,
                &inside,
                SpawnReason::Natural,
                None,
                &mut level,
                &mut own,
            );
            assert_eq!(Some(species::variant(&cat.base, Cat)), all_black);
        }
    }

    #[test]
    fn cats_get_a_variant_with_the_moon_and_a_sound_variant_at_spawn() {
        use rspigot_data::variants::VariantFamily::Cat;
        let all_black = Cat.variant_index("minecraft:all_black");
        let mut full = environment("minecraft:plains", Difficulty::Normal);
        full.moon_brightness = 1.0;
        let mut black = 0;
        let mut other = 0;
        for seed in 0..80 {
            let mut cat = mob(EntityKind::Cat);
            let mut level = LegacyRandom::new(seed);
            let mut own = LegacyRandom::new(seed + 1000);
            finalize_spawn(
                &mut cat,
                &full,
                SpawnReason::Natural,
                None,
                &mut level,
                &mut own,
            );
            let variant = species::variant(&cat.base, Cat);
            assert!(species::sound_variant(&cat.base, Cat) < Cat.sound_variants().len() as u32);
            if Some(variant) == all_black {
                black += 1;
            } else {
                other += 1;
            }
        }
        assert!(black > 0 && other > 0);
        let new_moon = environment("minecraft:plains", Difficulty::Normal);
        for seed in 0..80 {
            let mut cat = mob(EntityKind::Cat);
            let mut level = LegacyRandom::new(seed);
            let mut own = LegacyRandom::new(seed + 1000);
            finalize_spawn(
                &mut cat,
                &new_moon,
                SpawnReason::Natural,
                None,
                &mut level,
                &mut own,
            );
            assert_ne!(Some(species::variant(&cat.base, Cat)), all_black);
        }
    }

    #[test]
    fn skeletons_always_hold_a_bow() {
        let mut skeleton = mob(EntityKind::Skeleton);
        let env = environment("minecraft:plains", Difficulty::Easy);
        let mut level = LegacyRandom::new(3);
        let mut own = LegacyRandom::new(4);
        finalize_spawn(
            &mut skeleton,
            &env,
            SpawnReason::Command,
            None,
            &mut level,
            &mut own,
        );
        let living = skeleton.living().unwrap();
        assert_eq!(
            living.equipment(EquipmentSlot::Mainhand).map(|s| s.item),
            Some(ItemKind::Bow.id())
        );
    }

    fn finalized(kind: EntityKind) -> Entity {
        let mut entity = mob(kind);
        let env = environment("minecraft:plains", Difficulty::Easy);
        let mut level = LegacyRandom::new(3);
        let mut own = LegacyRandom::new(4);
        finalize_spawn(
            &mut entity,
            &env,
            SpawnReason::Command,
            None,
            &mut level,
            &mut own,
        );
        entity
    }

    #[test]
    fn stray_bogged_and_parched_hold_a_bow() {
        for kind in [EntityKind::Stray, EntityKind::Bogged, EntityKind::Parched] {
            let entity = finalized(kind);
            assert_eq!(
                entity
                    .living()
                    .unwrap()
                    .equipment(EquipmentSlot::Mainhand)
                    .map(|s| s.item),
                Some(ItemKind::Bow.id()),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_wither_skeleton_holds_a_stone_sword_wears_nothing_and_hits_for_four() {
        let mut entity = finalized(EntityKind::WitherSkeleton);
        let EntityState::Living(living) = &mut entity.state else {
            panic!("living");
        };
        assert_eq!(
            living.equipment(EquipmentSlot::Mainhand).map(|s| s.item),
            Some(ItemKind::StoneSword.id())
        );
        for slot in [
            EquipmentSlot::Head,
            EquipmentSlot::Chest,
            EquipmentSlot::Legs,
            EquipmentSlot::Feet,
        ] {
            assert!(living.equipment(slot).is_none());
        }
        let effects = crate::effect::ActiveEffects::default();
        assert_eq!(
            living.attributes.value(living::ATTACK_DAMAGE, &effects),
            4.0
        );
    }

    #[test]
    fn zombies_roll_reinforcements_and_knockback_bonus() {
        let mut zombie = mob(EntityKind::Zombie);
        let env = environment("minecraft:plains", Difficulty::Hard);
        let mut level = LegacyRandom::new(5);
        let mut own = LegacyRandom::new(6);
        let group = finalize_spawn(
            &mut zombie,
            &env,
            SpawnReason::Natural,
            None,
            &mut level,
            &mut own,
        );
        assert!(matches!(group, Some(SpawnGroupData::Zombie { .. })));
        let living = zombie.living().unwrap();
        assert!(
            living
                .attributes
                .has_modifier(KNOCKBACK_RESISTANCE, RANDOM_SPAWN_BONUS)
        );
    }

    #[test]
    fn husks_finalize_like_zombies_and_roll_pick_up_loot_twice() {
        let env = environment("minecraft:desert", Difficulty::Hard);
        let mut babies = 0;
        for seed in 0..400 {
            let mut husk = mob(EntityKind::Husk);
            let mut level = LegacyRandom::new(seed);
            let mut own = LegacyRandom::new(seed + 1000);
            let group = finalize_spawn(
                &mut husk,
                &env,
                SpawnReason::Natural,
                None,
                &mut level,
                &mut own,
            );
            assert!(matches!(group, Some(SpawnGroupData::Zombie { .. })));
            assert!(
                husk.living()
                    .unwrap()
                    .attributes
                    .has_modifier(KNOCKBACK_RESISTANCE, RANDOM_SPAWN_BONUS)
            );
            if husk.is_baby() {
                babies += 1;
            }
        }
        assert!((5..=45).contains(&babies), "{babies}");
    }

    #[test]
    fn armor_tiers_map_to_vanilla_items() {
        assert_eq!(
            equipment_for_slot(EquipmentSlot::Head, 0),
            Some(ItemKind::LeatherHelmet)
        );
        assert_eq!(
            equipment_for_slot(EquipmentSlot::Feet, 5),
            Some(ItemKind::DiamondBoots)
        );
        assert_eq!(equipment_for_slot(EquipmentSlot::Legs, 6), None);
        assert_eq!(equipment_for_slot(EquipmentSlot::Mainhand, 1), None);
    }

    struct Script {
        floats: Vec<f32>,
        int: i32,
    }

    impl RandomSource for Script {
        fn next_float(&mut self) -> f32 {
            if self.floats.is_empty() {
                0.9
            } else {
                self.floats.remove(0)
            }
        }

        fn next_int(&mut self, _: i32) -> i32 {
            self.int
        }

        fn next_double(&mut self) -> f64 {
            0.5
        }

        fn next_boolean(&mut self) -> bool {
            false
        }

        fn next_gaussian(&mut self) -> f64 {
            0.0
        }
    }

    fn jockey_of(kind: EntityKind, floats: Vec<f32>, int: i32) -> Option<Jockey> {
        let mut entity = mob(kind);
        let env = environment("minecraft:plains", Difficulty::Normal);
        let mut own = LegacyRandom::new(2);
        finalize_spawn(
            &mut entity,
            &env,
            SpawnReason::Natural,
            None,
            &mut Script { floats, int },
            &mut own,
        );
        entity
            .living()
            .and_then(|living| living.mob.as_ref())
            .and_then(|mob| mob.jockey)
    }

    #[test]
    fn a_baby_zombie_rolls_a_chicken_jockey_and_a_spider_a_skeleton_rider() {
        let existing = vec![0.9, 0.9, 0.0, 0.01];
        assert_eq!(
            jockey_of(EntityKind::Zombie, existing, 5),
            Some(Jockey::ExistingChicken)
        );
        let fresh = vec![0.9, 0.9, 0.0, 0.5, 0.01];
        assert_eq!(
            jockey_of(EntityKind::Zombie, fresh, 5),
            Some(Jockey::NewChicken)
        );
        let adult = vec![0.9, 0.9, 0.9, 0.01];
        assert_eq!(jockey_of(EntityKind::Zombie, adult, 5), None);
        assert_eq!(
            jockey_of(EntityKind::Spider, Vec::new(), 0),
            Some(Jockey::SkeletonRider)
        );
        assert_eq!(jockey_of(EntityKind::Spider, Vec::new(), 1), None);
        assert_eq!(jockey_of(EntityKind::Cow, Vec::new(), 0), None);
    }

    #[test]
    fn only_a_natural_adult_husk_plans_a_camel_husk_ride() {
        let adult = vec![0.9; 12];
        assert_eq!(
            jockey_of(EntityKind::Husk, adult, 5),
            Some(Jockey::CamelHuskRider)
        );
        let mut husk = mob(EntityKind::Husk);
        let env = environment("minecraft:desert", Difficulty::Normal);
        let mut own = LegacyRandom::new(2);
        finalize_spawn(
            &mut husk,
            &env,
            SpawnReason::Command,
            None,
            &mut LegacyRandom::new(4),
            &mut own,
        );
        assert_eq!(
            husk.living()
                .and_then(|living| living.mob.as_ref())
                .and_then(|mob| mob.jockey),
            None
        );
        assert_eq!(jockey_of(EntityKind::Zombie, vec![0.9; 12], 5), None);
    }

    fn stick_for(slot_name: &str) -> ItemStack {
        let mut stack = ItemStack::new(
            rspigot_items::ItemKind::Stick.id(),
            std::num::NonZeroU8::MIN,
        );
        stack.components.insert(
            "minecraft:equippable",
            rspigot_nbt::Compound::new().with("slot", slot_name),
        );
        stack
    }

    #[test]
    fn equipment_tables_honour_the_equippable_component() {
        let mut base = EntityBase::new(
            EntityId(1),
            Uuid::nil(),
            rspigot_entities::EntityKind::Zombie,
        );
        let mut living = crate::entity::living::LivingState::new(&mut base, 0.0);
        equip_from_table(&mut living, vec![stick_for("legs")], None);
        assert!(living.equipment(EquipmentSlot::Legs).is_some());
    }
}
