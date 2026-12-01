#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;
#[path = "common/screen.rs"]
mod screen;

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::dimension_rules::{GameplayRules, register_gameplay_rules};
use rspigot_domain::bed::BedRule;
use rspigot_domain::{BlockPos, Identifier};
use screen::use_block;

const FOOT: BlockPos = BlockPos::new(8, 64, 8);
const HEAD: BlockPos = BlockPos::new(8, 64, 9);

fn rig(kind: BlockKind) -> Scene {
    register_gameplay_rules(
        &Identifier::minecraft("overworld"),
        GameplayRules {
            straw_bed_rule: BedRule::DESTROY_ON_USE,
            ..GameplayRules::default()
        },
    );
    let cells = Cells::default()
        .state(
            FOOT,
            kind,
            &[("part", "foot"), ("facing", "south"), ("occupied", "false")],
        )
        .state(
            HEAD,
            kind,
            &[("part", "head"), ("facing", "south"), ("occupied", "false")],
        );
    let mut s = scene_of(cells, 3, 0);
    stream_chunk_of(&mut s, FOOT);
    s
}

#[test]
fn a_straw_bed_rule_of_destroy_on_use_makes_the_straw_bed_explode() {
    let mut s = rig(BlockKind::StrawBed);
    let alice = s.players[0].clone();
    use_block(&mut s, &alice, FOOT);
    s.tick(2);
    assert_eq!(kind_at(&s, FOOT), Some(BlockKind::Air));
    assert_eq!(kind_at(&s, HEAD), Some(BlockKind::Air));
}

#[test]
fn the_same_type_keeps_the_ordinary_bed_rule_for_the_other_beds() {
    let mut s = rig(BlockKind::RedBed);
    let alice = s.players[0].clone();
    use_block(&mut s, &alice, FOOT);
    s.tick(2);
    assert_eq!(property_at(&s, HEAD, "occupied").as_deref(), Some("true"));
}
