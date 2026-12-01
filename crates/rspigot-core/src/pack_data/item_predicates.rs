use rspigot_data::loot::{
    AttributeModifierPredicate, CollectionPredicate, EffectPredicate, EnchantmentPredicate,
    FireworkExplosionPredicate, FloatRange, IntRange, ItemCheck, ItemPredicate,
};
use rspigot_data::registries;
use rspigot_data::tags::HolderSet;
use serde_json::{Map, Value};

use super::json::{
    Parsed, holder_set, int_range, invalid, leak, leak_slice, leak_text, name, object, only_keys,
    optional_flag, required, unsupported,
};

const ITEM: &str = "minecraft:item";
const ATTRIBUTE: &str = "minecraft:attribute";
const MOB_EFFECT: &str = "minecraft:mob_effect";
const TRIM_MATERIAL: &str = "minecraft:trim_material";
const TRIM_PATTERN: &str = "minecraft:trim_pattern";
const JUKEBOX_SONG: &str = "minecraft:jukebox_song";
const VILLAGER_TYPE: &str = "minecraft:villager_type";
const SHAPES: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];

fn bare(key: &str) -> &str {
    key.strip_prefix("minecraft:").unwrap_or(key)
}

fn optional_int_range(map: &Map<String, Value>, key: &str) -> Parsed<Option<IntRange>> {
    map.get(key).map(int_range).transpose()
}

fn float_bound(value: &Value) -> Parsed<f64> {
    match value.as_f64() {
        Some(number) => Ok(number),
        None => invalid(format!("expected a number, found {value}")),
    }
}

fn float_range(value: &Value) -> Parsed<FloatRange> {
    match value {
        Value::Number(_) => {
            let exact = float_bound(value)?;
            Ok(FloatRange {
                min: Some(exact),
                max: Some(exact),
            })
        }
        Value::Object(map) => Ok(FloatRange {
            min: map.get("min").map(float_bound).transpose()?,
            max: map.get("max").map(float_bound).transpose()?,
        }),
        other => invalid(format!("expected a range, found {other}")),
    }
}

fn named_set(registry: &str, value: &Value) -> Parsed<HolderSet> {
    let lookup = |entry: &Value| -> Parsed<u32> {
        let text = name(entry)?;
        match registries::static_index(registry, &text)
            .or_else(|| registries::synced_index(registry, &text))
        {
            Some(id) => Ok(id),
            None => invalid(format!("unknown {registry} entry {text}")),
        }
    };
    match value {
        Value::String(text) => match text.strip_prefix('#') {
            Some(tag) => Ok(HolderSet::Tag(leak_text(name(&Value::from(tag))?))),
            None => Ok(HolderSet::Direct(leak_slice(vec![lookup(value)?]))),
        },
        Value::Array(items) => {
            let mut ids = Vec::with_capacity(items.len());
            for item in items {
                ids.push(lookup(item)?);
            }
            ids.sort_unstable();
            ids.dedup();
            Ok(HolderSet::Direct(leak_slice(ids)))
        }
        other => invalid(format!("expected a holder set, found {other}")),
    }
}

fn optional_set(map: &Map<String, Value>, key: &str, registry: &str) -> Parsed<Option<HolderSet>> {
    map.get(key)
        .map(|value| named_set(registry, value))
        .transpose()
}

fn optional_text(map: &Map<String, Value>, key: &str) -> Parsed<Option<&'static str>> {
    map.get(key)
        .map(|value| match value.as_str() {
            Some(text) => Ok(leak_text(text.to_owned())),
            None => invalid(format!("expected text, found {value}")),
        })
        .transpose()
}

fn entries(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(items) => items.iter().collect(),
        single => vec![single],
    }
}

fn collection<T: 'static>(
    value: &Value,
    element: fn(&Value) -> Parsed<T>,
) -> Parsed<CollectionPredicate<T>> {
    let map = object(value)?;
    only_keys(map, &["contains", "count", "size"], "collection predicate")?;
    let mut contains = Vec::new();
    if let Some(found) = map.get("contains") {
        for entry in entries(found) {
            contains.push(element(entry)?);
        }
    }
    let mut counts = Vec::new();
    if let Some(found) = map.get("count") {
        for entry in entries(found) {
            let entry = object(entry)?;
            only_keys(entry, &["test", "count"], "collection count")?;
            counts.push((
                element(required(entry, "test")?)?,
                int_range(required(entry, "count")?)?,
            ));
        }
    }
    Ok(CollectionPredicate {
        contains: leak_slice(contains),
        counts: leak_slice(counts),
        size: optional_int_range(map, "size")?,
    })
}

fn optional_collection<T: 'static>(
    map: &Map<String, Value>,
    key: &str,
    element: fn(&Value) -> Parsed<T>,
) -> Parsed<CollectionPredicate<T>> {
    map.get(key)
        .map_or(Ok(CollectionPredicate::EMPTY), |value| {
            collection(value, element)
        })
}

