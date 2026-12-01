mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use common::*;
use rspigot_core::events::ClientEvent;
use rspigot_core::plugins::events::EntityDamageCause;
use rspigot_core::plugins::{
    ActionErrorKind, Answer, DamageSpec, EntityOrder, EventKind, EventPayload, FromPlugin, Order,
    PlayerOrder, Question, ToPlugin,
};
use rspigot_domain::{EntityId, Vec3};

static NEXT: AtomicU64 = AtomicU64::new(60_000);

fn perform(s: &mut Scene, order: Order) -> Answer {
    let request = NEXT.fetch_add(1, Ordering::Relaxed);
    order_of(s, request, order);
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

fn order_of(s: &mut Scene, request: u64, order: Order) {
    common::order(&mut s.server, 1, FromPlugin::Action { request, order });
}

fn entity_of(s: &mut Scene, index: usize) -> EntityId {
    let player = s.players[index].clone();
    let Answer::Player(state) = s.ask(Question::Player(player.id)) else {
        panic!("expected the player state");
    };
    EntityId(state.player.entity_id)
}

fn zombie(s: &mut Scene) -> EntityId {
    let Answer::Spawned(view) = s.ask(Question::Spawn {
        kind: "minecraft:zombie".into(),
        position: Vec3::new(4.5, 64.0, 4.5),
    }) else {
        panic!("expected the spawned zombie");
    };
    view.id
}

fn spec(amount: f64) -> DamageSpec {
    DamageSpec {
        amount,
        damage_type: None,
        causing: None,
        direct: None,
        position: None,
    }
}

fn hurt_player(s: &mut Scene, spec: DamageSpec) -> Answer {
    let alice = s.players[0].clone();
    perform(s, to(&alice, PlayerOrder::DamageWith(spec)))
}

#[test]
fn damage_with_a_zombie_as_author_is_a_mob_attack_on_the_player() {
    let mut s = scene_with(
        &["Alice"],
        vec![observe(1, EventKind::EntityDamageByEntity)],
    );
    s.tick(60);
    let zombie = zombie(&mut s);

    let answer = hurt_player(
        &mut s,
        DamageSpec {
            causing: Some(zombie),
            ..spec(4.0)
        },
    );

    assert_eq!(answer, Answer::Done);
    let hits: Vec<_> = settled_for(&s.plugin, EventKind::EntityDamageByEntity)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::EntityDamageByEntity(hit) => Some(hit),
            _ => None,
        })
        .collect();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].damager.id, zombie);
    assert_eq!(hits[0].cause, EntityDamageCause::EntityAttack);
    assert_eq!(hits[0].damage_source.kind, "minecraft:mob_attack");
}

#[test]
fn damage_with_on_fire_and_no_author_is_a_fire_tick() {
    let mut s = scene_with(&["Alice"], vec![observe(1, EventKind::EntityDamage)]);
    s.tick(60);

    let answer = hurt_player(
        &mut s,
        DamageSpec {
            damage_type: Some("minecraft:on_fire".to_owned()),
            ..spec(2.0)
        },
    );

    assert_eq!(answer, Answer::Done);
    let causes: Vec<_> = settled_for(&s.plugin, EventKind::EntityDamage)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::EntityDamage(hit) => Some(hit.cause),
            _ => None,
        })
        .collect();
    assert_eq!(causes, [EntityDamageCause::FireTick]);
}

#[test]
fn damage_with_an_unknown_type_or_entity_is_an_invalid_argument() {
    let mut s = scene(&["Alice"]);
    s.tick(60);

    for bad in [
        DamageSpec {
            damage_type: Some("minecraft:nope".to_owned()),
            ..spec(2.0)
        },
        DamageSpec {
            causing: Some(EntityId(987_654)),
            ..spec(2.0)
        },
        DamageSpec {
            direct: Some(EntityId(987_654)),
            ..spec(2.0)
        },
    ] {
        let Answer::Failed(error) = hurt_player(&mut s, bad) else {
            panic!("expected a refusal");
        };
        assert_eq!(error.kind, ActionErrorKind::InvalidArgument);
    }
}

#[test]
fn damage_with_an_unknown_type_on_an_entity_is_an_invalid_argument() {
    let mut s = scene(&["Alice"]);
    let target = zombie(&mut s);

    let Answer::Failed(error) = perform(
        &mut s,
        Order::Entity {
            entity: target,
            order: EntityOrder::DamageWith(DamageSpec {
                damage_type: Some("minecraft:nope".to_owned()),
                ..spec(2.0)
            }),
        },
    ) else {
        panic!("expected a refusal");
    };
    assert_eq!(error.kind, ActionErrorKind::InvalidArgument);
}

#[test]
fn a_killing_blow_from_another_player_names_that_player_in_the_death_message() {
    let mut s = scene(&["Alice", "Bob"]);
    s.tick(60);
    let bob = entity_of(&mut s, 1);
    let alice = s.players[0].clone();
    s.act(to(&alice, PlayerOrder::SetHealth(2.0)));

    let answer = hurt_player(
        &mut s,
        DamageSpec {
            causing: Some(bob),
            ..spec(10.0)
        },
    );

    assert_eq!(answer, Answer::Done);
    s.tick(2);
    let messages: Vec<String> = alice
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::CombatKill { message, .. } => Some(message.plain_text()),
            _ => None,
        })
        .collect();
    assert!(
        messages
            .iter()
            .any(|text| text.contains("death.attack.player") && text.contains("Bob")),
        "{messages:?}"
    );
}
