#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::{ClientEvent, DigAction, Direction, Hand, PlayerInput};
use rspigot_core::plugins::{Answer, Question};
use rspigot_domain::attribute::value;
use rspigot_domain::{BlockPos, EntityId, Vec3};
use rspigot_entities::EntityKind as Kind;

const BLOCK_RANGE: &str = "minecraft:block_interaction_range";
const ENTITY_RANGE: &str = "minecraft:entity_interaction_range";

fn survival(cells: Cells, eye_x: f64) -> (Scene, Player) {
    let mut s = scene_of(cells, 7, 0);
    let alice = s.players[0].clone();
    console(&mut s, "gamemode survival Alice");
    console(&mut s, &format!("tp Alice {eye_x} 64 8.5"));
    s.tick(3);
    alice.link.take();
    (s, alice)
}

fn target(x: i32) -> BlockPos {
    BlockPos::new(x, 65, 8)
}

fn cells_at(x: i32) -> Cells {
    Cells::default().block(target(x), BlockKind::Stone)
}

fn use_stone_on(s: &mut Scene, alice: &Player, at: BlockPos) {
    console(s, "clear Alice");
    console(s, "give Alice stone 1");
    send_input(
        &mut s.server,
        alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos: at,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 1.0, 0.5),
            inside_block: false,
            sequence: 1,
        },
    );
    s.tick(2);
}

fn placed(s: &Scene, at: BlockPos) -> bool {
    kind_at(s, BlockPos::new(at.x, at.y + 1, at.z)) == Some(BlockKind::Stone)
}

fn attributes_sent(alice: &Player) -> Vec<rspigot_domain::effect::AttributeState> {
    alice
        .link
        .take_raw()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::Attributes { attributes, .. } => Some(attributes),
            _ => None,
        })
        .flatten()
        .collect()
}

fn last_value(states: &[rspigot_domain::effect::AttributeState], name: &str) -> Option<f64> {
    states
        .iter()
        .filter(|state| state.attribute == name)
        .map(value)
        .next_back()
}

#[test]
fn survival_block_use_is_accepted_at_5_4_from_the_eyes() {
    let (mut s, alice) = survival(cells_at(14), 8.6);
    use_stone_on(&mut s, &alice, target(14));
    assert!(placed(&s, target(14)));
}

#[test]
fn survival_block_use_is_refused_at_5_6_from_the_eyes() {
    let (mut s, alice) = survival(cells_at(14), 8.4);
    use_stone_on(&mut s, &alice, target(14));
    assert!(!placed(&s, target(14)));
}

#[test]
fn creative_block_break_follows_the_creative_range_of_6() {
    let (mut s, alice) = survival(cells_at(14), 8.1);
    console(&mut s, "gamemode creative Alice");
    s.tick(2);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Dig {
            action: DigAction::Start,
            pos: target(14),
            face: Direction::Up,
            sequence: 2,
        },
    );
    s.tick(2);
    assert_eq!(kind_at(&s, target(14)), Some(BlockKind::Air));
}

#[test]
fn creative_block_break_is_refused_beyond_the_creative_range() {
    let (mut s, alice) = survival(cells_at(14), 7.9);
    console(&mut s, "gamemode creative Alice");
    s.tick(2);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Dig {
            action: DigAction::Start,
            pos: target(14),
            face: Direction::Up,
            sequence: 2,
        },
    );
    s.tick(2);
    assert_eq!(kind_at(&s, target(14)), Some(BlockKind::Stone));
}

#[test]
fn a_block_interaction_range_base_of_10_accepts_a_block_at_10_5() {
    let (mut s, alice) = survival(cells_at(19), 8.5);
    use_stone_on(&mut s, &alice, target(19));
    assert!(!placed(&s, target(19)));
    console(
        &mut s,
        "attribute Alice minecraft:block_interaction_range base set 10",
    );
    use_stone_on(&mut s, &alice, target(19));
    assert!(placed(&s, target(19)));
}

#[test]
fn creative_mode_adds_range_modifiers_and_survival_removes_them() {
    let (mut s, alice) = survival(Cells::default(), 8.5);
    console(&mut s, "gamemode creative Alice");
    s.tick(2);
    let states = attributes_sent(&alice);
    assert_eq!(last_value(&states, BLOCK_RANGE), Some(5.0));
    assert_eq!(last_value(&states, ENTITY_RANGE), Some(5.0));
    let block = states
        .iter()
        .find(|state| state.attribute == BLOCK_RANGE)
        .expect("block range");
    assert_eq!(
        block.modifiers[0].id.as_ref(),
        "minecraft:creative_mode_block_range"
    );
    let entity = states
        .iter()
        .find(|state| state.attribute == ENTITY_RANGE)
        .expect("entity range");
    assert_eq!(
        entity.modifiers[0].id.as_ref(),
        "minecraft:creative_mode_entity_range"
    );
    console(&mut s, "gamemode survival Alice");
    s.tick(2);
    let states = attributes_sent(&alice);
    assert_eq!(last_value(&states, BLOCK_RANGE), Some(4.5));
    assert_eq!(last_value(&states, ENTITY_RANGE), Some(3.0));
}

