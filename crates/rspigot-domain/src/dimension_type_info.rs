use std::collections::BTreeMap;
use std::sync::{PoisonError, RwLock};

use crate::world_clock::{OVERWORLD, THE_END};

const OVERWORLD_TYPES: [&str; 2] = ["minecraft:overworld", "minecraft:overworld_caves"];
const NETHER_TYPE: &str = "minecraft:the_nether";
const END_TYPE: &str = "minecraft:the_end";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DimensionTypeInfo {
    pub logical_height: i32,
    pub infiniburn: &'static str,
    pub has_ender_dragon_fight: bool,
    pub default_clock: Option<&'static str>,
}

pub const OVERWORLD_INFO: DimensionTypeInfo = DimensionTypeInfo {
    logical_height: 384,
    infiniburn: "minecraft:infiniburn_overworld",
    has_ender_dragon_fight: false,
    default_clock: Some(OVERWORLD),
};

pub const NETHER_INFO: DimensionTypeInfo = DimensionTypeInfo {
    logical_height: 128,
    infiniburn: "minecraft:infiniburn_nether",
    has_ender_dragon_fight: false,
    default_clock: None,
};

pub const END_INFO: DimensionTypeInfo = DimensionTypeInfo {
    logical_height: 256,
    infiniburn: "minecraft:infiniburn_end",
    has_ender_dragon_fight: true,
    default_clock: Some(THE_END),
};

static REGISTERED: RwLock<BTreeMap<String, DimensionTypeInfo>> = RwLock::new(BTreeMap::new());

pub fn vanilla(type_id: &str) -> Option<DimensionTypeInfo> {
    if OVERWORLD_TYPES.contains(&type_id) {
        Some(OVERWORLD_INFO)
    } else if type_id == NETHER_TYPE {
        Some(NETHER_INFO)
    } else if type_id == END_TYPE {
        Some(END_INFO)
    } else {
        None
    }
}

pub fn register(type_id: &str, info: DimensionTypeInfo) {
    REGISTERED
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(type_id.to_owned(), info);
}

pub fn of(type_id: &str) -> DimensionTypeInfo {
    let registered = REGISTERED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(type_id)
        .copied();
    registered
        .or_else(|| vanilla(type_id))
        .unwrap_or(OVERWORLD_INFO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_types_carry_their_compiled_values() {
        assert_eq!(of("minecraft:the_end"), END_INFO);
        assert_eq!(of("minecraft:the_nether").default_clock, None);
        assert_eq!(of("minecraft:overworld_caves"), OVERWORLD_INFO);
        assert_eq!(of("demo:unknown"), OVERWORLD_INFO);
    }

    #[test]
    fn a_registered_type_replaces_the_compiled_values() {
        let info = DimensionTypeInfo {
            logical_height: 64,
            infiniburn: "demo:burns",
            has_ender_dragon_fight: true,
            default_clock: Some("demo:clock"),
        };
        register("demo:registered", info);
        assert_eq!(of("demo:registered"), info);
    }
}
