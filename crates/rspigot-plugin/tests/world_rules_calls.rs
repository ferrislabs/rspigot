mod fake_host;

use fake_host::*;
use rspigot_plugin::{
    Dimension, GameRule, GameRuleSetting, Generator, Layer, RuleSetting, WorldOptions,
};
use rspigot_plugin_protocol::v1::{self, answer, from_plugin, question, server_order, world_order};

fn listed(name: &str, key: &str) -> v1::WorldState {
    v1::WorldState {
        name: name.to_owned(),
        uuid: None,
        seed: 1,
        day_time: 0,
        game_time: 0,
        raining: false,
        thundering: false,
        difficulty: v1::Difficulty::Easy as i32,
        spawn: Some(v1::BlockPos { x: 0, y: 4, z: 0 }),
        pvp: true,
        rules: vec![
            v1::GameRuleValue {
                rule: v1::GameRule::RandomTickSpeed as i32,
                value: false,
                number: Some(3),
            },
            v1::GameRuleValue {
                rule: v1::GameRule::Pvp as i32,
                value: true,
                number: None,
            },
        ],
        key: key.to_owned(),
        persist: None,
    }
}

fn options(generator: Generator) -> WorldOptions {
    WorldOptions {
        name: "arena".to_owned(),
        dimension: Dimension::Overworld,
        seed: 7,
        generator,
        structures: false,
        persist: true,
    }
}

#[tokio::test]
async fn a_number_rule_sends_the_number_and_a_flag_rule_does_not() {
    let mut called = calling(|player| {
        Box::pin(async move {
            player
                .world
                .game_rule
                .set(GameRuleSetting::number(GameRule::RandomTickSpeed, 10));
            player
                .world
                .game_rule
                .set(GameRuleSetting::new(GameRule::SpawnPhantoms, false));
        })
    })
    .await;
    let number = called.session.hear().await;
    assert_eq!(
        number,
        from_plugin::Body::World(v1::WorldOrder {
            order: Some(world_order::Order::SetGameRule(v1::SetGameRule {
                rule: v1::GameRule::RandomTickSpeed as i32,
                value: false,
                number: Some(10),
            })),
        })
    );
    let flag = called.session.hear().await;
    assert_eq!(
        flag,
        from_plugin::Body::World(v1::WorldOrder {
            order: Some(world_order::Order::SetGameRule(v1::SetGameRule {
                rule: v1::GameRule::SpawnPhantoms as i32,
                value: false,
                number: None,
            })),
        })
    );
    called.finished().await;
}

#[tokio::test]
async fn the_world_list_reads_keys_and_numeric_rules() {
    let mut called = calling(|player| {
        Box::pin(async move {
            let worlds = player.world.list().await.unwrap();
            assert_eq!(worlds.len(), 2);
            assert_eq!(worlds[0].key, "minecraft:overworld");
            assert_eq!(worlds[1].key, "rspigot:arena");
            assert_eq!(worlds[1].name, "arena");
            assert_eq!(
                worlds[0].rules,
                vec![
                    (GameRule::RandomTickSpeed, RuleSetting::Number(3)),
                    (GameRule::Pvp, RuleSetting::Flag(true)),
                ]
            );
        })
    })
    .await;
    let (request, asked) = called.session.asked().await;
    assert!(matches!(asked, question::Question::Worlds(_)));
    called.session.say(answer(
        request,
        answer::Body::Worlds(v1::WorldList {
            worlds: vec![
                listed("world", "minecraft:overworld"),
                listed("arena", "rspigot:arena"),
            ],
        }),
    ));
    called.finished().await;
}

#[tokio::test]
async fn a_flat_generator_with_a_biome_and_the_presets_reach_the_wire() {
    let mut called = calling(|player| {
        Box::pin(async move {
            let flat = Generator::FlatBiome {
                layers: vec![Layer::new("minecraft:sand", 2)],
                biome: "minecraft:desert".to_owned(),
            };
            let _ = player.world.create(options(flat)).await;
            let _ = player.world.create(options(Generator::LargeBiomes)).await;
            let _ = player.world.create(options(Generator::Amplified)).await;
        })
    })
    .await;
    let mut kinds = Vec::new();
    for _ in 0..3 {
        let (request, body) = called.session.acted().await;
        let from_plugin::Body::Server(v1::ServerOrder {
            order: Some(server_order::Order::CreateWorld(create)),
        }) = body
        else {
            panic!("expected a world creation");
        };
        kinds.push(create.generator.and_then(|generator| generator.kind));
        called.session.say(answer(
            request,
            answer::Body::WorldCreated("rspigot:arena".to_owned()),
        ));
    }
    assert_eq!(
        kinds,
        vec![
            Some(v1::world_generator::Kind::Flat(v1::FlatLayers {
                layers: vec![v1::WorldLayer {
                    block: "minecraft:sand".to_owned(),
                    height: 2,
                }],
                biome: Some("minecraft:desert".to_owned()),
            })),
            Some(v1::world_generator::Kind::Preset(
                v1::LevelPreset::LargeBiomes as i32
            )),
            Some(v1::world_generator::Kind::Preset(
                v1::LevelPreset::Amplified as i32
            )),
        ]
    );
    called.finished().await;
}
