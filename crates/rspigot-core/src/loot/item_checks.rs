use std::num::NonZeroU8;

use rspigot_data::loot::{
    AttributeModifierPredicate, CollectionPredicate, EffectPredicate, EnchantmentPredicate,
    FireworkExplosionPredicate, IntRange, ItemCheck, ItemPredicate,
};
use rspigot_data::registries;
use rspigot_data::tags::HolderSet;
use rspigot_domain::item::ItemStack;
use rspigot_domain::potion::PotionContents;
use rspigot_domain::stack_components;
use rspigot_nbt::{Compound, Tag};
use serde_json::{Map, Number, Value};

use super::{enchantment_matches, item_matches};

const DAMAGE: &str = "minecraft:damage";
const MAX_DAMAGE: &str = "minecraft:max_damage";
const STORED_ENCHANTMENTS: &str = "minecraft:stored_enchantments";
const CUSTOM_DATA: &str = "minecraft:custom_data";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const CONTAINER: &str = "minecraft:container";
const BUNDLE_CONTENTS: &str = "minecraft:bundle_contents";
const ATTRIBUTE_MODIFIERS: &str = "minecraft:attribute_modifiers";
const FIREWORK_EXPLOSION: &str = "minecraft:firework_explosion";
const FIREWORKS: &str = "minecraft:fireworks";
const JUKEBOX_PLAYABLE: &str = "minecraft:jukebox_playable";
const TRIM: &str = "minecraft:trim";
const VILLAGER_VARIANT: &str = "minecraft:villager/variant";
const WRITABLE_BOOK: &str = "minecraft:writable_book_content";
const WRITTEN_BOOK: &str = "minecraft:written_book_content";
const POTION_REGISTRY: &str = "minecraft:potion";
const ATTRIBUTE_REGISTRY: &str = "minecraft:attribute";
const TRIM_MATERIAL: &str = "minecraft:trim_material";
const TRIM_PATTERN: &str = "minecraft:trim_pattern";
const JUKEBOX_SONG: &str = "minecraft:jukebox_song";
const VILLAGER_TYPE: &str = "minecraft:villager_type";
const DEFAULT_SHAPE: &str = "small_ball";
const DEFAULT_FLIGHT: i32 = 1;
const DEFAULT_SLOT: &str = "any";

pub(super) fn matches(predicate: &ItemPredicate, stack: Option<&ItemStack>) -> bool {
    predicate
        .count
        .is_none_or(|range| range.contains(stack.map_or(0, |stack| i32::from(stack.count.get()))))
        && predicate
            .components
            .iter()
            .all(|(key, wanted)| component_equals(stack, key, wanted))
        && predicate
            .checks
            .iter()
            .all(|check| check_matches(check, stack))
}

fn tag_json(tag: &Tag) -> Value {
    match tag {
        Tag::Byte(v) => Value::from(*v),
        Tag::Short(v) => Value::from(*v),
        Tag::Int(v) => Value::from(*v),
        Tag::Long(v) => Value::from(*v),
        Tag::Float(v) => Number::from_f64(f64::from(*v)).map_or(Value::Null, Value::Number),
        Tag::Double(v) => Number::from_f64(*v).map_or(Value::Null, Value::Number),
        Tag::String(v) => Value::String(v.clone()),
        Tag::List(list) => Value::Array(list.iter().map(tag_json).collect()),
        Tag::Compound(compound) => Value::Object(compound_json(compound)),
        _ => Value::Null,
    }
}

fn compound_json(compound: &Compound) -> Map<String, Value> {
    compound
        .iter()
        .map(|(key, value)| (key.to_owned(), tag_json(value)))
        .collect()
}

fn plain_text(value: &Value) -> Option<&str> {
    match value {
        Value::String(text) => Some(text),
        Value::Object(map) if map.len() == 1 => map.get("text").and_then(Value::as_str),
        _ => None,
    }
}

fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        _ => None,
    }
}

