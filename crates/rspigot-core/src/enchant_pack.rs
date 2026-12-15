use std::cell::RefCell;
use std::sync::Arc;

use rspigot_data::enchantments::{
    AttributeEffect, BlockCondition, ChargingSounds, ConditionalEffect, Cost, EffectRole,
    EnchantmentDef, EnchantmentEffects, EnchantmentOverlay, EntityCheck, EntityEffect, Immunity,
    Requirement, TargetedEffect, ValueEffect, ValueOp,
};
use rspigot_data::loot::{Condition, EntityTarget, LevelBasedValue};
use serde_json::{Map, Value};

use crate::pack_data::registry_overlay::RegistryOverlay;

type Parsed<T> = Result<T, String>;

const ENCHANTMENT_REGISTRY: &str = "minecraft:enchantment";

fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

fn leak_slice<T>(values: Vec<T>) -> &'static [T] {
    Vec::leak(values)
}

fn leak_text(text: &str) -> &'static str {
    text.to_owned().leak()
}

fn object(value: &Value) -> Parsed<&Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| format!("expected an object, found {value}"))
}

fn required<'a>(map: &'a Map<String, Value>, key: &str) -> Parsed<&'a Value> {
    map.get(key).ok_or_else(|| format!("missing {key}"))
}

fn number(value: &Value) -> Parsed<f32> {
    value
        .as_f64()
        .map(|number| number as f32)
        .ok_or_else(|| format!("expected a number, found {value}"))
}

fn integer(value: &Value) -> Parsed<i32> {
    value
        .as_i64()
        .and_then(|number| i32::try_from(number).ok())
        .ok_or_else(|| format!("expected an integer, found {value}"))
}

fn text(value: &Value) -> Parsed<&str> {
    value
        .as_str()
        .ok_or_else(|| format!("expected a string, found {value}"))
}

fn normalized(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

fn one_or_many(value: &Value) -> Parsed<Vec<&str>> {
    match value {
        Value::String(single) => Ok(vec![single.as_str()]),
        Value::Array(list) => list.iter().map(text).collect(),
        other => Err(format!("expected a name or a list, found {other}")),
    }
}

fn level_based(value: &Value) -> Parsed<LevelBasedValue> {
    if let Some(constant) = value.as_f64() {
        return Ok(LevelBasedValue::Constant(constant as f32));
    }
    let map = object(value)?;
    let nested = |key: &str| -> Parsed<&'static LevelBasedValue> {
        Ok(leak(level_based(required(map, key)?)?))
    };
    let float = |key: &str| number(required(map, key)?);
    match normalized(text(required(map, "type")?)?).as_str() {
        "minecraft:linear" => Ok(LevelBasedValue::Linear {
            base: float("base")?,
            per_level_above_first: float("per_level_above_first")?,
        }),
        "minecraft:fraction" => Ok(LevelBasedValue::Fraction {
            numerator: nested("numerator")?,
            denominator: nested("denominator")?,
        }),
        "minecraft:levels_squared" => Ok(LevelBasedValue::LevelsSquared {
            added: float("added")?,
        }),
        "minecraft:exponent" => Ok(LevelBasedValue::Exponent {
            base: nested("base")?,
            power: nested("power")?,
        }),
        "minecraft:clamped" => Ok(LevelBasedValue::Clamped {
            value: nested("value")?,
            min: float("min")?,
            max: float("max")?,
        }),
        "minecraft:lookup" => Ok(LevelBasedValue::Lookup {
            values: leak_slice(
                required(map, "values")?
                    .as_array()
                    .ok_or("lookup without a list of values")?
                    .iter()
                    .map(number)
                    .collect::<Parsed<Vec<f32>>>()?,
            ),
            fallback: nested("fallback")?,
        }),
        other => Err(format!("unsupported level based value {other}")),
    }
}

fn value_op(value: &Value) -> Parsed<ValueOp> {
    let map = object(value)?;
    let kind = normalized(text(required(map, "type")?)?);
    let field = |key: &str| level_based(required(map, key)?);
    match kind.as_str() {
        "minecraft:add" => Ok(ValueOp::Add(field("value")?)),
        "minecraft:multiply" => Ok(ValueOp::Multiply(field("factor")?)),
        "minecraft:set" => Ok(ValueOp::Set(field("value")?)),
        "minecraft:remove_binomial" => Ok(ValueOp::RemoveBinomial(field("chance")?)),
        "minecraft:exponential" => Ok(ValueOp::Exponential {
            base: field("base")?,
            exponent: field("exponent")?,
        }),
        "minecraft:all_of" => Ok(ValueOp::AllOf(leak_slice(
            required(map, "effects")?
                .as_array()
                .ok_or("missing effects")?
                .iter()
                .map(value_op)
                .collect::<Parsed<_>>()?,
        ))),
        other => Err(format!("unsupported value effect {other}")),
    }
}

fn loot_condition(value: &Value) -> Parsed<Condition> {
    fn renamed(value: &Value) -> Value {
        let Some(map) = value.as_object() else {
            return value.clone();
        };
        let mut out = Map::new();
        for (key, inner) in map {
            let key = if key == "type" && map.get("type").is_some_and(Value::is_string) {
                "condition"
            } else {
                key.as_str()
            };
            let inner = match key {
                "terms" => Value::Array(
                    inner
                        .as_array()
                        .map(|list| list.iter().map(renamed).collect())
                        .unwrap_or_default(),
                ),
                "term" => renamed(inner),
                _ => inner.clone(),
            };
            out.insert(key.to_owned(), inner);
        }
        Value::Object(out)
    }
    crate::pack_data::condition(&renamed(value)).map_err(|error| error.to_string())
}

fn value_effect(value: &Value) -> Parsed<ValueEffect> {
    let map = object(value)?;
    Ok(ValueEffect {
        op: value_op(map.get("effect").ok_or("missing effect")?)?,
        requirements: map.get("requirements").map(loot_condition).transpose()?,
    })
}

