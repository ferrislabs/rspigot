mod common;
#[path = "common/screen.rs"]
mod screen;
#[path = "common/seeded.rs"]
mod seeded;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::Inbound;
use rspigot_core::plugins::{BlockOrder, Order};
use rspigot_domain::{BlockPos, EntityId};
use rspigot_entities::EntityKind as Kind;
use seeded::{Seed, contents};

const DISPENSER: BlockPos = BlockPos::new(3, 64, 3);

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn powered(s: &mut Scene) {
    s.act(Order::Block {
        pos: BlockPos::new(3, 64, 2),
        order: BlockOrder::Set("minecraft:redstone_block".to_owned()),
    });
    s.tick(5);
}

fn world_with(item: &'static str, count: u8) -> Scene {
    seeded::world(
        vec![
            Seed::block(DISPENSER, BlockKind::Dispenser)
                .with("facing", "east")
                .holding(item, count),
        ],
        Vec::new(),
    )
}

fn cube(s: &mut Scene, nbt: &str) -> EntityId {
    console(
        s,
        &format!("summon minecraft:sulfur_cube 4.5 64 3.5 {{NoAI:1b,{nbt}}}"),
    );
    s.server.entities_of(Kind::SulfurCube)[0].id
}

fn saved(s: &Scene, id: EntityId) -> String {
    format!("{:?}", s.server.saved_entity(id).expect("a saved cube"))
}

#[test]
fn a_dispenser_feeds_a_swallowable_block_to_the_sulfur_cube_in_front_of_it() {
    let mut s = world_with("minecraft:oak_planks", 2);
    let cube = cube(&mut s, "");
    assert!(!saved(&s, cube).contains("oak_planks"));
    powered(&mut s);
    assert!(
        saved(&s, cube).contains("oak_planks"),
        "{}",
        saved(&s, cube)
    );
    let alice = s.players[0].clone();
    let left = contents(&mut s, &alice, DISPENSER, 1);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0], Some(("minecraft:oak_planks", 1)));
}

#[test]
fn a_dispenser_drops_the_block_when_the_cube_already_holds_the_same_one() {
    let mut s = world_with("minecraft:oak_planks", 1);
    let cube = cube(
        &mut s,
        "equipment:{body:{id:\"minecraft:oak_planks\",count:1}}",
    );
    let before = s.server.items_on_ground();
    powered(&mut s);
    assert!(saved(&s, cube).contains("oak_planks"));
    assert_eq!(s.server.items_on_ground(), before + 1);
}

#[test]
fn a_dispenser_drops_a_swallowable_block_when_no_cube_stands_in_front() {
    let mut s = world_with("minecraft:oak_planks", 1);
    let before = s.server.items_on_ground();
    powered(&mut s);
    assert_eq!(s.server.items_on_ground(), before + 1);
}

#[test]
fn a_dispenser_does_not_feed_a_block_the_cube_cannot_swallow() {
    let mut s = world_with("minecraft:stick", 1);
    let cube = cube(&mut s, "");
    let before = s.server.items_on_ground();
    powered(&mut s);
    assert!(!saved(&s, cube).contains("stick"));
    assert_eq!(s.server.items_on_ground(), before + 1);
}
