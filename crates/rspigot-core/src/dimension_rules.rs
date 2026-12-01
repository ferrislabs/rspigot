use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use rspigot_domain::Identifier;
use rspigot_domain::bed::BedRule;

use crate::ports::ClientLink;
use crate::server::Server;

const THE_NETHER: &str = "minecraft:the_nether";
const THE_END: &str = "minecraft:the_end";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameplayRules {
    pub fast_lava: bool,
    pub water_evaporates: bool,
    pub respawn_anchor_works: bool,
    pub bed_rule: BedRule,
    pub straw_bed_rule: BedRule,
    pub can_start_raid: bool,
}

impl Default for GameplayRules {
    fn default() -> Self {
        Self {
            fast_lava: false,
            water_evaporates: false,
            respawn_anchor_works: false,
            bed_rule: BedRule::CAN_SLEEP_WHEN_DARK,
            straw_bed_rule: BedRule::DESTROY_ON_LEAVE,
            can_start_raid: true,
        }
    }
}

static REGISTERED: Mutex<BTreeMap<String, GameplayRules>> = Mutex::new(BTreeMap::new());

pub fn register_gameplay_rules(type_id: &Identifier, rules: GameplayRules) {
    REGISTERED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(type_id.to_string(), rules);
}

pub fn gameplay_rules(type_id: &Identifier) -> GameplayRules {
    if let Some(rules) = REGISTERED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(type_id.as_str())
        .copied()
    {
        return rules;
    }
    match type_id.as_str() {
        THE_NETHER => GameplayRules {
            fast_lava: true,
            water_evaporates: true,
            respawn_anchor_works: true,
            bed_rule: BedRule::DESTROY_ON_USE,
            straw_bed_rule: BedRule::DESTROY_ON_USE,
            can_start_raid: false,
        },
        THE_END => GameplayRules {
            bed_rule: BedRule::DESTROY_ON_USE,
            straw_bed_rule: BedRule::DESTROY_ON_USE,
            ..GameplayRules::default()
        },
        _ => GameplayRules::default(),
    }
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn gameplay_rules(&self) -> GameplayRules {
        gameplay_rules(&self.world.dimension.dimension_type)
    }

    pub(crate) fn fast_lava(&self) -> bool {
        self.gameplay_rules().fast_lava
    }

    pub(crate) fn water_evaporates(&self) -> bool {
        self.gameplay_rules().water_evaporates
    }

    pub(crate) fn respawn_anchor_works(&self) -> bool {
        self.gameplay_rules().respawn_anchor_works
    }

    pub(crate) fn bed_rule(&self, straw: bool) -> BedRule {
        let rules = self.gameplay_rules();
        if straw {
            rules.straw_bed_rule
        } else {
            rules.bed_rule
        }
    }

    pub(crate) fn can_start_raid(&self) -> bool {
        self.gameplay_rules().can_start_raid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nether_type_has_the_three_vanilla_attributes_and_the_overworld_none() {
        let nether = gameplay_rules(&Identifier::minecraft("the_nether"));
        assert!(nether.fast_lava && nether.water_evaporates && nether.respawn_anchor_works);
        assert_eq!(
            gameplay_rules(&Identifier::minecraft("overworld")),
            GameplayRules::default()
        );
    }

    #[test]
    fn vanilla_types_without_a_registration_follow_the_vanilla_json() {
        let overworld = gameplay_rules(&Identifier::minecraft("overworld"));
        assert_eq!(overworld.bed_rule, BedRule::CAN_SLEEP_WHEN_DARK);
        assert_eq!(overworld.straw_bed_rule, BedRule::DESTROY_ON_LEAVE);
        assert!(overworld.can_start_raid);
        let nether = gameplay_rules(&Identifier::minecraft("the_nether"));
        assert_eq!(nether.bed_rule, BedRule::DESTROY_ON_USE);
        assert_eq!(nether.straw_bed_rule, BedRule::DESTROY_ON_USE);
        assert!(!nether.can_start_raid);
        let end = gameplay_rules(&Identifier::minecraft("the_end"));
        assert_eq!(end.bed_rule, BedRule::DESTROY_ON_USE);
        assert_eq!(end.straw_bed_rule, BedRule::DESTROY_ON_USE);
        assert!(end.can_start_raid);
        assert!(!end.fast_lava && !end.water_evaporates && !end.respawn_anchor_works);
    }

    #[test]
    fn the_default_is_the_overworld() {
        let rules = GameplayRules::default();
        assert_eq!(rules, gameplay_rules(&Identifier::minecraft("overworld")));
    }

    #[test]
    fn a_registered_custom_type_carries_its_own_attributes() {
        let id = Identifier::parse("w25_tests:hot").expect("an identifier");
        register_gameplay_rules(
            &id,
            GameplayRules {
                fast_lava: true,
                ..GameplayRules::default()
            },
        );
        let rules = gameplay_rules(&id);
        assert!(rules.fast_lava);
        assert!(!rules.water_evaporates);
    }
}
