mod common;
#[path = "common/screen.rs"]
mod screen;

use common::*;
use rspigot_core::events::{ClickInput, ClientEvent, Hand, PlayerInput};
use rspigot_core::plugins::{InventoryOrder, ItemSpec, Order, PlayerOrder};
use rspigot_domain::Rotation;
use screen::press;

const AIM: Rotation = Rotation::new(0.0, 0.0);
const HOTBAR_ZERO_MENU_SLOT: i16 = 36;
const CHEST_MENU_SLOT: i16 = 6;
const EAT_SOUND: &str = "minecraft:entity.generic.eat";
const DRINK_SOUND: &str = "minecraft:entity.generic.drink";
const IRON_EQUIP_SOUND: &str = "minecraft:item.armor.equip_iron";

fn give(s: &mut Scene, slot: i32, spec: ItemSpec) {
    let player = s.players[0].id;
    s.act(Order::Inventory {
        player,
        order: InventoryOrder::Set {
            slot,
            item: Some(spec),
        },
    });
}

fn heard(s: &Scene) -> Vec<(String, f32, f32)> {
    s.players[0]
        .link
        .take_raw()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::Sound {
                sound,
                volume,
                pitch,
                ..
            } => Some((sound.to_owned(), volume, pitch)),
            ClientEvent::NamedSound {
                sound,
                volume,
                pitch,
                ..
            } => Some((sound, volume, pitch)),
            _ => None,
        })
        .collect()
}

fn named<'a>(sounds: &'a [(String, f32, f32)], sound: &str) -> Vec<&'a (String, f32, f32)> {
    sounds.iter().filter(|(name, _, _)| name == sound).collect()
}

fn use_and_wait(s: &mut Scene, ticks: u32) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: AIM,
        },
    );
    s.tick(ticks);
}

fn hungry(s: &mut Scene) {
    let alice = s.players[0].clone();
    s.act(to(&alice, PlayerOrder::SetFoodLevel(10)));
}

fn click_slot(s: &mut Scene, slot: i16) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::ContainerClick(press(slot, 0, ClickInput::QuickMove)),
    );
    s.tick(1);
}

#[test]
fn eating_plays_the_eat_sound_every_four_ticks_once_a_fifth_of_the_use_has_passed() {
    let mut s = scene(&["Alice"]);
    s.tick(5);
    hungry(&mut s);
    give(&mut s, 0, ItemSpec::of("minecraft:apple", 2));
    heard(&s);
    use_and_wait(&mut s, 31);
    let sounds = heard(&s);
    let eating = named(&sounds, EAT_SOUND);
    assert_eq!(eating.len(), 6, "{sounds:?}");
    assert!(
        eating
            .iter()
            .all(|(_, volume, _)| *volume == 0.5 || *volume == 1.0)
    );
    assert!(
        eating
            .iter()
            .all(|(_, _, pitch)| (0.4..=1.6).contains(pitch))
    );
}

#[test]
fn drinking_plays_the_drink_sound_at_half_volume_while_in_use() {
    let mut s = scene(&["Alice"]);
    s.tick(5);
    give(&mut s, 0, ItemSpec::of("minecraft:potion", 1));
    heard(&s);
    use_and_wait(&mut s, 31);
    let sounds = heard(&s);
    let drinking = named(&sounds, DRINK_SOUND);
    assert_eq!(drinking.len(), 6, "{sounds:?}");
    assert!(drinking.iter().all(|(_, volume, _)| *volume == 0.5));
    assert!(
        drinking
            .iter()
            .all(|(_, _, pitch)| (0.9..=1.0).contains(pitch))
    );
}

#[test]
fn an_item_that_is_not_used_makes_no_use_sound() {
    let mut s = scene(&["Alice"]);
    s.tick(5);
    give(&mut s, 0, ItemSpec::of("minecraft:apple", 2));
    heard(&s);
    s.tick(20);
    assert!(named(&heard(&s), EAT_SOUND).is_empty());
}

#[test]
fn moving_armor_into_its_slot_with_a_click_plays_its_equip_sound() {
    let mut s = scene(&["Alice"]);
    s.tick(5);
    give(&mut s, 0, ItemSpec::of("minecraft:iron_chestplate", 1));
    heard(&s);
    click_slot(&mut s, HOTBAR_ZERO_MENU_SLOT);
    let sounds = heard(&s);
    assert_eq!(named(&sounds, IRON_EQUIP_SOUND).len(), 1, "{sounds:?}");
}

#[test]
fn taking_armor_off_with_a_click_plays_no_equip_sound() {
    let mut s = scene(&["Alice"]);
    s.tick(5);
    give(&mut s, 38, ItemSpec::of("minecraft:iron_chestplate", 1));
    heard(&s);
    click_slot(&mut s, CHEST_MENU_SLOT);
    assert!(named(&heard(&s), IRON_EQUIP_SOUND).is_empty());
}

#[test]
fn moving_a_stone_with_a_click_plays_no_equip_sound() {
    let mut s = scene(&["Alice"]);
    s.tick(5);
    give(&mut s, 0, ItemSpec::of("minecraft:stone", 1));
    heard(&s);
    click_slot(&mut s, HOTBAR_ZERO_MENU_SLOT);
    assert!(heard(&s).iter().all(|(name, _, _)| !name.contains("equip")));
}