fn json_equal(wanted: &Value, have: &Value) -> bool {
    if let (Some(wanted), Some(have)) = (as_number(wanted), as_number(have)) {
        return wanted == have;
    }
    if let (Some(wanted), Some(have)) = (plain_text(wanted), plain_text(have)) {
        return wanted == have;
    }
    match (wanted, have) {
        (Value::Array(wanted), Value::Array(have)) => {
            wanted.len() == have.len()
                && wanted
                    .iter()
                    .zip(have)
                    .all(|(wanted, have)| json_equal(wanted, have))
        }
        (Value::Object(wanted), Value::Object(have)) => {
            wanted.len() == have.len()
                && wanted
                    .iter()
                    .all(|(key, wanted)| have.get(key).is_some_and(|have| json_equal(wanted, have)))
        }
        (wanted, have) => wanted == have,
    }
}

fn damage_of(stack: &ItemStack) -> i32 {
    stack
        .components
        .get(DAMAGE)
        .and_then(Tag::as_i64)
        .and_then(|damage| i32::try_from(damage).ok())
        .unwrap_or(0)
}

fn default_component(stack: &ItemStack, key: &str) -> Option<Value> {
    match key {
        DAMAGE => stack_components::durability(stack).map(|_| Value::from(0)),
        MAX_DAMAGE => stack_components::durability(stack).map(Value::from),
        _ => None,
    }
}

fn component_equals(stack: Option<&ItemStack>, key: &str, wanted: &str) -> bool {
    let Some(stack) = stack else {
        return false;
    };
    let Ok(wanted) = serde_json::from_str::<Value>(wanted) else {
        return false;
    };
    stack
        .components
        .get(key)
        .map(tag_json)
        .or_else(|| default_component(stack, key))
        .is_some_and(|have| json_equal(&wanted, &have))
}

fn id_in(registry: &str, set: &HolderSet, entry: &str) -> bool {
    registries::static_index(registry, entry)
        .or_else(|| registries::synced_index(registry, entry))
        .is_some_and(|id| set.contains(registry, id))
}

fn text_of(tag: &Tag) -> Option<&str> {
    match tag {
        Tag::String(text) => Some(text),
        Tag::Compound(compound) => compound.get_str("raw"),
        _ => None,
    }
}

fn item_list(list: Option<&[Tag]>, nested: bool) -> Vec<ItemStack> {
    list.unwrap_or_default()
        .iter()
        .filter_map(|tag| {
            let entry = tag.as_compound()?;
            let entry = if nested {
                entry.get_compound("item")?
            } else {
                entry
            };
            let kind = rspigot_items::ItemKind::from_name(entry.get_str("id")?)?;
            let count = u8::try_from(entry.get_i32("count").unwrap_or(1).clamp(1, 99)).ok()?;
            let mut stack = ItemStack::new(kind.id(), NonZeroU8::new(count)?);
            if let Some(components) = entry.get_compound("components") {
                stack.components = components.clone();
            }
            Some(stack)
        })
        .collect()
}

fn held_stored(stack: &ItemStack) -> Vec<(String, i32)> {
    let Some(compound) = stack.components.get_compound(STORED_ENCHANTMENTS) else {
        return Vec::new();
    };
    let levels = compound.get_compound("levels").unwrap_or(compound);
    levels
        .iter()
        .filter_map(|(name, tag)| Some((name.to_owned(), i32::try_from(tag.as_i64()?).ok()?)))
        .collect()
}

fn effect_instance_matches(
    wanted: &EffectPredicate,
    effect: &str,
    amplifier: i32,
    duration: i32,
    ambient: bool,
    visible: bool,
) -> bool {
    wanted.effect == effect
        && wanted
            .amplifier
            .is_none_or(|range: IntRange| range.contains(amplifier))
        && wanted.duration.is_none_or(|range| range.contains(duration))
        && wanted.ambient.is_none_or(|flag| flag == ambient)
        && wanted.visible.is_none_or(|flag| flag == visible)
}

