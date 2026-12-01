mod common;

use common::*;
use rspigot_core::events::{Inbound, PlayerInput};
use rspigot_core::plugins::events::EntityDamageCause;
use rspigot_core::plugins::{
    Answer, EntityOrder, EntityView, EventKind, EventPayload, Order, Question,
};
use rspigot_domain::{BlockPos, Vec3};

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn spawn(s: &mut Scene, kind: &str, position: Vec3) -> EntityView {
    let Answer::Spawned(view) = s.ask(Question::Spawn {
        kind: kind.into(),
        position,
    }) else {
        panic!("expected the spawned {kind}");
    };
    view
}

fn plain_causes(s: &Scene) -> Vec<EntityDamageCause> {
    settled_for(&s.plugin, EventKind::EntityDamage)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::EntityDamage(hit) => Some(hit.cause),
            _ => None,
        })
        .collect()
}

fn entity_causes(s: &Scene, victim: rspigot_domain::EntityId) -> Vec<EntityDamageCause> {
    settled_for(&s.plugin, EventKind::EntityDamageByEntity)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::EntityDamageByEntity(hit) if hit.entity.id == victim => Some(hit.cause),
            _ => None,
        })
        .collect()
}

#[test]
fn a_player_in_powder_snow_is_hurt_with_the_freeze_cause() {
    let mut s = scene_with(&["Alice"], vec![observe(1, EventKind::EntityDamage)]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    console(&mut s, "setblock 0 64 0 minecraft:powder_snow");
    s.tick(240);
    let causes = plain_causes(&s);
    assert!(causes.contains(&EntityDamageCause::Freeze), "{causes:?}");
}

#[test]
fn a_poisoned_player_is_hurt_with_the_poison_cause() {
    let mut s = scene_with(&["Alice"], vec![observe(1, EventKind::EntityDamage)]);
    s.tick(60);
    console(&mut s, "effect give Alice minecraft:poison 30 0");
    s.tick(60);
    let causes = plain_causes(&s);
    assert!(causes.contains(&EntityDamageCause::Poison), "{causes:?}");
    assert!(!causes.contains(&EntityDamageCause::Magic), "{causes:?}");
}

#[test]
fn an_instant_damage_effect_keeps_the_magic_cause() {
    let mut s = scene_with(&["Alice"], vec![observe(1, EventKind::EntityDamage)]);
    s.tick(60);
    console(&mut s, "effect give Alice minecraft:instant_damage 1 0");
    s.tick(2);
    assert_eq!(plain_causes(&s), [EntityDamageCause::Magic]);
}

#[test]
fn a_primed_tnt_is_a_block_explosion_and_a_creeper_an_entity_explosion() {
    let mut s = scene_with(
        &["Alice"],
        vec![observe(1, EventKind::EntityDamageByEntity)],
    );
    s.tick(60);
    let near = spawn(&mut s, "minecraft:cow", Vec3::new(4.5, 64.0, 0.5));
    console(&mut s, "summon minecraft:tnt 4.5 64 1.5 {fuse:1}");
    s.tick(5);
    let tnt = entity_causes(&s, near.id);
    assert!(tnt.contains(&EntityDamageCause::BlockExplosion), "{tnt:?}");
    let far = spawn(&mut s, "minecraft:cow", Vec3::new(-6.5, 64.0, 0.5));
    console(
        &mut s,
        "summon minecraft:creeper -6.5 64 1.5 {Fuse:1,ignited:1b,NoAI:1b}",
    );
    s.tick(5);
    let creeper = entity_causes(&s, far.id);
    assert!(
        creeper.contains(&EntityDamageCause::EntityExplosion),
        "{creeper:?}"
    );
}

#[test]
fn a_swept_mob_is_hurt_with_the_attack_cause_because_spigot_never_marks_the_sweep() {
    let mut s = scene_with(
        &["Alice"],
        vec![observe(1, EventKind::EntityDamageByEntity)],
    );
    let alice = s.players[0].clone();
    console(&mut s, "give Alice minecraft:diamond_sword");
    let first = spawn(&mut s, "minecraft:cow", Vec3::new(1.5, 64.0, 0.5));
    let second = spawn(&mut s, "minecraft:cow", Vec3::new(1.5, 64.0, 1.5));
    s.act(Order::Entity {
        entity: first.id,
        order: EntityOrder::SetVelocity(Vec3::ZERO),
    });
    s.tick(30);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Move {
            position: Some(Vec3::new(0.5, 64.0, 0.5)),
            rotation: None,
            on_ground: true,
        },
    );
    send_input(&mut s.server, &alice, PlayerInput::Attack(first.id));
    assert_eq!(
        entity_causes(&s, first.id),
        [EntityDamageCause::EntityAttack]
    );
    assert_eq!(
        entity_causes(&s, second.id),
        [EntityDamageCause::EntityAttack]
    );
}