fn value_list(value: &Value) -> Parsed<&'static [ValueEffect]> {
    let list = value.as_array().ok_or("expected a list")?;
    Ok(leak_slice(
        list.iter().map(value_effect).collect::<Parsed<_>>()?,
    ))
}

fn entity_target(name: &str) -> Parsed<EntityTarget> {
    Ok(match name {
        "this" => EntityTarget::This,
        "attacker" => EntityTarget::Attacker,
        "direct_attacker" => EntityTarget::DirectAttacker,
        "attacking_player" => EntityTarget::AttackingPlayer,
        "target_entity" => EntityTarget::TargetEntity,
        "interacting_entity" => EntityTarget::InteractingEntity,
        other => return Err(format!("unknown entity target {other}")),
    })
}

fn entity_checks(predicate: &Map<String, Value>) -> Parsed<Vec<EntityCheck>> {
    let mut checks = Vec::new();
    for (key, value) in predicate {
        match key.as_str() {
            "minecraft:flags" => {
                for (flag, expected) in object(value)? {
                    let expected = expected.as_bool().ok_or("flag without a boolean")?;
                    checks.push(match flag.as_str() {
                        "is_on_ground" => EntityCheck::OnGround(expected),
                        "is_flying" => EntityCheck::Flying(expected),
                        "is_fall_flying" => EntityCheck::FallFlying(expected),
                        "is_in_water" => EntityCheck::InWater(expected),
                        other => return Err(format!("unsupported entity flag {other}")),
                    });
                }
            }
            "minecraft:vehicle" => checks.push(EntityCheck::Vehicle(true)),
            "minecraft:movement" => {
                for (field, bounds) in object(value)? {
                    let min = number(object(bounds)?.get("min").unwrap_or(&Value::Null))?;
                    checks.push(match field.as_str() {
                        "horizontal_speed" => EntityCheck::HorizontalSpeedMin(min),
                        "fall_distance" => EntityCheck::FallDistanceMin(min),
                        other => return Err(format!("unsupported movement {other}")),
                    });
                }
            }
            "minecraft:movement_affected_by" => {
                let blocks = text(
                    object(object(value)?.get("block").unwrap_or(&Value::Null))?
                        .get("blocks")
                        .unwrap_or(&Value::Null),
                )?;
                let tag = blocks
                    .strip_prefix('#')
                    .ok_or("movement_affected_by needs a tag")?;
                checks.push(EntityCheck::MovementAffectedBy(leak_text(&normalized(tag))));
            }
            "minecraft:periodic_tick" => checks.push(EntityCheck::PeriodicTick(integer(value)?)),
            "minecraft:location" => {
                let sky = object(value)?
                    .get("can_see_sky")
                    .and_then(Value::as_bool)
                    .ok_or("location without can_see_sky")?;
                checks.push(EntityCheck::CanSeeSky(sky));
            }
            "minecraft:type_specific/player" => {
                checks.push(EntityCheck::IsPlayer(true));
                let map = object(value)?;
                if let Some(modes) = map.get("gamemode") {
                    let modes: Vec<&'static str> = modes
                        .as_array()
                        .ok_or("gamemode without a list")?
                        .iter()
                        .map(|mode| text(mode).map(leak_text))
                        .collect::<Parsed<_>>()?;
                    checks.push(EntityCheck::Gamemode(leak_slice(modes)));
                }
                if let Some(food) = map.get("food") {
                    let min = integer(
                        object(object(food)?.get("level").unwrap_or(&Value::Null))?
                            .get("min")
                            .unwrap_or(&Value::Null),
                    )?;
                    checks.push(EntityCheck::FoodMin(min));
                }
            }
            "minecraft:entity_type" => {
                let name = text(value)?;
                if name.starts_with('#') {
                    return Err("entity type tags need the loot path".to_owned());
                }
                checks.push(EntityCheck::EntityType(leak_text(&normalized(name))));
            }
            other => return Err(format!("unsupported entity predicate {other}")),
        }
    }
    Ok(checks)
}

fn requirement(value: &Value) -> Parsed<Requirement> {
    let map = object(value)?;
    let kind = normalized(text(
        map.get("type")
            .or(map.get("condition"))
            .unwrap_or(&Value::Null),
    )?);
    let terms = |key: &str| -> Parsed<&'static [Requirement]> {
        let list = map
            .get(key)
            .and_then(Value::as_array)
            .ok_or("missing terms")?;
        Ok(leak_slice(
            list.iter().map(requirement).collect::<Parsed<_>>()?,
        ))
    };
    match kind.as_str() {
        "minecraft:all_of" => Ok(Requirement::AllOf(terms("terms")?)),
        "minecraft:any_of" => Ok(Requirement::AnyOf(terms("terms")?)),
        "minecraft:inverted" => Ok(Requirement::Not(leak(requirement(
            map.get("term").ok_or("missing term")?,
        )?))),
        "minecraft:enchantment_active_check" => Ok(Requirement::ActiveCheck(
            map.get("active")
                .and_then(Value::as_bool)
                .ok_or("missing active")?,
        )),
        "minecraft:weather_check" => Ok(Requirement::Loot(Condition::WeatherCheck {
            raining: map.get("raining").and_then(Value::as_bool),
            thundering: map.get("thundering").and_then(Value::as_bool),
        })),
        "minecraft:entity_properties" => {
            let target = entity_target(text(map.get("entity").unwrap_or(&Value::Null))?)?;
            let predicate = match map.get("predicate") {
                Some(predicate) => object(predicate)?.clone(),
                None => Map::new(),
            };
            let loot_only = predicate.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "minecraft:entity_type" | "minecraft:equipment" | "minecraft:components"
                ) || key.starts_with("minecraft:type_specific/")
                    && key != "minecraft:type_specific/player"
            }) && predicate.get("minecraft:flags").is_none_or(|flags| {
                flags
                    .as_object()
                    .is_some_and(|flags| flags.keys().all(|k| k == "baby" || k == "on_fire"))
            });
            let exact_type = predicate.len() == 1
                && predicate
                    .get("minecraft:entity_type")
                    .and_then(Value::as_str)
                    .is_some_and(|name| !name.starts_with('#'));
            if loot_only && !exact_type {
                return Ok(Requirement::Loot(loot_condition(value)?));
            }
            let checks: Vec<Requirement> = entity_checks(&predicate)?
                .into_iter()
                .map(|check| Requirement::Entity { target, check })
                .collect();
            match checks.as_slice() {
                [single] => Ok(*single),
                _ => Ok(Requirement::AllOf(leak_slice(checks))),
            }
        }
        _ => Ok(Requirement::Loot(loot_condition(value)?)),
    }
}

