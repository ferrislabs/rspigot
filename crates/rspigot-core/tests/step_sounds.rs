mod common;

use common::*;
use rspigot_core::events::{ClientEvent, Inbound, InputState, PlayerInput};
use rspigot_core::plugins::{BlockOrder, Order};
use rspigot_domain::{BlockPos, Vec3};
use rspigot_entities::SoundSource;

const STONE_STEP: &str = "minecraft:block.stone.step";
const WOOL_STEP: &str = "minecraft:block.wool.step";
const COW_STEP: &str = "minecraft:entity.cow.step";
const PLAYER_SWIM: &str = "minecraft:entity.player.swim";
const PLAYER_SPLASH: &str = "minecraft:entity.player.splash";
const GENERIC_SPLASH: &str = "minecraft:entity.generic.splash";
const GENERIC_SWIM: &str = "minecraft:entity.generic.swim";

#[derive(Debug, Clone, PartialEq)]
struct Heard {
    sound: String,
    source: SoundSource,
    volume: f32,
    pitch: f32,
    position: Vec3,
}

fn sounds(player: &Player) -> Vec<Heard> {
    player
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::Sound {
                sound,
                source,
                position,
                volume,
                pitch,
                ..
            } => Some(Heard {
                sound: sound.to_owned(),
                source,
                volume,
                pitch,
                position,
            }),
            _ => None,
        })
        .collect()
}

fn named<'a>(heard: &'a [Heard], sound: &str) -> Vec<&'a Heard> {
    heard.iter().filter(|h| h.sound == sound).collect()
}

fn two_players() -> Scene {
    let mut s = scene(&["Alice", "Bob"]);
    s.tick(30);
    for player in &s.players {
        player.link.take();
    }
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn put(s: &mut Scene, pos: BlockPos, kind: &str) {
    s.act(Order::Block {
        pos,
        order: BlockOrder::SetWith {
            kind: kind.to_owned(),
            properties: Vec::new(),
        },
    });
}

fn walk_to(s: &mut Scene, position: Vec3, on_ground: bool) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Move {
            position: Some(position),
            rotation: None,
            on_ground,
        },
    );
    s.tick(1);
}

fn walk_along(s: &mut Scene, from_x: f64, y: f64, blocks: u32) {
    let steps = blocks * 4;
    for step in 1..=steps {
        walk_to(s, Vec3::new(from_x + f64::from(step) * 0.5, y, 0.5), true);
    }
}

fn pool(s: &mut Scene) {
    for x in 6..=10 {
        for z in 6..=10 {
            put(s, BlockPos::new(x, 63, z), "minecraft:water");
        }
    }
}

#[test]
fn a_walking_player_is_heard_by_others_with_the_sound_of_the_block_under_it() {
    let mut s = two_players();
    walk_along(&mut s, 0.5, 64.0, 3);
    let bob = sounds(&s.players[1]);
    let steps = named(&bob, STONE_STEP);
    assert!(steps.len() >= 2, "{bob:?}");
    for step in &steps {
        assert_eq!(step.source, SoundSource::Players);
        assert_eq!(step.volume, 0.15);
        assert_eq!(step.pitch, 1.0);
    }
}

#[test]
fn a_walking_player_does_not_hear_their_own_steps() {
    let mut s = two_players();
    walk_along(&mut s, 0.5, 64.0, 3);
    let alice = sounds(&s.players[0]);
    assert!(named(&alice, STONE_STEP).is_empty(), "{alice:?}");
}

#[test]
fn player_steps_come_once_per_scaled_block_walked() {
    let mut s = two_players();
    walk_along(&mut s, 0.5, 64.0, 5);
    let bob = sounds(&s.players[1]);
    let count = named(&bob, STONE_STEP).len();
    assert!((5..=6).contains(&count), "{count}");
}

