mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_ai::VillagerAction;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::dye::DYE_COLORS;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, EntityId, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_nbt::Tag;

const CELEBRATE: &str = "minecraft:entity.villager.celebrate";

struct Plain;

impl ChunkGenerator for Plain {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(0));
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..=63 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z),
                        BlockKind::Stone.default_state(),
                    );
                }
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(0.5, 64.0, 0.5)
    }
}

fn village() -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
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
        Arc::new(Plain),
        StatusBoard::new(20),
    )
    .with_rng_seed(4);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn summon_villager(s: &mut Scene) -> EntityId {
    console(s, "summon minecraft:villager 4.5 64 4.5 {NoAI:1b}");
    s.server.entities_of(Kind::Villager)[0].id
}

#[test]
fn celebrate_plays_the_villager_celebrate_sound_as_its_voice() {
    let mut s = village();
    let villager = summon_villager(&mut s);
    s.players[0].link.take();
    s.server
        .apply_villager_action(villager, VillagerAction::Celebrate);
    s.server.deliver();
    let heard: Vec<_> = s.players[0]
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::Sound { sound, .. } if sound == CELEBRATE => Some(sound),
            _ => None,
        })
        .collect();
    assert_eq!(heard.len(), 1);
}

#[test]
fn a_celebration_firework_spawns_at_the_villager_eyes_with_a_burst_of_the_chosen_color() {
    let mut s = village();
    let villager = summon_villager(&mut s);
    let eye = s.server.entities_of(Kind::Villager)[0].position.y + 1.62;
    s.server.apply_villager_action(
        villager,
        VillagerAction::CelebrationFirework {
            color: 5,
            flight: 2,
        },
    );
    s.server.deliver();
    let rockets = s.server.entities_of(Kind::FireworkRocket);
    assert_eq!(rockets.len(), 1);
    assert_eq!(rockets[0].position.x, 4.5);
    assert_eq!(rockets[0].position.z, 4.5);
    assert!(
        (rockets[0].position.y - eye).abs() < 0.05,
        "{:?}",
        rockets[0].position
    );
    let saved = s.server.saved_entity(rockets[0].id).expect("saved rocket");
    let item = saved
        .get_compound("FireworksItem")
        .expect("the rocket item");
    let components = item.get_compound("components").expect("components");
    let fireworks = components
        .get_compound("minecraft:fireworks")
        .expect("fireworks component");
    assert_eq!(fireworks.get_i32("flight_duration"), Some(2));
    let explosions = fireworks.get_list("explosions").expect("explosions");
    assert_eq!(explosions.len(), 1);
    let Tag::Compound(explosion) = &explosions[0] else {
        panic!("an explosion compound");
    };
    assert_eq!(explosion.get_str("shape"), Some("burst"));
    let colors = explosion.get_list("colors").expect("colors");
    assert_eq!(colors.len(), 1);
    assert_eq!(colors[0], Tag::Int(DYE_COLORS[5].firework));
    assert_eq!(explosion.get_bool("has_trail"), Some(false));
    assert_eq!(explosion.get_bool("has_twinkle"), Some(false));
    assert_eq!(explosion.get_list("fade_colors").map(<[_]>::len), Some(0));
}