fn offset(value: Option<&Value>) -> Parsed<[i32; 3]> {
    let Some(list) = value else {
        return Ok([0; 3]);
    };
    let list = list
        .as_array()
        .filter(|list| list.len() == 3)
        .ok_or("bad offset")?;
    Ok([integer(&list[0])?, integer(&list[1])?, integer(&list[2])?])
}

fn vector(value: &Value) -> Parsed<[f32; 3]> {
    let list = value
        .as_array()
        .filter(|list| list.len() == 3)
        .ok_or("bad vector")?;
    Ok([number(&list[0])?, number(&list[1])?, number(&list[2])?])
}

fn block_condition(value: &Value) -> Parsed<BlockCondition> {
    let map = object(value)?;
    let kind = normalized(text(map.get("type").unwrap_or(&Value::Null))?);
    let at = offset(map.get("offset"))?;
    match kind.as_str() {
        "minecraft:all_of" => Ok(BlockCondition::AllOf(leak_slice(
            map.get("predicates")
                .and_then(Value::as_array)
                .ok_or("missing predicates")?
                .iter()
                .map(block_condition)
                .collect::<Parsed<_>>()?,
        ))),
        "minecraft:matching_block_tag" => Ok(BlockCondition::MatchingBlockTag {
            offset: at,
            tag: leak_text(&normalized(text(map.get("tag").unwrap_or(&Value::Null))?)),
        }),
        "minecraft:matching_blocks" => Ok(BlockCondition::MatchingBlocks {
            offset: at,
            blocks: leak_slice(
                one_or_many(map.get("blocks").unwrap_or(&Value::Null))?
                    .into_iter()
                    .map(|name| leak_text(&normalized(name)))
                    .collect(),
            ),
        }),
        "minecraft:matching_fluids" => Ok(BlockCondition::MatchingFluids {
            offset: at,
            fluids: leak_slice(
                one_or_many(map.get("fluids").unwrap_or(&Value::Null))?
                    .into_iter()
                    .map(|name| leak_text(&normalized(name)))
                    .collect(),
            ),
        }),
        "minecraft:unobstructed" => Ok(BlockCondition::Unobstructed),
        other => Err(format!("unsupported block predicate {other}")),
    }
}

fn particle_name(value: &Value) -> Parsed<&'static str> {
    let map = object(value)?;
    Ok(leak_text(&normalized(text(
        map.get("type").unwrap_or(&Value::Null),
    )?)))
}

const DEFAULT_PROPERTIES_EVENT: &str = "minecraft:block_change";
const OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];

fn attribute_operation(value: &Value) -> Parsed<&'static str> {
    let name = text(value)?;
    OPERATIONS
        .iter()
        .find(|known| **known == name)
        .copied()
        .ok_or_else(|| format!("unknown attribute operation {name}"))
}

fn game_event(value: Option<&Value>) -> Parsed<Option<&'static str>> {
    value
        .map(|name| text(name).map(|name| leak_text(&normalized(name))))
        .transpose()
}

fn properties_of(value: Option<&Value>) -> Parsed<&'static [(&'static str, &'static str)]> {
    let Some(value) = value else {
        return Ok(&[]);
    };
    let mut pairs = Vec::new();
    for (key, found) in object(value)? {
        let shown = match found {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            other => return Err(format!("property {key} without a text value: {other}")),
        };
        pairs.push((leak_text(key), leak_text(&shown)));
    }
    Ok(leak_slice(pairs))
}

type StateParts = (&'static str, &'static [(&'static str, &'static str)]);

fn block_state(value: &Value) -> Parsed<StateParts> {
    let map = object(value)?;
    let state = match map.get("type") {
        None => map,
        Some(kind) => match normalized(text(kind)?).as_str() {
            "minecraft:simple_state_provider" => object(required(map, "state")?)?,
            other => return Err(format!("unsupported block state provider {other}")),
        },
    };
    let id = state
        .get("id")
        .or_else(|| state.get("Name"))
        .ok_or("missing id")?;
    Ok((
        leak_text(&normalized(text(id)?)),
        properties_of(state.get("properties"))?,
    ))
}

