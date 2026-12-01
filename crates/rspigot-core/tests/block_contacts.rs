mod common;

use common::*;
use rspigot_core::events::Inbound;
use rspigot_core::plugins::events::EntityPotionEffectCause;
use rspigot_core::plugins::{Answer, EntityView, EventKind, EventPayload, Question};
use rspigot_domain::{BlockPos, Vec3};
use rspigot_entities::EntityKind as Kind;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn night() -> Scene {
    night_with(true)
}

fn night_with(griefing: bool) -> Scene {
    let server = configured_level(
        |config| config.rules.mob_griefing = griefing,
        |level| level.day_time = 18_000,
    );
    let mut s = scene_on(
        server,
        &["Alice"],
        vec![
            observe(1, EventKind::EntityPotionEffect),
            observe(2, EventKind::EntityChangeBlock),
            observe(3, EventKind::EntityInteract),
        ],
    );
    s.tick(40);
    s
}

fn waiting() -> Scene {
    let mut server = calm_server();
    let plugin = connect_with(
        &mut server,
        1,
        "tester",
        vec![
            deciding(1, EventKind::EntityInteract),
            observe(2, EventKind::EntityChangeBlock),
        ],
    );
    let alice = join(&mut server, "Alice");
    server.deliver();
    alice.link.take();
    let mut s = Scene {
        server,
        plugin,
        players: vec![alice],
    };
    s.tick(40);
    s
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

fn block(s: &mut Scene, pos: BlockPos) -> String {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state.kind,
        _ => "minecraft:air".to_owned(),
    }
}

fn effects(s: &Scene) -> Vec<(EntityPotionEffectCause, String, i32, i32)> {
    fired(&s.plugin)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::EntityPotionEffect(effect) => {
                let new = effect.new_effect?;
                Some((effect.cause, new.key, new.duration, new.amplifier))
            }
            _ => None,
        })
        .collect()
}

fn changes(s: &Scene) -> Vec<(BlockPos, String, bool)> {
    fired(&s.plugin)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::EntityChangeBlock(change) => {
                Some((change.block, change.to, event.cancelled))
            }
            _ => None,
        })
        .collect()
}

fn interactions(s: &Scene) -> usize {
    fired(&s.plugin)
        .into_iter()
        .filter(|event| event.payload.kind() == EventKind::EntityInteract)
        .count()
}

fn withered(s: &Scene) -> bool {
    effects(s).first().is_some_and(|first| {
        *first
            == (
                EntityPotionEffectCause::WitherRose,
                "minecraft:wither".to_owned(),
                40,
                0,
            )
    })
}

#[test]
fn a_zombie_in_a_wither_rose_gets_wither_for_forty_ticks_on_normal() {
    let mut s = night();
    console(&mut s, "difficulty normal");
    console(&mut s, "setblock 5 64 5 minecraft:wither_rose");
    spawn(&mut s, "minecraft:zombie", Vec3::new(5.5, 64.0, 5.5));
    s.tick(3);
    assert!(withered(&s), "{:?}", effects(&s));
}

#[test]
fn a_wither_rose_does_nothing_on_peaceful() {
    let mut s = night();
    console(&mut s, "difficulty peaceful");
    console(&mut s, "setblock 5 64 5 minecraft:wither_rose");
    spawn(&mut s, "minecraft:cow", Vec3::new(5.5, 64.0, 5.5));
    s.tick(3);
    assert!(effects(&s).is_empty());
}

#[test]
fn a_wither_skeleton_ignores_a_wither_rose() {
    let mut s = night();
    console(&mut s, "difficulty normal");
    console(&mut s, "setblock 5 64 5 minecraft:wither_rose");
    spawn(
        &mut s,
        "minecraft:wither_skeleton",
        Vec3::new(5.5, 64.0, 5.5),
    );
    s.tick(3);
    assert!(effects(&s).is_empty(), "{:?}", effects(&s));
}

#[test]
fn a_survival_player_gets_wither_from_a_rose_and_a_creative_one_does_not() {
    let mut s = night();
    console(&mut s, "difficulty normal");
    console(&mut s, "gamemode creative Alice");
    console(&mut s, "setblock 0 64 0 minecraft:wither_rose");
    s.tick(3);
    assert!(effects(&s).is_empty(), "{:?}", effects(&s));
    console(&mut s, "gamemode survival Alice");
    s.tick(3);
    assert!(withered(&s), "{:?}", effects(&s));
}

fn ravager_in(crop: &str, griefing: bool, kind: &str) -> Scene {
    let mut s = night_with(griefing);
    console(&mut s, "difficulty normal");
    console(&mut s, &format!("setblock 5 64 5 {crop}"));
    console(&mut s, &format!("summon {kind} 5.5 64 5.5 {{NoAI:1b}}"));
    s.tick(3);
    s
}

