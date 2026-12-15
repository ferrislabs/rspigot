mod common;
#[path = "common/screen.rs"]
mod screen;
#[path = "common/seeded.rs"]
mod seeded;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::Inbound;
use rspigot_core::plugins::{Answer, BlockOrder, Order, Question};
use rspigot_domain::BlockPos;
use rspigot_items::ItemKind;
use seeded::{Seed, contents, world};

const DISPENSER: BlockPos = BlockPos::new(3, 64, 3);
const POWER: BlockPos = BlockPos::new(3, 64, 2);
const FRONT_CENTER: &str = "4.5 64 3.5";

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn dispenser(item: &'static str) -> Seed {
    Seed::block(DISPENSER, BlockKind::Dispenser)
        .with("facing", "east")
        .holding(item, 1)
}

fn fire(item: &'static str) -> Scene {
    let mut s = world(vec![dispenser(item)], Vec::new());
    s.tick(5);
    s
}

fn power(s: &mut Scene) {
    s.act(Order::Block {
        pos: POWER,
        order: BlockOrder::Set("minecraft:redstone_block".to_owned()),
    });
    s.tick(6);
}

fn on_ground(s: &Scene, item: ItemKind) -> u32 {
    s.server
        .ground_items()
        .iter()
        .filter(|(_, stack)| stack.item == item.id())
        .map(|(_, stack)| u32::from(stack.count.get()))
        .sum()
}

fn kept(s: &mut Scene) -> Vec<Option<(&'static str, u8)>> {
    let alice = s.players[0].clone();
    contents(s, &alice, DISPENSER, 1)
}

fn count_of(s: &mut Scene, kind: &str) -> usize {
    match s.ask(Question::Entities {
        near: None,
        kind: Some(kind.to_owned()),
    }) {
        Answer::Entities(entities) => entities.len(),
        other => panic!("expected entities, got {other:?}"),
    }
}

#[test]
fn shears_take_the_antenna_off_a_copper_golem_in_front() {
    let mut s = fire("minecraft:shears");
    console(
        &mut s,
        &format!(
            "summon minecraft:copper_golem {FRONT_CENTER} {{NoAI:1b,equipment:{{saddle:{{id:\"minecraft:poppy\",count:1}}}}}}"
        ),
    );
    power(&mut s);
    assert_eq!(on_ground(&s, ItemKind::Poppy), 1);
    assert_eq!(kept(&mut s), [Some(("minecraft:shears", 1))]);
}

#[test]
fn shears_leave_a_copper_golem_without_an_antenna_alone() {
    let mut s = fire("minecraft:shears");
    console(
        &mut s,
        &format!("summon minecraft:copper_golem {FRONT_CENTER} {{NoAI:1b}}"),
    );
    power(&mut s);
    assert_eq!(on_ground(&s, ItemKind::Shears), 0);
    assert_eq!(kept(&mut s), [Some(("minecraft:shears", 1))]);
}

#[test]
fn shears_make_a_sulfur_cube_in_front_spit_its_block_out() {
    let mut s = fire("minecraft:shears");
    console(
        &mut s,
        &format!(
            "summon minecraft:sulfur_cube {FRONT_CENTER} {{Size:1,NoAI:1b,equipment:{{body:{{id:\"minecraft:dirt\",count:1}}}}}}"
        ),
    );
    power(&mut s);
    assert_eq!(on_ground(&s, ItemKind::Dirt), 1);
    assert_eq!(on_ground(&s, ItemKind::Shears), 0);
}

#[test]
fn shears_cut_the_leash_of_a_mob_in_front_and_drop_the_lead() {
    let mut s = fire("minecraft:shears");
    console(
        &mut s,
        "summon minecraft:pig 8.5 64 8.5 {NoAI:1b,UUID:[I;1,2,3,4]}",
    );
    console(
        &mut s,
        &format!("summon minecraft:cow {FRONT_CENTER} {{NoAI:1b,leash:{{UUID:[I;1,2,3,4]}}}}"),
    );
    s.tick(2);
    power(&mut s);
    assert_eq!(on_ground(&s, ItemKind::Lead), 1);
    assert_eq!(on_ground(&s, ItemKind::Shears), 0);
    assert_eq!(kept(&mut s), [Some(("minecraft:shears", 1))]);
}

#[test]
fn shears_cut_every_leash_held_by_a_mob_in_front() {
    let mut s = fire("minecraft:shears");
    console(
        &mut s,
        &format!("summon minecraft:pig {FRONT_CENTER} {{NoAI:1b,UUID:[I;1,2,3,4]}}"),
    );
    console(
        &mut s,
        "summon minecraft:cow 8.5 64 8.5 {NoAI:1b,leash:{UUID:[I;1,2,3,4]}}",
    );
    s.tick(2);
    power(&mut s);
    assert_eq!(on_ground(&s, ItemKind::Lead), 1);
}

#[test]
fn shears_in_front_of_nothing_shearable_stay_in_the_dispenser() {
    let mut s = fire("minecraft:shears");
    console(
        &mut s,
        &format!("summon minecraft:cow {FRONT_CENTER} {{NoAI:1b}}"),
    );
    power(&mut s);
    assert_eq!(on_ground(&s, ItemKind::Shears), 0);
    assert_eq!(kept(&mut s), [Some(("minecraft:shears", 1))]);
}

#[test]
fn the_throwable_bottles_each_launch_their_entity() {
    let cases = [
        ("minecraft:experience_bottle", "minecraft:experience_bottle"),
        ("minecraft:splash_potion", "minecraft:splash_potion"),
        ("minecraft:lingering_potion", "minecraft:lingering_potion"),
    ];
    for (item, entity) in cases {
        let mut s = fire(item);
        power(&mut s);
        assert_eq!(count_of(&mut s, entity), 1, "{item}");
    }
}
