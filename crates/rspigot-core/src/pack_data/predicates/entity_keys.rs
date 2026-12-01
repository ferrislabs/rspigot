use rspigot_data::loot::{
    AdvancementProgress, DistancePredicate, EffectPredicate, EntityFlags, EquipmentSlotName,
    FloatRange, InputPredicate, IntRange, ItemCheck, ItemPredicate, MoreFlags, MovementPredicate,
    PlayerPredicate, StatPredicate,
};
use rspigot_data::registries;
use serde_json::{Map, Value};

use super::{entity_predicate, item_predicate};
use crate::pack_data::json::{
    Parsed, flag, int_range, invalid, leak, leak_slice, leak_text, name, object, only_keys,
    optional_flag, required, whole,
};

const MOB_EFFECT: &str = "minecraft:mob_effect";
const GAME_MODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
const EQUIPMENT: [(&str, EquipmentSlotName); 7] = [
    ("mainhand", EquipmentSlotName::Mainhand),
    ("offhand", EquipmentSlotName::Offhand),
    ("head", EquipmentSlotName::Head),
    ("chest", EquipmentSlotName::Chest),
    ("legs", EquipmentSlotName::Legs),
    ("feet", EquipmentSlotName::Feet),
    ("body", EquipmentSlotName::Body),
];

const NO_INTS: IntRange = IntRange {
    min: None,
    max: None,
};

fn float_bound(value: &Value) -> Parsed<f64> {
    match value.as_f64() {
        Some(number) => Ok(number),
        None => invalid(format!("expected a number, found {value}")),
    }
}

pub(super) fn float_range(value: &Value) -> Parsed<FloatRange> {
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

fn floats<const N: usize>(
    map: &Map<String, Value>,
    keys: [&str; N],
    what: &str,
) -> Parsed<[FloatRange; N]> {
    only_keys(map, &keys, what)?;
    let mut found = [FloatRange::ANY; N];
    for (slot, key) in found.iter_mut().zip(keys) {
        if let Some(value) = map.get(key) {
            *slot = float_range(value)?;
        }
    }
    Ok(found)
}

pub(super) fn distance(value: &Value) -> Parsed<DistancePredicate> {
    let [x, y, z, horizontal, absolute] = floats(
        object(value)?,
        ["x", "y", "z", "horizontal", "absolute"],
        "distance predicate",
    )?;
    Ok(DistancePredicate {
        x,
        y,
        z,
        horizontal,
        absolute,
    })
}

pub(super) fn movement(value: &Value) -> Parsed<MovementPredicate> {
    let [
        x,
        y,
        z,
        speed,
        horizontal_speed,
        vertical_speed,
        fall_distance,
    ] = floats(
        object(value)?,
        [
            "x",
            "y",
            "z",
            "speed",
            "horizontal_speed",
            "vertical_speed",
            "fall_distance",
        ],
        "movement predicate",
    )?;
    Ok(MovementPredicate {
        x,
        y,
        z,
        speed,
        horizontal_speed,
        vertical_speed,
        fall_distance,
    })
}

pub(super) fn flags(value: &Value) -> Parsed<(EntityFlags, Option<MoreFlags>)> {
    let found = object(value)?;
    only_keys(
        found,
        &[
            "is_baby",
            "is_on_fire",
            "is_on_ground",
            "is_sneaking",
            "is_sprinting",
            "is_swimming",
            "is_flying",
            "is_in_water",
            "is_fall_flying",
        ],
        "entity flag",
    )?;
    let more = MoreFlags {
        on_ground: optional_flag(found, "is_on_ground")?,
        sneaking: optional_flag(found, "is_sneaking")?,
        sprinting: optional_flag(found, "is_sprinting")?,
        swimming: optional_flag(found, "is_swimming")?,
        flying: optional_flag(found, "is_flying")?,
        in_water: optional_flag(found, "is_in_water")?,
        fall_flying: optional_flag(found, "is_fall_flying")?,
    };
    let any = [
        more.on_ground,
        more.sneaking,
        more.sprinting,
        more.swimming,
        more.flying,
        more.in_water,
        more.fall_flying,
    ]
    .iter()
    .any(Option::is_some);
    Ok((
        EntityFlags {
            baby: optional_flag(found, "is_baby")?,
            on_fire: optional_flag(found, "is_on_fire")?,
        },
        any.then_some(more),
    ))
}

pub(super) fn effects(value: &Value) -> Parsed<&'static [EffectPredicate]> {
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
            amplifier: body.get("amplifier").map(int_range).transpose()?,
            duration: body.get("duration").map(int_range).transpose()?,
            ambient: optional_flag(body, "ambient")?,
            visible: optional_flag(body, "visible")?,
        });
    }
    found.sort_unstable_by_key(|effect| effect.effect);
    Ok(leak_slice(found))
}

