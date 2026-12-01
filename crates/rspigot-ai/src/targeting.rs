use rspigot_domain::Vec3;
use rspigot_entities::EntityKind;

use crate::brain::AiContext;
use crate::world::{AiWorld, Living, MobView};

const MIN_VISIBILITY_DISTANCE: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TargetingConditions {
    combat: bool,
    range: f64,
    check_line_of_sight: bool,
    test_invisible: bool,
}

impl TargetingConditions {
    pub const fn for_combat() -> Self {
        Self {
            combat: true,
            range: -1.0,
            check_line_of_sight: true,
            test_invisible: true,
        }
    }

    pub const fn for_non_combat() -> Self {
        Self {
            combat: false,
            ..Self::for_combat()
        }
    }

    pub const fn range(self, range: f64) -> Self {
        Self { range, ..self }
    }

    pub const fn ignore_line_of_sight(self) -> Self {
        Self {
            check_line_of_sight: false,
            ..self
        }
    }

    pub const fn ignore_invisibility_testing(self) -> Self {
        Self {
            test_invisible: false,
            ..self
        }
    }

    fn in_reach(&self, mob: &MobView, target: &Living) -> bool {
        if self.range <= 0.0 {
            return true;
        }
        let visibility = if self.test_invisible {
            target.visibility_percent(mob.kind)
        } else {
            1.0
        };
        let reach = (self.range * visibility).max(MIN_VISIBILITY_DISTANCE);
        mob.distance_to_sqr(target.position) <= reach * reach
    }

    pub fn test<W: AiWorld>(
        &self,
        context: &mut AiContext<'_, W>,
        target: &Living,
        selector: impl Fn(&Living) -> bool,
    ) -> bool {
        let mob = context.mob;
        if target.id == mob.id || !target.can_be_seen_by_anyone() || !selector(target) {
            return false;
        }
        if self.combat
            && (!mob_can_attack(mob, context.world, target)
                || crate::alliance::allied(mob.id, target.id))
        {
            return false;
        }
        if !self.in_reach(mob, target) {
            return false;
        }
        !self.check_line_of_sight
            || context
                .brain
                .sensing
                .has_line_of_sight(context.world, mob, target)
    }
}

pub fn can_attack(world: &impl AiWorld, target: &Living) -> bool {
    target.kind != EntityKind::Ghast
        && !(target.player && world.peaceful())
        && target.can_be_seen_as_enemy()
}

pub fn mob_can_attack(mob: &MobView, world: &impl AiWorld, target: &Living) -> bool {
    if mob.kind == EntityKind::Warden {
        return crate::warden::can_target_entity(mob, world, target);
    }
    if mob.kind == EntityKind::Breeze {
        return match mob.species.breeze.attack_target {
            Some(current) => target.id == current,
            None => {
                (target.player || target.kind == EntityKind::IronGolem) && can_attack(world, target)
            }
        };
    }
    can_attack(world, target) && !refuses(mob, target)
}

fn refuses(mob: &MobView, target: &Living) -> bool {
    if mob.kind == EntityKind::Dolphin && mob.baby {
        return true;
    }
    if mob.tamed && mob.owner == Some(target.id) {
        return true;
    }
    if mob.kind.extends("AbstractIllager") && target.kind.extends("AbstractVillager") && target.baby
    {
        return true;
    }
    mob.kind == EntityKind::IronGolem
        && ((mob.player_created && target.player) || target.kind == EntityKind::Creeper)
}

pub fn valid_player_target(world: &impl AiWorld, target: &Living) -> bool {
    target.player && !target.creative && !target.spectator && !world.peaceful()
}

pub fn is_angry_at(mob: &MobView, world: &impl AiWorld, target: &Living) -> bool {
    if !mob_can_attack(mob, world, target) {
        return false;
    }
    if valid_player_target(world, target)
        && world.universal_anger()
        && mob.angry
        && mob.anger_target.is_none()
    {
        return true;
    }
    mob.anger_target == Some(target.id)
}

pub fn goal_can_attack<W: AiWorld>(
    context: &mut AiContext<'_, W>,
    target: &Living,
    conditions: TargetingConditions,
) -> bool {
    conditions.test(context, target, |_| true)
        && context.mob.is_within_home(target.position.block())
}

pub fn valid_target(world: &impl AiWorld, target: Living) -> Option<Living> {
    if target.player && (target.creative || target.spectator) {
        return None;
    }
    can_attack(world, &target).then_some(target)
}

pub fn valid_mob_target(mob: &MobView, world: &impl AiWorld, target: Living) -> Option<Living> {
    if target.player && (target.creative || target.spectator) {
        return None;
    }
    mob_can_attack(mob, world, &target).then_some(target)
}

