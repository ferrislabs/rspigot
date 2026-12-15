use rspigot_items::{EquipmentSlot, ModifierOperation};

use crate::effect::{
    ActiveEffects, AttributeModifier, AttributeOperation, AttributeState, effect_attributes,
    player_base,
};
use crate::ids::ItemId;
use crate::item::ItemStack;
use rspigot_nbt::Tag;

pub const ATTRIBUTE_MODIFIERS: &str = "minecraft:attribute_modifiers";
const ATTRIBUTE_REGISTRY: &str = "minecraft:attribute";

pub const MAX_HEALTH: &str = "minecraft:max_health";
pub const MAX_ABSORPTION: &str = "minecraft:max_absorption";
pub const ATTACK_DAMAGE: &str = "minecraft:attack_damage";
pub const ATTACK_SPEED: &str = "minecraft:attack_speed";
pub const ATTACK_KNOCKBACK: &str = "minecraft:attack_knockback";
pub const ARMOR: &str = "minecraft:armor";
pub const ARMOR_TOUGHNESS: &str = "minecraft:armor_toughness";
pub const SAFE_FALL_DISTANCE: &str = "minecraft:safe_fall_distance";
pub const FALL_DAMAGE_MULTIPLIER: &str = "minecraft:fall_damage_multiplier";
pub const KNOCKBACK_RESISTANCE: &str = "minecraft:knockback_resistance";
pub const MOVEMENT_SPEED: &str = "minecraft:movement_speed";
pub const LUCK: &str = "minecraft:luck";

const RANGES: [(&str, f64, f64); 21] = [
    (MAX_HEALTH, 1.0, 1024.0),
    (MAX_ABSORPTION, 0.0, 2048.0),
    (ATTACK_DAMAGE, 0.0, 2048.0),
    (ATTACK_SPEED, 0.0, 1024.0),
    (ATTACK_KNOCKBACK, 0.0, 5.0),
    (ARMOR, 0.0, 30.0),
    (ARMOR_TOUGHNESS, 0.0, 20.0),
    (SAFE_FALL_DISTANCE, -1024.0, 1024.0),
    (FALL_DAMAGE_MULTIPLIER, 0.0, 100.0),
    (KNOCKBACK_RESISTANCE, -2.0, 1.0),
    (MOVEMENT_SPEED, 0.0, 1024.0),
    ("minecraft:scale", 0.0625, 16.0),
    ("minecraft:step_height", 0.0, 10.0),
    ("minecraft:gravity", -1.0, 1.0),
    ("minecraft:jump_strength", 0.0, 32.0),
    ("minecraft:block_interaction_range", 0.0, 64.0),
    ("minecraft:entity_interaction_range", 0.0, 64.0),
    ("minecraft:sneaking_speed", 0.0, 1.0),
    ("minecraft:movement_efficiency", 0.0, 1.0),
    ("minecraft:water_movement_efficiency", 0.0, 1.0),
    ("minecraft:explosion_knockback_resistance", 0.0, 1.0),
];

const SYNCABLE: [&str; 14] = [
    "minecraft:burning_time",
    "minecraft:explosion_knockback_resistance",
    "minecraft:mining_efficiency",
    "minecraft:oxygen_bonus",
    "minecraft:sneaking_speed",
    "minecraft:submerged_mining_speed",
    "minecraft:water_movement_efficiency",
    MAX_HEALTH,
    MAX_ABSORPTION,
    ATTACK_SPEED,
    ARMOR,
    ARMOR_TOUGHNESS,
    SAFE_FALL_DISTANCE,
    FALL_DAMAGE_MULTIPLIER,
];

