use rspigot_data::loot::{Condition, DistancePredicate, EntityTarget, IntRange};
use serde_json::{Map, Value, json};

use super::json::{
    Parsed, condition, flag, int_range, invalid, leak, leak_slice, leak_text, name, object,
    only_keys, unsupported,
};
use super::location_predicates::location_predicate;
use super::predicates::{
    block_predicate, damage_predicate, distance_predicate, entity_predicate, item_predicate,
};

const ENTITY_SLOTS: [&str; 10] = [
    "player",
    "entity",
    "child",
    "parent",
    "partner",
    "source",
    "cause",
    "projectile",
    "bystander",
    "lightning",
];
const AMOUNTS: [&str; 7] = [
    "level",
    "count",
    "signal_strength",
    "num_bees_inside",
    "unique_entity_types",
    "delta",
    "durability",
];
const SLOT_COUNTS: [&str; 3] = ["occupied", "full", "empty"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Bounds {
    pub fn contains(&self, value: f64) -> bool {
        self.min.is_none_or(|min| value >= min) && self.max.is_none_or(|max| value <= max)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageEntry {
    pub dealt: Bounds,
    pub taken: Bounds,
    pub blocked: Option<bool>,
    pub source: Option<Condition>,
    pub dealer: Option<Condition>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TriggerEntry {
    Item(Condition),
    Inventory(&'static [Condition]),
    Weapon(Condition),
    Ingredients(&'static [Condition]),
    Block(Condition),
    Entity {
        slot: &'static str,
        condition: Condition,
    },
    Location(Condition),
    Victims(&'static [Condition]),
    Effects(Condition),
    Damage(DamageEntry),
    KillingBlow(Condition),
    Distance(DistancePredicate),
    Start(Condition),
    Amount {
        name: &'static str,
        range: IntRange,
    },
    SlotCount {
        name: &'static str,
        range: IntRange,
    },
    Recipes(&'static [&'static str]),
    LootTables(&'static [&'static str]),
    To(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TriggerConditions {
    pub entries: &'static [TriggerEntry],
}

fn bound(value: &Value) -> Parsed<f64> {
    match value.as_f64() {
        Some(number) => Ok(number),
        None => invalid(format!("expected a number, found {value}")),
    }
}

fn bounds(value: &Value) -> Parsed<Bounds> {
    match value {
        Value::Number(_) => {
            let exact = bound(value)?;
            Ok(Bounds {
                min: Some(exact),
                max: Some(exact),
            })
        }
        Value::Object(map) => {
            only_keys(map, &["min", "max"], "number range")?;
            Ok(Bounds {
                min: map.get("min").map(bound).transpose()?,
                max: map.get("max").map(bound).transpose()?,
            })
        }
        other => invalid(format!("expected a range, found {other}")),
    }
}

fn names(value: &Value) -> Parsed<&'static [&'static str]> {
    let listed: Vec<&Value> = match value {
        Value::Array(many) => many.iter().collect(),
        one => vec![one],
    };
    let mut found = Vec::with_capacity(listed.len());
    for entry in listed {
        found.push(leak_text(name(entry)?));
    }
    Ok(leak_slice(found))
}

fn array(value: &Value) -> Parsed<&Vec<Value>> {
    match value.as_array() {
        Some(list) => Ok(list),
        None => invalid(format!("expected a list, found {value}")),
    }
}

fn entity_condition(predicate: &Value) -> Parsed<Condition> {
    Ok(Condition::EntityProperties {
        target: EntityTarget::This,
        predicate: Some(leak(entity_predicate(predicate)?)),
    })
}

fn damage_entry(value: &Value) -> Parsed<DamageEntry> {
    let map = object(value)?;
    only_keys(
        map,
        &["dealt", "taken", "blocked", "type", "source_entity"],
        "damage predicate",
    )?;
    let any = Bounds {
        min: None,
        max: None,
    };
    Ok(DamageEntry {
        dealt: map.get("dealt").map_or(Ok(any), bounds)?,
        taken: map.get("taken").map_or(Ok(any), bounds)?,
        blocked: map.get("blocked").map(flag).transpose()?,
        source: map
            .get("type")
            .map(|source| {
                damage_predicate(source).map(|found| Condition::DamageSourceProperties(leak(found)))
            })
            .transpose()?,
        dealer: map
            .get("source_entity")
            .map(|entity| {
                entity_predicate(entity).map(|found| Condition::EntityProperties {
                    target: EntityTarget::Attacker,
                    predicate: Some(leak(found)),
                })
            })
            .transpose()?,
    })
}

fn slot_counts(value: &Value, out: &mut Vec<TriggerEntry>) -> Parsed<()> {
    let map = object(value)?;
    only_keys(map, &SLOT_COUNTS, "slot counts")?;
    for key in SLOT_COUNTS {
        if let Some(range) = map.get(key) {
            out.push(TriggerEntry::SlotCount {
                name: key,
                range: int_range(range)?,
            });
        }
    }
    Ok(())
}

fn conditions_list(value: &Value) -> Parsed<&'static [Condition]> {
    let mut found = Vec::new();
    for entry in array(value)? {
        found.push(condition(entry)?);
    }
    Ok(leak_slice(found))
}

fn predicates_list(value: &Value) -> Parsed<&'static [Condition]> {
    let mut found = Vec::new();
    for entry in array(value)? {
        found.push(Condition::MatchTool(item_predicate(entry)?));
    }
    Ok(leak_slice(found))
}

fn entry(key: &str, value: &Value, out: &mut Vec<TriggerEntry>) -> Parsed<()> {
    if let Some(slot) = ENTITY_SLOTS.iter().find(|slot| **slot == key) {
        out.push(TriggerEntry::Entity {
            slot,
            condition: condition(value)?,
        });
        return Ok(());
    }
    if let Some(known) = AMOUNTS.iter().find(|known| **known == key) {
        out.push(TriggerEntry::Amount {
            name: known,
            range: int_range(value)?,
        });
        return Ok(());
    }
    out.push(match key {
        "item" => TriggerEntry::Item(Condition::MatchTool(item_predicate(value)?)),
        "items" => TriggerEntry::Inventory(predicates_list(value)?),
        "fired_from_weapon" => TriggerEntry::Weapon(Condition::MatchTool(item_predicate(value)?)),
        "ingredients" => TriggerEntry::Ingredients(predicates_list(value)?),
        "blocks" => TriggerEntry::Block(Condition::MatchBlock(block_predicate(
            &json!({ "blocks": value }),
        )?)),
        "location" => TriggerEntry::Location(condition(value)?),
        "victims" => TriggerEntry::Victims(conditions_list(value)?),
        "effects" => {
            TriggerEntry::Effects(entity_condition(&json!({ "minecraft:effects": value }))?)
        }
        "damage" => TriggerEntry::Damage(damage_entry(value)?),
        "killing_blow" => TriggerEntry::KillingBlow(Condition::DamageSourceProperties(leak(
            damage_predicate(value)?,
        ))),
        "distance" => TriggerEntry::Distance(distance_predicate(value)?),
        "start_position" => {
            let map = object(value)?;
            only_keys(map, &["position"], "start position")?;
            TriggerEntry::Start(Condition::LocationCheck {
                offset: [0; 3],
                predicate: leak(location_predicate(value)?),
            })
        }
        "recipes" => TriggerEntry::Recipes(names(value)?),
        "loot_tables" => TriggerEntry::LootTables(names(value)?),
        "to" => TriggerEntry::To(leak_text(name(value)?)),
        "slots" => return slot_counts(value, out),
        other => return unsupported(format!("trigger condition \"{other}\"")),
    });
    Ok(())
}

pub fn trigger_conditions(map: &Map<String, Value>) -> Parsed<TriggerConditions> {
    let mut entries = Vec::with_capacity(map.len());
    for (key, value) in map {
        entry(key, value, &mut entries)?;
    }
    Ok(TriggerConditions {
        entries: leak_slice(entries),
    })
}

pub fn parse_trigger_conditions(text: &str) -> Parsed<TriggerConditions> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => trigger_conditions(&map),
        Ok(other) => invalid(format!("expected an object, found {other}")),
        Err(error) => invalid(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_key_is_refused_by_name() {
        let error = parse_trigger_conditions(r#"{"surprise":{}}"#).unwrap_err();
        assert!(error.to_string().contains("surprise"));
    }

    #[test]
    fn an_unknown_entity_predicate_key_is_refused() {
        let text = r#"{"player":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:surprise":{}}}}"#;
        assert!(parse_trigger_conditions(text).is_err());
    }

    #[test]
    fn ranges_slots_and_entities_parse_into_entries() {
        let text = r#"{"level":{"min":1},"slots":{"occupied":{"min":10}},"entity":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:cow"}}}"#;
        let parsed = parse_trigger_conditions(text).unwrap();
        assert_eq!(parsed.entries.len(), 3);
        assert!(
            parsed
                .entries
                .iter()
                .any(|entry| matches!(entry, TriggerEntry::Amount { name: "level", .. }))
        );
    }
}