fn texts(map: &Map<String, Value>, key: &str) -> Parsed<&'static [&'static str]> {
    let mut found = Vec::new();
    match map.get(key) {
        None => {}
        Some(Value::Array(items)) => {
            for item in items {
                let Some(text) = item.as_str() else {
                    return invalid(format!("expected a string, found {item}"));
                };
                found.push(leak_text(text.to_owned()));
            }
        }
        Some(other) => return invalid(format!("expected a list, found {other}")),
    }
    Ok(leak_slice(found))
}

pub(super) type TagLists = (
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
);

pub(super) fn entity_tags(value: &Value) -> Parsed<TagLists> {
    let map = object(value)?;
    only_keys(
        map,
        &["all_of", "any_of", "none_of"],
        "entity tag predicate",
    )?;
    Ok((
        texts(map, "all_of")?,
        texts(map, "any_of")?,
        texts(map, "none_of")?,
    ))
}

pub(super) fn snbt(value: &Value) -> Parsed<&'static str> {
    let Some(text) = value.as_str() else {
        return invalid(format!("expected an NBT string, found {value}"));
    };
    match rspigot_nbt::parse_compound(text) {
        Ok(_) => Ok(leak_text(text.to_owned())),
        Err(error) => invalid(format!("bad NBT predicate {text}: {error:?}")),
    }
}

type Equipped = (
    Option<ItemPredicate>,
    &'static [(EquipmentSlotName, ItemPredicate)],
);

pub(super) fn equipment(value: &Value) -> Parsed<Equipped> {
    let map = object(value)?;
    let keys: Vec<&str> = EQUIPMENT.iter().map(|(key, _)| *key).collect();
    only_keys(map, &keys, "equipment slot")?;
    let mut mainhand = None;
    let mut others = Vec::new();
    for (key, slot) in EQUIPMENT {
        let Some(found) = map.get(key) else {
            continue;
        };
        let predicate = item_predicate(found)?;
        if slot == EquipmentSlotName::Mainhand {
            mainhand = Some(predicate);
        } else {
            others.push((slot, predicate));
        }
    }
    Ok((mainhand, leak_slice(others)))
}

pub(super) fn slots(value: &Value) -> Parsed<&'static [(&'static str, ItemPredicate)]> {
    let mut found = Vec::new();
    for (range, predicate) in object(value)? {
        if crate::commands::slots::slot_ids(range).is_none() {
            return invalid(format!("unknown slot range {range}"));
        }
        found.push((leak_text(range.clone()), item_predicate(predicate)?));
    }
    found.sort_unstable_by_key(|(range, _)| *range);
    Ok(leak_slice(found))
}

pub(super) fn partial_components(value: &Value) -> Parsed<&'static [ItemCheck]> {
    let wrapped = Value::Object(Map::from_iter([("predicates".to_owned(), value.clone())]));
    Ok(item_predicate(&wrapped)?.checks)
}

pub(super) fn period(value: &Value) -> Parsed<i32> {
    let ticks = whole(value)?;
    if ticks < 1 {
        return invalid("periodic_tick must be positive");
    }
    Ok(ticks)
}

fn stat(value: &Value) -> Parsed<StatPredicate> {
    let map = object(value)?;
    only_keys(map, &["type", "stat", "value"], "stat predicate")?;
    Ok(StatPredicate {
        kind: leak_text(name(required(map, "type")?)?),
        stat: leak_text(name(required(map, "stat")?)?),
        value: map.get("value").map_or(Ok(NO_INTS), int_range)?,
    })
}

fn stats(value: &Value) -> Parsed<&'static [StatPredicate]> {
    let Value::Array(items) = value else {
        return invalid(format!("expected a list of stats, found {value}"));
    };
    let parsed: Parsed<Vec<StatPredicate>> = items.iter().map(stat).collect();
    Ok(leak_slice(parsed?))
}

