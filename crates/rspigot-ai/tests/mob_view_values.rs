use std::borrow::Cow;

use rspigot_ai::{MobView, attribute};
use rspigot_domain::effect::{
    AttributeModifier, AttributeOperation, EffectDuration, EffectInstance, EffectKind,
};
use rspigot_domain::entity::EntityBase;
use rspigot_domain::entity::living::{self, LivingState};
use rspigot_domain::{EntityId, Vec3};
use rspigot_entities::EntityKind;
use uuid::Uuid;

const TEMPT_RANGE: &str = "minecraft:tempt_range";
const JUMP_BOOST_STEP: f32 = 0.1;
const SLOW_FALLING_GRAVITY: f64 = 0.01;

struct Reference {
    follow_range: f64,
    tempt_range: f64,
    step_height: f32,
    max_health: f32,
    jump_strength: f64,
    gravity: f64,
    jump_boost_power: f32,
    speed_effect_level: i32,
    slowness_effect_level: i32,
    levitating: bool,
}

fn level(living: &LivingState, name: &str) -> i32 {
    living
        .effect(name)
        .map_or(0, |effect| i32::from(effect.amplifier) + 1)
}

fn reference(base: &EntityBase, living: &LivingState) -> Reference {
    let gravity = if base.is_no_gravity() {
        0.0
    } else {
        let gravity = attribute(base.kind, living, living::GRAVITY);
        if base.velocity.y > 0.0 || living.effect("minecraft:slow_falling").is_none() {
            gravity
        } else {
            gravity.min(SLOW_FALLING_GRAVITY)
        }
    };
    Reference {
        follow_range: attribute(base.kind, living, living::FOLLOW_RANGE),
        tempt_range: attribute(base.kind, living, TEMPT_RANGE),
        step_height: attribute(base.kind, living, living::STEP_HEIGHT) as f32,
        max_health: attribute(base.kind, living, living::MAX_HEALTH) as f32,
        jump_strength: attribute(base.kind, living, living::JUMP_STRENGTH),
        gravity,
        jump_boost_power: living.effect("minecraft:jump_boost").map_or(0.0, |effect| {
            JUMP_BOOST_STEP * (effect.amplifier as f32 + 1.0)
        }),
        speed_effect_level: level(living, "minecraft:speed"),
        slowness_effect_level: level(living, "minecraft:slowness"),
        levitating: living.effect("minecraft:levitation").is_some(),
    }
}

fn check(step: &str, base: &EntityBase, living: &LivingState) {
    let view = MobView::of(base, living);
    let want = reference(base, living);
    assert_eq!(view.follow_range, want.follow_range, "{step} follow_range");
    assert_eq!(view.tempt_range, want.tempt_range, "{step} tempt_range");
    assert_eq!(view.step_height, want.step_height, "{step} step_height");
    assert_eq!(view.max_health, want.max_health, "{step} max_health");
    assert_eq!(
        view.jump_strength, want.jump_strength,
        "{step} jump_strength"
    );
    assert_eq!(view.gravity, want.gravity, "{step} gravity");
    assert_eq!(
        view.jump_boost_power, want.jump_boost_power,
        "{step} jump_boost_power"
    );
    assert_eq!(
        view.speed_effect_level, want.speed_effect_level,
        "{step} speed_effect_level"
    );
    assert_eq!(
        view.slowness_effect_level, want.slowness_effect_level,
        "{step} slowness_effect_level"
    );
    assert_eq!(view.levitating, want.levitating, "{step} levitating");
}

fn modifier(id: &'static str, amount: f64, operation: AttributeOperation) -> AttributeModifier {
    AttributeModifier {
        id: Cow::Borrowed(id),
        amount,
        operation,
    }
}

fn effect(kind: EffectKind, ticks: u32, amplifier: u8) -> EffectInstance {
    EffectInstance::new(kind.id(), EffectDuration::Ticks(ticks), amplifier, true)
}

