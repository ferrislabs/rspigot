use rspigot_data::loot::{FloatRange, FluidPredicate, IntRange, LocationPredicate, StateMatcher};
use rspigot_data::registries;
use serde_json::{Map, Value};

use super::json::{
    Parsed, flag, holder_set, int_range, invalid, leak_slice, leak_text, name, object, only_keys,
    required, unsupported,
};
use super::predicates::block_predicate;

const FLUID: &str = "minecraft:fluid";
const BIOME: &str = "minecraft:worldgen/biome";
const NEVER: &str = "";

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
        Value::Object(map) => {
            only_keys(map, &["min", "max"], "range")?;
            Ok(FloatRange {
                min: map.get("min").map(float_bound).transpose()?,
                max: map.get("max").map(float_bound).transpose()?,
            })
        }
        other => invalid(format!("expected a range, found {other}")),
    }
}

fn position(value: &Value) -> Parsed<[FloatRange; 3]> {
    let map = object(value)?;
    only_keys(map, &["x", "y", "z"], "position predicate")?;
    let axis = |key: &str| map.get(key).map_or(Ok(FloatRange::ANY), float_range);
    Ok([axis("x")?, axis("y")?, axis("z")?])
}

fn light(value: &Value) -> Parsed<IntRange> {
    let map = object(value)?;
    only_keys(map, &["light"], "light predicate")?;
    int_range(required(map, "light")?)
}

fn state_text(value: &Value) -> Parsed<&'static str> {
    match value {
        Value::String(text) => Ok(leak_text(text.clone())),
        Value::Bool(flag) => Ok(leak_text(flag.to_string())),
        Value::Number(number) => Ok(leak_text(number.to_string())),
        other => invalid(format!("bad state value {other}")),
    }
}

pub(super) fn state_matchers(value: &Value) -> Parsed<Vec<StateMatcher>> {
    let mut found = Vec::new();
    for (property, wanted) in object(value)? {
        let name = leak_text(property.clone());
        let matcher = match wanted {
            Value::Object(bounds) => {
                only_keys(bounds, &["min", "max"], "state range")?;
                if bounds.is_empty() {
                    return invalid(format!("empty range for \"{property}\""));
                }
                StateMatcher {
                    name,
                    exact: None,
                    min: bounds.get("min").map(state_text).transpose()?,
                    max: bounds.get("max").map(state_text).transpose()?,
                }
            }
            exact => StateMatcher {
                name,
                exact: Some(state_text(exact)?),
                min: None,
                max: None,
            },
        };
        found.push(matcher);
    }
    found.sort_unstable_by_key(|matcher| matcher.name);
    Ok(found)
}

fn fluid(value: &Value) -> Parsed<FluidPredicate> {
    let map = object(value)?;
    only_keys(map, &["fluids", "state"], "fluid predicate")?;
    Ok(FluidPredicate {
        fluids: map
            .get("fluids")
            .map(|fluids| holder_set(FLUID, fluids))
            .transpose()?,
        state: match map.get("state") {
            Some(state) => leak_slice(state_matchers(state)?),
            None => &[],
        },
    })
}

fn entries(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(items) => items.iter().collect(),
        single => vec![single],
    }
}

fn biomes(value: &Value) -> Parsed<&'static [&'static str]> {
    let mut names = Vec::new();
    for entry in entries(value) {
        let Some(text) = entry.as_str() else {
            return invalid(format!("bad biomes {entry}"));
        };
        match text.strip_prefix('#') {
            Some(tag) => {
                let tag = name(&Value::from(tag))?;
                let Some(members) = rspigot_data::tags::tag(BIOME, &tag) else {
                    return unsupported(format!("biome tag #{tag}"));
                };
                for id in members {
                    match registries::synced_entries(BIOME).and_then(|all| all.get(*id as usize)) {
                        Some(found) => names.push(*found),
                        None => return invalid(format!("unknown biome id {id}")),
                    }
                }
                if members.is_empty() {
                    names.push(NEVER);
                }
            }
            None => names.push(leak_text(name(entry)?)),
        }
    }
    Ok(leak_slice(names))
}

fn structures(value: &Value) -> Parsed<&'static [&'static str]> {
    let mut names = Vec::new();
    for entry in entries(value) {
        let Some(text) = entry.as_str() else {
            return invalid(format!("bad structures {entry}"));
        };
        match text.strip_prefix('#') {
            Some(tag) => {
                let tag = name(&Value::from(tag))?;
                if !crate::locate::structure_tag_names().any(|known| known == tag) {
                    return unsupported(format!("structure tag #{tag}"));
                }
                let mut members = Vec::new();
                crate::locate::expand_structure_tag(&tag, 0, &mut members);
                names.extend(members.into_iter().map(leak_text));
            }
            None => names.push(leak_text(name(entry)?)),
        }
    }
    Ok(leak_slice(names))
}

pub(super) fn location_predicate(value: &Value) -> Parsed<LocationPredicate> {
    let map: &Map<String, Value> = object(value)?;
    only_keys(
        map,
        &[
            "position",
            "dimension",
            "structures",
            "light",
            "fluid",
            "smokey",
            "can_see_sky",
            "biomes",
            "block",
        ],
        "location predicate",
    )?;
    Ok(LocationPredicate {
        position: map
            .get("position")
            .map_or(Ok([FloatRange::ANY; 3]), position)?,
        biomes: map.get("biomes").map_or(Ok(&[][..]), biomes)?,
        dimension: map
            .get("dimension")
            .map(|dimension| name(dimension).map(leak_text))
            .transpose()?,
        structures: map.get("structures").map(structures).transpose()?,
        smokey: map.get("smokey").map(flag).transpose()?,
        light: map.get("light").map(light).transpose()?,
        block: map.get("block").map(block_predicate).transpose()?,
        fluid: map.get("fluid").map(fluid).transpose()?,
        can_see_sky: map.get("can_see_sky").map(flag).transpose()?,
    })
}
