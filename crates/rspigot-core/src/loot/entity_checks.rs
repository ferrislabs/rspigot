use rspigot_data::loot::{
    AdvancementProgress, EffectPredicate, EntityPredicate, EntityPredicateCheck, EquipmentSlotName,
    InputPredicate, ItemCheck, ItemPredicate, MoreFlags, MovementPredicate, PlayerPredicate,
};
use rspigot_data::registries;
use rspigot_domain::{BlockPos, EntityId, Vec3};

use super::{
    LiveEffect, LiveEntity, LootContext, LootEntity, LootLevel, PlayerFacts, entity_matches,
    item_matches, location,
};
use crate::events::InputState;
use crate::stats::StatKind;

const VILLAGER_VARIANT: &str = "minecraft:villager/variant";
const VILLAGER_TYPE: &str = "minecraft:villager_type";
const TICKS_PER_SECOND: f64 = 20.0;

pub(super) fn matches(
    checks: &[EntityPredicateCheck],
    entity: &LootEntity,
    context: &LootContext,
) -> bool {
    if checks.is_empty() {
        return true;
    }
    let Some(level) = context.level.map(|level| level.0) else {
        return false;
    };
    let Some(id) = entity.id else {
        return false;
    };
    let Some(live) = level.live(id) else {
        return false;
    };
    let facts = Facts {
        id,
        entity,
        live: &live,
        level,
        context,
    };
    checks.iter().all(|check| facts.holds(check))
}

struct Facts<'a, 'c> {
    id: EntityId,
    entity: &'a LootEntity,
    live: &'a LiveEntity,
    level: &'a dyn LootLevel,
    context: &'a LootContext<'c>,
}

fn center(pos: BlockPos) -> Vec3 {
    Vec3::new(
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
    )
}

