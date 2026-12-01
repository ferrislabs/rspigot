#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::plugins::{BlockOrder, Order};
use rspigot_domain::BlockPos;

const SPOT: BlockPos = BlockPos::new(4, 66, 4);

fn scene(cells: Cells) -> Scene {
    scene_of(cells, 7, 0)
}

fn set(s: &mut Scene, pos: BlockPos, kind: &str) {
    s.act(Order::Block {
        pos,
        order: BlockOrder::SetWith {
            kind: kind.to_owned(),
            properties: Vec::new(),
        },
    });
}

fn remove(s: &mut Scene, pos: BlockPos) {
    set(s, pos, "minecraft:air");
}

fn below(pos: BlockPos) -> BlockPos {
    pos.offset(0, -1, 0)
}

fn above(pos: BlockPos) -> BlockPos {
    pos.offset(0, 1, 0)
}

fn pond(cells: Cells, floor: BlockKind) -> Cells {
    let mut cells = cells.block(below(SPOT), floor);
    for y in 0..4 {
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            cells = cells.block(SPOT.offset(dx, y, dz), BlockKind::Water);
        }
    }
    cells
}

#[test]
fn kelp_is_destroyed_one_tick_after_its_support_is_removed() {
    let cells = pond(Cells::default(), BlockKind::Stone).block(SPOT, BlockKind::Kelp);
    let mut s = scene(cells);
    s.tick(2);
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Kelp));
    remove(&mut s, below(SPOT));
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Kelp));
    s.tick(2);
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Water));
}

#[test]
fn a_kelp_body_survives_on_a_kelp_head_below_it_and_goes_with_the_stem() {
    let cells = pond(Cells::default(), BlockKind::Stone)
        .block(SPOT, BlockKind::KelpPlant)
        .block(above(SPOT), BlockKind::Kelp);
    let mut s = scene(cells);
    s.tick(2);
    assert_eq!(kind_at(&s, above(SPOT)), Some(BlockKind::Kelp));
    remove(&mut s, below(SPOT));
    s.tick(4);
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Water));
}

#[test]
fn weeping_vines_twisting_vines_and_cave_vines_are_destroyed_after_the_deferred_tick() {
    let weeping = SPOT.offset(0, 0, 0);
    let twisting = SPOT.offset(4, 0, 0);
    let cave = SPOT.offset(0, 0, 4);
    let cells = Cells::default()
        .block(above(weeping), BlockKind::Netherrack)
        .block(weeping, BlockKind::WeepingVines)
        .block(below(twisting), BlockKind::Netherrack)
        .block(twisting, BlockKind::TwistingVines)
        .block(above(cave), BlockKind::Stone)
        .block(cave, BlockKind::CaveVines);
    let mut s = scene(cells);
    s.tick(2);
    assert_eq!(kind_at(&s, weeping), Some(BlockKind::WeepingVines));
    assert_eq!(kind_at(&s, twisting), Some(BlockKind::TwistingVines));
    assert_eq!(kind_at(&s, cave), Some(BlockKind::CaveVines));
    remove(&mut s, above(weeping));
    remove(&mut s, below(twisting));
    remove(&mut s, above(cave));
    assert_eq!(kind_at(&s, weeping), Some(BlockKind::WeepingVines));
    s.tick(2);
    assert_eq!(kind_at(&s, weeping), Some(BlockKind::Air));
    assert_eq!(kind_at(&s, twisting), Some(BlockKind::Air));
    assert_eq!(kind_at(&s, cave), Some(BlockKind::Air));
}

#[test]
fn a_lily_pad_is_destroyed_at_once_when_the_water_under_it_goes() {
    let cells = Cells::default()
        .block(below(SPOT), BlockKind::Water)
        .block(SPOT, BlockKind::LilyPad);
    let mut s = scene(cells);
    s.tick(2);
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::LilyPad));
    remove(&mut s, below(SPOT));
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Air));
}

#[test]
fn a_chorus_flower_dies_after_the_deferred_tick_when_the_end_stone_goes() {
    let cells = Cells::default()
        .block(below(SPOT), BlockKind::EndStone)
        .block(SPOT, BlockKind::ChorusFlower);
    let mut s = scene(cells);
    s.tick(2);
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::ChorusFlower));
    remove(&mut s, below(SPOT));
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::ChorusFlower));
    s.tick(2);
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Air));
}

#[test]
fn a_chorus_plant_stem_falls_with_its_base() {
    let cells = Cells::default()
        .block(below(SPOT), BlockKind::EndStone)
        .block(SPOT, BlockKind::ChorusPlant)
        .block(above(SPOT), BlockKind::ChorusFlower);
    let mut s = scene(cells);
    s.tick(2);
    remove(&mut s, below(SPOT));
    s.tick(4);
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Air));
}

#[test]
fn hanging_roots_go_at_once_and_pale_hanging_moss_after_the_deferred_tick() {
    let roots = SPOT;
    let moss = SPOT.offset(3, 0, 0);
    let cells = Cells::default()
        .block(above(roots), BlockKind::Stone)
        .block(roots, BlockKind::HangingRoots)
        .block(above(moss), BlockKind::Stone)
        .block(moss, BlockKind::PaleHangingMoss);
    let mut s = scene(cells);
    s.tick(2);
    remove(&mut s, above(roots));
    remove(&mut s, above(moss));
    assert_eq!(kind_at(&s, roots), Some(BlockKind::Air));
    assert_eq!(kind_at(&s, moss), Some(BlockKind::PaleHangingMoss));
    s.tick(2);
    assert_eq!(kind_at(&s, moss), Some(BlockKind::Air));
}

