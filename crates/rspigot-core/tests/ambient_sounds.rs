mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData, PluginSettings};
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, EntityId, Vec3};
use rspigot_entities::{EntityKind as Kind, SoundSource};

struct Lake;

impl ChunkGenerator for Lake {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(0));
        for x in 0..16 {
            for z in 0..16 {
                let (bx, bz) = (pos.min_block_x() + x, pos.min_block_z() + z);
                let at = |y: i32| BlockPos::new(bx, y, bz);
                for y in 55..=62 {
                    chunk.set_block(at(y), BlockKind::Netherrack.default_state());
                }
                if bx >= 4 {
                    chunk.set_block(at(63), BlockKind::Lava.default_state());
                } else {
                    chunk.set_block(at(63), BlockKind::Netherrack.default_state());
                }
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(0.5, 64.0, 0.5)
    }
}

fn lake(seed: u64) -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        plugins: PluginSettings {
            decision_ticks: 1_000,
            ..PluginSettings::default()
        },
        ..GameConfig::default()
    };
    let level = LevelData {
        spawn_mobs: false,
        ..LevelData::default()
    };
    let mut server = Server::new(
        config,
        level,
        Arc::new(NoStore),
        Arc::new(Lake),
        StatusBoard::new(20),
    )
    .with_rng_seed(seed);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn summon(s: &mut Scene, kind: Kind, name: &str) -> EntityId {
    console(s, &format!("summon minecraft:{name} 2.5 64 2.5 {{}}"));
    s.server.entities_of(kind)[0].id
}

fn sounds_named(events: &[ClientEvent], name: &str) -> Vec<(SoundSource, f32)> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::Sound {
                sound,
                source,
                volume,
                ..
            } if *sound == name => Some((*source, *volume)),
            _ => None,
        })
        .collect()
}

const STRIDER_AMBIENT: &str = "minecraft:entity.strider.ambient";

fn strider_ambient_count(s: &mut Scene, ticks: u32) -> usize {
    let mut heard = 0;
    for _ in 0..ticks / 20 {
        s.tick(20);
        heard += sounds_named(&s.players[0].link.take(), STRIDER_AMBIENT).len();
    }
    heard
}

#[test]
fn a_calm_strider_plays_its_ambient_sound() {
    let mut s = lake(1);
    summon(&mut s, Kind::Strider, "strider");
    s.players[0].link.take();
    assert!(strider_ambient_count(&mut s, 600) > 0);
}

#[test]
fn a_tempted_strider_plays_no_ambient_sound() {
    let mut calm = lake(1);
    summon(&mut calm, Kind::Strider, "strider");
    calm.players[0].link.take();
    assert!(strider_ambient_count(&mut calm, 600) > 0);

    let mut s = lake(1);
    summon(&mut s, Kind::Strider, "strider");
    console(&mut s, "give Alice minecraft:warped_fungus_on_a_stick");
    console(&mut s, "give Alice minecraft:warped_fungus");
    s.players[0].link.take();
    assert_eq!(strider_ambient_count(&mut s, 600), 0);
}

#[test]
fn a_panicking_strider_plays_no_ambient_sound() {
    let mut s = lake(1);
    summon(&mut s, Kind::Strider, "strider");
    s.players[0].link.take();
    let mut heard = 0;
    for _ in 0..30 {
        console(&mut s, "damage @e[type=strider] 0.01");
        s.tick(20);
        heard += sounds_named(&s.players[0].link.take(), STRIDER_AMBIENT).len();
    }
    assert_eq!(heard, 0);
}

#[test]
fn a_witch_ambient_sound_reaches_the_tracker_as_hostile_at_full_volume() {
    let mut s = lake(1);
    summon(&mut s, Kind::Witch, "witch");
    s.players[0].link.take();
    s.tick(600);
    let heard = sounds_named(&s.players[0].link.take(), "minecraft:entity.witch.ambient");
    assert!(!heard.is_empty());
    assert!(
        heard
            .iter()
            .all(|&(source, volume)| source == SoundSource::Hostile && volume == 1.0)
    );
}

#[test]
fn a_squid_ambient_sound_reaches_the_tracker_at_reduced_volume() {
    let mut s = lake(1);
    summon(&mut s, Kind::Squid, "squid");
    s.players[0].link.take();
    s.tick(600);
    let heard = sounds_named(&s.players[0].link.take(), "minecraft:entity.squid.ambient");
    assert!(!heard.is_empty());
    assert!(heard.iter().all(|&(_, volume)| volume == 0.4));
}
