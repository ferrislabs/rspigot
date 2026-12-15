mod common;

use common::*;
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::events::Inbound;
use rspigot_domain::EntityId;
use rspigot_entities::EntityKind as Kind;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn settled() -> Scene {
    let mut s = scene(&["Alice"]);
    s.tick(40);
    s
}

fn summon(s: &mut Scene, kind: &str) -> EntityId {
    console(
        s,
        &format!("summon minecraft:{kind} 5.5 64 5.5 {{NoAI:1b}}"),
    );
    s.server
        .entities_of(Kind::from_name(kind).expect("a kind"))
        .last()
        .expect("summoned")
        .id
}

fn effects_of(s: &Scene, id: EntityId) -> Vec<String> {
    s.server
        .saved_entity(id)
        .and_then(|saved| {
            saved.get_list("active_effects").map(|effects| {
                effects
                    .iter()
                    .filter_map(|effect| Some(effect.as_compound()?.get_str("id")?.to_owned()))
                    .collect()
            })
        })
        .unwrap_or_default()
}

fn give(s: &mut Scene, kind: &str, effect: &str) -> (CommandOutcome, Vec<String>) {
    let id = summon(s, kind);
    let outcome = execute(
        &mut s.server,
        CommandSender::Console,
        &format!("effect give @e[type=minecraft:{kind}] minecraft:{effect} 60"),
    );
    s.server.deliver();
    (outcome, effects_of(s, id))
}

fn refused(kind: &str, effect: &str) -> bool {
    let mut s = settled();
    let (outcome, effects) = give(&mut s, kind, effect);
    assert_eq!(outcome == CommandOutcome::Failure, effects.is_empty());
    effects.is_empty()
}

#[test]
fn the_undead_refuse_poison_and_regeneration() {
    for kind in ["zombie", "skeleton", "phantom"] {
        assert!(refused(kind, "poison"), "{kind}");
        assert!(refused(kind, "regeneration"), "{kind}");
        assert!(!refused(kind, "slowness"), "{kind}");
    }
}

#[test]
fn silverfish_refuse_infested_and_slimes_refuse_oozing() {
    assert!(refused("silverfish", "infested"));
    assert!(!refused("silverfish", "oozing"));
    assert!(refused("slime", "oozing"));
    assert!(!refused("slime", "infested"));
}

#[test]
fn each_class_override_is_honoured() {
    assert!(refused("spider", "poison"));
    assert!(!refused("spider", "regeneration"));
    assert!(refused("wither_skeleton", "wither"));
    assert!(refused("parched", "weakness"));
    assert!(refused("wither", "wither"));
    assert!(!refused("wither", "weakness"));
    assert!(refused("nautilus", "poison"));
    assert!(!refused("nautilus", "regeneration"));
}

#[test]
fn a_cow_takes_every_effect() {
    for effect in ["poison", "regeneration", "infested", "oozing", "wither"] {
        assert!(!refused("cow", effect), "{effect}");
    }
}

#[test]
fn effect_give_on_an_immune_mob_fails_with_the_vanilla_message() {
    let mut s = settled();
    summon(&mut s, "zombie");
    let alice = s.players[0].clone();
    console(&mut s, "op Alice");
    alice.link.take();
    let outcome = execute(
        &mut s.server,
        CommandSender::Player(alice.id),
        "effect give @e[type=minecraft:zombie] minecraft:poison",
    );
    s.server.deliver();
    assert_eq!(outcome, CommandOutcome::Failure);
    let said: Vec<String> = system_texts(&alice);
    assert_eq!(
        said,
        [
            "Unable to apply this effect (target is either immune to effects, or has something stronger)"
        ]
    );
}

#[test]
fn players_still_take_poison_and_regeneration() {
    let mut s = settled();
    for effect in ["poison", "regeneration"] {
        let outcome = execute(
            &mut s.server,
            CommandSender::Console,
            &format!("effect give Alice minecraft:{effect} 60"),
        );
        assert_eq!(outcome, CommandOutcome::Success, "{effect}");
    }
}

const POTION: &str = "Item:{id:\"minecraft:splash_potion\",count:1,components:{\"minecraft:potion_contents\":{potion:\"minecraft:poison\"}}}";

#[test]
fn a_splash_potion_does_not_poison_an_immune_mob_but_poisons_a_cow() {
    let mut s = settled();
    let zombie = summon(&mut s, "zombie");
    console(
        &mut s,
        &format!("summon minecraft:splash_potion 5.5 66 5.5 {{{POTION},Motion:[0.0d,-1.0d,0.0d]}}"),
    );
    s.tick(3);
    assert!(effects_of(&s, zombie).is_empty());
    let cow = summon(&mut s, "cow");
    console(
        &mut s,
        &format!("summon minecraft:splash_potion 5.5 66 5.5 {{{POTION},Motion:[0.0d,-1.0d,0.0d]}}"),
    );
    s.tick(3);
    assert_eq!(effects_of(&s, cow), ["minecraft:poison"]);
}

#[test]
fn a_lingering_cloud_does_not_poison_an_immune_mob_but_poisons_a_cow() {
    let mut s = settled();
    let zombie = summon(&mut s, "zombie");
    let cow = summon(&mut s, "cow");
    console(
        &mut s,
        "summon minecraft:area_effect_cloud 5.5 64 5.5 {Radius:3.0f,Duration:200,potion_contents:{custom_effects:[{id:\"minecraft:poison\",duration:200}]}}",
    );
    s.tick(25);
    assert!(effects_of(&s, zombie).is_empty());
    assert_eq!(effects_of(&s, cow), ["minecraft:poison"]);
}
