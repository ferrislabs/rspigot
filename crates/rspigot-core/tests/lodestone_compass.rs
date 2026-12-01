mod common;

use common::*;
use rspigot_core::config::PluginSettings;
use rspigot_core::events::{ClientEvent, Direction, Hand, Inbound, PlayerInput};
use rspigot_core::plugins::{Answer, BlockOrder, InventoryOrder, ItemSpec, Order, Question};
use rspigot_domain::{BlockPos, Vec3};
use rspigot_nbt::{Compound, Tag};

const LODESTONE: BlockPos = BlockPos::new(2, 64, 2);
const FLOOR: BlockPos = BlockPos::new(2, 63, 2);
const LOCK_SOUND: &str = "minecraft:item.lodestone_compass.lock";
const TRACKER: &str = "minecraft:lodestone_tracker";

fn scene_of() -> Scene {
    let mut s = scene_on(
        server(PluginSettings::default()).with_rng_seed(9),
        &["Alice"],
        Vec::new(),
    );
    stream_chunk_of(&mut s, FLOOR);
    s.tick(2);
    s.server.handle(Inbound::Console(
        "setblock 2 64 2 minecraft:lodestone".to_owned(),
    ));
    s.server.deliver();
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn put(s: &mut Scene, slot: i32, item: ItemSpec) {
    let alice = s.players[0].clone();
    s.act(Order::Inventory {
        player: alice.id,
        order: InventoryOrder::Set {
            slot,
            item: Some(item),
        },
    });
}

fn slot(s: &mut Scene, slot: usize) -> Option<ItemSpec> {
    let Answer::Inventory(inventory) = s.ask(Question::Inventory(s.players[0].id)) else {
        panic!("expected Alice's inventory");
    };
    inventory.slots[slot].clone()
}

fn components_of(spec: &ItemSpec) -> Compound {
    let mut bytes = spec.components.as_slice();
    match rspigot_nbt::read_network(&mut bytes) {
        Ok(Some(Tag::Compound(components))) => components,
        _ => Compound::new(),
    }
}

fn tracker_of(spec: &ItemSpec) -> Option<Compound> {
    components_of(spec).get_compound(TRACKER).cloned()
}

fn use_on(s: &mut Scene, pos: BlockPos) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 1.0, 0.5),
            inside_block: false,
            sequence: 2,
        },
    );
    s.tick(2);
}

fn heard_lock(s: &Scene) -> bool {
    s.players[0]
        .link
        .take()
        .iter()
        .any(|event| matches!(event, ClientEvent::Sound { sound, .. } if *sound == LOCK_SOUND))
}

fn assert_locked_on(tracker: &Compound, x: i32, y: i32, z: i32) {
    let target = tracker.get_compound("target").expect("target");
    assert_eq!(target.get_str("dimension"), Some("minecraft:overworld"));
    assert_eq!(target.get_int_array("pos"), Some(&[x, y, z][..]));
    assert_eq!(tracker.get_bool("tracked"), Some(true));
}

fn break_lodestone(s: &mut Scene) {
    s.act(Order::Block {
        pos: LODESTONE,
        order: BlockOrder::Set("minecraft:air".to_owned()),
    });
}

#[test]
fn a_single_compass_used_on_a_lodestone_gets_the_tracker_and_plays_the_lock_sound() {
    let mut s = scene_of();
    put(&mut s, 0, ItemSpec::of("minecraft:compass", 1));
    s.players[0].link.take();
    use_on(&mut s, LODESTONE);
    let held = slot(&mut s, 0).unwrap();
    assert_eq!(held.key, "minecraft:compass");
    assert_eq!(held.count, 1);
    assert_locked_on(&tracker_of(&held).expect("tracker"), 2, 64, 2);
    assert!(heard_lock(&s));
}

#[test]
fn two_compasses_leave_one_plain_and_add_a_tracked_copy() {
    let mut s = scene_of();
    put(&mut s, 0, ItemSpec::of("minecraft:compass", 2));
    use_on(&mut s, LODESTONE);
    let held = slot(&mut s, 0).unwrap();
    assert_eq!(held.count, 1);
    assert!(tracker_of(&held).is_none());
    let tracked = (1..36)
        .filter_map(|index| slot(&mut s, index))
        .find(|spec| spec.key == "minecraft:compass")
        .expect("a tracked compass");
    assert_locked_on(&tracker_of(&tracked).expect("tracker"), 2, 64, 2);
}

#[test]
fn a_creative_player_keeps_the_held_compass_and_receives_a_tracked_copy() {
    let mut s = scene_of();
    console(&mut s, "gamemode creative Alice");
    put(&mut s, 0, ItemSpec::of("minecraft:compass", 1));
    use_on(&mut s, LODESTONE);
    let held = slot(&mut s, 0).unwrap();
    assert!(tracker_of(&held).is_none());
    let tracked = (1..36)
        .filter_map(|index| slot(&mut s, index))
        .find(|spec| spec.key == "minecraft:compass")
        .expect("a tracked compass");
    assert_locked_on(&tracker_of(&tracked).expect("tracker"), 2, 64, 2);
}

#[test]
fn a_compass_used_on_another_block_is_left_alone() {
    let mut s = scene_of();
    put(&mut s, 0, ItemSpec::of("minecraft:compass", 1));
    use_on(&mut s, FLOOR);
    assert!(tracker_of(&slot(&mut s, 0).unwrap()).is_none());
}

#[test]
fn breaking_the_lodestone_clears_the_target_and_resyncs_the_slot() {
    let mut s = scene_of();
    put(&mut s, 0, ItemSpec::of("minecraft:compass", 1));
    use_on(&mut s, LODESTONE);
    s.tick(2);
    s.players[0].link.take();
    break_lodestone(&mut s);
    s.tick(2);
    let events = s.players[0].link.take();
    let tracker = tracker_of(&slot(&mut s, 0).unwrap()).expect("tracker");
    assert!(tracker.get_compound("target").is_none());
    assert_eq!(tracker.get_bool("tracked"), Some(true));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ClientEvent::InventorySlot { .. }))
    );
}

#[test]
fn a_target_in_another_dimension_stays_after_the_lodestone_is_gone() {
    let mut s = scene_of();
    console(
        &mut s,
        "give Alice minecraft:compass[minecraft:lodestone_tracker={target:{dimension:\"minecraft:the_nether\",pos:[I;2,64,2]},tracked:1b}]",
    );
    break_lodestone(&mut s);
    s.tick(2);
    let tracked = (0..36)
        .filter_map(|index| slot(&mut s, index))
        .find(|spec| spec.key == "minecraft:compass")
        .expect("the compass");
    let tracker = tracker_of(&tracked).expect("tracker");
    assert_eq!(
        tracker.get_compound("target").unwrap().get_str("dimension"),
        Some("minecraft:the_nether")
    );
}

#[test]
fn a_target_in_an_unloaded_chunk_stays() {
    let mut s = scene_of();
    console(
        &mut s,
        "give Alice minecraft:compass[minecraft:lodestone_tracker={target:{dimension:\"minecraft:overworld\",pos:[I;4000,64,4000]},tracked:1b}]",
    );
    s.tick(2);
    let tracked = (0..36)
        .filter_map(|index| slot(&mut s, index))
        .find(|spec| spec.key == "minecraft:compass")
        .expect("the compass");
    assert_locked_on(&tracker_of(&tracked).expect("tracker"), 4000, 64, 4000);
}