fn potion_matches(
    potions: Option<HolderSet>,
    effects: &CollectionPredicate<&'static [EffectPredicate]>,
    stack: &ItemStack,
) -> bool {
    let Some(contents) = stack.components.get_compound(POTION_CONTENTS) else {
        return false;
    };
    let facts = PotionContents::of_compound(contents);
    if let Some(set) = potions {
        let Some(potion) = facts.potion else {
            return false;
        };
        if !id_in(POTION_REGISTRY, &set, potion) {
            return false;
        }
    }
    let instances = facts.effects();
    effects.matches(&instances, |wanted, instance| {
        instance.effect.name().is_some_and(|effect| {
            wanted.iter().any(|entry| {
                effect_instance_matches(
                    entry,
                    effect,
                    i32::from(instance.amplifier),
                    instance.duration.wire_ticks(),
                    instance.ambient,
                    instance.visible,
                )
            })
        })
    })
}

fn modifier_matches(wanted: &AttributeModifierPredicate, entry: &Compound) -> bool {
    wanted.attribute.is_none_or(|set| {
        entry
            .get_str("type")
            .is_some_and(|attribute| id_in(ATTRIBUTE_REGISTRY, &set, attribute))
    }) && wanted.id.is_none_or(|id| entry.get_str("id") == Some(id))
        && wanted
            .amount
            .contains(entry.get_f64("amount").unwrap_or_default())
        && wanted
            .operation
            .is_none_or(|operation| entry.get_str("operation") == Some(operation))
        && wanted
            .slot
            .is_none_or(|slot| entry.get_str("slot").unwrap_or(DEFAULT_SLOT) == slot)
}

fn attribute_matches(
    collection: &CollectionPredicate<AttributeModifierPredicate>,
    stack: &ItemStack,
) -> bool {
    let list = match stack.components.get(ATTRIBUTE_MODIFIERS) {
        Some(Tag::List(list)) => Some(list.as_slice()),
        Some(Tag::Compound(compound)) => compound.get_list("modifiers"),
        _ => None,
    };
    let Some(list) = list else {
        return false;
    };
    let entries: Vec<&Compound> = list.iter().filter_map(Tag::as_compound).collect();
    collection.matches(&entries, |wanted, entry| modifier_matches(wanted, entry))
}

fn explosion_matches(wanted: &FireworkExplosionPredicate, entry: &Compound) -> bool {
    wanted
        .shape
        .is_none_or(|shape| entry.get_str("shape").unwrap_or(DEFAULT_SHAPE) == shape)
        && wanted
            .twinkle
            .is_none_or(|flag| entry.get_bool("has_twinkle").unwrap_or(false) == flag)
        && wanted
            .trail
            .is_none_or(|flag| entry.get_bool("has_trail").unwrap_or(false) == flag)
}

fn page_json(tag: &Tag) -> Value {
    match tag {
        Tag::Compound(compound) => compound.get("raw").map_or_else(|| tag_json(tag), tag_json),
        other => tag_json(other),
    }
}

fn written_matches(
    author: Option<&str>,
    title: Option<&str>,
    generation: Option<IntRange>,
    resolved: Option<bool>,
    pages: &CollectionPredicate<&'static str>,
    content: &Compound,
) -> bool {
    author.is_none_or(|author| content.get_str("author") == Some(author))
        && title.is_none_or(|title| content.get("title").and_then(text_of) == Some(title))
        && generation.is_none_or(|range| range.contains(content.get_i32("generation").unwrap_or(0)))
        && resolved.is_none_or(|flag| content.get_bool("resolved").unwrap_or(false) == flag)
        && {
            let have: Vec<Value> = content
                .get_list("pages")
                .unwrap_or_default()
                .iter()
                .map(page_json)
                .collect();
            pages.matches(&have, |wanted, page| {
                serde_json::from_str::<Value>(wanted).is_ok_and(|wanted| json_equal(&wanted, page))
            })
        }
}

fn writable_matches(pages: &CollectionPredicate<&'static str>, content: &Compound) -> bool {
    let have: Vec<&str> = content
        .get_list("pages")
        .unwrap_or_default()
        .iter()
        .filter_map(text_of)
        .collect();
    pages.matches(&have, |wanted, page| wanted == page)
}