#[test]
fn a_sneaking_player_on_the_ground_makes_no_step_sound() {
    let mut s = two_players();
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Input(InputState {
            shift: true,
            ..InputState::default()
        }),
    );
    walk_along(&mut s, 0.5, 64.0, 4);
    let bob = sounds(&s.players[1]);
    assert!(named(&bob, STONE_STEP).is_empty(), "{bob:?}");
}

#[test]
fn a_player_in_the_air_makes_no_step_sound() {
    let mut s = two_players();
    for step in 1..=12 {
        walk_to(
            &mut s,
            Vec3::new(0.5 + f64::from(step) * 0.5, 66.0, 0.5),
            false,
        );
    }
    let bob = sounds(&s.players[1]);
    assert!(named(&bob, STONE_STEP).is_empty(), "{bob:?}");
}

#[test]
fn a_carpet_on_the_floor_adds_a_muffled_wool_step() {
    let mut s = two_players();
    for x in 0..8 {
        put(&mut s, BlockPos::new(x, 64, 0), "minecraft:white_carpet");
    }
    walk_along(&mut s, 0.5, 64.0625, 3);
    let bob = sounds(&s.players[1]);
    let stone = named(&bob, STONE_STEP);
    let wool = named(&bob, WOOL_STEP);
    assert!(!stone.is_empty() && stone.len() == wool.len(), "{bob:?}");
    assert!(wool.iter().all(|h| (h.volume - 0.05).abs() < 1e-6));
    assert!(wool.iter().all(|h| (h.pitch - 0.8).abs() < 1e-6));
}

#[test]
fn a_player_swimming_is_heard_by_others_with_the_swim_sound() {
    let mut s = two_players();
    pool(&mut s);
    walk_to(&mut s, Vec3::new(5.5, 64.0, 8.5), true);
    let mut x = 6.5;
    walk_to(&mut s, Vec3::new(x, 63.5, 8.5), false);
    for _ in 0..10 {
        x += 0.3;
        walk_to(&mut s, Vec3::new(x, 63.5, 8.5), false);
    }
    let bob = sounds(&s.players[1]);
    let swum = named(&bob, PLAYER_SWIM);
    assert!(!swum.is_empty(), "{bob:?}");
    assert!(swum.iter().all(|h| h.source == SoundSource::Players));
    let alice = sounds(&s.players[0]);
    assert!(named(&alice, PLAYER_SWIM).is_empty());
}

#[test]
fn a_player_entering_the_water_is_heard_splashing_by_others_only() {
    let mut s = two_players();
    pool(&mut s);
    walk_to(&mut s, Vec3::new(5.5, 64.0, 8.5), true);
    walk_to(&mut s, Vec3::new(6.5, 63.5, 8.5), false);
    let bob = sounds(&s.players[1]);
    assert_eq!(named(&bob, PLAYER_SPLASH).len(), 1, "{bob:?}");
    let alice = sounds(&s.players[0]);
    assert!(named(&alice, PLAYER_SPLASH).is_empty());
}

#[test]
fn a_mob_with_its_own_feet_plays_them_while_walking() {
    let mut s = two_players();
    console(
        &mut s,
        "summon minecraft:cow 2.5 64 8.5 {Motion:[0.9d,0.0d,0.0d]}",
    );
    let mut heard = Vec::new();
    for _ in 0..40 {
        s.tick(1);
        heard.extend(sounds(&s.players[0]));
    }
    let steps = named(&heard, COW_STEP);
    assert!(!steps.is_empty(), "{heard:?}");
    assert!(steps.iter().all(|h| h.volume == 0.15 && h.pitch == 1.0));
    assert!(steps.iter().all(|h| h.source == SoundSource::Neutral));
    assert!(named(&heard, STONE_STEP).is_empty());
}

