mod common;

use common::*;
use rspigot_core::plugins::{Answer, EntityOrder, Order, Question};
use rspigot_domain::{EntityId, Vec3};

const MAX_HEALTH: &str = "minecraft:max_health";
const MOVEMENT_SPEED: &str = "minecraft:movement_speed";

fn entity_of(s: &mut Scene) -> EntityId {
    let alice = s.players[0].clone();
    let Answer::Player(state) = s.ask(Question::Player(alice.id)) else {
        panic!("expected the player state");
    };
    EntityId(state.player.entity_id)
}

fn max_health(s: &mut Scene) -> f32 {
    let alice = s.players[0].clone();
    let Answer::Player(state) = s.ask(Question::Player(alice.id)) else {
        panic!("expected the player state");
    };
    state.max_health
}

fn set(s: &mut Scene, entity: EntityId, attribute: &str, value: f64) {
    s.act(Order::Entity {
        entity,
        order: EntityOrder::SetAttribute {
            attribute: attribute.to_owned(),
            value,
        },
    });
}

fn value(s: &mut Scene, entity: EntityId, attribute: &str) -> Answer {
    s.ask(Question::AttributeValue {
        entity,
        attribute: attribute.to_owned(),
    })
}

fn spawn(s: &mut Scene, kind: &str) -> EntityId {
    let at = Vec3::new(4.5, 64.0, 4.5);
    stream_chunk_of(s, at.block());
    let Answer::Spawned(view) = s.ask(Question::Spawn {
        kind: kind.into(),
        position: at,
    }) else {
        panic!("expected the spawned {kind}");
    };
    view.id
}

#[test]
fn max_health_attribute_changes_the_limit() {
    let mut s = scene(&["Alice"]);
    let alice = entity_of(&mut s);
    assert_eq!(max_health(&mut s), 20.0);

    set(&mut s, alice, MAX_HEALTH, 40.0);

    assert_eq!(max_health(&mut s), 40.0);
    assert_eq!(
        value(&mut s, alice, MAX_HEALTH),
        Answer::AttributeValue(40.0)
    );
}

#[test]
fn an_attribute_of_a_mob_changes_its_base_value() {
    let mut s = scene(&["Alice"]);
    let zombie = spawn(&mut s, "minecraft:cow");

    set(&mut s, zombie, MAX_HEALTH, 100.0);
    set(&mut s, zombie, MOVEMENT_SPEED, 0.5);

    assert_eq!(
        value(&mut s, zombie, MAX_HEALTH),
        Answer::AttributeValue(100.0)
    );
    assert_eq!(
        value(&mut s, zombie, MOVEMENT_SPEED),
        Answer::AttributeValue(0.5)
    );
}

#[test]
fn an_attribute_the_entity_does_not_have_is_refused() {
    let mut s = scene(&["Alice"]);
    let cow = spawn(&mut s, "minecraft:cow");

    assert!(matches!(
        value(&mut s, cow, "minecraft:attack_damage"),
        Answer::Refused(_)
    ));
    set(&mut s, cow, "minecraft:attack_damage", 4.0);
    assert!(
        s.warnings()
            .iter()
            .any(|warning| warning.contains("entity.set_attribute"))
    );
}

#[test]
fn the_attribute_of_a_gone_entity_is_not_found() {
    let mut s = scene(&["Alice"]);

    assert_eq!(
        value(&mut s, EntityId(987_654), MAX_HEALTH),
        Answer::NotFound
    );
}

mod modifiers {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    use rspigot_core::plugins::{ActionErrorKind, AttributeInstanceView, FromPlugin, ToPlugin};
    use rspigot_domain::effect::AttributeOperation;

    static NEXT: AtomicU64 = AtomicU64::new(40_000);

    fn perform(s: &mut Scene, order: Order) -> Answer {
        let request = NEXT.fetch_add(1, Ordering::Relaxed);
        common::order(&mut s.server, 1, FromPlugin::Action { request, order });
        s.plugin
            .received()
            .into_iter()
            .find_map(|message| match message {
                ToPlugin::Answer {
                    request: answered,
                    answer,
                } if answered == request => Some(answer),
                _ => None,
            })
            .expect("the server answers the action")
    }

