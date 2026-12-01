#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;
#[path = "common/screen.rs"]
mod screen;
#[path = "common/seeded.rs"]
mod seeded;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{ClientEvent, Direction, Hand, Inbound, PlayerInput};
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::{BlockPos, Vec3};
use rspigot_entities::EntityKind as Kind;
use seeded::{Seed, world_configured};

fn run(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn frame_breaks_on_tick(frequency: i32) -> u32 {
    let mut server = configured_level(
        |config| config.world_keys.hanging_tick_frequency = frequency,
        |_| {},
    );
    server.deliver();
    let mut s = scene_on(server, &["Alice"], Vec::new());
    run(
        &mut s,
        "summon minecraft:item_frame 5.5 64.5 5.5 {Facing:5b,TileX:5,TileY:64,TileZ:5,Item:{id:\"minecraft:stone\",count:1}}",
    );
    assert_eq!(s.server.entities_of(Kind::ItemFrame).len(), 1);
    for tick in 1..=200 {
        s.tick(1);
        if s.server.entities_of(Kind::ItemFrame).is_empty() {
            return tick;
        }
    }
    0
}

#[test]
fn a_hanging_entity_without_support_breaks_on_the_eleventh_tick_at_frequency_ten() {
    assert_eq!(frame_breaks_on_tick(10), 11);
}

#[test]
fn a_hanging_entity_without_support_breaks_on_the_hundred_and_first_tick_by_default() {
    assert_eq!(frame_breaks_on_tick(100), 101);
}

fn portal_scene(spawns: bool) -> Scene {
    let mut cells = blocks_common::Cells::default();
    for x in 4..=11 {
        for z in 4..=7 {
            for y in 64..=70 {
                cells = cells.state(
                    BlockPos::new(x, y, z),
                    BlockKind::NetherPortal,
                    &[("axis", "x")],
                );
            }
        }
    }
    let mut config = GameConfig {
        view_distance: 4,
        chunk_workers: 2,
        spawn_protection: 0,
        ..GameConfig::default()
    };
    config.world_keys.zombie_pigmen_portal_spawns = spawns;
    let data = LevelData {
        spawn_mobs: false,
        day_time: 18_000,
        daylight_cycle: false,
        ..LevelData::default()
    };
    let mut server: Server<Link> = Server::new(
        config,
        data,
        Arc::new(NoStore),
        Arc::new(cells),
        StatusBoard::new(20),
    )
    .with_rng_seed(21);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(8, 64, 10));
    s.tick(2);
    run(&mut s, "difficulty normal");
    run(&mut s, "gamerule random_tick_speed 4096");
    s
}

#[test]
fn a_nether_portal_spawns_zombified_piglins_on_normal_when_the_key_is_true() {
    let mut s = portal_scene(true);
    s.tick(60);
    assert!(!s.server.entities_of(Kind::ZombifiedPiglin).is_empty());
}

#[test]
fn a_nether_portal_spawns_no_zombified_piglin_when_the_key_is_false() {
    let mut s = portal_scene(false);
    s.tick(60);
    assert!(s.server.entities_of(Kind::ZombifiedPiglin).is_empty());
}

fn two_players(radius: impl FnOnce(&mut GameConfig)) -> Scene {
    let server = configured_level(radius, |_| {});
    let mut s = scene_on(server, &["Alice", "Bob"], Vec::new());
    run(&mut s, "tp Alice 20.5 64 0.5");
    run(&mut s, "tp Bob 50.5 64 0.5");
    s.tick(2);
    for player in &s.players {
        player.link.take();
    }
    s
}

fn heard(s: &Scene, name: usize, code: i32) -> bool {
    s.players[name]
        .link
        .take()
        .iter()
        .any(|event| matches!(event, ClientEvent::GlobalLevelEvent { event, .. } if *event == code))
}

fn wither_born(radius: i32) -> (bool, bool) {
    let mut s = two_players(|config| config.world_keys.wither_spawn_sound_radius = radius);
    run(
        &mut s,
        "summon minecraft:wither 0.5 100 0.5 {Invul:5,Health:100f}",
    );
    s.tick(8);
    (heard(&s, 0, 1023), heard(&s, 1, 1023))
}

#[test]
fn a_wither_birth_reaches_only_the_players_inside_the_sound_radius() {
    assert_eq!(wither_born(32), (true, false));
}

#[test]
fn a_wither_birth_reaches_every_player_when_the_sound_radius_is_zero() {
    assert_eq!(wither_born(0), (true, true));
}

