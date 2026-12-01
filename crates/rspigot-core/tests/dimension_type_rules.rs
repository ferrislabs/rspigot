#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;
#[path = "common/screen.rs"]
mod screen;

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::PluginSettings;
use rspigot_core::dimension_rules::{GameplayRules, register_gameplay_rules};
use rspigot_core::events::{Hand, PlayerInput};
use rspigot_core::plugins::EventKind;
use rspigot_domain::bed::{BedRule, Rule};
use rspigot_domain::world::Difficulty;
use rspigot_domain::{BlockPos, Identifier, Rotation};
use screen::use_block;

const FOOT: BlockPos = BlockPos::new(8, 64, 8);
const HEAD: BlockPos = BlockPos::new(8, 64, 9);

fn hot_rules() -> GameplayRules {
    GameplayRules {
        fast_lava: true,
        water_evaporates: true,
        respawn_anchor_works: true,
        bed_rule: BedRule {
            can_sleep: Rule::Never,
            can_set_spawn: Rule::Never,
            destroy_on_use: true,
            destroy_on_leave: false,
            error_message: None,
        },
        straw_bed_rule: BedRule::DESTROY_ON_LEAVE,
        can_start_raid: false,
    }
}

fn register_hot() {
    register_gameplay_rules(&Identifier::minecraft("overworld"), hot_rules());
}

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

#[test]
fn a_dimension_type_with_fast_lava_spreads_lava_at_nether_speed() {
    register_hot();
    let mut s = scene_of(Cells::default(), 3, 0);
    console(&mut s, "setblock 4 64 4 lava");
    s.tick(2);
    assert_eq!(kind_at(&s, BlockPos::new(5, 64, 4)), Some(BlockKind::Air));
    s.tick(14);
    assert_eq!(kind_at(&s, BlockPos::new(5, 64, 4)), Some(BlockKind::Lava));
    s.tick(300);
    assert_eq!(kind_at(&s, BlockPos::new(11, 64, 4)), Some(BlockKind::Lava));
    assert_eq!(kind_at(&s, BlockPos::new(12, 64, 4)), Some(BlockKind::Air));
}

#[test]
fn a_dimension_type_where_water_evaporates_loses_the_water_of_a_bucket() {
    register_hot();
    let mut s = scene_of(Cells::default(), 3, 0);
    let alice = s.players[0].clone();
    console(&mut s, "give Alice water_bucket 1");
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: Rotation::new(0.0, 90.0),
        },
    );
    s.tick(2);
    let water = (0..16)
        .flat_map(|x| (0..16).map(move |z| BlockPos::new(x, 64, z)))
        .any(|pos| kind_at(&s, pos) == Some(BlockKind::Water));
    assert!(!water);
}

#[test]
fn a_bed_rule_of_destroy_on_use_makes_the_bed_explode_like_in_the_nether() {
    register_hot();
    let mut s = scene_of(bed(BlockKind::RedBed), 3, 0);
    stream_chunk_of(&mut s, FOOT);
    let alice = s.players[0].clone();
    use_block(&mut s, &alice, FOOT);
    s.tick(2);
    assert_eq!(kind_at(&s, FOOT), Some(BlockKind::Air));
    assert_eq!(kind_at(&s, HEAD), Some(BlockKind::Air));
}

#[test]
fn a_dimension_type_where_raids_cannot_start_emits_no_raid_trigger_and_no_raid() {
    register_hot();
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
    assert!(settled_for(&s.plugin, EventKind::RaidTrigger).is_empty());
    assert!(s.server.raids().is_empty());
}

#[test]
fn the_registered_rules_are_the_ones_the_world_reads() {
    register_hot();
    let rules = rspigot_core::dimension_rules::gameplay_rules(&Identifier::minecraft("overworld"));
    assert_eq!(rules, hot_rules());
}
