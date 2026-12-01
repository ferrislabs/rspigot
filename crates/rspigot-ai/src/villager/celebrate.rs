use crate::action::MobAction;
use crate::behavior::{Behavior, BehaviorCx, Condition};
use crate::random::RandomSource;
use crate::villager::{MoveToSkySeeingSpot, VillagerAction};
use crate::world::AiWorld;

const CELEBRATE_DURATION: i32 = 600;
const SOUND_BOUND: i32 = 100;
const FIREWORK_BOUND: i32 = 200;
const DYE_COLOR_COUNT: i32 = 16;
const FLIGHT_BOUND: i32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CelebrateVillagersSurvivedRaid;

impl CelebrateVillagersSurvivedRaid {
    pub const DURATION: i32 = CELEBRATE_DURATION;

    pub fn new() -> Self {
        Self
    }

    fn has_no_blocks_above<W: AiWorld>(cx: &BehaviorCx<'_, '_, W>) -> bool {
        MoveToSkySeeingSpot::has_no_blocks_above(
            cx.ai.world,
            cx.ai.mob.position.y,
            cx.ai.mob.block_pos(),
        )
    }
}

impl Behavior for CelebrateVillagersSurvivedRaid {
    fn entry_condition(&self) -> &[Condition] {
        &[]
    }

    fn check_extra_start_conditions<W: AiWorld>(&mut self, cx: &mut BehaviorCx<'_, '_, W>) -> bool {
        cx.ai
            .world
            .raid_at(cx.ai.mob.block_pos())
            .is_some_and(|raid| raid.victory)
            && Self::has_no_blocks_above(cx)
    }

    fn can_still_use<W: AiWorld>(&mut self, cx: &mut BehaviorCx<'_, '_, W>, _now: i64) -> bool {
        cx.ai
            .world
            .raid_at(cx.ai.mob.block_pos())
            .is_some_and(|raid| !raid.stopped)
    }

    fn tick<W: AiWorld>(&mut self, cx: &mut BehaviorCx<'_, '_, W>, _now: i64) {
        if cx.ai.brain.random.next_int(SOUND_BOUND) == 0 {
            cx.ai.act(MobAction::Villager(VillagerAction::Celebrate));
        }
        if cx.ai.brain.random.next_int(FIREWORK_BOUND) == 0 && Self::has_no_blocks_above(cx) {
            let color = cx.ai.brain.random.next_int(DYE_COLOR_COUNT) as u8;
            let flight = cx.ai.brain.random.next_int(FLIGHT_BOUND) as u8;
            cx.ai
                .act(MobAction::Villager(VillagerAction::CelebrationFirework {
                    color,
                    flight,
                }));
        }
    }

    fn stop<W: AiWorld>(&mut self, cx: &mut BehaviorCx<'_, '_, W>, _now: i64) {
        let clock = cx.ai.world.clock_time();
        let game_time = cx.ai.world.game_time();
        cx.brain.update_activity_from_schedule(clock, game_time);
    }
}

#[cfg(test)]
mod tests {
    use rspigot_domain::Vec3;
    use rspigot_entities::EntityKind;

    use super::*;
    use crate::action::MobAction;
    use crate::behavior::{Activity, Behavior, BehaviorCx, PackedMemories};
    use crate::mock::{Harness, Mock};
    use crate::random::{MobRandom, RandomSource};
    use crate::villager::{RaidFacts, VillagerAction, villager_brain};

    fn raid(victory: bool, stopped: bool) -> RaidFacts {
        RaidFacts {
            victory,
            stopped,
            ..RaidFacts::default()
        }
    }

    fn harness(raid: Option<RaidFacts>, sky: bool, seed: i64) -> Harness {
        let world = Mock {
            raid,
            sky,
            ..Mock::default()
        };
        let mut harness =
            Harness::new(EntityKind::Villager, Vec3::new(0.5, 64.0, 0.5), world, seed);
        harness.brain.random = MobRandom::new(seed);
        harness
    }

    fn run<R>(
        harness: &mut Harness,
        brain: &mut crate::behavior::BehaviorBrain<crate::behavior::MobControl>,
        run: impl FnOnce(&mut BehaviorCx<'_, '_, Mock>) -> R,
    ) -> R {
        harness.run(|ai| {
            let mut cx = BehaviorCx {
                ai,
                brain: brain.state_mut(),
            };
            run(&mut cx)
        })
    }

    fn brain(seed: i64) -> crate::behavior::BehaviorBrain<crate::behavior::MobControl> {
        villager_brain(
            rspigot_domain::entity::species::villager::Profession::None,
            false,
            &PackedMemories::default(),
            &mut MobRandom::new(seed),
        )
    }

