mod common;

use std::time::{Duration, Instant};

use common::*;
use rspigot_core::events::Inbound;
use rspigot_core::plugins::{BlockOrder, BlockPlacement, Order, WorldOrder};
use rspigot_domain::BlockPos;

const SIDE: i32 = 32;
const DEFAULT_RUNS: usize = 5;

fn region() -> Vec<BlockPos> {
    (70..70 + SIDE)
        .flat_map(|y| (0..SIDE).flat_map(move |z| (0..SIDE).map(move |x| BlockPos::new(x, y, z))))
        .collect()
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn reset(s: &mut Scene) {
    console(s, "fill 0 70 0 31 101 31 minecraft:air");
}

fn best(mut run: impl FnMut() -> Duration) -> Duration {
    let runs = std::env::var("BULK_RUNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_RUNS);
    (0..runs).map(|_| run()).min().unwrap_or_default()
}

#[test]
#[ignore = "timing harness: cargo test --release -p rspigot-core --test bulk_edit_timing -- --ignored --nocapture"]
fn time_a_bulk_edit_of_32768_blocks() {
    let mut s = scene(&[]);
    s.tick(40);
    let positions = region();
    let fill = best(|| {
        reset(&mut s);
        let started = Instant::now();
        console(&mut s, "fill 0 70 0 31 101 31 minecraft:stone");
        started.elapsed()
    });
    let batch = best(|| {
        reset(&mut s);
        let placements = positions
            .iter()
            .map(|pos| BlockPlacement {
                pos: *pos,
                kind: "minecraft:stone".to_owned(),
                properties: Vec::new(),
            })
            .collect();
        let started = Instant::now();
        s.act(Order::World(WorldOrder::SetBlocks(placements)));
        started.elapsed()
    });
    let singles = best(|| {
        reset(&mut s);
        let started = Instant::now();
        for pos in &positions {
            s.act(Order::Block {
                pos: *pos,
                order: BlockOrder::Set("minecraft:stone".to_owned()),
            });
        }
        started.elapsed()
    });
    println!("blocks: {}", positions.len());
    println!("fill_ms: {:.1}", fill.as_secs_f64() * 1000.0);
    println!("plugin_batch_ms: {:.1}", batch.as_secs_f64() * 1000.0);
    println!(
        "plugin_single_orders_ms: {:.1}",
        singles.as_secs_f64() * 1000.0
    );
}