#[test]
fn a_mob_without_its_own_feet_plays_the_block_sound() {
    let mut s = two_players();
    console(
        &mut s,
        "summon minecraft:villager 2.5 64 8.5 {Motion:[0.9d,0.0d,0.0d]}",
    );
    let mut heard = Vec::new();
    for _ in 0..40 {
        s.tick(1);
        heard.extend(sounds(&s.players[0]));
    }
    let steps = named(&heard, STONE_STEP);
    assert!(!steps.is_empty(), "{heard:?}");
    assert!(steps.iter().all(|h| h.volume == 0.15 && h.pitch == 1.0));
}

#[test]
fn a_silent_mob_makes_no_step_sound() {
    let mut s = two_players();
    console(
        &mut s,
        "summon minecraft:cow 2.5 64 8.5 {Silent:1b,Motion:[0.9d,0.0d,0.0d]}",
    );
    let mut heard = Vec::new();
    for _ in 0..40 {
        s.tick(1);
        heard.extend(sounds(&s.players[0]));
    }
    assert!(named(&heard, COW_STEP).is_empty(), "{heard:?}");
}

#[test]
fn a_mob_moving_through_the_air_makes_no_step_sound() {
    let mut s = two_players();
    console(
        &mut s,
        "summon minecraft:cow 2.5 70 8.5 {NoGravity:1b,Motion:[0.9d,0.0d,0.0d]}",
    );
    let mut heard = Vec::new();
    for _ in 0..10 {
        s.tick(1);
        heard.extend(sounds(&s.players[0]));
    }
    assert!(named(&heard, COW_STEP).is_empty(), "{heard:?}");
}

#[test]
fn a_mob_that_enters_water_splashes_with_the_generic_sound() {
    let mut s = two_players();
    pool(&mut s);
    console(&mut s, "summon minecraft:cow 8.5 70 8.5");
    let mut heard = Vec::new();
    for _ in 0..40 {
        s.tick(1);
        heard = sounds(&s.players[0]);
        if !named(&heard, GENERIC_SPLASH).is_empty() {
            break;
        }
    }
    let splash = named(&heard, GENERIC_SPLASH);
    assert_eq!(splash.len(), 1, "{heard:?}");
    assert!(splash[0].volume > 0.0 && splash[0].volume <= 1.0);
    assert_eq!(splash[0].source, SoundSource::Neutral);
}

#[test]
fn a_mob_spawned_inside_water_does_not_splash() {
    let mut s = two_players();
    pool(&mut s);
    console(&mut s, "summon minecraft:cow 8.5 63 8.5 {NoAI:1b}");
    let mut heard = Vec::new();
    for _ in 0..10 {
        s.tick(1);
        heard.extend(sounds(&s.players[0]));
    }
    assert!(named(&heard, GENERIC_SPLASH).is_empty(), "{heard:?}");
}

#[test]
fn a_mob_swimming_in_water_plays_the_swim_sound() {
    let mut s = two_players();
    pool(&mut s);
    console(
        &mut s,
        "summon minecraft:cow 6.5 63.2 8.5 {Motion:[0.5d,0.0d,0.0d]}",
    );
    let mut heard = Vec::new();
    for _ in 0..40 {
        s.tick(1);
        heard.extend(sounds(&s.players[0]));
    }
    assert!(!named(&heard, GENERIC_SWIM).is_empty(), "{heard:?}");
}

#[test]
fn a_walking_goat_plays_its_own_step_once_per_step() {
    let mut s = two_players();
    console(
        &mut s,
        "summon minecraft:goat 2.5 64 8.5 {Motion:[0.9d,0.0d,0.0d]}",
    );
    let mut heard = Vec::new();
    for _ in 0..40 {
        s.tick(1);
        heard.extend(sounds(&s.players[0]));
    }
    let steps = named(&heard, "minecraft:entity.goat.step");
    assert!(!steps.is_empty(), "{heard:?}");
    assert!(steps.iter().all(|h| h.volume == 0.15));
    assert!(named(&heard, STONE_STEP).is_empty());
}