fn item_ref(value: &Value) -> Parsed<&'static ItemPredicate> {
    item_predicate(value).map(leak)
}

fn page_text(value: &Value) -> Parsed<&'static str> {
    match value.as_str() {
        Some(text) => Ok(leak_text(text.to_owned())),
        None => invalid(format!("expected page text, found {value}")),
    }
}

fn page_component(value: &Value) -> Parsed<&'static str> {
    Ok(leak_text(value.to_string()))
}

fn shape(value: &Value) -> Parsed<&'static str> {
    match value.as_str() {
        Some(text) if SHAPES.contains(&text) => Ok(leak_text(text.to_owned())),
        _ => invalid(format!("unknown firework shape {value}")),
    }
}

fn explosion(value: &Value) -> Parsed<FireworkExplosionPredicate> {
    let map = object(value)?;
    only_keys(
        map,
        &["shape", "has_twinkle", "has_trail"],
        "firework explosion predicate",
    )?;
    Ok(FireworkExplosionPredicate {
        shape: map.get("shape").map(shape).transpose()?,
        twinkle: optional_flag(map, "has_twinkle")?,
        trail: optional_flag(map, "has_trail")?,
    })
}

fn attribute_entry(value: &Value) -> Parsed<AttributeModifierPredicate> {
    let map = object(value)?;
    only_keys(
        map,
        &["attribute", "id", "amount", "operation", "slot"],
        "attribute modifier predicate",
    )?;
    Ok(AttributeModifierPredicate {
        attribute: optional_set(map, "attribute", ATTRIBUTE)?,
        id: map
            .get("id")
            .map(|id| name(id).map(leak_text))
            .transpose()?,
        amount: map.get("amount").map_or(Ok(FloatRange::ANY), float_range)?,
        operation: optional_text(map, "operation")?,
        slot: optional_text(map, "slot")?,
    })
}

fn effect_entry(value: &Value) -> Parsed<&'static [EffectPredicate]> {
    let mut found = Vec::new();
    for (effect, body) in object(value)? {
        let effect = name(&Value::from(effect.as_str()))?;
        if registries::static_index(MOB_EFFECT, &effect).is_none() {
            return invalid(format!("unknown mob effect {effect}"));
        }
        let body = object(body)?;
        only_keys(
            body,
            &["amplifier", "duration", "ambient", "visible"],
            "effect predicate",
        )?;
        found.push(EffectPredicate {
            effect: leak_text(effect),
            amplifier: optional_int_range(body, "amplifier")?,
            duration: optional_int_range(body, "duration")?,
            ambient: optional_flag(body, "ambient")?,
            visible: optional_flag(body, "visible")?,
        });
    }
    Ok(leak_slice(found))
}

fn snbt(value: &Value) -> Parsed<&'static str> {
    let Some(text) = value.as_str() else {
        return invalid(format!("expected an NBT string, found {value}"));
    };
    match rspigot_nbt::parse_compound(text) {
        Ok(_) => Ok(leak_text(text.to_owned())),
        Err(error) => invalid(format!("bad NBT predicate {text}: {error:?}")),
    }
}

fn enchantment_names(value: &Value) -> Parsed<&'static [&'static str]> {
    let mut names = Vec::new();
    for entry in entries(value) {
        let Some(text) = entry.as_str() else {
            return invalid(format!("bad enchantments {entry}"));
        };
        match text.strip_prefix('#') {
            Some(tag) => {
                let tag = name(&Value::from(tag))?;
                match rspigot_data::tags::tag("minecraft:enchantment", &tag) {
                    Some(members) => {
                        for id in members {
                            match registries::synced_entries("minecraft:enchantment")
                                .and_then(|all| all.get(*id as usize))
                            {
                                Some(found) => names.push(*found),
                                None => return invalid(format!("unknown enchantment id {id}")),
                            }
                        }
                    }
                    None => return unsupported(format!("enchantment tag #{tag}")),
                }
            }
            None => names.push(leak_text(name(entry)?)),
        }
    }
    Ok(leak_slice(names))
}

fn enchantment_predicate(value: &Value) -> Parsed<EnchantmentPredicate> {
    let map = object(value)?;
    only_keys(map, &["enchantments", "levels"], "enchantment predicate")?;
    Ok(EnchantmentPredicate {
        enchantments: map.get("enchantments").map(enchantment_names).transpose()?,
        levels: optional_int_range(map, "levels")?,
    })
}

fn enchantment_list(value: &Value) -> Parsed<Vec<EnchantmentPredicate>> {
    let Value::Array(list) = value else {
        return invalid(format!("expected an enchantment list, found {value}"));
    };
    list.iter().map(enchantment_predicate).collect()
}

