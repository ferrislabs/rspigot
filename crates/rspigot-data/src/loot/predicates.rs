use super::{BlockPredicate, EnchantmentPredicate, EntityPredicate, IntRange, ItemPredicate};
use crate::tags::HolderSet;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatRange {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Eq for FloatRange {}

impl FloatRange {
    pub const ANY: Self = Self {
        min: None,
        max: None,
    };

    pub fn contains(&self, value: f64) -> bool {
        self.min.is_none_or(|min| value >= min) && self.max.is_none_or(|max| value <= max)
    }

    pub fn contains_sqr(&self, value: f64) -> bool {
        self.min.is_none_or(|min| min * min <= value)
            && self.max.is_none_or(|max| max * max >= value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DistancePredicate {
    pub x: FloatRange,
    pub y: FloatRange,
    pub z: FloatRange,
    pub horizontal: FloatRange,
    pub absolute: FloatRange,
}

impl DistancePredicate {
    pub fn matches(&self, from: [f64; 3], to: [f64; 3]) -> bool {
        let dx = (from[0] - to[0]).abs();
        let dy = (from[1] - to[1]).abs();
        let dz = (from[2] - to[2]).abs();
        self.x.contains(dx)
            && self.y.contains(dy)
            && self.z.contains(dz)
            && self.horizontal.contains_sqr(dx * dx + dz * dz)
            && self.absolute.contains_sqr(dx * dx + dy * dy + dz * dz)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateMatcher {
    pub name: &'static str,
    pub exact: Option<&'static str>,
    pub min: Option<&'static str>,
    pub max: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FluidPredicate {
    pub fluids: Option<HolderSet>,
    pub state: &'static [StateMatcher],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocationPredicate {
    pub position: [FloatRange; 3],
    pub biomes: &'static [&'static str],
    pub dimension: Option<&'static str>,
    pub structures: Option<&'static [&'static str]>,
    pub smokey: Option<bool>,
    pub light: Option<IntRange>,
    pub block: Option<BlockPredicate>,
    pub fluid: Option<FluidPredicate>,
    pub can_see_sky: Option<bool>,
}

impl LocationPredicate {
    pub const ANY: Self = Self {
        position: [FloatRange::ANY; 3],
        biomes: &[],
        dimension: None,
        structures: None,
        smokey: None,
        light: None,
        block: None,
        fluid: None,
        can_see_sky: None,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectionPredicate<T: 'static> {
    pub contains: &'static [T],
    pub counts: &'static [(T, IntRange)],
    pub size: Option<IntRange>,
}

impl<T: 'static> CollectionPredicate<T> {
    pub const EMPTY: Self = Self {
        contains: &[],
        counts: &[],
        size: None,
    };

    pub fn matches<X>(&self, items: &[X], test: impl Fn(&T, &X) -> bool) -> bool {
        self.contains
            .iter()
            .all(|wanted| items.iter().any(|item| test(wanted, item)))
            && self.counts.iter().all(|(wanted, range)| {
                let found = items.iter().filter(|item| test(wanted, item)).count();
                i32::try_from(found).is_ok_and(|found| range.contains(found))
            })
            && self
                .size
                .is_none_or(|range| i32::try_from(items.len()).is_ok_and(|n| range.contains(n)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttributeModifierPredicate {
    pub attribute: Option<HolderSet>,
    pub id: Option<&'static str>,
    pub amount: FloatRange,
    pub operation: Option<&'static str>,
    pub slot: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FireworkExplosionPredicate {
    pub shape: Option<&'static str>,
    pub twinkle: Option<bool>,
    pub trail: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemCheck {
    AttributeModifiers(CollectionPredicate<AttributeModifierPredicate>),
    BundleContents(CollectionPredicate<&'static ItemPredicate>),
    Container(CollectionPredicate<&'static ItemPredicate>),
    CustomData(&'static str),
    Damage {
        damage: Option<IntRange>,
        durability: Option<IntRange>,
    },
    FireworkExplosion(FireworkExplosionPredicate),
    Fireworks {
        explosions: CollectionPredicate<FireworkExplosionPredicate>,
        flight_duration: Option<IntRange>,
    },
    JukeboxPlayable(Option<HolderSet>),
    PotionContents {
        potions: Option<HolderSet>,
        effects: CollectionPredicate<&'static [EffectPredicate]>,
    },
    StoredEnchantments(&'static [EnchantmentPredicate]),
    Trim {
        material: Option<HolderSet>,
        pattern: Option<HolderSet>,
    },
    VillagerVariant(HolderSet),
    WritableBook {
        pages: CollectionPredicate<&'static str>,
    },
    WrittenBook {
        author: Option<&'static str>,
        title: Option<&'static str>,
        generation: Option<IntRange>,
        resolved: Option<bool>,
        pages: CollectionPredicate<&'static str>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectPredicate {
    pub effect: &'static str,
    pub amplifier: Option<IntRange>,
    pub duration: Option<IntRange>,
    pub ambient: Option<bool>,
    pub visible: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MovementPredicate {
    pub x: FloatRange,
    pub y: FloatRange,
    pub z: FloatRange,
    pub speed: FloatRange,
    pub horizontal_speed: FloatRange,
    pub vertical_speed: FloatRange,
    pub fall_distance: FloatRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoreFlags {
    pub on_ground: Option<bool>,
    pub sneaking: Option<bool>,
    pub sprinting: Option<bool>,
    pub swimming: Option<bool>,
    pub flying: Option<bool>,
    pub in_water: Option<bool>,
    pub fall_flying: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipmentSlotName {
    Mainhand,
    Offhand,
    Head,
    Chest,
    Legs,
    Feet,
    Body,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatPredicate {
    pub kind: &'static str,
    pub stat: &'static str,
    pub value: IntRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvancementProgress {
    Done(bool),
    Criteria(&'static [(&'static str, bool)]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputPredicate {
    pub forward: Option<bool>,
    pub backward: Option<bool>,
    pub left: Option<bool>,
    pub right: Option<bool>,
    pub jump: Option<bool>,
    pub sneak: Option<bool>,
    pub sprint: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerPredicate {
    pub gamemode: &'static [&'static str],
    pub level: Option<IntRange>,
    pub food_level: Option<IntRange>,
    pub food_saturation: FloatRange,
    pub stats: &'static [StatPredicate],
    pub recipes: &'static [(&'static str, bool)],
    pub advancements: &'static [(&'static str, AdvancementProgress)],
    pub looking_at: Option<&'static EntityPredicate>,
    pub input: InputPredicate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityPredicateCheck {
    Distance(DistancePredicate),
    Effects(&'static [EffectPredicate]),
    EntityTags {
        all_of: &'static [&'static str],
        any_of: &'static [&'static str],
        none_of: &'static [&'static str],
    },
    Equipment(&'static [(EquipmentSlotName, ItemPredicate)]),
    Flags(MoreFlags),
    Lightning {
        blocks_set_on_fire: Option<IntRange>,
        entity_struck: Option<&'static EntityPredicate>,
    },
    Location(&'static LocationPredicate),
    Movement(MovementPredicate),
    MovementAffectedBy(&'static LocationPredicate),
    Nbt(&'static str),
    Passenger(&'static EntityPredicate),
    PartialComponents(&'static [ItemCheck]),
    PeriodicTick(i32),
    Player(&'static PlayerPredicate),
    Slots(&'static [(&'static str, ItemPredicate)]),
    SteppingOn(&'static LocationPredicate),
    TargetedEntity(&'static EntityPredicate),
    Team(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collection_predicate_checks_contents_counts_and_size() {
        let wanted = CollectionPredicate {
            contains: &[1, 2],
            counts: &[(
                1,
                IntRange {
                    min: Some(2),
                    max: None,
                },
            )],
            size: Some(IntRange {
                min: None,
                max: Some(4),
            }),
        };
        let same = |wanted: &i32, item: &i32| wanted == item;
        assert!(wanted.matches(&[1, 1, 2], same));
        assert!(!wanted.matches(&[1, 2], same));
        assert!(!wanted.matches(&[1, 1, 3], same));
        assert!(!wanted.matches(&[1, 1, 2, 2, 2], same));
        assert!(CollectionPredicate::<i32>::EMPTY.matches(&[], same));
    }

    #[test]
    fn a_float_range_with_no_bound_contains_everything() {
        assert!(FloatRange::ANY.contains(-1.0e9));
        assert!(FloatRange::ANY.contains_sqr(1.0e9));
    }

    #[test]
    fn a_float_range_bounds_are_inclusive() {
        let range = FloatRange {
            min: Some(1.0),
            max: Some(2.0),
        };
        assert!(range.contains(1.0));
        assert!(range.contains(2.0));
        assert!(!range.contains(0.99));
        assert!(!range.contains(2.01));
    }

    #[test]
    fn a_squared_float_range_compares_against_the_squared_bounds() {
        let range = FloatRange {
            min: Some(2.0),
            max: Some(3.0),
        };
        assert!(range.contains_sqr(4.0));
        assert!(range.contains_sqr(9.0));
        assert!(!range.contains_sqr(3.9));
        assert!(!range.contains_sqr(9.1));
    }

    #[test]
    fn a_distance_predicate_checks_each_axis_horizontal_and_absolute() {
        let at_most = |max| FloatRange {
            min: None,
            max: Some(max),
        };
        let distance = DistancePredicate {
            x: at_most(3.0),
            y: FloatRange::ANY,
            z: FloatRange::ANY,
            horizontal: at_most(5.0),
            absolute: at_most(6.0),
        };
        assert!(distance.matches([0.0, 0.0, 0.0], [3.0, 0.0, 4.0]));
        assert!(!distance.matches([0.0, 0.0, 0.0], [4.0, 0.0, 0.0]));
        assert!(!distance.matches([0.0, 0.0, 0.0], [3.0, 0.0, 4.1]));
        assert!(!distance.matches([0.0, 0.0, 0.0], [3.0, 4.0, 4.0]));
    }
}