fn contents_matches(
    collection: &CollectionPredicate<&'static ItemPredicate>,
    items: &[ItemStack],
) -> bool {
    collection.matches(items, |wanted, stack| item_matches(wanted, Some(stack)))
}

fn name_in(set: Option<HolderSet>, registry: &str, entry: Option<&str>) -> bool {
    set.is_none_or(|set| entry.is_some_and(|entry| id_in(registry, &set, entry)))
}

fn check_matches(check: &ItemCheck, stack: Option<&ItemStack>) -> bool {
    let Some(stack) = stack else {
        return false;
    };
    let components = &stack.components;
    match check {
        ItemCheck::StoredEnchantments(wanted) => {
            components.contains_key(STORED_ENCHANTMENTS)
                && wanted.iter().all(|entry: &EnchantmentPredicate| {
                    enchantment_matches(entry, &held_stored(stack))
                })
        }
        ItemCheck::CustomData(snbt) => {
            let (Some(have), Ok((wanted, _))) = (
                components.get_compound(CUSTOM_DATA),
                rspigot_nbt::parse_compound(snbt),
            ) else {
                return false;
            };
            Tag::Compound(wanted).contains(&Tag::Compound(have.clone()))
        }
        ItemCheck::Damage { damage, durability } => {
            let Some(max) = stack_components::durability(stack) else {
                return false;
            };
            let worn = damage_of(stack);
            damage.is_none_or(|range| range.contains(worn))
                && durability.is_none_or(|range| range.contains(max - worn))
        }
        ItemCheck::PotionContents { potions, effects } => potion_matches(*potions, effects, stack),
        ItemCheck::Container(collection) => components
            .get_list(CONTAINER)
            .is_some_and(|list| contents_matches(collection, &item_list(Some(list), true))),
        ItemCheck::BundleContents(collection) => components
            .get_list(BUNDLE_CONTENTS)
            .is_some_and(|list| contents_matches(collection, &item_list(Some(list), false))),
        ItemCheck::AttributeModifiers(collection) => attribute_matches(collection, stack),
        ItemCheck::FireworkExplosion(wanted) => components
            .get_compound(FIREWORK_EXPLOSION)
            .is_some_and(|entry| explosion_matches(wanted, entry)),
        ItemCheck::Fireworks {
            explosions,
            flight_duration,
        } => components.get_compound(FIREWORKS).is_some_and(|content| {
            flight_duration.is_none_or(|range| {
                range.contains(content.get_i32("flight_duration").unwrap_or(DEFAULT_FLIGHT))
            }) && {
                let have: Vec<&Compound> = content
                    .get_list("explosions")
                    .unwrap_or_default()
                    .iter()
                    .filter_map(Tag::as_compound)
                    .collect();
                explosions.matches(&have, |wanted, entry| explosion_matches(wanted, entry))
            }
        }),
        ItemCheck::JukeboxPlayable(set) => components.get(JUKEBOX_PLAYABLE).is_some_and(|tag| {
            let song = match tag {
                Tag::Compound(compound) => compound.get_str("song"),
                other => other.as_str(),
            };
            name_in(*set, JUKEBOX_SONG, song)
        }),
        ItemCheck::Trim { material, pattern } => {
            components.get_compound(TRIM).is_some_and(|trim| {
                name_in(*material, TRIM_MATERIAL, trim.get_str("material"))
                    && name_in(*pattern, TRIM_PATTERN, trim.get_str("pattern"))
            })
        }
        ItemCheck::VillagerVariant(set) => components
            .get(VILLAGER_VARIANT)
            .and_then(Tag::as_str)
            .is_some_and(|variant| id_in(VILLAGER_TYPE, set, variant)),
        ItemCheck::WritableBook { pages } => components
            .get_compound(WRITABLE_BOOK)
            .is_some_and(|content| writable_matches(pages, content)),
        ItemCheck::WrittenBook {
            author,
            title,
            generation,
            resolved,
            pages,
        } => components
            .get_compound(WRITTEN_BOOK)
            .is_some_and(|content| {
                written_matches(*author, *title, *generation, *resolved, pages, content)
            }),
    }
}