fn check(key: &str, value: &Value) -> Parsed<Option<ItemCheck>> {
    let found = match key {
        "enchantments" => return Ok(None),
        "stored_enchantments" => {
            ItemCheck::StoredEnchantments(leak_slice(enchantment_list(value)?))
        }
        "custom_data" => ItemCheck::CustomData(snbt(value)?),
        "damage" => {
            let map = object(value)?;
            only_keys(map, &["damage", "durability"], "damage predicate")?;
            ItemCheck::Damage {
                damage: optional_int_range(map, "damage")?,
                durability: optional_int_range(map, "durability")?,
            }
        }
        "container" | "bundle_contents" => {
            let map = object(value)?;
            only_keys(map, &["items"], "container predicate")?;
            let items = optional_collection(map, "items", item_ref)?;
            if key == "container" {
                ItemCheck::Container(items)
            } else {
                ItemCheck::BundleContents(items)
            }
        }
        "attribute_modifiers" => {
            let map = object(value)?;
            only_keys(map, &["modifiers"], "attribute modifiers predicate")?;
            ItemCheck::AttributeModifiers(optional_collection(map, "modifiers", attribute_entry)?)
        }
        "potion_contents" => {
            let map = object(value)?;
            only_keys(map, &["potions", "effects"], "potion contents predicate")?;
            ItemCheck::PotionContents {
                potions: optional_set(map, "potions", "minecraft:potion")?,
                effects: optional_collection(map, "effects", effect_entry)?,
            }
        }
        "firework_explosion" => ItemCheck::FireworkExplosion(explosion(value)?),
        "fireworks" => {
            let map = object(value)?;
            only_keys(
                map,
                &["explosions", "flight_duration"],
                "fireworks predicate",
            )?;
            ItemCheck::Fireworks {
                explosions: optional_collection(map, "explosions", explosion)?,
                flight_duration: optional_int_range(map, "flight_duration")?,
            }
        }
        "jukebox_playable" => {
            let map = object(value)?;
            only_keys(map, &["song"], "jukebox predicate")?;
            ItemCheck::JukeboxPlayable(optional_set(map, "song", JUKEBOX_SONG)?)
        }
        "trim" => {
            let map = object(value)?;
            only_keys(map, &["material", "pattern"], "trim predicate")?;
            ItemCheck::Trim {
                material: optional_set(map, "material", TRIM_MATERIAL)?,
                pattern: optional_set(map, "pattern", TRIM_PATTERN)?,
            }
        }
        "villager/variant" => ItemCheck::VillagerVariant(named_set(VILLAGER_TYPE, value)?),
        "writable_book_content" => {
            let map = object(value)?;
            only_keys(map, &["pages"], "writable book predicate")?;
            ItemCheck::WritableBook {
                pages: optional_collection(map, "pages", page_text)?,
            }
        }
        "written_book_content" => {
            let map = object(value)?;
            only_keys(
                map,
                &["pages", "author", "title", "generation", "resolved"],
                "written book predicate",
            )?;
            ItemCheck::WrittenBook {
                author: optional_text(map, "author")?,
                title: optional_text(map, "title")?,
                generation: optional_int_range(map, "generation")?,
                resolved: optional_flag(map, "resolved")?,
                pages: optional_collection(map, "pages", page_component)?,
            }
        }
        other => return unsupported(format!("item sub-predicate key \"minecraft:{other}\"")),
    };
    Ok(Some(found))
}

fn component_pairs(value: &Value) -> Parsed<&'static [(&'static str, &'static str)]> {
    let mut pairs = Vec::new();
    for (component, wanted) in object(value)? {
        let component = name(&Value::from(component.as_str()))?;
        pairs.push((leak_text(component), leak_text(wanted.to_string())));
    }
    pairs.sort_unstable();
    Ok(leak_slice(pairs))
}

pub(super) fn item_predicate(value: &Value) -> Parsed<ItemPredicate> {
    let map = object(value)?;
    only_keys(
        map,
        &["items", "count", "components", "predicates"],
        "item predicate",
    )?;
    let mut enchantments = Vec::new();
    let mut checks = Vec::new();
    if let Some(predicates) = map.get("predicates") {
        let mut keyed: Vec<(&str, &Value)> = Vec::new();
        for (key, body) in object(predicates)? {
            keyed.push((bare(key), body));
        }
        keyed.sort_unstable_by_key(|(key, _)| *key);
        for (key, body) in keyed {
            if key == "enchantments" {
                enchantments = enchantment_list(body)?;
            } else if let Some(found) = check(key, body)? {
                checks.push(found);
            }
        }
    }
    Ok(ItemPredicate {
        items: map
            .get("items")
            .map(|items| holder_set(ITEM, items))
            .transpose()?,
        enchantments: leak_slice(enchantments),
        count: optional_int_range(map, "count")?,
        components: map.get("components").map_or(Ok(&[][..]), component_pairs)?,
        checks: leak_slice(checks),
    })
}
