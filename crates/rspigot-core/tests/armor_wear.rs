mod common;

use common::*;
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::plugins::{Answer, EventKind, InventoryOrder, ItemSpec, Order, Question};
use rspigot_nbt::{Compound, Tag};

const HELMET: i32 = 39;
const CHESTPLATE: i32 = 38;
const LEGGINGS: i32 = 37;
const BOOTS: i32 = 36;
const SLOTS: [(i32, &str); 4] = [
    (HELMET, "minecraft:iron_helmet"),
    (CHESTPLATE, "minecraft:iron_chestplate"),
    (LEGGINGS, "minecraft:iron_leggings"),
    (BOOTS, "minecraft:iron_boots"),
];

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn with_components(key: &str, components: Compound) -> ItemSpec {
    let mut spec = ItemSpec::of(key, 1);
    let mut bytes = Vec::new();
    rspigot_nbt::write_network(&mut bytes, &Tag::Compound(components));
    spec.components = bytes;
    spec
}

fn put(s: &mut Scene, slot: i32, item: ItemSpec) {
    let player = s.players[0].id;
    s.act(Order::Inventory {
        player,
        order: InventoryOrder::Set {
            slot,
            item: Some(item),
        },
    });
}

fn dressed(armor: &[(i32, &str)]) -> Scene {
    let mut s = scene_with(&["Alice"], Vec::new());
    for (slot, key) in armor {
        put(&mut s, *slot, ItemSpec::of(*key, 1));
    }
    s.tick(25);
    s
}

fn worn(s: &mut Scene, slot: i32) -> Option<i32> {
    let player = s.players[0].id;
    let Answer::Inventory(inventory) = s.ask(Question::Inventory(player)) else {
        panic!("expected the inventory");
    };
    let spec = inventory.slots[slot as usize].as_ref()?;
    let mut bytes = spec.components.as_slice();
    let components = rspigot_nbt::read_network_compound(&mut bytes)
        .ok()
        .flatten()
        .unwrap_or_default();
    Some(components.get_i32("minecraft:damage").unwrap_or(0))
}

fn wear_of(s: &mut Scene) -> [i32; 4] {
    SLOTS.map(|(slot, _)| worn(s, slot).unwrap_or(-1))
}

#[test]
fn a_mob_attack_wears_each_worn_piece_by_a_quarter_of_the_hit() {
    let mut s = dressed(&SLOTS);
    console(&mut s, "damage Alice 8 minecraft:mob_attack");
    assert_eq!(wear_of(&mut s), [2, 2, 2, 2]);
}

#[test]
fn a_small_hit_wears_each_piece_by_one() {
    let mut s = dressed(&SLOTS);
    console(&mut s, "damage Alice 1 minecraft:mob_attack");
    assert_eq!(wear_of(&mut s), [1, 1, 1, 1]);
}

#[test]
fn damage_that_bypasses_armor_wears_nothing() {
    let mut s = dressed(&SLOTS);
    console(&mut s, "damage Alice 8 minecraft:starve");
    assert_eq!(wear_of(&mut s), [0, 0, 0, 0]);
}

#[test]
fn a_falling_anvil_wears_the_helmet_on_top_of_the_armor() {
    let mut s = dressed(&SLOTS);
    console(&mut s, "damage Alice 8 minecraft:falling_anvil");
    assert_eq!(wear_of(&mut s), [3, 1, 1, 1]);
}

#[test]
fn a_cancelled_item_damage_event_keeps_the_armor_intact() {
    let mut s = scene_with(&["Alice"], vec![deciding(1, EventKind::PlayerItemDamage)]);
    put(
        &mut s,
        CHESTPLATE,
        ItemSpec::of("minecraft:iron_chestplate", 1),
    );
    s.tick(25);
    console(&mut s, "damage Alice 8 minecraft:mob_attack");
    let asked = last_asked(&s.plugin, EventKind::PlayerItemDamage);
    rule_on(&mut s.server, 1, asked.id, true, None);
    assert_eq!(worn(&mut s, CHESTPLATE), Some(0));
}

#[test]
fn unbreakable_armor_does_not_wear() {
    let mut s = scene_with(&["Alice"], Vec::new());
    put(
        &mut s,
        CHESTPLATE,
        with_components(
            "minecraft:iron_chestplate",
            Compound::new().with("minecraft:unbreakable", Compound::new()),
        ),
    );
    s.tick(25);
    console(&mut s, "damage Alice 8 minecraft:mob_attack");
    assert_eq!(worn(&mut s, CHESTPLATE), Some(0));
}

#[test]
fn netherite_armor_does_not_wear_from_fire() {
    let mut s = dressed(&[
        (CHESTPLATE, "minecraft:netherite_chestplate"),
        (LEGGINGS, "minecraft:iron_leggings"),
    ]);
    console(&mut s, "damage Alice 8 minecraft:lava");
    assert_eq!(worn(&mut s, CHESTPLATE), Some(0));
    assert_eq!(worn(&mut s, LEGGINGS), Some(2));
}

#[test]
fn an_elytra_is_not_worn_by_hits() {
    let mut s = dressed(&[(CHESTPLATE, "minecraft:elytra")]);
    console(&mut s, "damage Alice 8 minecraft:mob_attack");
    assert_eq!(worn(&mut s, CHESTPLATE), Some(0));
}

#[test]
fn a_mob_in_armor_does_not_wear_it_when_hit() {
    let mut s = scene_with(&["Alice"], Vec::new());
    s.tick(25);
    console(
        &mut s,
        "summon minecraft:husk 1.5 64 0.5 {equipment:{head:{id:\"minecraft:iron_helmet\",count:1}}}",
    );
    s.tick(2);
    s.players[0].link.take();
    console(
        &mut s,
        "damage @e[type=minecraft:husk,limit=1] 8 minecraft:mob_attack",
    );
    let equipment = s.players[0]
        .link
        .take()
        .into_iter()
        .filter(|event| matches!(event, ClientEvent::EntityEquipment { .. }))
        .count();
    assert_eq!(equipment, 0);
}
