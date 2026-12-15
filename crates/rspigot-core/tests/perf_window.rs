mod common;

use std::time::{Duration, Instant};

use common::*;
use rspigot_core::commands::{CommandSender, execute};
use rspigot_core::events::Inbound;

const FILL_BLOCKS: u32 = 4_096;
const BETWEEN_TICKS: &str = "between_ticks";

#[test]
fn the_report_counts_every_tick_of_the_window_including_the_last() {
    let directory =
        std::env::temp_dir().join(format!("rspigot-perf-window-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::env::set_current_dir(&directory).unwrap();
    let mut s = scene(&["Alice"]);
    execute(&mut s.server, CommandSender::Console, "perf start");
    s.tick(200);
    let report = std::fs::read_dir(directory.join("debug/profiling"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let text = std::fs::read_to_string(report).unwrap();
    assert!(text.contains("\nprofiled_ticks: 200\n"), "{text}");
    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_console_fill_between_ticks_shows_in_the_profile_with_its_real_time() {
    let mut s = scene(&["Alice"]);
    s.tick(2);
    let before = s.server.tick_profile();
    let started = Instant::now();
    s.server.handle_between_ticks(Inbound::Console(
        "fill 0 64 0 15 79 15 minecraft:stone".to_owned(),
    ));
    let elapsed = started.elapsed();
    let window = s.server.tick_profile().since(&before);
    let (_, stat) = window
        .passes()
        .iter()
        .find(|(name, _)| *name == BETWEEN_TICKS)
        .expect("the work between ticks has its own line");
    assert_eq!(stat.count, 1);
    assert!(stat.total <= elapsed, "{:?} {elapsed:?}", stat.total);
    assert!(stat.total >= elapsed / 2, "{:?} {elapsed:?}", stat.total);
    assert!(stat.total > Duration::ZERO);
    assert!(window.lines().iter().any(|l| l.starts_with(BETWEEN_TICKS)));
    let filled = (64..80)
        .filter(|y| {
            s.server
                .block_at(rspigot_domain::BlockPos::new(3, *y, 3))
                .and_then(|state| state.kind())
                .is_some_and(|kind| kind.name() == "minecraft:stone")
        })
        .count();
    assert_eq!(filled * 16 * 16, FILL_BLOCKS as usize);
}