    fn add(s: &mut Scene, entity: EntityId, key: &str, amount: f64) -> Answer {
        perform(
            s,
            Order::Entity {
                entity,
                order: EntityOrder::AddAttributeModifier {
                    attribute: MOVEMENT_SPEED.to_owned(),
                    key: key.to_owned(),
                    amount,
                    operation: AttributeOperation::AddMultipliedBase,
                },
            },
        )
    }

    fn remove(s: &mut Scene, entity: EntityId, key: &str) -> Answer {
        perform(
            s,
            Order::Entity {
                entity,
                order: EntityOrder::RemoveAttributeModifier {
                    attribute: MOVEMENT_SPEED.to_owned(),
                    key: key.to_owned(),
                },
            },
        )
    }

    fn instance(s: &mut Scene, entity: EntityId) -> AttributeInstanceView {
        match s.ask(Question::AttributeInstance {
            entity,
            attribute: MOVEMENT_SPEED.to_owned(),
        }) {
            Answer::AttributeInstance(view) => view,
            other => panic!("expected an attribute instance, got {other:?}"),
        }
    }

    fn assert_close(left: f64, right: f64) {
        assert!((left - right).abs() < 1e-9, "{left} != {right}");
    }

    #[test]
    fn a_scalar_modifier_raises_the_value_by_a_fraction_of_the_base() {
        let mut s = scene(&["Alice"]);
        let zombie = spawn(&mut s, "minecraft:zombie");
        let base = instance(&mut s, zombie).base;

        assert_eq!(add(&mut s, zombie, "kit:speed", 0.5), Answer::Done);

        let view = instance(&mut s, zombie);
        assert_close(view.value, base * 1.5);
        assert_eq!(view.modifiers.len(), 1);
        assert_eq!(view.modifiers[0].key, "kit:speed");
        assert_eq!(view.modifiers[0].amount, 0.5);
        assert_eq!(
            value(&mut s, zombie, MOVEMENT_SPEED),
            Answer::AttributeValue(view.value)
        );
    }

    #[test]
    fn the_same_modifier_key_twice_is_an_incompatible_state() {
        let mut s = scene(&["Alice"]);
        let zombie = spawn(&mut s, "minecraft:zombie");
        add(&mut s, zombie, "kit:speed", 0.5);

        let Answer::Failed(error) = add(&mut s, zombie, "kit:speed", 0.5) else {
            panic!("expected a refusal");
        };

        assert_eq!(error.kind, ActionErrorKind::IncompatibleState);
    }

    #[test]
    fn removing_a_modifier_restores_the_base_and_a_missing_key_is_done() {
        let mut s = scene(&["Alice"]);
        let zombie = spawn(&mut s, "minecraft:zombie");
        let base = instance(&mut s, zombie).base;
        add(&mut s, zombie, "kit:speed", 0.5);

        assert_eq!(remove(&mut s, zombie, "kit:speed"), Answer::Done);
        assert_close(instance(&mut s, zombie).value, base);
        assert_eq!(remove(&mut s, zombie, "kit:speed"), Answer::Done);
    }

    #[test]
    fn a_modifier_on_a_player_works_and_a_bad_key_is_invalid() {
        let mut s = scene(&["Alice"]);
        let alice = entity_of(&mut s);
        let base = instance(&mut s, alice).base;

        assert_eq!(add(&mut s, alice, "kit:speed", 1.0), Answer::Done);
        assert_close(instance(&mut s, alice).value, base * 2.0);
        let Answer::Failed(error) = add(&mut s, alice, "not a key", 1.0) else {
            panic!("expected a refusal");
        };
        assert_eq!(error.kind, ActionErrorKind::InvalidArgument);
        let Answer::Failed(error) = add(&mut s, alice, "kit:nan", f64::NAN) else {
            panic!("expected a refusal");
        };
        assert_eq!(error.kind, ActionErrorKind::InvalidArgument);
    }
}