pub fn is_syncable(attribute: &str) -> bool {
    SYNCABLE.contains(&attribute)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttributeId {
    FollowRange,
    TemptRange,
    StepHeight,
    MaxHealth,
    JumpStrength,
    Gravity,
}

impl AttributeId {
    pub const COUNT: usize = 6;
    pub const ALL: [Self; Self::COUNT] = [
        Self::FollowRange,
        Self::TemptRange,
        Self::StepHeight,
        Self::MaxHealth,
        Self::JumpStrength,
        Self::Gravity,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::FollowRange => "minecraft:follow_range",
            Self::TemptRange => "minecraft:tempt_range",
            Self::StepHeight => "minecraft:step_height",
            Self::MaxHealth => MAX_HEALTH,
            Self::JumpStrength => "minecraft:jump_strength",
            Self::Gravity => "minecraft:gravity",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|id| id.name() == name)
    }

    pub const fn range(self) -> Option<(f64, f64)> {
        match self {
            Self::MaxHealth => Some((1.0, 1024.0)),
            Self::StepHeight => Some((0.0, 10.0)),
            Self::Gravity => Some((-1.0, 1.0)),
            Self::JumpStrength => Some((0.0, 32.0)),
            Self::FollowRange | Self::TemptRange => None,
        }
    }
}

pub fn sanitize(attribute: &str, value: f64) -> f64 {
    clamp_to_range(
        RANGES
            .iter()
            .find(|(name, _, _)| *name == attribute)
            .map(|(_, min, max)| (*min, *max)),
        value,
    )
}

pub fn clamp_to_range(range: Option<(f64, f64)>, value: f64) -> f64 {
    match range {
        Some((min, _)) if value.is_nan() => min,
        Some((min, max)) => value.clamp(min, max),
        None => value,
    }
}

pub fn fold_terms(
    base: f64,
    terms: impl Iterator<Item = (AttributeOperation, f64)> + Clone,
) -> f64 {
    let operation = |kind: AttributeOperation| {
        terms
            .clone()
            .filter(move |(operation, _)| *operation == kind)
            .map(|(_, amount)| amount)
    };
    let base = base + operation(AttributeOperation::AddValue).sum::<f64>();
    let mut result = base;
    for amount in operation(AttributeOperation::AddMultipliedBase) {
        result += base * amount;
    }
    for amount in operation(AttributeOperation::AddMultipliedTotal) {
        result *= 1.0 + amount;
    }
    result
}

pub fn value(state: &AttributeState) -> f64 {
    sanitize(
        state.attribute,
        fold_terms(
            state.base,
            state.modifiers.iter().map(|m| (m.operation, m.amount)),
        ),
    )
}

const fn operation(operation: ModifierOperation) -> AttributeOperation {
    match operation {
        ModifierOperation::AddValue => AttributeOperation::AddValue,
        ModifierOperation::AddMultipliedBase => AttributeOperation::AddMultipliedBase,
        ModifierOperation::AddMultipliedTotal => AttributeOperation::AddMultipliedTotal,
    }
}

pub fn equipment_modifiers(
    slot: EquipmentSlot,
    item: ItemId,
) -> impl Iterator<Item = (&'static str, AttributeModifier)> {
    item.kind()
        .map_or(&[][..], |kind| kind.attribute_modifiers())
        .iter()
        .filter(move |m| m.slot.contains(slot))
        .map(|m| {
            (
                m.attribute,
                AttributeModifier {
                    id: std::borrow::Cow::Borrowed(m.id),
                    amount: m.amount,
                    operation: operation(m.operation),
                },
            )
        })
}

fn registered_attribute(name: &str) -> Option<&'static str> {
    let name = if name.contains(':') {
        std::borrow::Cow::Borrowed(name)
    } else {
        std::borrow::Cow::Owned(format!("minecraft:{name}"))
    };
    rspigot_data::registries::static_entries(ATTRIBUTE_REGISTRY)?
        .iter()
        .copied()
        .find(|known| *known == name)
}