fn cow_at_8_5(s: &mut Scene) -> EntityId {
    console(s, "summon minecraft:cow 9.45 64 0.5 {NoAI:1b}");
    s.server.entities_of(Kind::Cow)[0].id
}

fn ranged() -> (Scene, Player) {
    let mut s = scene_of(Cells::default(), 7, 0);
    let alice = s.players[0].clone();
    console(&mut s, "gamemode survival Alice");
    console(&mut s, "tp Alice 0.5 64 0.5");
    s.tick(30);
    alice.link.take();
    (s, alice)
}

fn health_of(s: &mut Scene, id: EntityId) -> f32 {
    match s.ask(Question::Entity(id)) {
        Answer::Entity(details) => details.health.unwrap_or(0.0),
        other => panic!("expected the entity, got {other:?}"),
    }
}

fn first_item(s: &mut Scene) -> Option<String> {
    let alice = s.players[0].clone();
    match s.ask(Question::Inventory(alice.id)) {
        Answer::Inventory(inventory) => inventory
            .slots
            .into_iter()
            .flatten()
            .next()
            .map(|spec| spec.key),
        other => panic!("expected the inventory, got {other:?}"),
    }
}

fn milk(s: &mut Scene, alice: &Player, cow: EntityId) -> bool {
    console(s, "clear Alice");
    console(s, "give Alice bucket 1");
    send_input(&mut s.server, alice, PlayerInput::HeldSlot(0));
    s.tick(2);
    send_input(
        &mut s.server,
        alice,
        PlayerInput::Interact {
            target: cow,
            hand: Hand::Main,
            sneaking: false,
            location: Vec3::new(0.0, 0.5, 0.0),
        },
    );
    s.tick(2);
    first_item(s).as_deref() == Some("minecraft:milk_bucket")
}

#[test]
fn an_entity_interaction_range_base_of_6_accepts_interaction_at_8_5() {
    let (mut s, alice) = ranged();
    let cow = cow_at_8_5(&mut s);
    assert!(!milk(&mut s, &alice, cow));
    console(
        &mut s,
        "attribute Alice minecraft:entity_interaction_range base set 6",
    );
    assert!(milk(&mut s, &alice, cow));
}

fn hit(s: &mut Scene, alice: &Player, cow: EntityId) -> bool {
    let before = health_of(s, cow);
    send_input(&mut s.server, alice, PlayerInput::Attack(cow));
    health_of(s, cow) < before
}

#[test]
fn an_entity_interaction_range_base_of_6_accepts_an_attack_at_8_5() {
    let (mut s, alice) = ranged();
    let cow = cow_at_8_5(&mut s);
    assert!(!hit(&mut s, &alice, cow));
    console(
        &mut s,
        "attribute Alice minecraft:entity_interaction_range base set 6",
    );
    s.tick(25);
    assert!(hit(&mut s, &alice, cow));
}

fn trading(s: &mut Scene, alice: &Player) -> EntityId {
    console(
        s,
        "summon minecraft:villager 2.5 64 0.5 {NoAI:1b,VillagerData:{profession:\"minecraft:armorer\",level:1,type:\"minecraft:plains\"}}",
    );
    let villager = s.server.entities_of(Kind::Villager)[0].id;
    send_input(
        &mut s.server,
        alice,
        PlayerInput::Interact {
            target: villager,
            hand: Hand::Main,
            sneaking: false,
            location: Vec3::new(0.0, 0.5, 0.0),
        },
    );
    s.tick(2);
    villager
}

fn closed_after_leaving(base: Option<f64>) -> bool {
    let (mut s, alice) = ranged();
    if let Some(base) = base {
        console(
            &mut s,
            &format!("attribute Alice minecraft:entity_interaction_range base set {base}"),
        );
    }
    trading(&mut s, &alice);
    alice.link.take();
    console(&mut s, "tp Alice -6.45 64 0.5");
    s.tick(5);
    alice
        .link
        .take_raw()
        .iter()
        .any(|event| matches!(event, ClientEvent::ContainerClose(_)))
}

#[test]
fn a_trade_menu_stays_open_inside_the_range_from_attributes() {
    assert!(closed_after_leaving(None));
    assert!(!closed_after_leaving(Some(6.0)));
}
