use rspigot_data::loot::{
    BlockPredicate, DamageSourcePredicate, EntityFlags, EntityPredicate, EntityPredicateCheck,
    EntitySubPredicate, EntityTarget, IntRange, StateMatcher, TagPredicate,
};
use serde_json::Value;

use super::json::{
    Parsed, flag, holder_set, int_range, invalid, leak, leak_slice, leak_text, name, object,
    only_keys, optional_flag, required, unsupported,
};
use super::location_predicates::{location_predicate, state_matchers};

mod entity_keys;

pub(super) use super::item_predicates::item_predicate;

pub(super) fn distance_predicate(value: &Value) -> Parsed<rspigot_data::loot::DistancePredicate> {
    entity_keys::distance(value)
}

const BLOCK: &str = "minecraft:block";
const ENTITY_TYPE: &str = "minecraft:entity_type";

type StateSplit = (
    &'static [(&'static str, &'static str)],
    &'static [StateMatcher],
);

fn state_split(value: &Value) -> Parsed<StateSplit> {
    let mut pairs = Vec::new();
    let mut ranges = Vec::new();
    for matcher in state_matchers(value)? {
        match matcher.exact {
            Some(exact) => pairs.push((matcher.name, exact)),
            None => ranges.push(matcher),
        }
    }
    pairs.sort_unstable();
    Ok((leak_slice(pairs), leak_slice(ranges)))
}

fn block_nbt(value: &Value) -> Parsed<&'static str> {
    let Some(text) = value.as_str() else {
        return invalid(format!("expected an NBT string, found {value}"));
    };
    match rspigot_nbt::parse_compound(text) {
        Ok(_) => Ok(leak_text(text.to_owned())),
        Err(error) => invalid(format!("bad NBT predicate {text}: {error:?}")),
    }
}

pub(super) fn block_predicate(value: &Value) -> Parsed<BlockPredicate> {
    let map = object(value)?;
    only_keys(map, &["blocks", "state", "nbt"], "block predicate")?;
    let (state, ranges) = map
        .get("state")
        .map_or(Ok((&[][..], &[][..])), state_split)?;
    Ok(BlockPredicate {
        blocks: map
            .get("blocks")
            .map(|blocks| holder_set(BLOCK, blocks))
            .transpose()?,
        state,
        nbt: map.get("nbt").map(block_nbt).transpose()?,
        ranges,
    })
}

fn bare(key: &str) -> &str {
    key.strip_prefix("minecraft:").unwrap_or(key)
}

fn component_pairs(value: &Value) -> Parsed<&'static [(&'static str, &'static str)]> {
    let mut pairs = Vec::new();
    for (component, wanted) in object(value)? {
        let text = match wanted.as_str() {
            Some(text) => text.to_owned(),
            None => wanted.to_string(),
        };
        pairs.push((leak_text(component.clone()), leak_text(text)));
    }
    pairs.sort_unstable();
    Ok(leak_slice(pairs))
}

fn sub_predicate(key: &str, value: &Value) -> Parsed<EntitySubPredicate> {
    let map = object(value)?;
    match key {
        "type_specific/sheep" => {
            only_keys(map, &["sheared"], "sheep predicate")?;
            Ok(EntitySubPredicate::Sheep {
                sheared: optional_flag(map, "sheared")?,
            })
        }
        "type_specific/cube_mob" => {
            only_keys(map, &["size"], "cube mob predicate")?;
            Ok(EntitySubPredicate::CubeMob {
                size: map.get("size").map_or(
                    Ok(IntRange {
                        min: None,
                        max: None,
                    }),
                    int_range,
                )?,
            })
        }
        "type_specific/raider" => {
            only_keys(map, &["has_raid", "is_captain"], "raider predicate")?;
            Ok(EntitySubPredicate::Raider {
                has_raid: optional_flag(map, "has_raid")?,
                captain: optional_flag(map, "is_captain")?,
            })
        }
        _ => {
            only_keys(map, &["in_open_water"], "fishing hook predicate")?;
            Ok(EntitySubPredicate::FishingHook {
                in_open_water: optional_flag(map, "in_open_water")?,
            })
        }
    }
}

const SUB_KEYS: [&str; 4] = [
    "type_specific/sheep",
    "type_specific/cube_mob",
    "type_specific/raider",
    "type_specific/fishing_hook",
];