fn slot_group(name: &str) -> Option<rspigot_items::SlotGroup> {
    use rspigot_items::SlotGroup as Group;
    Some(match name {
        "any" => Group::Any,
        "mainhand" => Group::Mainhand,
        "offhand" => Group::Offhand,
        "hand" => Group::Hand,
        "feet" => Group::Feet,
        "legs" => Group::Legs,
        "chest" => Group::Chest,
        "head" => Group::Head,
        "armor" => Group::Armor,
        "body" => Group::Body,
        "saddle" => Group::Saddle,
        _ => return None,
    })
}

fn parse_operation(name: &str) -> Option<AttributeOperation> {
    Some(match name {
        "add_value" => AttributeOperation::AddValue,
        "add_multiplied_base" => AttributeOperation::AddMultipliedBase,
        "add_multiplied_total" => AttributeOperation::AddMultipliedTotal,
        _ => return None,
    })
}

fn component_modifier(
    slot: EquipmentSlot,
    entry: &Tag,
) -> Option<(&'static str, AttributeModifier)> {
    let entry = entry.as_compound()?;
    let attribute = registered_attribute(entry.get_str("type")?)?;
    let group = slot_group(entry.get_str("slot").unwrap_or("any"))?;
    if !group.contains(slot) {
        return None;
    }
    let operation = parse_operation(entry.get_str("operation")?)?;
    Some((
        attribute,
        AttributeModifier {
            id: std::borrow::Cow::Owned(entry.get_str("id")?.to_owned()),
            amount: entry
                .get_f64("amount")
                .filter(|amount| amount.is_finite())?,
            operation,
        },
    ))
}

pub fn worn_modifiers(
    slot: EquipmentSlot,
    item: ItemId,
    component: Option<&Tag>,
) -> Vec<(&'static str, AttributeModifier)> {
    match component {
        Some(Tag::List(entries)) => entries
            .iter()
            .filter_map(|entry| component_modifier(slot, entry))
            .collect(),
        _ => equipment_modifiers(slot, item).collect(),
    }
}

pub fn enchantment_modifiers(
    slot: EquipmentSlot,
    stack: &ItemStack,
) -> Vec<(&'static str, AttributeModifier)> {
    enchantment_modifiers_for(slot, &crate::enchant::levels(stack))
}

pub fn enchantment_modifiers_for(
    slot: EquipmentSlot,
    levels: &[(String, u8)],
) -> Vec<(&'static str, AttributeModifier)> {
    let mut out = Vec::new();
    for (name, level) in levels {
        let Some(effects) = rspigot_data::enchantments::effects(name) else {
            continue;
        };
        let in_slot = effects
            .slots
            .iter()
            .any(|group| slot_group(group).is_some_and(|group| group.contains(slot)));
        if !in_slot {
            continue;
        }
        for entry in effects.attributes {
            let (Some(attribute), Some(operation)) = (
                registered_attribute(entry.attribute),
                parse_operation(entry.operation),
            ) else {
                continue;
            };
            out.push((
                attribute,
                AttributeModifier {
                    id: std::borrow::Cow::Owned(format!("{}/{}", entry.id, slot.name())),
                    amount: f64::from(entry.amount.calculate(i32::from(*level))),
                    operation,
                },
            ));
        }
    }
    out
}