    #[test]
    fn celebration_starts_on_a_won_raid_under_a_clear_sky() {
        let mut behavior = CelebrateVillagersSurvivedRaid::new();
        let mut brain = brain(1);
        let mut harness = harness(Some(raid(true, false)), true, 1);
        assert!(run(&mut harness, &mut brain, |cx| {
            behavior.check_extra_start_conditions(cx)
        }));
        let mut harness = harness_with(Some(raid(false, false)), true);
        assert!(!run(&mut harness, &mut brain, |cx| {
            behavior.check_extra_start_conditions(cx)
        }));
        let mut harness = harness_with(Some(raid(true, false)), false);
        assert!(!run(&mut harness, &mut brain, |cx| {
            behavior.check_extra_start_conditions(cx)
        }));
        let mut harness = harness_with(None, true);
        assert!(!run(&mut harness, &mut brain, |cx| {
            behavior.check_extra_start_conditions(cx)
        }));
    }

    fn harness_with(raid: Option<RaidFacts>, sky: bool) -> Harness {
        harness(raid, sky, 1)
    }

    #[test]
    fn celebration_lasts_six_hundred_ticks_and_continues_until_the_raid_stops() {
        assert_eq!(CelebrateVillagersSurvivedRaid::DURATION, 600);
        let mut behavior = CelebrateVillagersSurvivedRaid::new();
        let mut brain = brain(1);
        let mut harness = harness_with(Some(raid(true, false)), true);
        assert!(run(&mut harness, &mut brain, |cx| behavior.can_still_use(cx, 0)));
        let mut harness = harness_with(Some(raid(true, true)), true);
        assert!(!run(&mut harness, &mut brain, |cx| behavior.can_still_use(cx, 0)));
        let mut harness = harness_with(None, true);
        assert!(!run(&mut harness, &mut brain, |cx| behavior.can_still_use(cx, 0)));
    }

    #[test]
    fn celebration_stop_returns_the_activity_to_the_schedule() {
        let mut behavior = CelebrateVillagersSurvivedRaid::new();
        let mut brain = brain(1);
        brain
            .state_mut()
            .set_active_activity_if_possible(Activity::Raid);
        assert!(brain.state().is_active(Activity::Raid));
        let mut harness = harness_with(None, true);
        run(&mut harness, &mut brain, |cx| behavior.stop(cx, 0));
        assert!(brain.state().is_active(Activity::Idle));
        assert!(!brain.state().is_active(Activity::Raid));
    }

    fn drawn(seed: i64) -> (bool, bool) {
        let mut random = MobRandom::new(seed);
        (random.next_int(100) == 0, random.next_int(200) == 0)
    }

    fn seed_of(want: (bool, bool)) -> i64 {
        crate::mock::seed_where(|random| {
            (random.next_int(100) == 0, random.next_int(200) == 0) == want
        })
    }

    fn actions_after_tick(seed: i64, sky: bool) -> Vec<MobAction> {
        let mut behavior = CelebrateVillagersSurvivedRaid::new();
        let mut brain = brain(seed);
        let mut harness = harness(Some(raid(true, false)), sky, seed);
        run(&mut harness, &mut brain, |cx| behavior.tick(cx, 0));
        harness.brain.actions.clone()
    }

    #[test]
    fn celebration_plays_the_celebrate_sound_when_the_hundred_roll_is_zero() {
        let seed = seed_of((true, false));
        assert_eq!(drawn(seed), (true, false));
        assert_eq!(
            actions_after_tick(seed, true),
            vec![MobAction::Villager(VillagerAction::Celebrate)]
        );
    }

    #[test]
    fn celebration_launches_a_firework_when_the_two_hundred_roll_is_zero_under_a_clear_sky() {
        let seed = seed_of((false, true));
        let mut random = MobRandom::new(seed);
        random.next_int(100);
        random.next_int(200);
        let color = random.next_int(16) as u8;
        let flight = random.next_int(3) as u8;
        let actions = actions_after_tick(seed, true);
        assert_eq!(
            actions,
            vec![MobAction::Villager(VillagerAction::CelebrationFirework {
                color,
                flight
            })]
        );
        assert!(color < 16 && flight < 3);
    }

    #[test]
    fn celebration_launches_no_firework_when_blocks_are_above() {
        let seed = seed_of((false, true));
        assert!(actions_after_tick(seed, false).is_empty());
    }

    #[test]
    fn celebration_does_nothing_when_both_rolls_miss() {
        let seed = seed_of((false, false));
        assert!(actions_after_tick(seed, true).is_empty());
    }

    #[test]
    fn raid_package_runs_the_celebration_through_the_brain_after_a_victory() {
        use crate::behavior::{BehaviorControl, MobBehavior, MobControl, Status};
        let mut brain = brain(1);
        brain
            .state_mut()
            .set_active_activity_if_possible(Activity::Raid);
        let mut harness = harness_with(Some(raid(true, false)), true);
        harness.run(|ai| brain.tick(ai));
        let running =
            brain
                .activity_behaviors(Activity::Raid)
                .into_iter()
                .any(|(priority, control)| {
                    priority == 0
                        && control.status() == Status::Running
                        && matches!(
                            control,
                            MobControl::Timed(timed)
                                if matches!(
                                    timed.inner(),
                                    MobBehavior::CelebrateVillagersSurvivedRaid(_)
                                )
                        )
                });
        assert!(running);
    }
}