fn entity_effect(value: &Value, location: bool) -> Parsed<EntityEffect> {
    let map = object(value)?;
    let kind = normalized(text(map.get("type").unwrap_or(&Value::Null))?);
    let get = |key: &str| map.get(key).unwrap_or(&Value::Null);
    let based = |key: &str| level_based(get(key));
    match kind.as_str() {
        "minecraft:all_of" => Ok(EntityEffect::AllOf(leak_slice(
            get("effects")
                .as_array()
                .ok_or("missing effects")?
                .iter()
                .map(|effect| entity_effect(effect, location))
                .collect::<Parsed<_>>()?,
        ))),
        "minecraft:ignite" => Ok(EntityEffect::Ignite(based("duration")?)),
        "minecraft:change_item_damage" => Ok(EntityEffect::ChangeItemDamage(based("amount")?)),
        "minecraft:damage_entity" => Ok(EntityEffect::DamageEntity {
            damage_type: leak_text(&normalized(text(get("damage_type"))?)),
            min_damage: based("min_damage")?,
            max_damage: based("max_damage")?,
        }),
        "minecraft:apply_mob_effect" => Ok(EntityEffect::ApplyMobEffect {
            effect: leak_text(&normalized(text(get("to_apply"))?)),
            min_duration: based("min_duration")?,
            max_duration: based("max_duration")?,
            min_amplifier: map
                .get("min_amplifier")
                .map_or(Ok(LevelBasedValue::Constant(0.0)), level_based)?,
            max_amplifier: map
                .get("max_amplifier")
                .map_or(Ok(LevelBasedValue::Constant(0.0)), level_based)?,
        }),
        "minecraft:apply_impulse" => Ok(EntityEffect::ApplyImpulse {
            direction: vector(get("direction"))?,
            coordinate_scale: vector(get("coordinate_scale"))?,
            magnitude: level_based(get("magnitude"))?,
        }),
        "minecraft:apply_exhaustion" => {
            Ok(EntityEffect::ApplyExhaustion(level_based(get("amount"))?))
        }
        "minecraft:explode" => Ok(EntityEffect::Explode {
            block_interaction: leak_text(
                map.get("block_interaction")
                    .and_then(Value::as_str)
                    .unwrap_or("trigger"),
            ),
            immune_blocks: map
                .get("immune_blocks")
                .and_then(Value::as_str)
                .map(|tag| leak_text(&normalized(tag.trim_start_matches('#')))),
            knockback_multiplier: map
                .get("knockback_multiplier")
                .map_or(Ok(LevelBasedValue::Constant(1.0)), level_based)?,
            radius: level_based(get("radius"))?,
            small_particle: map.get("small_particle").map(particle_name).transpose()?,
            large_particle: map.get("large_particle").map(particle_name).transpose()?,
            sound: leak_text(&normalized(text(get("sound"))?)),
            create_fire: map
                .get("create_fire")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            attribute_to_user: map
                .get("attribute_to_user")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "minecraft:summon_entity" => Ok(EntityEffect::SummonEntity {
            entity: leak_text(&normalized(text(get("entity"))?)),
            join_team: map
                .get("join_team")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "minecraft:replace_disk" => {
            let (block, state) = block_state(get("block_state"))?;
            Ok(EntityEffect::ReplaceDisk {
                radius: level_based(get("radius"))?,
                height: level_based(get("height"))?,
                offset: offset(map.get("offset"))?,
                block,
                state,
                predicate: map.get("predicate").map(block_condition).transpose()?,
                trigger_game_event: game_event(map.get("trigger_game_event"))?,
            })
        }
        "minecraft:replace_block" => {
            let (block, state) = block_state(get("block_state"))?;
            Ok(EntityEffect::ReplaceBlock {
                offset: offset(map.get("offset"))?,
                predicate: map.get("predicate").map(block_condition).transpose()?,
                block,
                state,
                trigger_game_event: game_event(map.get("trigger_game_event"))?,
            })
        }
        "minecraft:set_block_properties" => Ok(EntityEffect::SetBlockProperties {
            properties: properties_of(Some(required(map, "properties")?))?,
            offset: offset(map.get("offset"))?,
            trigger_game_event: match map.get("trigger_game_event") {
                Some(_) => game_event(map.get("trigger_game_event"))?,
                None => Some(DEFAULT_PROPERTIES_EVENT),
            },
        }),
        "minecraft:run_function" => Ok(EntityEffect::RunFunction {
            function: leak_text(&normalized(text(required(map, "function")?)?)),
        }),
        "minecraft:spawn_particles" => Ok(EntityEffect::SpawnParticles {
            particle: particle_name(get("particle"))?,
            speed: number(get("speed"))?,
            horizontal_movement_scale: map
                .get("horizontal_velocity")
                .and_then(|velocity| velocity.get("movement_scale"))
                .map_or(Ok(0.0), number)?,
            vertical_base: map
                .get("vertical_velocity")
                .and_then(|velocity| velocity.get("base"))
                .map_or(Ok(0.0), number)?,
            vertical_offset: map
                .get("vertical_position")
                .and_then(|position| position.get("offset"))
                .map_or(Ok(0.0), number)?,
        }),
        "minecraft:play_sound" => {
            let (low, high) = match get("pitch") {
                Value::Object(pitch) => (
                    number(pitch.get("min_inclusive").unwrap_or(&Value::Null))?,
                    number(pitch.get("max_exclusive").unwrap_or(&Value::Null))?,
                ),
                single => (number(single)?, number(single)?),
            };
            Ok(EntityEffect::PlaySound {
                sounds: leak_slice(
                    one_or_many(get("sound"))?
                        .into_iter()
                        .map(|name| leak_text(&normalized(name)))
                        .collect(),
                ),
                volume: number(get("volume"))?,
                pitch_min: low,
                pitch_max: high,
            })
        }
        "minecraft:attribute" if location => Ok(EntityEffect::Attribute {
            id: leak_text(&normalized(text(get("id"))?)),
            attribute: leak_text(&normalized(text(get("attribute"))?)),
            amount: level_based(get("amount"))?,
            operation: attribute_operation(get("operation"))?,
        }),
        "minecraft:attribute" => Err(
            "unsupported entity effect minecraft:attribute (location based effects only)"
                .to_owned(),
        ),
        other => Err(format!("unsupported entity effect {other}")),
    }
}

fn conditional_list(value: &Value, location: bool) -> Parsed<&'static [ConditionalEffect]> {
    let list = value.as_array().ok_or("expected a list")?;
    let mut out = Vec::new();
    for entry in list {
        let map = object(entry)?;
        out.push(ConditionalEffect {
            effect: entity_effect(map.get("effect").ok_or("missing effect")?, location)?,
            requirements: map.get("requirements").map(requirement).transpose()?,
        });
    }
    Ok(leak_slice(out))
}

fn role(value: Option<&Value>) -> Parsed<EffectRole> {
    Ok(match value.and_then(Value::as_str) {
        Some("attacker") => EffectRole::Attacker,
        Some("victim") => EffectRole::Victim,
        Some("damaging_entity") => EffectRole::DamagingEntity,
        other => return Err(format!("unknown effect role {other:?}")),
    })
}

fn targeted_list(value: &Value) -> Parsed<&'static [TargetedEffect]> {
    let list = value.as_array().ok_or("expected a list")?;
    let mut out = Vec::new();
    for entry in list {
        let map = object(entry)?;
        out.push(TargetedEffect {
            enchanted: role(map.get("enchanted"))?,
            affected: role(map.get("affected"))?,
            effect: entity_effect(map.get("effect").ok_or("missing effect")?, false)?,
            requirements: map.get("requirements").map(requirement).transpose()?,
        });
    }
    Ok(leak_slice(out))
}

fn names(value: &Value) -> Parsed<&'static [&'static str]> {
    Ok(leak_slice(
        one_or_many(value)?
            .into_iter()
            .map(|name| leak_text(&normalized(name)))
            .collect(),
    ))
}

fn effects_of(
    slots: &'static [&'static str],
    effects: &Map<String, Value>,
) -> Parsed<EnchantmentEffects> {
    let values = |key: &str| {
        effects
            .get(&format!("minecraft:{key}"))
            .map_or(Ok(&[][..]), value_list)
    };
    let conditional = |key: &str, location: bool| {
        effects
            .get(&format!("minecraft:{key}"))
            .map_or(Ok(&[][..]), |value| conditional_list(value, location))
    };
    let has = |key: &str| effects.contains_key(&format!("minecraft:{key}"));
    let op = |key: &str| {
        effects
            .get(&format!("minecraft:{key}"))
            .map(value_op)
            .transpose()
    };
    let mut charging = Vec::new();
    if let Some(list) = effects.get("minecraft:crossbow_charging_sounds") {
        for entry in list.as_array().ok_or("charging sounds without a list")? {
            let map = object(entry)?;
            charging.push(ChargingSounds {
                start: leak_text(&normalized(text(map.get("start").unwrap_or(&Value::Null))?)),
                end: leak_text(&normalized(text(map.get("end").unwrap_or(&Value::Null))?)),
            });
        }
    }
    let mut immunity = Vec::new();
    if let Some(list) = effects.get("minecraft:damage_immunity") {
        for entry in list.as_array().ok_or("immunity without a list")? {
            let map = object(entry)?;
            immunity.push(Immunity {
                requirements: map.get("requirements").map(loot_condition).transpose()?,
            });
        }
    }
    let mut attributes = Vec::new();
    if let Some(list) = effects.get("minecraft:attributes") {
        for entry in list.as_array().ok_or("attributes without a list")? {
            let map = object(entry)?;
            attributes.push(AttributeEffect {
                id: leak_text(&normalized(text(required(map, "id")?)?)),
                attribute: leak_text(&normalized(text(required(map, "attribute")?)?)),
                amount: level_based(required(map, "amount")?)?,
                operation: attribute_operation(required(map, "operation")?)?,
            });
        }
    }
    Ok(EnchantmentEffects {
        slots,
        damage: values("damage")?,
        damage_protection: values("damage_protection")?,
        knockback: values("knockback")?,
        armor_effectiveness: values("armor_effectiveness")?,
        smash_damage_per_fallen_block: values("smash_damage_per_fallen_block")?,
        equipment_drops: values("equipment_drops")?,
        ammo_use: values("ammo_use")?,
        projectile_count: values("projectile_count")?,
        projectile_spread: values("projectile_spread")?,
        projectile_piercing: values("projectile_piercing")?,
        block_experience: values("block_experience")?,
        mob_experience: values("mob_experience")?,
        fishing_luck_bonus: values("fishing_luck_bonus")?,
        fishing_time_reduction: values("fishing_time_reduction")?,
        item_damage: values("item_damage")?,
        repair_with_xp: values("repair_with_xp")?,
        trident_return_acceleration: values("trident_return_acceleration")?,
        trident_spin_attack_strength: op("trident_spin_attack_strength")?,
        trident_sound: match effects.get("minecraft:trident_sound") {
            Some(value) => names(value)?,
            None => &[],
        },
        crossbow_charge_time: op("crossbow_charge_time")?,
        crossbow_charging_sounds: leak_slice(charging),
        prevent_armor_change: has("prevent_armor_change"),
        prevent_equipment_drop: has("prevent_equipment_drop"),
        damage_immunity: leak_slice(immunity),
        post_attack: match effects.get("minecraft:post_attack") {
            Some(value) => targeted_list(value)?,
            None => &[],
        },
        post_piercing_attack: conditional("post_piercing_attack", false)?,
        projectile_spawned: conditional("projectile_spawned", false)?,
        hit_block: conditional("hit_block", false)?,
        location_changed: conditional("location_changed", true)?,
        tick: conditional("tick", false)?,
        attributes: leak_slice(attributes),
    })
}

