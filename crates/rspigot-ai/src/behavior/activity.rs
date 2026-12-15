use rspigot_domain::world_clock::{
    self, BABY_VILLAGER_ACTIVITY_TRACK, ClockData, TextKeyframe, VILLAGER_ACTIVITY_TRACK,
};

macro_rules! activities {
    ($($variant:ident = $name:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Activity {
            $($variant,)*
        }

        impl Activity {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }
        }
    };
}

activities! {
    Core = "minecraft:core";
    Idle = "minecraft:idle";
    Work = "minecraft:work";
    Play = "minecraft:play";
    Rest = "minecraft:rest";
    Meet = "minecraft:meet";
    Panic = "minecraft:panic";
    Raid = "minecraft:raid";
    PreRaid = "minecraft:pre_raid";
    Hide = "minecraft:hide";
    Fight = "minecraft:fight";
    Celebrate = "minecraft:celebrate";
    AdmireItem = "minecraft:admire_item";
    Avoid = "minecraft:avoid";
    Ride = "minecraft:ride";
    PlayDead = "minecraft:play_dead";
    LongJump = "minecraft:long_jump";
    Ram = "minecraft:ram";
    Tongue = "minecraft:tongue";
    Swim = "minecraft:swim";
    LaySpawn = "minecraft:lay_spawn";
    Sniff = "minecraft:sniff";
    Investigate = "minecraft:investigate";
    Roar = "minecraft:roar";
    Emerge = "minecraft:emerge";
    Dig = "minecraft:dig";
}

impl Activity {
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|activity| activity.name() == name)
    }
}

pub const VILLAGER_PERIOD_TICKS: i64 = 24_000;

#[derive(Debug, Clone, Copy)]
enum Keyframes {
    Compiled(&'static [(i64, Activity)]),
    Track(&'static [TextKeyframe]),
}

#[derive(Debug, Clone, Copy)]
pub struct Schedule {
    period_ticks: i64,
    keyframes: Keyframes,
}

impl PartialEq for Schedule {
    fn eq(&self, other: &Self) -> bool {
        self.period_ticks == other.period_ticks && self.resolved().eq(other.resolved())
    }
}

impl Eq for Schedule {}

impl Schedule {
    pub const VILLAGER: Self = Self {
        period_ticks: VILLAGER_PERIOD_TICKS,
        keyframes: Keyframes::Compiled(&[
            (10, Activity::Idle),
            (2000, Activity::Work),
            (9000, Activity::Meet),
            (11000, Activity::Idle),
            (12000, Activity::Rest),
        ]),
    };

    pub const BABY_VILLAGER: Self = Self {
        period_ticks: VILLAGER_PERIOD_TICKS,
        keyframes: Keyframes::Compiled(&[
            (10, Activity::Idle),
            (3000, Activity::Play),
            (6000, Activity::Idle),
            (10000, Activity::Play),
            (12000, Activity::Rest),
        ]),
    };

    pub fn villager_on(clock: &str) -> Self {
        Self::villager_in(&world_clock::current(), clock)
    }

    pub fn baby_villager_on(clock: &str) -> Self {
        Self::baby_villager_in(&world_clock::current(), clock)
    }

    pub fn villager_in(data: &ClockData, clock: &str) -> Self {
        Self::from_track(data, clock, VILLAGER_ACTIVITY_TRACK, Self::VILLAGER)
    }

    pub fn baby_villager_in(data: &ClockData, clock: &str) -> Self {
        Self::from_track(
            data,
            clock,
            BABY_VILLAGER_ACTIVITY_TRACK,
            Self::BABY_VILLAGER,
        )
    }

    fn from_track(data: &ClockData, clock: &str, track_id: &str, missing: Self) -> Self {
        let Some(track) = data.track_of(clock, track_id) else {
            return missing;
        };
        let period_ticks = data
            .timelines
            .iter()
            .filter(|timeline| timeline.clock == clock)
            .find(|timeline| timeline.tracks.iter().any(|known| known.id == track_id))
            .and_then(|timeline| timeline.period_ticks)
            .unwrap_or(VILLAGER_PERIOD_TICKS);
        Self {
            period_ticks,
            keyframes: Keyframes::Track(track.keyframes),
        }
    }

    fn resolved(&self) -> impl Iterator<Item = (i64, Activity)> + '_ {
        let (compiled, track): (&[(i64, Activity)], &[TextKeyframe]) = match self.keyframes {
            Keyframes::Compiled(frames) => (frames, &[]),
            Keyframes::Track(frames) => (&[], frames),
        };
        compiled.iter().copied().chain(track.iter().map(|frame| {
            (
                frame.ticks,
                Activity::from_name(frame.value).unwrap_or(Activity::Idle),
            )
        }))
    }

    pub fn activity_at(&self, clock_ticks: i64) -> Activity {
        let time = clock_ticks.rem_euclid(self.period_ticks);
        let mut found = None;
        let mut last = None;
        for (ticks, activity) in self.resolved() {
            last = Some(activity);
            if ticks <= time {
                found = Some(activity);
            }
        }
        found.or(last).unwrap_or(Activity::Idle)
    }
}

#[cfg(test)]
mod tests {
    use rspigot_domain::world_clock::{ClockSpec, OVERWORLD, THE_END, TimelineSpec, TrackSpec};