fn bare(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn effect_holds(wanted: &EffectPredicate, held: &LiveEffect) -> bool {
    bare(wanted.effect) == bare(held.effect)
        && wanted
            .amplifier
            .is_none_or(|range| range.contains(held.amplifier))
        && wanted
            .duration
            .is_none_or(|range| range.contains(held.duration))
        && wanted.ambient.is_none_or(|ambient| ambient == held.ambient)
        && wanted.visible.is_none_or(|visible| visible == held.visible)
}

fn flags_hold(wanted: &MoreFlags, live: &LiveEntity) -> bool {
    [
        (wanted.on_ground, live.on_ground),
        (wanted.sneaking, live.crouching),
        (wanted.sprinting, live.sprinting),
        (wanted.swimming, live.swimming),
        (wanted.flying, live.flying),
        (wanted.in_water, live.in_water),
        (wanted.fall_flying, live.fall_flying),
    ]
    .iter()
    .all(|(wanted, held)| wanted.is_none_or(|wanted| wanted == *held))
}

fn movement_holds(wanted: &MovementPredicate, live: &LiveEntity) -> bool {
    let x = live.velocity.x * TICKS_PER_SECOND;
    let y = live.velocity.y * TICKS_PER_SECOND;
    let z = live.velocity.z * TICKS_PER_SECOND;
    wanted.x.contains(x)
        && wanted.y.contains(y)
        && wanted.z.contains(z)
        && wanted.speed.contains_sqr(x * x + y * y + z * z)
        && wanted.horizontal_speed.contains_sqr(x * x + z * z)
        && wanted.vertical_speed.contains(y.abs())
        && wanted.fall_distance.contains(live.fall_distance)
}

fn equipment_stack(
    live: &LiveEntity,
    slot: EquipmentSlotName,
) -> Option<&rspigot_domain::item::ItemStack> {
    live.equipment
        .iter()
        .find(|(held, _)| *held == slot)
        .map(|(_, stack)| stack)
}

fn input_holds(wanted: &InputPredicate, held: &InputState) -> bool {
    [
        (wanted.forward, held.forward),
        (wanted.backward, held.backward),
        (wanted.left, held.left),
        (wanted.right, held.right),
        (wanted.jump, held.jump),
        (wanted.sneak, held.shift),
        (wanted.sprint, held.sprint),
    ]
    .iter()
    .all(|(wanted, held)| wanted.is_none_or(|wanted| wanted == *held))
}

fn stat_value(facts: &PlayerFacts, kind: &str, stat: &str) -> i32 {
    StatKind::ALL
        .iter()
        .find(|known| known.registry_name() == kind)
        .map_or(0, |known| facts.stats.get(*known, stat))
}

fn progress_holds(facts: &PlayerFacts, advancement: &str, wanted: &AdvancementProgress) -> bool {
    let Some((index, found)) = rspigot_data::advancements::find(advancement) else {
        return false;
    };
    match wanted {
        AdvancementProgress::Done(done) => facts.advancements.is_done(index) == *done,
        AdvancementProgress::Criteria(criteria) => criteria.iter().all(|(name, done)| {
            found.criteria.iter().any(|known| known.name == *name)
                && facts.advancements.has(index, name) == *done
        }),
    }
}

fn player_holds(wanted: &PlayerPredicate, facts: &PlayerFacts) -> bool {
    wanted.level.is_none_or(|range| range.contains(facts.level))
        && wanted
            .food_level
            .is_none_or(|range| range.contains(facts.food_level))
        && wanted
            .food_saturation
            .contains(f64::from(facts.food_saturation))
        && (wanted.gamemode.is_empty()
            || wanted
                .gamemode
                .iter()
                .any(|mode| bare(mode) == facts.gamemode))
        && wanted
            .stats
            .iter()
            .all(|stat| stat.value.contains(stat_value(facts, stat.kind, stat.stat)))
        && wanted
            .recipes
            .iter()
            .all(|(recipe, known)| facts.recipes.contains(recipe) == *known)
        && wanted
            .advancements
            .iter()
            .all(|(advancement, progress)| progress_holds(facts, advancement, progress))
        && input_holds(&wanted.input, &facts.input)
}

fn periodic(period: i32, ticks: i32) -> bool {
    ticks.checked_rem(period) == Some(0)
}

impl Facts<'_, '_> {
    fn nested(&self, predicate: &EntityPredicate, id: EntityId) -> bool {
        self.level
            .loot_facts(id)
            .is_some_and(|facts| entity_matches(predicate, Some(&facts), self.context))
    }

    fn at(&self, predicate: &rspigot_data::loot::LocationPredicate, at: Vec3) -> bool {
        location::location_matches(predicate, self.level, at)
    }

    fn slot_holds(&self, range: &str, predicate: &ItemPredicate) -> bool {
        let Some(ids) = crate::commands::slots::slot_ids(range) else {
            return false;
        };
        ids.iter().any(|id| {
            let stack = self
                .live
                .inventory
                .iter()
                .find(|(slot, _)| slot == id)
                .map(|(_, stack)| stack);
            item_matches(predicate, stack)
        })
    }

    fn villager_variant(&self, check: &ItemCheck) -> bool {
        let ItemCheck::VillagerVariant(set) = check else {
            return false;
        };
        self.entity.components.iter().any(|(name, value)| {
            *name == VILLAGER_VARIANT
                && registries::static_index(VILLAGER_TYPE, value)
                    .is_some_and(|id| set.contains(VILLAGER_TYPE, id))
        })
    }

    fn holds(&self, check: &EntityPredicateCheck) -> bool {
        let live = self.live;
        match check {
            EntityPredicateCheck::Distance(distance) => self.context.origin.is_some_and(|origin| {
                distance.matches(
                    [origin.x, origin.y, origin.z],
                    [live.position.x, live.position.y, live.position.z],
                )
            }),
            EntityPredicateCheck::Location(predicate) => self.at(predicate, live.position),
            EntityPredicateCheck::SteppingOn(predicate) => {
                live.on_ground && self.at(predicate, center(live.on_pos))
            }
            EntityPredicateCheck::MovementAffectedBy(predicate) => {
                self.at(predicate, center(live.movement_pos))
            }
            EntityPredicateCheck::Effects(wanted) => wanted
                .iter()
                .all(|wanted| live.effects.iter().any(|held| effect_holds(wanted, held))),
            EntityPredicateCheck::EntityTags {
                all_of,
                any_of,
                none_of,
            } => {
                let has = |tag: &&str| live.tags.iter().any(|held| held == tag);
                all_of.iter().all(has)
                    && (any_of.is_empty() || any_of.iter().any(has))
                    && !none_of.iter().any(has)
            }
            EntityPredicateCheck::Equipment(wanted) => wanted
                .iter()
                .all(|(slot, predicate)| item_matches(predicate, equipment_stack(live, *slot))),
            EntityPredicateCheck::Flags(wanted) => flags_hold(wanted, live),
            EntityPredicateCheck::Movement(wanted) => movement_holds(wanted, live),
            EntityPredicateCheck::Nbt(wanted) => {
                location::nbt_contains(wanted, self.level.nbt(self.id).as_ref())
            }
            EntityPredicateCheck::Passenger(predicate) => live
                .passengers
                .iter()
                .any(|passenger| self.nested(predicate, *passenger)),
            EntityPredicateCheck::TargetedEntity(predicate) => live
                .target
                .is_some_and(|target| self.nested(predicate, target)),
            EntityPredicateCheck::PartialComponents(checks) => {
                checks.iter().all(|check| self.villager_variant(check))
            }
            EntityPredicateCheck::PeriodicTick(period) => periodic(*period, live.tick_count),
            EntityPredicateCheck::Slots(wanted) => wanted
                .iter()
                .all(|(range, predicate)| self.slot_holds(range, predicate)),
            EntityPredicateCheck::Team(name) => live.team.as_deref() == Some(*name),
            EntityPredicateCheck::Player(wanted) => {
                self.level.player(self.id).is_some_and(|facts| {
                    player_holds(wanted, &facts)
                        && wanted.looking_at.is_none_or(|predicate| {
                            self.level
                                .looking_at(self.id)
                                .is_some_and(|seen| self.nested(predicate, seen))
                        })
                })
            }
            EntityPredicateCheck::Lightning {
                blocks_set_on_fire,
                entity_struck,
            } => live.lightning.as_ref().is_some_and(|bolt| {
                blocks_set_on_fire.is_none_or(|range| range.contains(bolt.blocks_set_on_fire))
                    && entity_struck.is_none_or(|predicate| {
                        bolt.struck
                            .iter()
                            .any(|struck| self.nested(predicate, *struck))
                    })
            }),
        }
    }
}