fn cost(value: &Value) -> Parsed<Cost> {
    let map = object(value)?;
    Ok(Cost {
        base: integer(map.get("base").unwrap_or(&Value::Null))?,
        per_level_above_first: integer(map.get("per_level_above_first").unwrap_or(&Value::Null))?,
    })
}

fn tag_of(value: &Value) -> Parsed<&'static str> {
    let name = text(value)?;
    name.strip_prefix('#')
        .map(|_| leak_text(name))
        .ok_or_else(|| format!("expected a tag reference, found {name}"))
}

pub fn parse(name: &str, json: &str) -> Parsed<(EnchantmentDef, EnchantmentEffects)> {
    let value: Value = serde_json::from_str(json).map_err(|error| error.to_string())?;
    let map = object(&value)?;
    let get = |key: &str| map.get(key).ok_or_else(|| format!("missing {key}"));
    let level =
        |key: &str| u8::try_from(integer(get(key)?)?).map_err(|_| format!("{key} out of range"));
    let slots = names(get("slots")?).map(|slots| {
        leak_slice(
            slots
                .iter()
                .map(|slot| slot.trim_start_matches("minecraft:"))
                .collect(),
        )
    })?;
    let empty = Map::new();
    let effects = match map.get("effects") {
        Some(effects) => object(effects)?,
        None => &empty,
    };
    let def = EnchantmentDef {
        name: leak_text(&normalized(name)),
        max_level: level("max_level")?,
        min_cost: cost(get("min_cost")?)?,
        max_cost: cost(get("max_cost")?)?,
        anvil_cost: level("anvil_cost")?,
        weight: level("weight")?,
        exclusive_set: map.get("exclusive_set").map(tag_of).transpose()?,
        supported_items: tag_of(get("supported_items")?)?,
        primary_items: map.get("primary_items").map(tag_of).transpose()?,
    };
    Ok((def, effects_of(slots, effects)?))
}

