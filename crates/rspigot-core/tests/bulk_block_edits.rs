mod common;

use common::*;
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::plugins::{Answer, BlockPlacement, Order, Question, WorldOrder};
use rspigot_domain::{BlockPos, ChunkPos};

const SECTION_BLOCKS: usize = 4096;
const SETTLE_TICKS: u32 = 30;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn viewed() -> Scene {
    let mut s = scene(&["Alice"]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s.tick(20);
    s.players[0].link.take_raw();
    s
}

fn section_events(events: &[ClientEvent]) -> Vec<(ChunkPos, i32, usize)> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::SectionBlocks {
                chunk,
                section,
                changes,
            } => Some((*chunk, *section, changes.len())),
            _ => None,
        })
        .collect()
}

fn single_updates(events: &[ClientEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, ClientEvent::BlockUpdate { .. }))
        .count()
}

#[test]
fn filling_a_whole_section_sends_one_section_event() {
    let mut s = viewed();
    console(&mut s, "fill 0 96 0 15 111 15 minecraft:stone");
    let events = s.players[0].link.take_raw();
    assert_eq!(
        section_events(&events),
        [(ChunkPos::new(0, 0), 6, SECTION_BLOCKS)]
    );
    assert_eq!(single_updates(&events), 0);
}

#[test]
fn a_fill_over_several_sections_and_chunks_sends_one_event_per_section() {
    let mut s = viewed();
    console(&mut s, "fill 8 90 0 23 101 3 minecraft:stone");
    let events = s.players[0].link.take_raw();
    let mut sections = section_events(&events);
    sections.sort_by_key(|(chunk, section, _)| (chunk.x, *section));
    assert_eq!(
        sections,
        [
            (ChunkPos::new(0, 0), 5, 8 * 4 * 6),
            (ChunkPos::new(0, 0), 6, 8 * 4 * 6),
            (ChunkPos::new(1, 0), 5, 8 * 4 * 6),
            (ChunkPos::new(1, 0), 6, 8 * 4 * 6),
        ]
    );
    assert_eq!(single_updates(&events), 0);
}

#[test]
fn a_single_change_stays_a_block_update() {
    let mut s = viewed();
    console(&mut s, "setblock 3 90 3 minecraft:stone");
    let events = s.players[0].link.take_raw();
    assert!(section_events(&events).is_empty());
    assert_eq!(single_updates(&events), 1);
}

#[test]
fn a_bulk_fill_leaves_the_same_world_as_the_changes_one_by_one() {
    let mut bulk = viewed();
    let mut single = viewed();
    for s in [&mut bulk, &mut single] {
        console(s, "fill 0 64 0 7 64 15 minecraft:water");
        console(s, "fill 0 64 12 7 64 12 minecraft:air");
    }
    console(&mut bulk, "fill 0 70 0 5 72 5 minecraft:sand");
    console(&mut bulk, "fill 0 64 0 5 64 5 minecraft:sand");
    console(&mut bulk, "fill 0 64 8 5 64 8 minecraft:chest");
    console(&mut bulk, "fill 6 64 8 6 64 8 minecraft:chest[type=left]");
    console(&mut bulk, "fill 7 64 8 7 64 8 minecraft:chest[type=right]");
    console(&mut bulk, "fill 0 64 12 3 64 12 minecraft:redstone_wire");
    console(&mut bulk, "fill 4 64 12 4 64 12 minecraft:redstone_torch");
    for y in 70..=72 {
        for z in 0..=5 {
            for x in 0..=5 {
                console(&mut single, &format!("setblock {x} {y} {z} minecraft:sand"));
            }
        }
    }
    for z in 0..=5 {
        for x in 0..=5 {
            console(&mut single, &format!("setblock {x} 64 {z} minecraft:sand"));
        }
    }
    for x in 0..=5 {
        console(&mut single, &format!("setblock {x} 64 8 minecraft:chest"));
    }
    for x in 0..=3 {
        console(
            &mut single,
            &format!("setblock {x} 64 12 minecraft:redstone_wire"),
        );
    }
    console(&mut single, "setblock 4 64 12 minecraft:redstone_torch");
    console(&mut single, "setblock 6 64 8 minecraft:chest[type=left]");
    console(&mut single, "setblock 7 64 8 minecraft:chest[type=right]");
    bulk.tick(SETTLE_TICKS);
    single.tick(SETTLE_TICKS);
    for y in 60..=75 {
        for z in 0..=15 {
            for x in 0..=7 {
                let pos = BlockPos::new(x, y, z);
                let left = bulk.ask(Question::Block(pos));
                let right = single.ask(Question::Block(pos));
                assert_eq!(left, right, "{pos:?}");
            }
        }
    }
    let Answer::Block(chest) = bulk.ask(Question::Block(BlockPos::new(6, 64, 8))) else {
        panic!("a block");
    };
    assert_eq!(chest.kind, "minecraft:chest");
    assert!(
        chest
            .properties
            .iter()
            .any(|(name, value)| name == "type" && value != "single"),
        "{chest:?}"
    );
}

