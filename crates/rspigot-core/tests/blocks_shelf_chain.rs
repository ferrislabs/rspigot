#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;
#[path = "common/screen.rs"]
mod screen;

use blocks_common::*;
use common::*;
use rspigot_core::events::{ClientEvent, Direction, Hand, PlayerInput};
use rspigot_core::plugins::{Answer, Question};
use rspigot_domain::{BlockPos, Vec3};
use rspigot_entities::SoundSource;
use rspigot_nbt::Tag;

const ROW: i32 = 5;
const HEIGHT: i32 = 64;
const ACTIVATE: &str = "minecraft:block.shelf.activate";
const DEACTIVATE: &str = "minecraft:block.shelf.deactivate";
const MULTI_SWAP: &str = "minecraft:block.shelf.multi_swap";

fn shelf(x: i32) -> BlockPos {
    BlockPos::new(x, HEIGHT, ROW)
}

fn feed(x: i32) -> BlockPos {
    BlockPos::new(x, HEIGHT, ROW + 1)
}

fn scene() -> (Scene, Player) {
    let mut s = scene_of(Cells::default(), 1, 0);
    let alice = s.players[0].clone();
    console(&mut s, "gamemode survival Alice");
    for x in 4..=9 {
        console(
            &mut s,
            &format!("setblock {x} {HEIGHT} {ROW} minecraft:oak_shelf[facing=north]"),
        );
    }
    alice.link.take();
    (s, alice)
}

fn power(s: &mut Scene, x: i32) {
    let at = feed(x);
    console(
        s,
        &format!(
            "setblock {} {} {} minecraft:redstone_block",
            at.x, at.y, at.z
        ),
    );
}

fn unpower(s: &mut Scene, x: i32) {
    let at = feed(x);
    console(
        s,
        &format!("setblock {} {} {} minecraft:air", at.x, at.y, at.z),
    );
}

fn part(s: &Scene, x: i32) -> String {
    property_at(s, shelf(x), "side_chain").unwrap_or_default()
}

fn powered(s: &Scene, x: i32) -> bool {
    property_at(s, shelf(x), "powered").as_deref() == Some("true")
}

fn click(s: &mut Scene, player: &Player, x: i32) {
    send_input(
        &mut s.server,
        player,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos: shelf(x),
            face: Direction::North,
            cursor: Vec3::new(0.5, 0.5, 0.0),
            inside_block: false,
            sequence: 1,
        },
    );
    s.tick(1);
}

fn sounds(player: &Player) -> Vec<(&'static str, SoundSource)> {
    player
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::Sound { sound, source, .. } => Some((sound, source)),
            _ => None,
        })
        .collect()
}

fn items_of(s: &Scene, x: i32) -> Vec<(i64, String)> {
    let Some(data) = s.server.block_entity_nbt(shelf(x)) else {
        return Vec::new();
    };
    data.get_list("Items")
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .map(|entry| {
            (
                entry.get_i64("Slot").unwrap(),
                entry.get_str("id").unwrap().to_owned(),
            )
        })
        .collect()
}

fn held_count(s: &mut Scene, player: &Player, key: &str) -> i32 {
    match s.ask(Question::Inventory(player.id)) {
        Answer::Inventory(inventory) => inventory
            .slots
            .iter()
            .flatten()
            .filter(|item| item.key == key)
            .map(|item| item.count)
            .sum(),
        other => panic!("expected the inventory, got {other:?}"),
    }
}

#[test]
fn a_shelf_next_to_a_power_source_becomes_powered_and_unconnected() {
    let (mut s, alice) = scene();
    power(&mut s, 5);
    assert!(powered(&s, 5));
    assert_eq!(part(&s, 5), "unconnected");
    assert_eq!(sounds(&alice), vec![(ACTIVATE, SoundSource::Blocks)]);
}

#[test]
fn losing_the_power_unpowers_the_shelf_and_plays_the_deactivate_sound() {
    let (mut s, alice) = scene();
    power(&mut s, 5);
    alice.link.take();
    unpower(&mut s, 5);
    assert!(!powered(&s, 5));
    assert_eq!(part(&s, 5), "unconnected");
    assert_eq!(sounds(&alice), vec![(DEACTIVATE, SoundSource::Blocks)]);
}

#[test]
fn two_powered_neighbours_of_the_same_facing_connect() {
    let (mut s, _) = scene();
    power(&mut s, 5);
    power(&mut s, 6);
    assert_eq!(part(&s, 5), "right");
    assert_eq!(part(&s, 6), "left");
}

#[test]
fn a_third_powered_neighbour_makes_the_middle_one_the_centre() {
    let (mut s, _) = scene();
    power(&mut s, 5);
    power(&mut s, 6);
    power(&mut s, 7);
    assert_eq!(part(&s, 5), "right");
    assert_eq!(part(&s, 6), "center");
    assert_eq!(part(&s, 7), "left");
}

#[test]
fn a_chain_never_grows_past_three_shelves() {
    let (mut s, _) = scene();
    for x in 5..=8 {
        power(&mut s, x);
    }
    assert_eq!(part(&s, 8), "unconnected");
    assert_eq!(part(&s, 7), "left");
    assert_eq!(part(&s, 6), "center");
    assert_eq!(part(&s, 5), "right");
}