#[test]
fn hooks_shelf_mushrooms_buttons_and_levers_break_when_their_support_is_removed() {
    let support = |dx: i32| SPOT.offset(dx * 2, 0, 1);
    let mut cells = Cells::default();
    for dx in 0..4 {
        cells = cells.block(support(dx), BlockKind::Stone);
    }
    cells = cells
        .state(
            SPOT,
            BlockKind::TripwireHook,
            &[("facing", "north"), ("attached", "false")],
        )
        .state(
            SPOT.offset(2, 0, 0),
            BlockKind::ShelfMushroom,
            &[("facing", "north")],
        )
        .state(
            SPOT.offset(4, 0, 0),
            BlockKind::StoneButton,
            &[("face", "wall"), ("facing", "north")],
        )
        .state(
            SPOT.offset(6, 0, 0),
            BlockKind::Lever,
            &[("face", "wall"), ("facing", "north")],
        );
    let mut s = scene(cells);
    s.tick(2);
    for dx in 0..4 {
        assert_ne!(kind_at(&s, SPOT.offset(dx * 2, 0, 0)), Some(BlockKind::Air));
        remove(&mut s, support(dx));
    }
    for dx in 0..4 {
        assert_eq!(kind_at(&s, SPOT.offset(dx * 2, 0, 0)), Some(BlockKind::Air));
    }
}

#[test]
fn a_ceiling_button_breaks_when_the_block_above_goes() {
    let cells = Cells::default().block(above(SPOT), BlockKind::Stone).state(
        SPOT,
        BlockKind::StoneButton,
        &[("face", "ceiling"), ("facing", "north")],
    );
    let mut s = scene(cells);
    s.tick(2);
    remove(&mut s, above(SPOT));
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Air));
}

#[test]
fn glow_lichen_loses_one_face_then_breaks_with_the_last() {
    let cells = Cells::default()
        .block(SPOT.offset(0, 0, -1), BlockKind::Stone)
        .block(below(SPOT), BlockKind::Stone)
        .state(
            SPOT,
            BlockKind::GlowLichen,
            &[("north", "true"), ("down", "true")],
        );
    let mut s = scene(cells);
    s.tick(2);
    remove(&mut s, SPOT.offset(0, 0, -1));
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::GlowLichen));
    assert_eq!(property_at(&s, SPOT, "north").as_deref(), Some("false"));
    assert_eq!(property_at(&s, SPOT, "down").as_deref(), Some("true"));
    remove(&mut s, below(SPOT));
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::Air));
}

#[test]
fn a_kelp_body_under_a_broken_head_becomes_a_head_with_a_random_age_below_25() {
    let columns: Vec<BlockPos> = (0..3).map(|i| SPOT.offset(i * 3, 0, 0)).collect();
    let mut cells = Cells::default();
    for column in &columns {
        for y in 0..5 {
            cells = cells.block(column.offset(0, y - 1, 0), BlockKind::Water);
        }
        cells = cells
            .block(below(*column), BlockKind::Stone)
            .block(*column, BlockKind::KelpPlant)
            .block(above(*column), BlockKind::Kelp);
    }
    let mut s = scene(cells);
    s.tick(2);
    for column in &columns {
        remove(&mut s, above(*column));
    }
    s.tick(2);
    let mut ages = Vec::new();
    for column in &columns {
        assert_eq!(kind_at(&s, *column), Some(BlockKind::Kelp));
        let age: u32 = property_at(&s, *column, "age")
            .expect("age")
            .parse()
            .expect("number");
        assert!(age < 25, "{age}");
        ages.push(age);
    }
    assert!(ages.iter().any(|age| *age != 0), "{ages:?}");
}

#[test]
fn a_kelp_head_below_a_newly_placed_head_becomes_a_body() {
    let cells = pond(Cells::default(), BlockKind::Stone).block(SPOT, BlockKind::Kelp);
    let mut s = scene(cells);
    s.tick(2);
    set(&mut s, above(SPOT), "minecraft:kelp");
    s.tick(2);
    assert_eq!(kind_at(&s, SPOT), Some(BlockKind::KelpPlant));
    assert_eq!(kind_at(&s, above(SPOT)), Some(BlockKind::Kelp));
}

#[test]
fn a_dirt_path_turns_to_dirt_under_a_stone_but_stays_under_a_gate() {
    let gate = SPOT.offset(3, 0, 0);
    let cells = Cells::default()
        .block(below(SPOT), BlockKind::DirtPath)
        .block(below(gate), BlockKind::DirtPath);
    let mut s = scene(cells);
    s.tick(2);
    set(&mut s, SPOT, "minecraft:stone");
    set(&mut s, gate, "minecraft:oak_fence_gate");
    s.tick(3);
    assert_eq!(kind_at(&s, below(SPOT)), Some(BlockKind::Dirt));
    assert_eq!(kind_at(&s, below(gate)), Some(BlockKind::DirtPath));
}
