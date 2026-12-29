mod common;

use common::*;
use rspigot_core::events::{ClientEvent, PlayerInput};
use rspigot_core::plugins::{
    Answer, EventKind, HandlerSpec, InventoryOrder, ItemSpec, Order, Question,
};
use rspigot_domain::item::ItemStack;
use rspigot_items::ItemKind;

const HELD_SLOT: i32 = 0;
const HELD_MENU_SLOT: i16 = 36;
const EMPTY_MENU_SLOT: i16 = 37;
const OUTSIDE_SLOTS: [i16; 5] = [-999, -1, 0, 46, i16::MAX];
const EDGE_SLOTS: [i16; 3] = [1, 5, 45];

fn holding_diamonds(handlers: Vec<HandlerSpec>) -> Scene {
    let mut s = scene_with(&["Alice"], handlers);
    let player = s.players[0].id;
    s.act(Order::Inventory {
        player,
        order: InventoryOrder::Set {
            slot: HELD_SLOT,
            item: Some(ItemSpec::of("minecraft:diamond", 3)),
        },
    });
    s.tick(2);
    s.players[0].link.take();
    s
}

fn refuse(s: &mut Scene, slot: i16) -> Vec<ClientEvent> {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::CreativeSlotRefused { slot },
    );
    alice.link.take()
}

fn corrections(events: &[ClientEvent]) -> Vec<(i16, Option<ItemStack>)> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::InventorySlot { slot, stack, .. } => Some((*slot, stack.clone())),
            _ => None,
        })
        .collect()
}

fn slots(s: &mut Scene) -> Vec<Option<ItemSpec>> {
    let player = s.players[0].id;
    let Answer::Inventory(inventory) = s.ask(Question::Inventory(player)) else {
        panic!("expected the inventory");
    };
    inventory.slots
}

#[test]
fn mv_19_a_refused_creative_slot_is_sent_back() {
    let mut s = holding_diamonds(Vec::new());
    let before = slots(&mut s);

    let events = refuse(&mut s, HELD_MENU_SLOT);

    let sent: Vec<(i16, Option<(_, u8)>)> = corrections(&events)
        .into_iter()
        .map(|(slot, stack)| (slot, stack.map(|stack| (stack.item, stack.count.get()))))
        .collect();
    assert_eq!(
        sent,
        vec![(HELD_MENU_SLOT, Some((ItemKind::Diamond.id(), 3)))]
    );
    assert_eq!(slots(&mut s), before);
}

#[test]
fn mv_19_a_refused_empty_slot_is_sent_back_empty() {
    let mut s = holding_diamonds(Vec::new());
    let before = slots(&mut s);

    let events = refuse(&mut s, EMPTY_MENU_SLOT);

    assert_eq!(corrections(&events), vec![(EMPTY_MENU_SLOT, None)]);
    assert_eq!(slots(&mut s), before);
}

#[test]
fn a_refused_slot_at_the_edges_of_the_inventory_is_sent_back() {
    let mut s = holding_diamonds(Vec::new());
    let before = slots(&mut s);

    for slot in EDGE_SLOTS {
        let events = refuse(&mut s, slot);
        assert_eq!(corrections(&events), vec![(slot, None)], "slot {slot}");
    }
    assert_eq!(slots(&mut s), before);
}

#[test]
fn a_refused_slot_outside_the_inventory_sends_nothing() {
    let mut s = holding_diamonds(Vec::new());
    let before = slots(&mut s);

    for slot in OUTSIDE_SLOTS {
        let events = refuse(&mut s, slot);
        assert!(events.is_empty(), "slot {slot}: {events:?}");
    }
    assert_eq!(slots(&mut s), before);
}

#[test]
fn a_refused_slot_raises_no_plugin_event() {
    let mut s = holding_diamonds(vec![observe(1, EventKind::InventoryCreative)]);

    refuse(&mut s, HELD_MENU_SLOT);
    s.tick(2);

    assert!(asked_for(&s.plugin, EventKind::InventoryCreative).is_empty());
    assert!(settled_for(&s.plugin, EventKind::InventoryCreative).is_empty());
}