fn placements(positions: impl Iterator<Item = BlockPos>, kind: &str) -> Vec<BlockPlacement> {
    positions
        .map(|pos| BlockPlacement {
            pos,
            kind: kind.to_owned(),
            properties: Vec::new(),
        })
        .collect()
}

fn full_section() -> impl Iterator<Item = BlockPos> {
    (96..112).flat_map(|y| (0..16).flat_map(move |z| (0..16).map(move |x| BlockPos::new(x, y, z))))
}

#[test]
fn one_batch_order_places_every_block_and_sends_one_event_per_section() {
    let mut s = viewed();
    let wide = full_section().chain((0..16).map(|x| BlockPos::new(x, 120, 2)));
    s.act(Order::World(WorldOrder::SetBlocks(placements(
        wide,
        "minecraft:stone",
    ))));
    assert!(s.warnings().is_empty(), "{:?}", s.warnings());
    let events = s.players[0].link.take_raw();
    let mut sections = section_events(&events);
    sections.sort_by_key(|(_, section, _)| *section);
    assert_eq!(
        sections,
        [
            (ChunkPos::new(0, 0), 6, SECTION_BLOCKS),
            (ChunkPos::new(0, 0), 7, 16)
        ]
    );
    assert_eq!(single_updates(&events), 0);
    for pos in [BlockPos::new(5, 100, 5), BlockPos::new(15, 120, 2)] {
        let Answer::Block(state) = s.ask(Question::Block(pos)) else {
            panic!("a block");
        };
        assert_eq!(state.kind, "minecraft:stone");
    }
}

#[test]
fn a_batch_order_equals_the_single_orders() {
    let mut batch = viewed();
    let mut single = viewed();
    let region: Vec<BlockPos> = (70..73)
        .flat_map(|y| (0..6).flat_map(move |z| (0..6).map(move |x| BlockPos::new(x, y, z))))
        .collect();
    batch.act(Order::World(WorldOrder::SetBlocks(placements(
        region.iter().copied(),
        "minecraft:sand",
    ))));
    for pos in &region {
        single.act(Order::Block {
            pos: *pos,
            order: rspigot_core::plugins::BlockOrder::Set("minecraft:sand".to_owned()),
        });
    }
    batch.tick(SETTLE_TICKS);
    single.tick(SETTLE_TICKS);
    for y in 60..=75 {
        for z in 0..6 {
            for x in 0..6 {
                let pos = BlockPos::new(x, y, z);
                assert_eq!(
                    batch.ask(Question::Block(pos)),
                    single.ask(Question::Block(pos)),
                    "{pos:?}"
                );
            }
        }
    }
}

#[test]
fn a_batch_order_with_a_bad_block_places_the_rest_and_warns_once() {
    let mut s = viewed();
    let mut list = placements((0..4).map(|x| BlockPos::new(x, 90, 0)), "minecraft:stone");
    list[1].kind = "minecraft:nonsense".to_owned();
    list[2].pos = BlockPos::new(2, 5000, 0);
    s.act(Order::World(WorldOrder::SetBlocks(list)));
    assert_eq!(s.warnings().len(), 1, "{:?}", s.warnings());
    let kinds: Vec<String> = (0..4)
        .map(|x| match s.ask(Question::Block(BlockPos::new(x, 90, 0))) {
            Answer::Block(state) => state.kind,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "minecraft:stone",
            "minecraft:air",
            "minecraft:air",
            "minecraft:stone"
        ]
    );
}