pub fn stack_modifiers(
    slot: EquipmentSlot,
    stack: &ItemStack,
) -> Vec<(&'static str, AttributeModifier)> {
    worn_modifiers(slot, stack.item, stack.components.get(ATTRIBUTE_MODIFIERS))
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Attributes {
    pub states: Vec<AttributeState>,
}

impl Attributes {
    pub fn of(effects: &ActiveEffects, equipment: &[(EquipmentSlot, &ItemStack)]) -> Self {
        let mut states = effect_attributes(effects);
        for (slot, stack) in equipment {
            let modifiers = stack_modifiers(*slot, stack)
                .into_iter()
                .chain(enchantment_modifiers(*slot, stack));
            for (attribute, modifier) in modifiers {
                match states.iter_mut().find(|s| s.attribute == attribute) {
                    Some(state) => state.modifiers.push(modifier),
                    None => states.push(AttributeState {
                        attribute,
                        base: player_base(attribute),
                        modifiers: vec![modifier],
                    }),
                }
            }
        }
        Self { states }
    }

    pub fn with_base(mut self, attribute: &'static str, base: f64) -> Self {
        match self.states.iter_mut().find(|s| s.attribute == attribute) {
            Some(state) => state.base = base,
            None => self.states.push(AttributeState {
                attribute,
                base,
                modifiers: Vec::new(),
            }),
        }
        self
    }

    pub fn with_instance(mut self, edit: &crate::entity::living::AttributeInstance) -> Self {
        match self
            .states
            .iter_mut()
            .find(|s| s.attribute == edit.attribute)
        {
            Some(state) => {
                state.base = edit.base;
                state.modifiers.extend(edit.modifiers.iter().cloned());
            }
            None => self.states.push(AttributeState {
                attribute: edit.attribute,
                base: edit.base,
                modifiers: edit.modifiers.clone(),
            }),
        }
        self
    }

    pub fn get(&self, attribute: &str) -> f64 {
        self.states
            .iter()
            .find(|s| s.attribute == attribute)
            .map_or_else(|| sanitize(attribute, player_base(attribute)), value)
    }

    pub fn state(&self, attribute: &'static str) -> AttributeState {
        self.states
            .iter()
            .find(|s| s.attribute == attribute)
            .cloned()
            .unwrap_or(AttributeState {
                attribute,
                base: player_base(attribute),
                modifiers: Vec::new(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{EffectDuration, EffectId, EffectInstance};
    use rspigot_nbt::{Compound, Tag};

    fn effect(name: &str, amplifier: u8) -> EffectInstance {
        EffectInstance::new(
            EffectId::from_name(name).unwrap(),
            EffectDuration::Ticks(100),
            amplifier,
            true,
        )
    }

    fn item(name: &str) -> ItemStack {
        ItemStack::new(
            rspigot_items::ItemKind::from_name(name).unwrap().id(),
            std::num::NonZeroU8::MIN,
        )
    }

    fn with_modifiers(mut stack: ItemStack, entries: Vec<Tag>) -> ItemStack {
        stack
            .components
            .insert(ATTRIBUTE_MODIFIERS, Tag::List(entries));
        stack
    }

    fn entry(attribute: &str, amount: f64, operation: &str, slot: &str) -> Tag {
        Tag::Compound(
            Compound::new()
                .with("type", attribute)
                .with("id", "test:mod")
                .with("amount", amount)
                .with("operation", operation)
                .with("slot", slot),
        )
    }

    fn of(effects: &ActiveEffects, worn: &[(EquipmentSlot, ItemStack)]) -> Attributes {
        let borrowed: Vec<(EquipmentSlot, &ItemStack)> =
            worn.iter().map(|(slot, stack)| (*slot, stack)).collect();
        Attributes::of(effects, &borrowed)
    }

    #[test]
    fn the_luck_effects_raise_and_lower_the_luck_attribute() {
        let mut effects = ActiveEffects::default();
        assert_eq!(of(&effects, &[]).get(LUCK), 0.0);
        let _ = effects.apply(effect("minecraft:luck", 2));
        assert_eq!(of(&effects, &[]).get(LUCK), 3.0);
        let mut unlucky = ActiveEffects::default();
        let _ = unlucky.apply(effect("minecraft:unluck", 1));
        assert_eq!(of(&unlucky, &[]).get(LUCK), -2.0);
    }

    #[test]
    fn a_stack_modifier_replaces_the_defaults_of_the_item_for_its_slot() {
        let relic = with_modifiers(
            item("diamond_sword"),
            vec![entry(ATTACK_DAMAGE, 5.0, "add_value", "mainhand")],
        );
        let held = [(EquipmentSlot::Mainhand, relic.clone())];
        let attributes = of(&ActiveEffects::default(), &held);
        assert_eq!(attributes.get(ATTACK_DAMAGE), 6.0);
        assert_eq!(attributes.get(ATTACK_SPEED), 4.0);
        let offhand = [(EquipmentSlot::Offhand, relic)];
        assert_eq!(
            of(&ActiveEffects::default(), &offhand).get(ATTACK_DAMAGE),
            1.0
        );
    }

    #[test]
    fn an_empty_list_removes_the_defaults() {
        let bare = with_modifiers(item("diamond_chestplate"), Vec::new());
        let worn = [(EquipmentSlot::Chest, bare)];
        let attributes = of(&ActiveEffects::default(), &worn);
        assert_eq!(attributes.get(ARMOR), 0.0);
        assert_eq!(attributes.get(ARMOR_TOUGHNESS), 0.0);
    }

    #[test]
    fn a_stack_replaces_the_default_armor_and_a_slot_mismatch_does_nothing() {
        let plated = with_modifiers(
            item("diamond_chestplate"),
            vec![entry(ARMOR, 2.0, "add_value", "chest")],
        );
        let worn = [(EquipmentSlot::Chest, plated)];
        let attributes = of(&ActiveEffects::default(), &worn);
        assert_eq!(attributes.get(ARMOR), 2.0);
        assert_eq!(attributes.get(ARMOR_TOUGHNESS), 0.0);
        let wrong = with_modifiers(
            item("diamond_chestplate"),
            vec![entry(ARMOR, 7.0, "add_value", "feet")],
        );
        let worn = [(EquipmentSlot::Chest, wrong)];
        assert_eq!(of(&ActiveEffects::default(), &worn).get(ARMOR), 0.0);
    }

    #[test]
    fn stack_modifiers_apply_their_operations_in_vanilla_order_and_groups_match() {
        let tool = with_modifiers(
            item("stick"),
            vec![
                entry(ATTACK_DAMAGE, 1.0, "add_value", "hand"),
                entry(ATTACK_DAMAGE, 0.5, "add_multiplied_base", "any"),
                entry(ATTACK_DAMAGE, 1.0, "add_multiplied_total", "mainhand"),
                entry(ATTACK_DAMAGE, 100.0, "add_value", "armor"),
            ],
        );
        let held = [(EquipmentSlot::Mainhand, tool)];
        let attributes = of(&ActiveEffects::default(), &held);
        assert_eq!(attributes.get(ATTACK_DAMAGE), 6.0);
    }

    #[test]
    fn invalid_stack_entries_are_skipped() {
        let junk = with_modifiers(
            item("stick"),
            vec![
                entry("minecraft:nope", 1.0, "add_value", "any"),
                entry(ATTACK_DAMAGE, 1.0, "bad", "any"),
                entry(ATTACK_DAMAGE, 1.0, "add_value", "bad"),
                Tag::Int(3),
                entry(ATTACK_DAMAGE, 2.0, "add_value", "any"),
            ],
        );
        let held = [(EquipmentSlot::Mainhand, junk)];
        assert_eq!(of(&ActiveEffects::default(), &held).get(ATTACK_DAMAGE), 3.0);
    }

    #[test]
    fn defaults_are_the_player_bases() {
        let attributes = Attributes::default();
        assert_eq!(attributes.get(MAX_HEALTH), 20.0);
        assert_eq!(attributes.get(ATTACK_DAMAGE), 1.0);
        assert_eq!(attributes.get(ATTACK_SPEED), 4.0);
        assert_eq!(attributes.get(SAFE_FALL_DISTANCE), 3.0);
        assert_eq!(attributes.get(FALL_DAMAGE_MULTIPLIER), 1.0);
        assert_eq!(attributes.get(ARMOR), 0.0);
    }

    #[test]
    fn held_sword_and_strength_add_attack_damage() {
        let mut effects = ActiveEffects::default();
        let _ = effects.apply(effect("strength", 1));
        let held = [(EquipmentSlot::Mainhand, item("diamond_sword"))];
        let attributes = of(&effects, &held);
        assert_eq!(attributes.get(ATTACK_DAMAGE), 1.0 + 6.0 + 6.0);
        assert!((attributes.get(ATTACK_SPEED) - 1.6).abs() < 1e-6);
        let offhand = [(EquipmentSlot::Offhand, item("diamond_sword"))];
        assert_eq!(
            of(&ActiveEffects::default(), &offhand).get(ATTACK_DAMAGE),
            1.0
        );
    }

    #[test]
    fn jump_boost_and_health_boost_raise_their_attributes() {
        let mut effects = ActiveEffects::default();
        let _ = effects.apply(effect("jump_boost", 1));
        let _ = effects.apply(effect("health_boost", 0));
        let attributes = Attributes::of(&effects, &[]);
        assert_eq!(attributes.get(SAFE_FALL_DISTANCE), 5.0);
        assert_eq!(attributes.get(MAX_HEALTH), 24.0);
    }

    #[test]
    fn armor_pieces_stack_and_operations_follow_vanilla_order() {
        let worn = [
            (EquipmentSlot::Head, item("diamond_helmet")),
            (EquipmentSlot::Chest, item("diamond_chestplate")),
            (EquipmentSlot::Mainhand, item("diamond_helmet")),
        ];
        let attributes = of(&ActiveEffects::default(), &worn);
        assert_eq!(attributes.get(ARMOR), 3.0 + 8.0);
        assert_eq!(attributes.get(ARMOR_TOUGHNESS), 4.0);
        let state = AttributeState {
            attribute: ATTACK_DAMAGE,
            base: 2.0,
            modifiers: vec![
                AttributeModifier {
                    id: "a".into(),
                    amount: 1.0,
                    operation: AttributeOperation::AddValue,
                },
                AttributeModifier {
                    id: "b".into(),
                    amount: 0.5,
                    operation: AttributeOperation::AddMultipliedBase,
                },
                AttributeModifier {
                    id: "c".into(),
                    amount: 1.0,
                    operation: AttributeOperation::AddMultipliedTotal,
                },
            ],
        };
        assert_eq!(value(&state), 9.0);
        assert_eq!(sanitize(MAX_HEALTH, 0.0), 1.0);
        assert_eq!(sanitize(ARMOR, 99.0), 30.0);
        assert_eq!(sanitize(ARMOR, f64::NAN), 0.0);
        assert_eq!(sanitize("minecraft:scale", 0.0), 0.0625);
        assert_eq!(sanitize("minecraft:scale", 100.0), 16.0);
        assert_eq!(sanitize("minecraft:gravity", 0.08), 0.08);
    }

    #[test]
    fn a_new_base_keeps_the_modifiers_and_its_range() {
        let mut effects = ActiveEffects::default();
        let _ = effects.apply(effect("speed", 1));
        let attributes = Attributes::of(&effects, &[]).with_base(MOVEMENT_SPEED, 0.2);
        let state = attributes.state(MOVEMENT_SPEED);
        assert_eq!(state.base, 0.2);
        assert_eq!(state.modifiers.len(), 1);
        assert!((attributes.get(MOVEMENT_SPEED) - 0.2 * 1.4).abs() < 1e-6);

        let still = Attributes::default().with_base(MOVEMENT_SPEED, -0.5);
        assert_eq!(still.state(MOVEMENT_SPEED).base, -0.5);
        assert!(still.state(MOVEMENT_SPEED).modifiers.is_empty());
        assert_eq!(still.get(MOVEMENT_SPEED), 0.0);
    }

    fn enchanted(name: &str, enchantment: &str, level: u8) -> ItemStack {
        let mut stack = item(name);
        crate::enchant::set_levels(&mut stack, &[(enchantment.to_owned(), level)]);
        stack
    }

    fn worn(slot: EquipmentSlot, stack: &ItemStack) -> Attributes {
        Attributes::of(&ActiveEffects::default(), &[(slot, stack)])
    }

    #[test]
    fn aqua_affinity_multiplies_submerged_mining_speed_by_five() {
        let helmet = enchanted("iron_helmet", "minecraft:aqua_affinity", 1);
        let attributes = worn(EquipmentSlot::Head, &helmet);
        assert!((attributes.get("minecraft:submerged_mining_speed") - 1.0).abs() < 1e-6);
        let bare = worn(EquipmentSlot::Head, &item("iron_helmet"));
        assert!((bare.get("minecraft:submerged_mining_speed") - 0.2).abs() < 1e-6);
    }

    #[test]
    fn enchantment_attributes_only_apply_in_their_slot() {
        let helmet = enchanted("iron_helmet", "minecraft:aqua_affinity", 1);
        let in_hand = worn(EquipmentSlot::Mainhand, &helmet);
        assert!((in_hand.get("minecraft:submerged_mining_speed") - 0.2).abs() < 1e-6);
    }

    #[test]
    fn depth_strider_respiration_and_swift_sneak_add_their_levels() {
        let boots = enchanted("iron_boots", "minecraft:depth_strider", 3);
        let water = worn(EquipmentSlot::Feet, &boots).get("minecraft:water_movement_efficiency");
        assert!((water - 1.0).abs() < 1e-5, "{water}");
        let helmet = enchanted("iron_helmet", "minecraft:respiration", 2);
        assert_eq!(
            worn(EquipmentSlot::Head, &helmet).get("minecraft:oxygen_bonus"),
            2.0
        );
        let legs = enchanted("iron_leggings", "minecraft:swift_sneak", 2);
        let sneak = worn(EquipmentSlot::Legs, &legs).get("minecraft:sneaking_speed");
        assert!((sneak - 0.6).abs() < 1e-6, "{sneak}");
    }

    #[test]
    fn fire_and_blast_protection_set_burning_time_and_explosion_resistance() {
        let fire = enchanted("iron_chestplate", "minecraft:fire_protection", 4);
        let burning = worn(EquipmentSlot::Chest, &fire).get("minecraft:burning_time");
        assert!((burning - 0.4).abs() < 1e-6, "{burning}");
        let blast = enchanted("iron_chestplate", "minecraft:blast_protection", 4);
        let resistance =
            worn(EquipmentSlot::Chest, &blast).get("minecraft:explosion_knockback_resistance");
        assert!((resistance - 0.6).abs() < 1e-6, "{resistance}");
    }

    #[test]
    fn efficiency_adds_level_squared_plus_one_to_mining_efficiency() {
        let pickaxe = enchanted("iron_pickaxe", "minecraft:efficiency", 3);
        assert_eq!(
            worn(EquipmentSlot::Mainhand, &pickaxe).get("minecraft:mining_efficiency"),
            10.0
        );
        assert_eq!(
            worn(EquipmentSlot::Offhand, &pickaxe).get("minecraft:mining_efficiency"),
            0.0
        );
    }

    struct Fixed {
        enchantment: &'static str,
        slot: &'static str,
        attribute: &'static str,
        operation: AttributeOperation,
        base: f32,
        step: f32,
        squared: bool,
    }

    const THIRD: f32 = 0.333_333_34;

    const FIXED: [Fixed; 7] = [
        Fixed {
            enchantment: "minecraft:aqua_affinity",
            slot: "head",
            attribute: "minecraft:submerged_mining_speed",
            operation: AttributeOperation::AddMultipliedTotal,
            base: 4.0,
            step: 4.0,
            squared: false,
        },
        Fixed {
            enchantment: "minecraft:depth_strider",
            slot: "feet",
            attribute: "minecraft:water_movement_efficiency",
            operation: AttributeOperation::AddValue,
            base: THIRD,
            step: THIRD,
            squared: false,
        },
        Fixed {
            enchantment: "minecraft:respiration",
            slot: "head",
            attribute: "minecraft:oxygen_bonus",
            operation: AttributeOperation::AddValue,
            base: 1.0,
            step: 1.0,
            squared: false,
        },
        Fixed {
            enchantment: "minecraft:swift_sneak",
            slot: "legs",
            attribute: "minecraft:sneaking_speed",
            operation: AttributeOperation::AddValue,
            base: 0.15,
            step: 0.15,
            squared: false,
        },
        Fixed {
            enchantment: "minecraft:fire_protection",
            slot: "armor",
            attribute: "minecraft:burning_time",
            operation: AttributeOperation::AddMultipliedBase,
            base: -0.15,
            step: -0.15,
            squared: false,
        },
        Fixed {
            enchantment: "minecraft:blast_protection",
            slot: "armor",
            attribute: "minecraft:explosion_knockback_resistance",
            operation: AttributeOperation::AddValue,
            base: 0.15,
            step: 0.15,
            squared: false,
        },
        Fixed {
            enchantment: "minecraft:efficiency",
            slot: "mainhand",
            attribute: "minecraft:mining_efficiency",
            operation: AttributeOperation::AddValue,
            base: 1.0,
            step: 0.0,
            squared: true,
        },
    ];

    const SLOTS: [EquipmentSlot; 7] = [
        EquipmentSlot::Mainhand,
        EquipmentSlot::Offhand,
        EquipmentSlot::Feet,
        EquipmentSlot::Legs,
        EquipmentSlot::Chest,
        EquipmentSlot::Head,
        EquipmentSlot::Body,
    ];

    #[test]
    fn the_generic_path_gives_the_modifiers_of_the_old_hard_coded_table() {
        for fixed in &FIXED {
            let max = rspigot_data::enchantments::by_name(fixed.enchantment)
                .unwrap()
                .max_level;
            let group = slot_group(fixed.slot).unwrap();
            let path = fixed.enchantment.trim_start_matches("minecraft:");
            for level in 1..=max {
                for slot in SLOTS {
                    let got =
                        enchantment_modifiers_for(slot, &[(fixed.enchantment.to_owned(), level)]);
                    if !group.contains(slot) {
                        assert!(got.is_empty(), "{} {slot:?}", fixed.enchantment);
                        continue;
                    }
                    let amount = if fixed.squared {
                        (i32::from(level) * i32::from(level)) as f32 + fixed.base
                    } else {
                        fixed.base + fixed.step * (i32::from(level) - 1) as f32
                    };
                    let [(attribute, modifier)] = got.as_slice() else {
                        panic!("one modifier for {}", fixed.enchantment)
                    };
                    assert_eq!(*attribute, fixed.attribute);
                    assert_eq!(
                        modifier.id,
                        format!("minecraft:enchantment.{path}/{}", slot.name())
                    );
                    assert_eq!(
                        modifier.amount,
                        f64::from(amount),
                        "{} {level}",
                        fixed.enchantment
                    );
                    assert_eq!(modifier.operation, fixed.operation);
                }
            }
        }
    }

    #[test]
    fn an_enchantment_without_attributes_and_an_unknown_one_give_nothing() {
        let sharp = [("minecraft:sharpness".to_owned(), 5)];
        assert!(enchantment_modifiers_for(EquipmentSlot::Mainhand, &sharp).is_empty());
        let missing = [("t:missing".to_owned(), 1)];
        assert!(enchantment_modifiers_for(EquipmentSlot::Mainhand, &missing).is_empty());
    }

    #[test]
    fn attribute_ids_name_and_range_match_the_string_tables() {
        for id in AttributeId::ALL {
            assert_eq!(AttributeId::from_name(id.name()), Some(id));
            assert_eq!(AttributeId::ALL[id.index()], id);
            let table = RANGES
                .iter()
                .find(|(name, _, _)| *name == id.name())
                .map(|(_, min, max)| (*min, *max));
            assert_eq!(id.range(), table, "{}", id.name());
        }
        assert_eq!(AttributeId::from_name("minecraft:armor"), None);
    }
}