fn mob(kind: EntityKind) -> (EntityBase, LivingState) {
    let mut base = EntityBase::new(EntityId(1), Uuid::from_u128(1), kind);
    base.position = Vec3::new(1.0, 64.0, 1.0);
    let state = LivingState::new(&mut base, 0.0);
    (base, state)
}

#[test]
fn view_values_match_the_by_name_lookups_through_modifier_and_effect_changes() {
    for kind in [
        EntityKind::Cow,
        EntityKind::Zombie,
        EntityKind::Horse,
        EntityKind::Pig,
    ] {
        let (mut base, mut state) = mob(kind);
        check("default", &base, &state);

        let attributes = [
            (living::GRAVITY, -0.01, AttributeOperation::AddValue),
            (
                living::MAX_HEALTH,
                0.5,
                AttributeOperation::AddMultipliedBase,
            ),
            (
                living::FOLLOW_RANGE,
                0.25,
                AttributeOperation::AddMultipliedTotal,
            ),
            (living::STEP_HEIGHT, 50.0, AttributeOperation::AddValue),
            (living::JUMP_STRENGTH, 0.3, AttributeOperation::AddValue),
            (TEMPT_RANGE, 4.0, AttributeOperation::AddValue),
        ];
        for (name, amount, operation) in attributes {
            let _ = state
                .attributes
                .add_modifier(name, modifier("test:table", amount, operation));
            check("modifier added", &base, &state);
        }
        for (name, ..) in attributes {
            let _ = state.attributes.remove_modifier(name, "test:table");
            check("modifier removed", &base, &state);
        }
        let _ = state.attributes.set_base(living::GRAVITY, 0.05);
        check("base changed", &base, &state);
        let _ = state.attributes.set_base(living::GRAVITY, 0.08);

        let _ = state.attributes.add_modifier(
            living::MAX_HEALTH,
            modifier("test:keep", 4.0, AttributeOperation::AddValue),
        );
        let _ = state.effects.apply(effect(EffectKind::Speed, 100, 0));
        check("speed started", &base, &state);
        let _ = state.effects.apply(effect(EffectKind::Speed, 100, 2));
        check("speed upgraded", &base, &state);
        let _ = state.effects.apply(effect(EffectKind::Slowness, 100, 1));
        let _ = state.effects.apply(effect(EffectKind::JumpBoost, 100, 1));
        let _ = state.effects.apply(effect(EffectKind::Levitation, 100, 0));
        let _ = state.effects.apply(effect(EffectKind::SlowFalling, 100, 0));
        let _ = state.effects.apply(effect(EffectKind::HealthBoost, 100, 2));
        check("several effects", &base, &state);
        base.velocity.y = 0.2;
        check("rising with slow falling", &base, &state);
        base.velocity.y = -0.2;
        check("falling with slow falling", &base, &state);
        let _ = state.effects.remove(EffectKind::HealthBoost.id());
        check("health boost removed", &base, &state);

        let _ = state.effects.apply(effect(EffectKind::Speed, 3, 4));
        let _ = state.effects.apply(effect(EffectKind::Speed, 1, 7));
        for tick in 0..6 {
            let _ = state.effects.tick();
            check(&format!("tick {tick}"), &base, &state);
        }
        let _ = state.effects.countdown();
        check("countdown", &base, &state);
        let _ = state.effects.clear();
        check("cleared", &base, &state);
    }
}

#[test]
fn a_hidden_effect_that_comes_back_changes_the_view_like_the_by_name_lookups() {
    let (base, mut state) = mob(EntityKind::Cow);
    let _ = state.effects.apply(effect(EffectKind::HealthBoost, 2, 0));
    let _ = state.effects.apply(effect(EffectKind::HealthBoost, 10, 0));
    let _ = state.effects.apply(effect(EffectKind::Speed, 2, 3));
    let _ = state.effects.apply(effect(EffectKind::Speed, 200, 0));
    for tick in 0..4 {
        let _ = state.effects.countdown();
        let _ = state.effects.take_restored();
        check(&format!("hidden tick {tick}"), &base, &state);
    }
}
