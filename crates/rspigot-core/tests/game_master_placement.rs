#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;

use std::sync::atomic::{AtomicI32, Ordering};

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::{Direction, Hand, PlayerInput};
use rspigot_domain::{BlockPos, Vec3};

static SEQUENCE: AtomicI32 = AtomicI32::new(1);

const FLOOR: BlockPos = BlockPos::new(5, 63, 5);
const TARGET: BlockPos = BlockPos::new(5, 64, 5);

fn start(operator: bool, mode: &str) -> (Scene, Player) {
    let mut s = scene_of(Cells::default(), 7, 0);
    let alice = s.players[0].clone();
    if operator {
        console(&mut s, "op Alice");
    }
    console(&mut s, &format!("gamemode {mode} Alice"));
    alice.link.take();
    (s, alice)
}

fn place(s: &mut Scene, alice: &Player, item: &str) {
    console(s, "clear Alice");
    console(s, &format!("give Alice {item} 1"));
    send_input(
        &mut s.server,
        alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos: FLOOR,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 1.0, 0.5),
            inside_block: false,
            sequence: SEQUENCE.fetch_add(1, Ordering::Relaxed),
        },
    );
    s.tick(2);
}

const KINDS: [(&str, BlockKind); 6] = [
    ("command_block", BlockKind::CommandBlock),
    ("chain_command_block", BlockKind::ChainCommandBlock),
    ("repeating_command_block", BlockKind::RepeatingCommandBlock),
    ("structure_block", BlockKind::StructureBlock),
    ("jigsaw", BlockKind::Jigsaw),
    ("test_block", BlockKind::TestBlock),
];

#[test]
fn a_player_without_operator_rights_cannot_place_game_master_blocks() {
    for (item, _) in KINDS {
        let (mut s, alice) = start(false, "creative");
        place(&mut s, &alice, item);
        assert_eq!(kind_at(&s, TARGET), Some(BlockKind::Air), "{item}");
    }
}

#[test]
fn an_operator_outside_creative_mode_cannot_place_game_master_blocks() {
    for (item, _) in KINDS {
        let (mut s, alice) = start(true, "survival");
        place(&mut s, &alice, item);
        assert_eq!(kind_at(&s, TARGET), Some(BlockKind::Air), "{item}");
    }
}

#[test]
fn a_creative_operator_places_game_master_blocks() {
    for (item, kind) in KINDS {
        let (mut s, alice) = start(true, "creative");
        place(&mut s, &alice, item);
        assert_eq!(kind_at(&s, TARGET), Some(kind), "{item}");
    }
}

#[test]
fn a_player_without_rights_still_places_ordinary_blocks() {
    let (mut s, alice) = start(false, "creative");
    place(&mut s, &alice, "stone");
    assert_eq!(kind_at(&s, TARGET), Some(BlockKind::Stone));
}