#[test]
fn a_ravager_breaks_ripe_wheat_through_an_entity_change_block() {
    let mut s = ravager_in("minecraft:wheat[age=7]", true, "minecraft:ravager");
    let at = BlockPos::new(5, 64, 5);
    assert_eq!(changes(&s)[0], (at, "minecraft:air".to_owned(), false));
    assert_eq!(block(&mut s, at), "minecraft:air");
    assert!(!s.server.entities_of(Kind::Item).is_empty());
}

#[test]
fn a_ravager_with_mob_griefing_off_is_refused_and_the_wheat_stays() {
    let mut s = ravager_in("minecraft:wheat[age=7]", false, "minecraft:ravager");
    let at = BlockPos::new(5, 64, 5);
    assert_eq!(changes(&s)[0], (at, "minecraft:air".to_owned(), true));
    assert_eq!(block(&mut s, at), "minecraft:wheat");
}

#[test]
fn a_ravager_breaks_a_pitcher_crop_without_any_event() {
    let mut s = ravager_in("minecraft:pitcher_crop", true, "minecraft:ravager");
    assert!(changes(&s).is_empty());
    assert_ne!(
        block(&mut s, BlockPos::new(5, 64, 5)),
        "minecraft:pitcher_crop"
    );
}

#[test]
fn a_ravager_leaves_a_pitcher_crop_when_mob_griefing_is_off() {
    let mut s = ravager_in("minecraft:pitcher_crop", false, "minecraft:ravager");
    assert_eq!(
        block(&mut s, BlockPos::new(5, 64, 5)),
        "minecraft:pitcher_crop"
    );
}

#[test]
fn a_zombie_breaks_no_wheat() {
    let mut s = ravager_in("minecraft:wheat[age=7]", true, "minecraft:zombie");
    assert!(changes(&s).is_empty());
    assert_eq!(block(&mut s, BlockPos::new(5, 64, 5)), "minecraft:wheat");
}

fn farm(s: &mut Scene) -> BlockPos {
    let soil = BlockPos::new(4, 63, 4);
    console(s, "setblock 4 63 4 minecraft:farmland[moisture=7]");
    soil
}

#[test]
fn a_cow_falling_four_blocks_tramples_farmland_into_dirt() {
    let mut s = night();
    let soil = farm(&mut s);
    spawn(&mut s, "minecraft:cow", Vec3::new(4.5, 68.0, 4.5));
    s.tick(40);
    assert_eq!(block(&mut s, soil), "minecraft:dirt");
    assert_eq!(interactions(&s), 1);
    assert_eq!(changes(&s), [(soil, "minecraft:dirt".to_owned(), false)]);
    let kinds: Vec<EventKind> = fired(&s.plugin)
        .into_iter()
        .map(|event| event.payload.kind())
        .collect();
    assert_eq!(
        kinds,
        [EventKind::EntityInteract, EventKind::EntityChangeBlock]
    );
}

#[test]
fn a_chicken_never_tramples_farmland() {
    let mut s = night();
    let soil = farm(&mut s);
    spawn(&mut s, "minecraft:chicken", Vec3::new(4.5, 68.0, 4.5));
    s.tick(40);
    assert_eq!(block(&mut s, soil), "minecraft:farmland");
    assert_eq!(interactions(&s), 0);
}

#[test]
fn a_half_block_fall_does_not_trample_farmland() {
    let mut s = night();
    let soil = farm(&mut s);
    spawn(&mut s, "minecraft:cow", Vec3::new(4.5, 64.4375, 4.5));
    s.tick(40);
    assert_eq!(block(&mut s, soil), "minecraft:farmland");
    assert_eq!(interactions(&s), 0);
}

#[test]
fn mob_griefing_off_keeps_farmland_under_a_falling_cow() {
    let mut s = night_with(false);
    let soil = farm(&mut s);
    spawn(&mut s, "minecraft:cow", Vec3::new(4.5, 68.0, 4.5));
    s.tick(40);
    assert_eq!(block(&mut s, soil), "minecraft:farmland");
    assert_eq!(interactions(&s), 0);
}

#[test]
fn a_cancelled_entity_interact_keeps_the_farmland() {
    let mut s = waiting();
    let soil = farm(&mut s);
    spawn(&mut s, "minecraft:cow", Vec3::new(4.5, 68.0, 4.5));
    let mut asked = Vec::new();
    for _ in 0..40 {
        s.tick(1);
        asked = asked_for(&s.plugin, EventKind::EntityInteract);
        if !asked.is_empty() {
            break;
        }
    }
    assert_eq!(asked.len(), 1);
    rule_on(&mut s.server, 1, asked[0].id, true, None);
    s.tick(5);
    assert_eq!(block(&mut s, soil), "minecraft:farmland");
    assert!(changes(&s).is_empty());
}