#[test]
fn a_dragon_death_sound_reaches_only_the_players_inside_the_radius() {
    let mut s = two_players(|config| config.world_keys.dragon_death_sound_radius = 32);
    run(
        &mut s,
        "summon minecraft:ender_dragon 0.5 100 0.5 {Health:0f}",
    );
    s.tick(4);
    assert!(heard(&s, 0, 1028));
    assert!(!heard(&s, 1, 1028));
}

#[test]
fn a_dragon_death_sound_reaches_every_player_when_the_radius_is_zero() {
    let mut s = two_players(|_| {});
    run(
        &mut s,
        "summon minecraft:ender_dragon 0.5 100 0.5 {Health:0f}",
    );
    s.tick(4);
    assert!(heard(&s, 0, 1028));
    assert!(heard(&s, 1, 1028));
}

fn portal_opens(radius: i32) -> (bool, bool) {
    portal_opens_with(radius, false)
}

fn portal_opens_with(radius: i32, bob_in_nether: bool) -> (bool, bool) {
    let center = BlockPos::new(2, 64, 2);
    let mut seeds = Vec::new();
    for i in -1..=1 {
        for (dx, dz, facing) in [
            (i, -2, "south"),
            (i, 2, "north"),
            (-2, i, "east"),
            (2, i, "west"),
        ] {
            let eye = if (dx, dz) == (-1, -2) {
                "false"
            } else {
                "true"
            };
            seeds.push(
                Seed::block(
                    BlockPos::new(center.x + dx, 64, center.z + dz),
                    BlockKind::EndPortalFrame,
                )
                .with("facing", facing)
                .with("eye", eye),
            );
        }
    }
    let mut s = world_configured(seeds, Vec::new(), false, |config| {
        config.world_keys.end_portal_sound_radius = radius;
    });
    let alice = s.players[0].clone();
    run(&mut s, "gamemode creative Alice");
    run(&mut s, "give Alice minecraft:ender_eye");
    run(&mut s, "tp Alice 0.5 64 0.5");
    s.tick(2);
    let bob = join(&mut s.server, "Bob");
    s.server.deliver();
    s.players.push(bob);
    run(&mut s, "tp Bob 52.5 64 2.5");
    s.tick(2);
    if bob_in_nether {
        s.server.load_dimension(
            rspigot_domain::Identifier::minecraft("the_nether"),
            rspigot_domain::world::Dimension::nether(),
            std::sync::Arc::new(Floor),
            std::sync::Arc::new(NoStore),
        );
        let bob_id = s.players[1].id;
        s.server.change_dimension(
            bob_id,
            rspigot_domain::Identifier::minecraft("the_nether"),
            Vec3::new(2.5, 70.0, 2.5),
            None,
            rspigot_core::plugins::events::PlayerTeleportCause::NetherPortal,
        );
        s.server.deliver();
        s.tick(3);
    }
    for player in &s.players {
        player.link.take();
    }
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos: BlockPos::new(1, 64, 0),
            face: Direction::Up,
            cursor: Vec3::new(0.5, 1.0, 0.5),
            inside_block: false,
            sequence: 1,
        },
    );
    s.tick(2);
    (heard(&s, 0, 1038), heard(&s, 1, 1038))
}

#[test]
fn an_end_portal_opening_reaches_only_the_players_inside_the_sound_radius() {
    assert_eq!(portal_opens(32), (true, false));
}

#[test]
fn an_end_portal_opening_does_not_reach_a_player_in_another_dimension_inside_the_radius() {
    assert_eq!(portal_opens_with(32, true), (true, false));
}

#[test]
fn an_end_portal_opening_reaches_every_player_when_the_sound_radius_is_zero() {
    assert_eq!(portal_opens(0), (true, true));
}

fn two_orbs(radius: f64) -> Vec<i32> {
    let server = configured_level(|config| config.world_keys.merge_radius_exp = radius, |_| {});
    let mut s = scene_on(server, &["Alice"], Vec::new());
    run(
        &mut s,
        "summon minecraft:experience_orb 8.5 70 8.5 {Value:5s}",
    );
    run(
        &mut s,
        "summon minecraft:experience_orb 10.5 70 8.5 {Value:7s}",
    );
    let mut values: Vec<i32> = s
        .server
        .experience_orbs()
        .iter()
        .map(|orb| orb.value)
        .collect();
    values.sort_unstable();
    values
}

#[test]
fn a_new_orb_absorbs_the_orbs_inside_the_merge_radius() {
    assert_eq!(two_orbs(3.0), [12]);
}

#[test]
fn a_negative_merge_radius_keeps_both_orbs() {
    assert_eq!(two_orbs(-1.0), [5, 7]);
}
