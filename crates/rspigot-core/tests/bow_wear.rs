mod common;

use common::*;
use rspigot_core::events::{
    ClientEvent, DigAction, Direction, EntityStatus, Hand, Inbound, PlayerInput,
};
use rspigot_core::plugins::{Answer, EventKind, InventoryOrder, ItemSpec, Order, Question};
use rspigot_domain::{BlockPos, Rotation};
use rspigot_nbt::{Compound, Tag};

const AIM: Rotation = Rotation::new(0.0, 0.0);
const FULL_DRAW: u32 = 25;
const BOW_SLOT: i32 = 0;
const ARROW_SLOT: i32 = 9;
const BOW_DURABILITY: i32 = 384;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn bow_with(components: Compound, enchantments: &[(&str, i32)]) -> ItemSpec {
    let mut spec = ItemSpec::of("minecraft:bow", 1);
    spec.enchantments = enchantments
        .iter()
        .map(|(name, level)| ((*name).to_owned(), *level))
        .collect();
    let mut bytes = Vec::new();
    rspigot_nbt::write_network(&mut bytes, &Tag::Compound(components));
    spec.components = bytes;
    spec
}

fn archer(handlers: Vec<rspigot_core::plugins::HandlerSpec>, bow: ItemSpec, arrows: i32) -> Scene {
    let mut s = scene_with(&["Alice"], handlers);
    let player = s.players[0].id;
    for (slot, item) in [
        (BOW_SLOT, bow),
        (ARROW_SLOT, ItemSpec::of("minecraft:arrow", arrows)),
    ] {
        s.act(Order::Inventory {
            player,
            order: InventoryOrder::Set {
                slot,
                item: Some(item),
            },
        });
    }
    s.tick(25);
    s
}

fn loose(s: &mut Scene) {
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
    s.tick(FULL_DRAW);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Dig {
            action: DigAction::ReleaseUseItem,
            pos: BlockPos::new(0, 0, 0),
            face: Direction::Down,
            sequence: 0,
        },
    );
    s.tick(1);
}

fn bow_damage(s: &mut Scene) -> Option<i32> {
    let player = s.players[0].id;
    let Answer::Inventory(inventory) = s.ask(Question::Inventory(player)) else {
        panic!("expected the inventory");
    };
    let spec = inventory.slots[BOW_SLOT as usize].as_ref()?;
    let mut bytes = spec.components.as_slice();
    let components = rspigot_nbt::read_network_compound(&mut bytes)
        .ok()
        .flatten()
        .unwrap_or_default();
    Some(components.get_i32("minecraft:damage").unwrap_or(0))
}

fn damaged(amount: i32) -> Compound {
    Compound::new().with("minecraft:damage", amount)
}

#[test]
fn a_shot_costs_the_bow_one_durability() {
    let mut s = archer(Vec::new(), bow_with(Compound::new(), &[]), 4);
    loose(&mut s);
    assert_eq!(bow_damage(&mut s), Some(1));
}

#[test]
fn a_shot_that_does_not_draw_far_enough_costs_nothing() {
    let mut s = archer(Vec::new(), bow_with(Compound::new(), &[]), 4);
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
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Dig {
            action: DigAction::ReleaseUseItem,
            pos: BlockPos::new(0, 0, 0),
            face: Direction::Down,
            sequence: 0,
        },
    );
    assert_eq!(bow_damage(&mut s), Some(0));
}

#[test]
fn the_last_point_of_durability_breaks_the_bow_with_the_break_sound() {
    let mut s = archer(
        vec![observe(1, EventKind::PlayerItemBreak)],
        bow_with(damaged(BOW_DURABILITY - 1), &[]),
        4,
    );
    s.players[0].link.take();
    loose(&mut s);
    assert_eq!(bow_damage(&mut s), None);
    assert_eq!(settled_for(&s.plugin, EventKind::PlayerItemBreak).len(), 1);
    let broke = s.players[0].link.take().into_iter().any(|event| {
        matches!(
            event,
            ClientEvent::EntityStatus {
                status: EntityStatus::EquipmentBreak(_),
                ..
            }
        )
    });
    assert!(broke);
}

#[test]
fn creative_mode_costs_nothing() {
    let mut s = archer(Vec::new(), bow_with(Compound::new(), &[]), 4);
    console(&mut s, "gamemode creative Alice");
    loose(&mut s);
    assert_eq!(bow_damage(&mut s), Some(0));
}

#[test]
fn an_unbreakable_bow_costs_nothing() {
    let mut s = archer(
        Vec::new(),
        bow_with(
            Compound::new().with("minecraft:unbreakable", Compound::new()),
            &[],
        ),
        4,
    );
    loose(&mut s);
    assert_eq!(bow_damage(&mut s), Some(0));
}

#[test]
fn unbreaking_spares_most_shots_at_the_vanilla_odds() {
    let shots = 48;
    let mut s = archer(
        Vec::new(),
        bow_with(Compound::new(), &[("minecraft:unbreaking", 3)]),
        64,
    );
    for _ in 0..shots {
        loose(&mut s);
    }
    let worn = bow_damage(&mut s).expect("the bow survives");
    assert!(worn > 0 && worn < shots / 2, "{worn}");
}

#[test]
fn the_wear_goes_through_the_item_damage_event_and_a_cancel_prevents_it() {
    let mut s = archer(
        vec![deciding(1, EventKind::PlayerItemDamage)],
        bow_with(Compound::new(), &[]),
        4,
    );
    loose(&mut s);
    let asked = last_asked(&s.plugin, EventKind::PlayerItemDamage);
    rule_on(&mut s.server, 1, asked.id, true, None);
    assert_eq!(bow_damage(&mut s), Some(0));
}

#[test]
fn a_cancelled_shot_costs_nothing() {
    let mut s = archer(
        vec![deciding(1, EventKind::EntityShootBow)],
        bow_with(Compound::new(), &[]),
        4,
    );
    loose(&mut s);
    let asked = last_asked(&s.plugin, EventKind::EntityShootBow);
    rule_on(&mut s.server, 1, asked.id, true, None);
    assert_eq!(bow_damage(&mut s), Some(0));
}