pub fn build(overlay: &RegistryOverlay) -> EnchantmentOverlay {
    let mut built = EnchantmentOverlay::default();
    for entry in overlay.entries(ENCHANTMENT_REGISTRY) {
        match parse(&entry.id, &entry.json) {
            Ok((def, effects)) => built.insert(&normalized(&entry.id), leak(def), leak(effects)),
            Err(error) => {
                tracing::warn!("Failed to load enchantment {}: {error}", entry.id);
            }
        }
    }
    built
}

thread_local! {
    static SEEN: RefCell<Option<Arc<RegistryOverlay>>> = const { RefCell::new(None) };
}

pub(crate) fn activate(overlay: &Arc<RegistryOverlay>) {
    let unchanged = SEEN.with(|seen| {
        seen.borrow()
            .as_ref()
            .map_or(overlay.entries(ENCHANTMENT_REGISTRY).is_empty(), |known| {
                Arc::ptr_eq(known, overlay)
            })
    });
    if unchanged {
        return;
    }
    SEEN.with(|seen| *seen.borrow_mut() = Some(Arc::clone(overlay)));
    rspigot_data::enchantments::activate(&Arc::new(build(overlay)));
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn based(value: Value) -> LevelBasedValue {
        level_based(&value).unwrap()
    }

    fn file(effects: Value) -> String {
        json!({
            "anvil_cost": 1,
            "max_level": 3,
            "min_cost": {"base": 1, "per_level_above_first": 1},
            "max_cost": {"base": 5, "per_level_above_first": 1},
            "slots": ["mainhand"],
            "supported_items": "#minecraft:enchantable/weapon",
            "weight": 1,
            "effects": effects,
        })
        .to_string()
    }

    fn parsed(effects: Value) -> Parsed<EnchantmentEffects> {
        parse("t:probe", &file(effects)).map(|(_, effects)| effects)
    }

    #[test]
    fn a_plain_number_is_a_constant_level_based_value() {
        assert_eq!(based(json!(2.5)), LevelBasedValue::Constant(2.5));
        assert_eq!(based(json!(2.5)).calculate(9), 2.5);
    }

    #[test]
    fn linear_adds_the_step_per_level_above_the_first() {
        let value =
            based(json!({"type": "minecraft:linear", "base": 1.0, "per_level_above_first": 0.5}));
        assert_eq!(value.calculate(1), 1.0);
        assert_eq!(value.calculate(5), 3.0);
    }

    #[test]
    fn fraction_divides_and_gives_zero_for_a_zero_divisor() {
        let value = based(json!({
            "type": "minecraft:fraction",
            "numerator": {"type": "minecraft:linear", "base": 1.0, "per_level_above_first": 1.0},
            "denominator": 4.0
        }));
        assert_eq!(value.calculate(3), 0.75);
        let zero =
            based(json!({"type": "minecraft:fraction", "numerator": 3.0, "denominator": 0.0}));
        assert_eq!(zero.calculate(2), 0.0);
    }

    #[test]
    fn levels_squared_is_the_square_of_the_level_plus_added() {
        let value = based(json!({"type": "minecraft:levels_squared", "added": 1.0}));
        assert_eq!(value.calculate(3), 10.0);
    }

    #[test]
    fn exponent_raises_the_base_to_the_power_at_the_level() {
        let value = based(json!({
            "type": "minecraft:exponent",
            "base": 2.0,
            "power": {"type": "minecraft:linear", "base": 1.0, "per_level_above_first": 1.0}
        }));
        assert_eq!(value.calculate(1), 2.0);
        assert_eq!(value.calculate(5), 32.0);
    }

    #[test]
    fn clamped_bounds_the_inner_value() {
        let value = based(json!({
            "type": "minecraft:clamped",
            "value": {"type": "minecraft:linear", "base": 3.0, "per_level_above_first": 1.0},
            "min": 0.0,
            "max": 16.0
        }));
        assert_eq!(value.calculate(1), 3.0);
        assert_eq!(value.calculate(40), 16.0);
    }

    #[test]
    fn lookup_reads_the_list_by_level_then_the_fallback() {
        let value = based(json!({
            "type": "minecraft:lookup",
            "values": [1.0, 1.75],
            "fallback": {"type": "minecraft:linear", "base": 1.5, "per_level_above_first": 0.35}
        }));
        assert_eq!(value.calculate(2), 1.75);
        assert!((value.calculate(4) - 2.55).abs() < 1e-5);
    }

    #[test]
    fn an_unknown_level_based_type_is_refused_by_name() {
        let error = level_based(&json!({"type": "minecraft:cubic"})).unwrap_err();
        assert!(error.contains("minecraft:cubic"), "{error}");
        assert!(level_based(&json!({"type": "minecraft:linear", "base": 1.0})).is_err());
    }

    fn op(value: Value) -> ValueOp {
        value_op(&value).unwrap()
    }

    fn run(op: ValueOp, level: i32, value: f32) -> f32 {
        op.apply(level, value, &mut || 1.0)
    }

    #[test]
    fn add_multiply_and_set_follow_their_formulas() {
        assert_eq!(
            run(op(json!({"type": "minecraft:add", "value": 2.0})), 1, 5.0),
            7.0
        );
        assert_eq!(
            run(
                op(json!({"type": "minecraft:multiply", "factor": 3.0})),
                1,
                5.0
            ),
            15.0
        );
        assert_eq!(
            run(op(json!({"type": "minecraft:set", "value": 4.0})), 1, 5.0),
            4.0
        );
    }

    #[test]
    fn remove_binomial_removes_each_unit_with_the_chance() {
        let remove = op(json!({"type": "minecraft:remove_binomial", "chance": 0.5}));
        let mut always = || 0.0;
        assert_eq!(remove.apply(1, 4.0, &mut always), 0.0);
        let mut never = || 0.9;
        assert_eq!(remove.apply(1, 4.0, &mut never), 4.0);
        let mut alternate = [0.1, 0.9, 0.1, 0.9].into_iter();
        assert_eq!(remove.apply(1, 4.0, &mut || alternate.next().unwrap()), 2.0);
    }

    #[test]
    fn exponential_scales_the_value_by_base_to_the_exponent() {
        let scale = op(json!({
            "type": "minecraft:exponential",
            "base": 2.0,
            "exponent": {"type": "minecraft:linear", "base": 1.0, "per_level_above_first": 1.0}
        }));
        assert_eq!(run(scale, 1, 3.0), 6.0);
        assert_eq!(run(scale, 3, 3.0), 24.0);
    }

    #[test]
    fn all_of_applies_its_effects_in_order() {
        let chain = op(json!({
            "type": "minecraft:all_of",
            "effects": [
                {"type": "minecraft:add", "value": 1.0},
                {"type": "minecraft:multiply", "factor": 4.0},
                {"type": "minecraft:set", "value": 9.0},
                {"type": "minecraft:add", "value": 0.5}
            ]
        }));
        assert_eq!(run(chain, 1, 2.0), 9.5);
        let ordered = op(json!({
            "type": "minecraft:all_of",
            "effects": [
                {"type": "minecraft:add", "value": 1.0},
                {"type": "minecraft:multiply", "factor": 4.0}
            ]
        }));
        assert_eq!(run(ordered, 1, 2.0), 12.0);
    }

    #[test]
    fn an_unknown_value_effect_refuses_the_file_by_name() {
        let error = parsed(json!({
            "minecraft:damage": [{"effect": {"type": "minecraft:square", "value": 1.0}}]
        }))
        .unwrap_err();
        assert!(error.contains("minecraft:square"), "{error}");
    }

    type EffectCase = (&'static str, fn() -> Value);

    const ENTITY_EFFECTS: [EffectCase; 14] = [
        (
            "all_of",
            || json!({"type": "minecraft:all_of", "effects": [{"type": "minecraft:ignite", "duration": 4.0}]}),
        ),
        (
            "apply_mob_effect",
            || json!({"type": "minecraft:apply_mob_effect", "to_apply": "minecraft:slowness", "min_duration": 1.0, "max_duration": 2.0}),
        ),
        (
            "change_item_damage",
            || json!({"type": "minecraft:change_item_damage", "amount": 2}),
        ),
        (
            "damage_entity",
            || json!({"type": "minecraft:damage_entity", "damage_type": "minecraft:magic", "min_damage": 1.0, "max_damage": 2.0}),
        ),
        (
            "explode",
            || json!({"type": "minecraft:explode", "radius": 3.0, "sound": "minecraft:entity.generic.explode"}),
        ),
        (
            "ignite",
            || json!({"type": "minecraft:ignite", "duration": 4.0}),
        ),
        (
            "apply_impulse",
            || json!({"type": "minecraft:apply_impulse", "direction": [0.0, 1.0, 0.0], "coordinate_scale": [1.0, 1.0, 1.0], "magnitude": 1.0}),
        ),
        (
            "apply_exhaustion",
            || json!({"type": "minecraft:apply_exhaustion", "amount": 1.0}),
        ),
        (
            "play_sound",
            || json!({"type": "minecraft:play_sound", "sound": "minecraft:block.stone.hit", "volume": 1.0, "pitch": 1.0}),
        ),
        (
            "replace_block",
            || json!({"type": "minecraft:replace_block", "block_state": {"type": "minecraft:simple_state_provider", "state": {"Name": "minecraft:stone"}}, "offset": [0, -1, 0]}),
        ),
        (
            "replace_disk",
            || json!({"type": "minecraft:replace_disk", "block_state": {"id": "minecraft:stone"}, "radius": 2.0, "height": 1.0}),
        ),
        (
            "run_function",
            || json!({"type": "minecraft:run_function", "function": "t:probe"}),
        ),
        (
            "set_block_properties",
            || json!({"type": "minecraft:set_block_properties", "properties": {"lit": "true"}}),
        ),
        (
            "spawn_particles",
            || json!({"type": "minecraft:spawn_particles", "particle": {"type": "minecraft:flame"}, "speed": 0.1, "horizontal_velocity": {"movement_scale": 0.0}, "vertical_velocity": {"base": 0.0}, "vertical_position": {"offset": 0.0}}),
        ),
    ];

    #[test]
    fn every_entity_effect_type_parses() {
        for (name, build) in ENTITY_EFFECTS {
            let effect = entity_effect(&build(), false);
            assert!(effect.is_ok(), "{name}: {effect:?}");
        }
        assert!(
            entity_effect(
                &json!({"type": "minecraft:summon_entity", "entity": "minecraft:bat"}),
                false
            )
            .is_ok()
        );
    }

    #[test]
    fn every_entity_effect_type_is_also_a_location_based_effect() {
        for (name, build) in ENTITY_EFFECTS {
            assert!(entity_effect(&build(), true).is_ok(), "{name}");
        }
    }

    #[test]
    fn the_attribute_effect_is_location_based_only() {
        let attribute = json!({
            "type": "minecraft:attribute",
            "id": "t:speed",
            "attribute": "minecraft:movement_speed",
            "amount": 0.1,
            "operation": "add_value"
        });
        assert!(matches!(
            entity_effect(&attribute, true),
            Ok(EntityEffect::Attribute { id: "t:speed", .. })
        ));
        let error = entity_effect(&attribute, false).unwrap_err();
        assert!(error.contains("minecraft:attribute"), "{error}");
        let tick = parsed(json!({"minecraft:tick": [{"effect": attribute}]}));
        assert!(tick.is_err());
        let moved = parsed(json!({"minecraft:location_changed": [{"effect": attribute}]}));
        assert!(moved.is_ok());
    }

    #[test]
    fn an_unknown_entity_effect_refuses_the_file_by_name() {
        let error = parsed(json!({
            "minecraft:tick": [{"effect": {"type": "minecraft:teleport"}}]
        }))
        .unwrap_err();
        assert!(error.contains("minecraft:teleport"), "{error}");
    }

    #[test]
    fn replace_block_reads_its_offset_predicate_state_and_event() {
        let effect = entity_effect(
            &json!({
                "type": "minecraft:replace_block",
                "offset": [0, -1, 0],
                "predicate": {"type": "minecraft:matching_blocks", "blocks": "minecraft:dirt"},
                "block_state": {"id": "minecraft:farmland", "properties": {"moisture": "7"}},
                "trigger_game_event": "minecraft:block_place"
            }),
            false,
        )
        .unwrap();
        let EntityEffect::ReplaceBlock {
            offset,
            predicate,
            block,
            state,
            trigger_game_event,
        } = effect
        else {
            panic!("replace block")
        };
        assert_eq!(offset, [0, -1, 0]);
        assert!(matches!(
            predicate,
            Some(BlockCondition::MatchingBlocks { .. })
        ));
        assert_eq!(block, "minecraft:farmland");
        assert_eq!(state, [("moisture", "7")]);
        assert_eq!(trigger_game_event, Some("minecraft:block_place"));
    }

    #[test]
    fn set_block_properties_defaults_to_the_block_change_event() {
        let effect = entity_effect(
            &json!({"type": "minecraft:set_block_properties", "properties": {"age": 3, "lit": "true"}}),
            false,
        )
        .unwrap();
        assert_eq!(
            effect,
            EntityEffect::SetBlockProperties {
                properties: &[("age", "3"), ("lit", "true")],
                offset: [0, 0, 0],
                trigger_game_event: Some("minecraft:block_change"),
            }
        );
    }

    #[test]
    fn run_function_reads_the_function_id() {
        let effect = entity_effect(
            &json!({"type": "minecraft:run_function", "function": "t:on_hit"}),
            false,
        );
        assert_eq!(
            effect,
            Ok(EntityEffect::RunFunction {
                function: "t:on_hit"
            })
        );
    }

    #[test]
    fn a_block_state_provider_other_than_the_simple_one_is_refused_by_name() {
        let error = entity_effect(
            &json!({
                "type": "minecraft:replace_block",
                "block_state": {"type": "minecraft:noise_provider"}
            }),
            false,
        )
        .unwrap_err();
        assert!(error.contains("minecraft:noise_provider"), "{error}");
    }

    #[test]
    fn location_check_keeps_every_field_of_the_shared_location_predicate() {
        let parsed = requirement(&json!({
            "condition": "minecraft:location_check",
            "offsetY": -1,
            "predicate": {
                "dimension": "minecraft:the_nether",
                "can_see_sky": false,
                "block": {"blocks": "#minecraft:lightning_rods"},
                "light": {"light": {"min": 4}}
            }
        }))
        .unwrap();
        let Requirement::Loot(Condition::LocationCheck { offset, predicate }) = parsed else {
            panic!("location check")
        };
        assert_eq!(offset, [0, -1, 0]);
        assert_eq!(predicate.dimension, Some("minecraft:the_nether"));
        assert_eq!(predicate.can_see_sky, Some(false));
        assert!(predicate.block.is_some());
        assert!(predicate.light.is_some());
    }

    #[test]
    fn a_location_check_with_an_unknown_key_refuses_the_file() {
        let error = requirement(&json!({
            "condition": "minecraft:location_check",
            "predicate": {"moon_phase": 3}
        }))
        .unwrap_err();
        assert!(error.contains("moon_phase"), "{error}");
    }

    fn vanilla_files() -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../re/server/data/minecraft/enchantment");
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut files: Vec<(String, String)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_stem()?.to_str()?.to_owned();
                let text = std::fs::read_to_string(&path).ok()?;
                Some((format!("minecraft:{name}"), text))
            })
            .collect();
        files.sort();
        files
    }

    #[test]
    fn the_43_vanilla_files_parse_through_the_datapack_path() {
        let files = vanilla_files();
        if files.is_empty() {
            return;
        }
        assert_eq!(files.len(), 43);
        let failures: Vec<String> = files
            .iter()
            .filter_map(|(name, text)| {
                parse(name, text)
                    .err()
                    .map(|error| format!("{name}: {error}"))
            })
            .collect();
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn the_datapack_path_reads_every_vanilla_file_like_the_generated_table() {
        let mut different = Vec::new();
        for (name, text) in vanilla_files() {
            let (def, effects) = parse(&name, &text).unwrap();
            let table = rspigot_data::enchantments::by_name(&name).unwrap();
            let table_effects = rspigot_data::enchantments::effects(&name).unwrap();
            if def != *table {
                different.push(format!("{name} definition"));
            }
            if effects != *table_effects {
                different.push(format!("{name} effects"));
            }
        }
        assert!(different.is_empty(), "{different:#?}");
    }
}