pub fn nearest<W: AiWorld>(
    context: &mut AiContext<'_, W>,
    candidates: impl IntoIterator<Item = Living>,
    conditions: TargetingConditions,
    selector: impl Fn(&Living) -> bool,
    origin: Vec3,
) -> Option<Living> {
    let mut best: Option<(f64, Living)> = None;
    for candidate in candidates {
        if !conditions.test(context, &candidate, &selector) {
            continue;
        }
        let distance = candidate.position.distance_squared(origin);
        if best.as_ref().is_none_or(|(current, _)| distance < *current) {
            best = Some((distance, candidate));
        }
    }
    best.map(|(_, living)| living)
}

pub fn nearest_player<W: AiWorld>(
    context: &mut AiContext<'_, W>,
    conditions: TargetingConditions,
    selector: impl Fn(&Living) -> bool,
    origin: Vec3,
) -> Option<Living> {
    let world = context.world;
    nearest(
        context,
        world.players().iter().copied(),
        conditions,
        selector,
        origin,
    )
}

#[cfg(test)]
mod tests {
    use rspigot_domain::entity::living::LivingState;
    use rspigot_domain::entity::visibility::Concealment;
    use rspigot_domain::entity::{Aabb, EntityBase};
    use rspigot_domain::item::ItemStack;
    use rspigot_domain::{EntityId, ItemId};
    use rspigot_items::{EquipmentSlot, ItemKind};
    use std::num::NonZeroU8;
    use uuid::Uuid;

    use super::*;
    use crate::world::Facts;

    fn steve(concealment: Concealment) -> Living {
        let position = Vec3::new(7.0, 64.0, 0.0);
        Living {
            id: EntityId(100),
            player: true,
            kind: EntityKind::Player,
            position,
            eye_height: 1.62,
            bounds: Aabb::of_size(position, 0.6, 1.8),
            alive: true,
            spectator: false,
            creative: false,
            invulnerable: false,
            discrete: false,
            invisible: false,
            armor_cover: 0.0,
            main_hand: None::<ItemId>,
            off_hand: None,
            yaw: 0.0,
            pitch: 0.0,
            in_water: false,
            baby: false,
            age: 0,
            in_love: false,
            panicking: false,
            has_target: false,
            scared: false,
            facts: Facts {
                concealment,
                ..Facts::default()
            },
        }
    }

    fn looker(kind: EntityKind) -> (EntityBase, LivingState) {
        let mut base = EntityBase::new(EntityId(1), Uuid::from_u128(1), kind);
        base.position = Vec3::new(0.0, 64.0, 0.0);
        base.old_position = base.position;
        let living = LivingState::new(&mut base, 0.0);
        (base, living)
    }

    fn worn(kind: ItemKind, slot: EquipmentSlot) -> Concealment {
        let stack = ItemStack::new(kind.id(), NonZeroU8::MIN);
        Concealment::of(std::iter::once((slot, &stack)))
    }

    fn reaches(kind: EntityKind, concealment: Concealment) -> bool {
        let (base, living) = looker(kind);
        let view = MobView::of(&base, &living);
        TargetingConditions::for_combat()
            .range(10.0)
            .in_reach(&view, &steve(concealment))
    }

    #[test]
    fn a_zombie_head_on_the_head_hides_a_player_from_a_zombie_at_seven_tenths_of_the_range() {
        assert!(reaches(EntityKind::Zombie, Concealment::default()));
        assert!(!reaches(
            EntityKind::Zombie,
            worn(ItemKind::ZombieHead, EquipmentSlot::Head)
        ));
        assert!(reaches(
            EntityKind::Skeleton,
            worn(ItemKind::ZombieHead, EquipmentSlot::Head)
        ));
    }

    #[test]
    fn a_zombie_head_in_the_main_hand_does_not_reduce_the_range() {
        assert!(reaches(
            EntityKind::Zombie,
            worn(ItemKind::ZombieHead, EquipmentSlot::Mainhand)
        ));
    }

    fn zombie_sees(combat: bool, allied: bool) -> bool {
        use crate::mock::{Harness, Mock, living};
        let mut harness = Harness::new(
            EntityKind::Zombie,
            Vec3::new(0.0, 64.0, 0.0),
            Mock::default(),
            1,
        );
        let target = living(100, EntityKind::Player, Vec3::new(3.0, 64.0, 0.0));
        let mut table = crate::alliance::Alliances::default();
        table.insert(harness.mob.id, 0);
        if allied {
            table.insert(target.id, 0);
        }
        crate::alliance::activate(Some(std::sync::Arc::new(table)));
        let conditions = if combat {
            TargetingConditions::for_combat()
        } else {
            TargetingConditions::for_non_combat()
        };
        let seen = harness.run(|context| {
            conditions
                .ignore_line_of_sight()
                .test(context, &target, |_| true)
        });
        crate::alliance::activate(None);
        seen
    }

    #[test]
    fn an_allied_target_is_refused_in_combat_and_accepted_otherwise() {
        assert!(!zombie_sees(true, true));
        assert!(zombie_sees(true, false));
        assert!(zombie_sees(false, true));
    }
}