pub(super) fn entity_predicate(value: &Value) -> Parsed<EntityPredicate> {
    let map = object(value)?;
    let mut mainhand = None;
    let mut kind = None;
    let mut flags = EntityFlags {
        baby: None,
        on_fire: None,
    };
    let mut vehicle = None;
    let mut components: &'static [(&'static str, &'static str)] = &[];
    let mut sub = Vec::new();
    let mut checks: Vec<(&str, EntityPredicateCheck)> = Vec::new();
    for (key, found) in map {
        let key = bare(key);
        match key {
            "entity_type" | "type" => kind = Some(holder_set(ENTITY_TYPE, found)?),
            "flags" => {
                let (plain, more) = entity_keys::flags(found)?;
                flags = plain;
                checks.extend(more.map(|more| (key, EntityPredicateCheck::Flags(more))));
            }
            "equipment" => {
                let (hand, others) = entity_keys::equipment(found)?;
                mainhand = hand;
                if !others.is_empty() {
                    checks.push((key, EntityPredicateCheck::Equipment(others)));
                }
            }
            "vehicle" => vehicle = Some(leak(entity_predicate(found)?)),
            "components" => components = component_pairs(found)?,
            "distance" => checks.push((
                key,
                EntityPredicateCheck::Distance(entity_keys::distance(found)?),
            )),
            "effects" => checks.push((
                key,
                EntityPredicateCheck::Effects(entity_keys::effects(found)?),
            )),
            "entity_tags" => {
                let (all_of, any_of, none_of) = entity_keys::entity_tags(found)?;
                checks.push((
                    key,
                    EntityPredicateCheck::EntityTags {
                        all_of,
                        any_of,
                        none_of,
                    },
                ));
            }
            "location" => checks.push((
                key,
                EntityPredicateCheck::Location(leak(location_predicate(found)?)),
            )),
            "stepping_on" => checks.push((
                key,
                EntityPredicateCheck::SteppingOn(leak(location_predicate(found)?)),
            )),
            "movement_affected_by" => checks.push((
                key,
                EntityPredicateCheck::MovementAffectedBy(leak(location_predicate(found)?)),
            )),
            "movement" => checks.push((
                key,
                EntityPredicateCheck::Movement(entity_keys::movement(found)?),
            )),
            "nbt" => checks.push((key, EntityPredicateCheck::Nbt(entity_keys::snbt(found)?))),
            "passenger" => checks.push((
                key,
                EntityPredicateCheck::Passenger(leak(entity_predicate(found)?)),
            )),
            "targeted_entity" => checks.push((
                key,
                EntityPredicateCheck::TargetedEntity(leak(entity_predicate(found)?)),
            )),
            "periodic_tick" => checks.push((
                key,
                EntityPredicateCheck::PeriodicTick(entity_keys::period(found)?),
            )),
            "predicates" => checks.push((
                key,
                EntityPredicateCheck::PartialComponents(entity_keys::partial_components(found)?),
            )),
            "slots" => checks.push((key, EntityPredicateCheck::Slots(entity_keys::slots(found)?))),
            "team" => match found.as_str() {
                Some(team) => {
                    checks.push((key, EntityPredicateCheck::Team(leak_text(team.to_owned()))))
                }
                None => return invalid(format!("expected a team name, found {found}")),
            },
            "type_specific/player" => checks.push((
                key,
                EntityPredicateCheck::Player(leak(entity_keys::player(found)?)),
            )),
            "type_specific/lightning" => {
                let (blocks_set_on_fire, entity_struck) = entity_keys::lightning(found)?;
                checks.push((
                    key,
                    EntityPredicateCheck::Lightning {
                        blocks_set_on_fire,
                        entity_struck,
                    },
                ));
            }
            other if SUB_KEYS.contains(&other) => sub.push(sub_predicate(other, found)?),
            _ => return unsupported(format!("entity predicate key \"{key}\"")),
        }
    }
    sub.sort_by_key(|entry| match entry {
        EntitySubPredicate::Sheep { .. } => 0,
        EntitySubPredicate::CubeMob { .. } => 1,
        EntitySubPredicate::Raider { .. } => 2,
        EntitySubPredicate::FishingHook { .. } => 3,
    });
    checks.sort_by_key(|(key, _)| *key);
    Ok(EntityPredicate {
        kind,
        flags,
        mainhand,
        vehicle,
        components,
        sub: leak_slice(sub),
        checks: leak_slice(checks.into_iter().map(|(_, check)| check).collect()),
    })
}

pub(super) fn target(value: &Value) -> Parsed<EntityTarget> {
    match value.as_str() {
        Some("this") => Ok(EntityTarget::This),
        Some("attacker") => Ok(EntityTarget::Attacker),
        Some("direct_attacker") => Ok(EntityTarget::DirectAttacker),
        Some("attacking_player") => Ok(EntityTarget::AttackingPlayer),
        Some("target_entity") => Ok(EntityTarget::TargetEntity),
        Some("interacting_entity") => Ok(EntityTarget::InteractingEntity),
        _ => invalid(format!("unknown entity target {value}")),
    }
}

pub(super) fn damage_predicate(value: &Value) -> Parsed<DamageSourcePredicate> {
    let map = object(value)?;
    only_keys(
        map,
        &["tags", "source_entity", "direct_entity", "is_direct"],
        "damage source predicate",
    )?;
    let mut tags = Vec::new();
    if let Some(Value::Array(list)) = map.get("tags") {
        for entry in list {
            let entry = object(entry)?;
            let id = required(entry, "id")?;
            let text = id.as_str().unwrap_or_default();
            tags.push(TagPredicate {
                tag: leak_text(name(&Value::from(text.trim_start_matches('#')))?),
                expected: flag(required(entry, "expected")?)?,
            });
        }
    }
    Ok(DamageSourcePredicate {
        tags: leak_slice(tags),
        source_entity: map
            .get("source_entity")
            .map(|entity| entity_predicate(entity).map(leak))
            .transpose()?,
        direct_entity: map
            .get("direct_entity")
            .map(|entity| entity_predicate(entity).map(leak))
            .transpose()?,
        is_direct: optional_flag(map, "is_direct")?,
    })
}