fn recipes(value: &Value) -> Parsed<&'static [(&'static str, bool)]> {
    let mut found = Vec::new();
    for (recipe, wanted) in object(value)? {
        found.push((
            leak_text(name(&Value::from(recipe.as_str()))?),
            flag(wanted)?,
        ));
    }
    found.sort_unstable();
    Ok(leak_slice(found))
}

fn advancements(value: &Value) -> Parsed<&'static [(&'static str, AdvancementProgress)]> {
    let mut found = Vec::new();
    for (advancement, progress) in object(value)? {
        let progress = match progress {
            Value::Bool(done) => AdvancementProgress::Done(*done),
            Value::Object(criteria) => {
                let mut listed = Vec::new();
                for (criterion, done) in criteria {
                    listed.push((leak_text(criterion.clone()), flag(done)?));
                }
                listed.sort_unstable();
                AdvancementProgress::Criteria(leak_slice(listed))
            }
            other => return invalid(format!("bad advancement progress {other}")),
        };
        found.push((
            leak_text(name(&Value::from(advancement.as_str()))?),
            progress,
        ));
    }
    found.sort_unstable_by_key(|(advancement, _)| *advancement);
    Ok(leak_slice(found))
}

fn input(value: &Value) -> Parsed<InputPredicate> {
    let map = object(value)?;
    only_keys(
        map,
        &[
            "forward", "backward", "left", "right", "jump", "sneak", "sprint",
        ],
        "input predicate",
    )?;
    Ok(InputPredicate {
        forward: optional_flag(map, "forward")?,
        backward: optional_flag(map, "backward")?,
        left: optional_flag(map, "left")?,
        right: optional_flag(map, "right")?,
        jump: optional_flag(map, "jump")?,
        sneak: optional_flag(map, "sneak")?,
        sprint: optional_flag(map, "sprint")?,
    })
}

fn gamemodes(map: &Map<String, Value>) -> Parsed<&'static [&'static str]> {
    let listed = texts(map, "gamemode")?;
    match listed.iter().find(|mode| !GAME_MODES.contains(mode)) {
        Some(mode) => invalid(format!("unknown game mode {mode}")),
        None => Ok(listed),
    }
}

pub(super) fn player(value: &Value) -> Parsed<PlayerPredicate> {
    let map = object(value)?;
    only_keys(
        map,
        &[
            "gamemode",
            "level",
            "food",
            "stats",
            "recipes",
            "advancements",
            "looking_at",
            "input",
        ],
        "player predicate",
    )?;
    let (food_level, food_saturation) = match map.get("food") {
        None => (None, FloatRange::ANY),
        Some(food) => {
            let food = object(food)?;
            only_keys(food, &["level", "saturation"], "food predicate")?;
            (
                food.get("level").map(int_range).transpose()?,
                food.get("saturation")
                    .map_or(Ok(FloatRange::ANY), float_range)?,
            )
        }
    };
    Ok(PlayerPredicate {
        gamemode: gamemodes(map)?,
        level: map.get("level").map(int_range).transpose()?,
        food_level,
        food_saturation,
        stats: map.get("stats").map_or(Ok(&[][..]), stats)?,
        recipes: map.get("recipes").map_or(Ok(&[][..]), recipes)?,
        advancements: map.get("advancements").map_or(Ok(&[][..]), advancements)?,
        looking_at: map
            .get("looking_at")
            .map(|entity| entity_predicate(entity).map(leak))
            .transpose()?,
        input: map.get("input").map_or(
            Ok(InputPredicate {
                forward: None,
                backward: None,
                left: None,
                right: None,
                jump: None,
                sneak: None,
                sprint: None,
            }),
            input,
        )?,
    })
}

pub(super) type Struck = (
    Option<IntRange>,
    Option<&'static rspigot_data::loot::EntityPredicate>,
);

pub(super) fn lightning(value: &Value) -> Parsed<Struck> {
    let map = object(value)?;
    only_keys(
        map,
        &["blocks_set_on_fire", "entity_struck"],
        "lightning predicate",
    )?;
    Ok((
        map.get("blocks_set_on_fire").map(int_range).transpose()?,
        map.get("entity_struck")
            .map(|entity| entity_predicate(entity).map(leak))
            .transpose()?,
    ))
}
