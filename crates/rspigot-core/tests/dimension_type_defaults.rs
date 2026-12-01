#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;
#[path = "common/screen.rs"]
mod screen;

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::PluginSettings;
use rspigot_core::events::{ClientEvent, MovementAction, PlayerInput};
use rspigot_core::plugins::EventKind;
use rspigot_domain::BlockPos;
use rspigot_domain::world::Difficulty;
use screen::use_block;

const FOOT: BlockPos = BlockPos::new(8, 64, 8);
const HEAD: BlockPos = BlockPos::new(8, 64, 9);

fn bed(kind: BlockKind) -> Cells {
    Cells::default()
        .state(
            FOOT,
            kind,
            &[("part", "foot"), ("facing", "south"), ("occupied", "false")],
        )
        .state(
            HEAD,
            kind,
            &[("part", "head"), ("facing", "south"), ("occupied", "false")],
        )
}

fn occupied(s: &Scene) -> bool {
    property_at(s, HEAD, "occupied").as_deref() == Some("true")
}

#[test]
fn a_type_without_a_bed_rule_lets_a_player_sleep_at_night_and_sets_the_spawn() {
    let mut s = scene_of(bed(BlockKind::RedBed), 3, 0);
    stream_chunk_of(&mut s, FOOT);
    let alice = s.players[0].clone();
    use_block(&mut s, &alice, FOOT);
    s.tick(2);
    assert!(occupied(&s));
    assert_eq!(kind_at(&s, FOOT), Some(BlockKind::RedBed));
    let spawn_messages = alice
        .link
        .take()
        .iter()
        .filter(|event| {
            matches!(event, ClientEvent::SystemChat { message, .. }
                if rspigot_core::console::console_text(message).contains("pawn"))
        })
        .count();
    assert!(spawn_messages > 0);
}

#[test]
fn a_type_without_a_bed_rule_refuses_sleep_by_day_without_destroying_the_bed() {
    let mut s = scene_of(bed(BlockKind::RedBed), 3, 0);
    stream_chunk_of(&mut s, FOOT);
    console(&mut s, "time set 1000");
    let alice = s.players[0].clone();
    use_block(&mut s, &alice, FOOT);
    s.tick(2);
    assert!(!occupied(&s));
    assert_eq!(kind_at(&s, FOOT), Some(BlockKind::RedBed));
}

#[test]
fn the_straw_bed_follows_the_default_rule_and_destroys_itself_when_left() {
    let mut s = scene_of(bed(BlockKind::StrawBed), 3, 0);
    stream_chunk_of(&mut s, FOOT);
    let alice = s.players[0].clone();
    use_block(&mut s, &alice, FOOT);
    s.tick(2);
    assert!(occupied(&s));
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Movement(MovementAction::LeaveBed),
    );
    s.server.deliver();
    s.tick(2);
    assert_eq!(kind_at(&s, FOOT), Some(BlockKind::Air));
}

#[test]
fn a_type_without_can_start_raid_lets_a_raid_start_in_the_overworld() {
    let server = configured_level(
        |config| {
            config.difficulty = Difficulty::Normal;
            config.plugins = PluginSettings::default();
        },
        |level| {
            level.day_time = 4_000;
            level.daylight_cycle = false;
        },
    )
    .with_rng_seed(11);
    let mut s = scene_on(server, &["Alice"], vec![observe(5, EventKind::RaidTrigger)]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    console(&mut s, "setblock 8 64 8 lectern");
    console(
        &mut s,
        "summon minecraft:villager 7.5 64 8.5 {VillagerData:{type:\"minecraft:plains\",profession:\"minecraft:librarian\",level:2},Xp:20}",
    );
    s.tick(200);
    console(&mut s, "effect give Alice minecraft:bad_omen 120 0");
    s.tick(650);
    assert_eq!(settled_for(&s.plugin, EventKind::RaidTrigger).len(), 1);
    assert!(!s.server.raids().is_empty());
}
