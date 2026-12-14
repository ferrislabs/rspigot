use rspigot_ai::{Activity, GoalSettings, MobAi, follow_clock};
use rspigot_domain::entity::species::villager::Profession;
use rspigot_domain::world_clock::{
    ClockSpec, TimelineSpec, TrackSpec, VILLAGER_ACTIVITY_TRACK, install,
};
use rspigot_entities::EntityKind;

const SHORT: &str = "demo:short";

fn install_short_day() {
    let mut spec = ClockSpec::vanilla();
    spec.put_clock(SHORT);
    spec.put_timeline(TimelineSpec {
        id: "demo:short_day".to_owned(),
        clock: SHORT.to_owned(),
        period_ticks: Some(1000),
        markers: Vec::new(),
        tracks: vec![TrackSpec {
            id: VILLAGER_ACTIVITY_TRACK.to_owned(),
            keyframes: vec![
                (0, "minecraft:rest".to_owned()),
                (400, "minecraft:work".to_owned()),
            ],
        }],
    });
    install(spec.build());
}

#[test]
fn a_villager_follows_the_schedule_of_the_clock_it_is_given() {
    install_short_day();
    let mut ai = MobAi::new(EntityKind::Villager, 1, GoalSettings::default());
    ai.rebuild_villager_brain(Profession::None, false);
    let overworld = ai.behavior_brain().unwrap().state().schedule().unwrap();
    assert_eq!(overworld.activity_at(100), Activity::Idle);
    follow_clock(ai.behavior_brain_mut().unwrap(), SHORT, false);
    let own = ai.behavior_brain().unwrap().state().schedule().unwrap();
    assert_eq!(own.activity_at(100), Activity::Rest);
    assert_eq!(own.activity_at(1500), Activity::Work);
    follow_clock(
        ai.behavior_brain_mut().unwrap(),
        rspigot_domain::world_clock::OVERWORLD,
        false,
    );
    let back = ai.behavior_brain().unwrap().state().schedule().unwrap();
    assert_eq!(back.activity_at(2_500), Activity::Work);
}
