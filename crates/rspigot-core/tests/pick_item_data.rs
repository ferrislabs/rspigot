mod common;

use common::*;
use rspigot_core::events::{ClientEvent, PlayerInput};
use rspigot_core::plugins::{Answer, NpcSpec, Question};
use rspigot_domain::item::ItemStack;
use rspigot_domain::{BlockPos, EntityId, Vec3};

const CHEST: BlockPos = BlockPos::new(1, 64, 0);

fn console(s: &mut Scene, line: &str) {
    s.server
        .handle(rspigot_core::events::Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn setup(mode: &str, op: bool) -> Scene {
    let mut s = scene_with(&["Alice", "Bob"], Vec::new());
    stream_chunk_of(&mut s, CHEST);
    console(
        &mut s,
        "setblock 1 64 0 minecraft:chest{CustomName:'\"Boxy\"',Items:[{Slot:0b,id:\"minecraft:diamond\",count:1}]}",
    );
    if op {
        console(&mut s, "op Alice");
    }
    console(&mut s, &format!("gamemode {mode} Alice"));
    s.players[0].link.take();
    s
}

fn pick_block(s: &mut Scene, include_data: bool) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::PickBlock {
            pos: CHEST,
            include_data,
        },
    );
}

fn pick_entity(s: &mut Scene, entity: EntityId, include_data: bool) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::PickEntity {
            entity,
            include_data,
        },
    );
}

fn picked(s: &Scene) -> Option<ItemStack> {
    s.players[0]
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::InventorySlot { stack, .. } => stack,
            _ => None,
        })
        .next_back()
}

fn bare(stack: &ItemStack) -> bool {
    stack.components.is_empty()
}

#[test]
fn an_operator_in_creative_picks_a_chest_with_its_data() {
    let mut s = setup("creative", true);
    pick_block(&mut s, true);
    let stack = picked(&s).expect("a chest is given");
    assert!(stack.components.get("minecraft:custom_name").is_some());
    let container = stack
        .components
        .get_list("minecraft:container")
        .expect("the container component");
    assert_eq!(container.len(), 1);
    let data = stack
        .components
        .get_compound("minecraft:block_entity_data")
        .expect("the block entity data");
    assert_eq!(data.get_str("id"), Some("minecraft:chest"));
    for key in ["x", "y", "z", "Items", "CustomName"] {
        assert!(data.get(key).is_none(), "{key} must not be duplicated");
    }
}

#[test]
fn a_pick_without_include_data_gives_a_bare_chest() {
    let mut s = setup("creative", true);
    pick_block(&mut s, false);
    assert!(bare(&picked(&s).expect("a chest is given")));
}

#[test]
fn a_survival_player_never_gets_the_data_of_the_chest() {
    let mut s = setup("survival", true);
    console(&mut s, "give Alice minecraft:chest");
    s.players[0].link.take();
    pick_block(&mut s, true);
    let stack = picked(&s);
    assert!(stack.is_none_or(|stack| bare(&stack)));
}

#[test]
fn a_creative_player_who_is_not_operator_gets_a_bare_chest() {
    let mut s = setup("creative", false);
    pick_block(&mut s, true);
    assert!(bare(&picked(&s).expect("a chest is given")));
}

fn npc(s: &mut Scene) -> EntityId {
    let Answer::Npc(view) = s.ask(Question::CreateNpc(NpcSpec {
        key: "guide".to_owned(),
        name: "Guide".to_owned(),
        position: Vec3::new(1.5, 64.0, 0.5),
        rotation: None,
        skin: None,
        skin_layers: None,
    })) else {
        panic!("expected the created npc");
    };
    view.id
}

fn profile_messages(s: &Scene) -> Vec<String> {
    s.players[0]
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::SystemChat { message, .. } => Some(format!("{message:?}")),
            _ => None,
        })
        .filter(|text| text.contains("commands.fetchprofile.entity.success"))
        .collect()
}

#[test]
fn picking_an_npc_with_data_sends_the_fetched_profile() {
    let mut s = setup("creative", true);
    let target = npc(&mut s);
    s.players[0].link.take();
    pick_entity(&mut s, target, true);
    assert_eq!(profile_messages(&s).len(), 1);
}

#[test]
fn picking_another_player_with_data_sends_the_fetched_profile() {
    let mut s = setup("creative", true);
    let bob = s.server.player_entity_id(s.players[1].id).expect("bob");
    pick_entity(&mut s, bob, true);
    assert_eq!(profile_messages(&s).len(), 1);
}

#[test]
fn picking_a_player_without_data_or_rights_sends_no_profile() {
    let mut s = setup("creative", true);
    let bob = s.server.player_entity_id(s.players[1].id).expect("bob");
    pick_entity(&mut s, bob, false);
    assert!(profile_messages(&s).is_empty());
    let mut s = setup("creative", false);
    let bob = s.server.player_entity_id(s.players[1].id).expect("bob");
    pick_entity(&mut s, bob, true);
    assert!(profile_messages(&s).is_empty());
}