#[test]
fn an_unpowered_neighbour_is_left_out_of_the_chain() {
    let (mut s, _) = scene();
    power(&mut s, 5);
    power(&mut s, 7);
    assert_eq!(part(&s, 5), "unconnected");
    assert_eq!(part(&s, 7), "unconnected");
    assert_eq!(part(&s, 6), "unconnected");
}

#[test]
fn removing_the_power_of_the_middle_shelf_disconnects_both_ends() {
    let (mut s, _) = scene();
    for x in 5..=7 {
        power(&mut s, x);
    }
    unpower(&mut s, 6);
    assert_eq!(part(&s, 6), "unconnected");
    assert_eq!(part(&s, 5), "unconnected");
    assert_eq!(part(&s, 7), "unconnected");
    assert!(powered(&s, 5) && powered(&s, 7));
}

#[test]
fn breaking_a_powered_shelf_disconnects_its_neighbours() {
    let (mut s, _) = scene();
    power(&mut s, 5);
    power(&mut s, 6);
    console(&mut s, &format!("setblock 6 {HEIGHT} {ROW} minecraft:air"));
    assert_eq!(part(&s, 5), "unconnected");
}

#[test]
fn a_chain_of_two_swaps_its_slots_with_the_hotbar() {
    let (mut s, alice) = scene();
    for item in [
        "apple",
        "stick",
        "dirt",
        "gold_ingot",
        "iron_ingot",
        "coal",
        "emerald",
    ] {
        console(&mut s, &format!("give Alice minecraft:{item} 1"));
    }
    power(&mut s, 5);
    power(&mut s, 6);
    alice.link.take();
    click(&mut s, &alice, 5);
    let first: Vec<String> = items_of(&s, 5).into_iter().map(|(_, id)| id).collect();
    let second: Vec<String> = items_of(&s, 6).into_iter().map(|(_, id)| id).collect();
    assert_eq!(
        items_of(&s, 5),
        vec![
            (0, "minecraft:gold_ingot".to_owned()),
            (1, "minecraft:iron_ingot".to_owned()),
            (2, "minecraft:coal".to_owned())
        ],
        "{first:?}"
    );
    assert_eq!(
        items_of(&s, 6),
        vec![(0, "minecraft:emerald".to_owned())],
        "{second:?}"
    );
    assert_eq!(held_count(&mut s, &alice, "minecraft:gold_ingot"), 0);
    assert_eq!(held_count(&mut s, &alice, "minecraft:apple"), 1);
    assert!(sounds(&alice).contains(&(MULTI_SWAP, SoundSource::Blocks)));
}

#[test]
fn a_second_click_swaps_everything_back() {
    let (mut s, alice) = scene();
    for item in [
        "apple",
        "stick",
        "dirt",
        "gold_ingot",
        "iron_ingot",
        "coal",
        "emerald",
        "diamond",
        "lapis_lazuli",
    ] {
        console(&mut s, &format!("give Alice minecraft:{item} 1"));
    }
    power(&mut s, 5);
    click(&mut s, &alice, 5);
    assert_eq!(held_count(&mut s, &alice, "minecraft:emerald"), 0);
    assert_eq!(items_of(&s, 5).len(), 3);
    click(&mut s, &alice, 5);
    assert_eq!(held_count(&mut s, &alice, "minecraft:emerald"), 1);
    assert_eq!(held_count(&mut s, &alice, "minecraft:lapis_lazuli"), 1);
    assert!(items_of(&s, 5).is_empty());
}

#[test]
fn a_lone_powered_shelf_swaps_the_last_three_hotbar_slots() {
    let (mut s, alice) = scene();
    for item in [
        "apple",
        "stick",
        "dirt",
        "gold_ingot",
        "iron_ingot",
        "coal",
        "emerald",
        "diamond",
        "lapis_lazuli",
    ] {
        console(&mut s, &format!("give Alice minecraft:{item} 1"));
    }
    power(&mut s, 5);
    click(&mut s, &alice, 5);
    assert_eq!(
        items_of(&s, 5),
        vec![
            (0, "minecraft:emerald".to_owned()),
            (1, "minecraft:diamond".to_owned()),
            (2, "minecraft:lapis_lazuli".to_owned())
        ]
    );
}

#[test]
fn an_unpowered_shelf_still_uses_the_single_slot() {
    let (mut s, alice) = scene();
    console(&mut s, "give Alice minecraft:stick 5");
    alice.link.take();
    click(&mut s, &alice, 5);
    assert_eq!(items_of(&s, 5), vec![(1, "minecraft:stick".to_owned())]);
    assert!(sounds(&alice).contains(&("minecraft:block.shelf.place_item", SoundSource::Blocks)));
}

#[test]
fn taking_an_item_with_an_empty_hand_plays_the_take_sound() {
    let (mut s, alice) = scene();
    console(&mut s, "give Alice minecraft:stick 5");
    click(&mut s, &alice, 5);
    alice.link.take();
    click(&mut s, &alice, 5);
    assert!(sounds(&alice).contains(&("minecraft:block.shelf.take_item", SoundSource::Blocks)));
}

#[test]
fn swapping_an_item_for_another_plays_the_single_swap_sound() {
    let (mut s, alice) = scene();
    console(&mut s, "give Alice minecraft:stick 5");
    click(&mut s, &alice, 5);
    console(&mut s, "give Alice minecraft:apple 2");
    alice.link.take();
    click(&mut s, &alice, 5);
    assert!(sounds(&alice).contains(&("minecraft:block.shelf.single_swap", SoundSource::Blocks)));
}
