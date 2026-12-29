mod common;

use common::*;
use rspigot_core::events::{ClientEvent, DigAction, Direction, Hand, PlayerInput};
use rspigot_core::plugins::{Answer, InventoryOrder, ItemSpec, Order, PlayerOrder, Question};
use rspigot_domain::{BlockPos, Rotation};

const BOW_SLOT: i32 = 0;
const ARROW_SLOT: i32 = 9;
const ARROWS: i32 = 4;
const FULL_DRAW: u32 = 25;
const PART_OF_A_MEAL: u32 = 10;
const LONGER_THAN_A_MEAL: u32 = 40;
const FOOD_LEVEL: i32 = 10;

fn holding(items: &[(i32, ItemSpec)]) -> Scene {
    let mut s = scene(&["Alice"]);
    let player = s.players[0].id;
    for (slot, item) in items {
        s.act(Order::Inventory {
            player,
            order: InventoryOrder::Set {
                slot: *slot,
                item: Some(item.clone()),
            },
        });
    }
    s.tick(25);
    s.players[0].link.take();
    s
}

fn archer() -> Scene {
    holding(&[
        (BOW_SLOT, ItemSpec::of("minecraft:bow", 1)),
        (ARROW_SLOT, ItemSpec::of("minecraft:arrow", ARROWS)),
    ])
}

fn send(s: &mut Scene, input: PlayerInput) {
    let alice = s.players[0].clone();
    send_input(&mut s.server, &alice, input);
}

fn use_held(s: &mut Scene) {
    send(
        s,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: Rotation::new(0.0, 0.0),
        },
    );
}

fn end_use(s: &mut Scene, action: DigAction) {
    send(
        s,
        PlayerInput::Dig {
            action,
            pos: BlockPos::new(0, 0, 0),
            face: Direction::Down,
            sequence: 0,
        },
    );
}

fn slots(s: &mut Scene) -> Vec<Option<ItemSpec>> {
    let player = s.players[0].id;
    let Answer::Inventory(inventory) = s.ask(Question::Inventory(player)) else {
        panic!("expected the inventory");
    };
    inventory.slots
}

fn food(s: &mut Scene) -> i32 {
    let Answer::Player(state) = s.ask(Question::Player(s.players[0].id)) else {
        panic!("expected Alice");
    };
    state.food
}

#[test]
fn mv_41_cancelling_a_bow_draw_shoots_nothing() {
    let mut s = archer();
    let before = slots(&mut s);
    use_held(&mut s);
    s.tick(FULL_DRAW);

    end_use(&mut s, DigAction::CancelUseItem);
    s.tick(1);
    end_use(&mut s, DigAction::ReleaseUseItem);
    s.tick(1);

    assert!(s.server.arrows().is_empty());
    assert_eq!(slots(&mut s), before);
}

#[test]
fn mv_41_cancelling_food_eats_nothing() {
    let mut s = holding(&[(0, ItemSpec::of("minecraft:bread", 1))]);
    let alice = s.players[0].clone();
    s.act(to(&alice, PlayerOrder::SetFoodLevel(FOOD_LEVEL)));
    let before = slots(&mut s);
    use_held(&mut s);
    s.tick(PART_OF_A_MEAL);

    end_use(&mut s, DigAction::CancelUseItem);
    s.tick(LONGER_THAN_A_MEAL);

    assert_eq!(slots(&mut s), before);
    assert_eq!(food(&mut s), FOOD_LEVEL);
}

#[test]
fn cancel_without_a_use_does_nothing() {
    let mut s = archer();
    let before = slots(&mut s);

    end_use(&mut s, DigAction::CancelUseItem);

    let sent = s.players[0].link.take();
    assert!(
        !sent.iter().any(|event| matches!(
            event,
            ClientEvent::InventoryContent { .. }
                | ClientEvent::InventorySlot { .. }
                | ClientEvent::EntityMetadata { .. }
                | ClientEvent::Sound { .. }
        )),
        "{sent:?}"
    );
    assert!(s.server.arrows().is_empty());
    assert_eq!(slots(&mut s), before);
}
