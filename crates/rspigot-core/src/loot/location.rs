use rspigot_blocks::BlockKind;
use rspigot_data::loot::{BlockPredicate, FluidPredicate, LocationPredicate, StateMatcher};
use rspigot_data::registries;
use rspigot_domain::{BlockPos, BlockStateId, Vec3};
use rspigot_nbt::{Compound, Tag};

use super::{LootLevel, block_matches};

const FLUID_REGISTRY: &str = "minecraft:fluid";
const EMPTY_FLUID: &str = "minecraft:empty";
const SOURCE_AMOUNT: i32 = 8;

fn rank(value: &str, declared: &[&str]) -> Option<usize> {
    match value {
        "false" => Some(0),
        "true" => Some(1),
        _ => declared.iter().position(|candidate| *candidate == value),
    }
}

pub(super) fn is_range_value(value: &str, matcher: &StateMatcher, declared: &[&str]) -> bool {
    let order = |left: &str, right: &str| match (left.parse::<i32>(), right.parse::<i32>()) {
        (Ok(left), Ok(right)) => left.cmp(&right),
        _ => match (rank(left, declared), rank(right, declared)) {
            (Some(left), Some(right)) => left.cmp(&right),
            _ => left.cmp(right),
        },
    };
    matcher.min.is_none_or(|min| order(value, min).is_ge())
        && matcher.max.is_none_or(|max| order(value, max).is_le())
}

pub(super) fn nbt_contains(wanted: &str, actual: Option<&Compound>) -> bool {
    let (Some(actual), Ok((wanted, _))) = (actual, rspigot_nbt::parse_compound(wanted)) else {
        return false;
    };
    Tag::Compound(wanted).contains(&Tag::Compound(actual.clone()))
}

fn block_holds(
    predicate: &BlockPredicate,
    level: &dyn LootLevel,
    pos: BlockPos,
    state: Option<BlockStateId>,
) -> bool {
    block_matches(predicate, state)
        && predicate
            .nbt
            .is_none_or(|wanted| nbt_contains(wanted, level.block_entity(pos).as_ref()))
}

struct FluidFacts {
    name: &'static str,
    amount: i32,
    falling: bool,
}

fn fluid_facts(state: Option<BlockStateId>) -> Option<FluidFacts> {
    let state = state?;
    let name = crate::fluids::saved_fluid_id(state)?;
    let raw: i32 = if matches!(state.kind(), Some(BlockKind::Water | BlockKind::Lava)) {
        state
            .property("level")
            .and_then(|level| level.parse().ok())
            .unwrap_or(0)
    } else {
        0
    };
    let falling = raw >= SOURCE_AMOUNT;
    let amount = if raw == 0 || falling {
        SOURCE_AMOUNT
    } else {
        SOURCE_AMOUNT - raw
    };
    Some(FluidFacts {
        name,
        amount,
        falling,
    })
}

fn fluid_holds(predicate: &FluidPredicate, state: Option<BlockStateId>) -> bool {
    let facts = fluid_facts(state);
    let name = facts.as_ref().map_or(EMPTY_FLUID, |facts| facts.name);
    let in_set = predicate.fluids.is_none_or(|fluids| {
        registries::static_index(FLUID_REGISTRY, name)
            .is_some_and(|id| fluids.contains(FLUID_REGISTRY, id))
    });
    in_set
        && predicate.state.iter().all(|matcher| {
            let Some(facts) = facts.as_ref() else {
                return false;
            };
            let value = match matcher.name {
                "level" => facts.amount.to_string(),
                "falling" => facts.falling.to_string(),
                _ => return false,
            };
            matcher.exact.is_none_or(|exact| exact == value) && is_range_value(&value, matcher, &[])
        })
}

pub(super) fn location_matches(
    predicate: &LocationPredicate,
    level: &dyn LootLevel,
    at: Vec3,
) -> bool {
    let [x, y, z] = &predicate.position;
    if !(x.contains(at.x) && y.contains(at.y) && z.contains(at.z)) {
        return false;
    }
    if predicate
        .dimension
        .is_some_and(|dimension| dimension != level.dimension())
    {
        return false;
    }
    let pos = at.block();
    if !level.is_loaded(pos) {
        return false;
    }
    if !predicate.biomes.is_empty()
        && !level
            .biome(pos)
            .is_some_and(|biome| predicate.biomes.contains(&biome))
    {
        return false;
    }
    if predicate.structures.is_some_and(|wanted| {
        let inside = level.structures(pos);
        !wanted
            .iter()
            .any(|name| inside.iter().any(|found| found == name))
    }) {
        return false;
    }
    if predicate
        .smokey
        .is_some_and(|smokey| smokey != level.smokey(pos))
    {
        return false;
    }
    if predicate
        .light
        .is_some_and(|range| !range.contains(level.light(pos)))
    {
        return false;
    }
    if let Some(block) = &predicate.block
        && !block_holds(block, level, pos, level.block(pos))
    {
        return false;
    }
    if let Some(fluid) = &predicate.fluid
        && !fluid_holds(fluid, level.block(pos))
    {
        return false;
    }
    predicate
        .can_see_sky
        .is_none_or(|wanted| wanted == level.can_see_sky(pos))
}