    use super::*;

    fn data_with(clock: &str, period: i64, frames: &[(i64, &str)]) -> ClockData {
        let mut spec = ClockSpec::vanilla();
        spec.put_clock(clock);
        spec.put_timeline(TimelineSpec {
            id: "demo:schedule".to_owned(),
            clock: clock.to_owned(),
            period_ticks: Some(period),
            markers: Vec::new(),
            tracks: vec![
                TrackSpec {
                    id: VILLAGER_ACTIVITY_TRACK.to_owned(),
                    keyframes: frames.iter().map(|(t, v)| (*t, (*v).to_owned())).collect(),
                },
                TrackSpec {
                    id: BABY_VILLAGER_ACTIVITY_TRACK.to_owned(),
                    keyframes: vec![(0, "minecraft:play".to_owned())],
                },
            ],
        });
        spec.build()
    }

    #[test]
    fn the_overworld_clock_data_gives_the_compiled_villager_schedules() {
        let vanilla = world_clock::VANILLA;
        let adult = Schedule::villager_in(&vanilla, OVERWORLD);
        let baby = Schedule::baby_villager_in(&vanilla, OVERWORLD);
        assert_eq!(adult, Schedule::VILLAGER);
        assert_eq!(baby, Schedule::BABY_VILLAGER);
        assert_ne!(adult, Schedule::BABY_VILLAGER);
        for ticks in (0..2 * VILLAGER_PERIOD_TICKS).step_by(50) {
            assert_eq!(
                adult.activity_at(ticks),
                Schedule::VILLAGER.activity_at(ticks)
            );
            assert_eq!(
                baby.activity_at(ticks),
                Schedule::BABY_VILLAGER.activity_at(ticks)
            );
        }
    }

    #[test]
    fn a_clock_with_its_own_track_gives_the_villagers_its_own_day() {
        let data = data_with(
            "demo:short",
            1000,
            &[(0, "minecraft:rest"), (400, "minecraft:work")],
        );
        let adult = Schedule::villager_in(&data, "demo:short");
        assert_eq!(adult.activity_at(100), Activity::Rest);
        assert_eq!(adult.activity_at(400), Activity::Work);
        assert_eq!(adult.activity_at(1100), Activity::Rest);
        assert_eq!(adult.activity_at(1500), Activity::Work);
        assert_eq!(
            Schedule::baby_villager_in(&data, "demo:short").activity_at(7),
            Activity::Play
        );
        assert_ne!(adult, Schedule::VILLAGER);
    }

    #[test]
    fn a_clock_without_a_track_keeps_the_compiled_schedule() {
        let data = data_with("demo:short", 1000, &[(0, "minecraft:rest")]);
        assert_eq!(Schedule::villager_in(&data, THE_END), Schedule::VILLAGER);
        assert_eq!(
            Schedule::baby_villager_in(&data, THE_END),
            Schedule::BABY_VILLAGER
        );
    }
}
