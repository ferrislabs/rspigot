mod fake_host;

use fake_host::*;
use rspigot_plugin::{BlockPos, Uuid};
use rspigot_plugin_protocol::v1::{
    self, answer, extra_answer, extra_question, from_plugin, question, world_order,
};

const HERO: u128 = 77;

fn extra_query(query: extra_question::Query) -> question::Question {
    question::Question::Extra(v1::ExtraQuestion { query: Some(query) })
}

fn extra_body(body: extra_answer::Answer) -> answer::Body {
    answer::Body::Extra(v1::ExtraAnswer { answer: Some(body) })
}

fn worldly(order: world_order::Order) -> from_plugin::Body {
    from_plugin::Body::World(v1::WorldOrder { order: Some(order) })
}

fn config(total: f32) -> v1::TrialConfigInfo {
    v1::TrialConfigInfo {
        spawn_range: 4,
        total_mobs: total,
        simultaneous_mobs: 2.0,
        total_mobs_per_player: 2.0,
        simultaneous_mobs_per_player: 1.0,
        ticks_between_spawn: 40,
    }
}

#[tokio::test]
async fn raid_and_trial_spawner_orders_go_on_the_wire() {
    let mut called = calling(|player| {
        Box::pin(async move {
            let world = player.world.info();
            world.set_raid_bad_omen_level(2, 4);
            let pos = BlockPos { x: 1, y: 2, z: 3 };
            world.set_trial_spawner_cooldown_length(pos, 300);
            world.set_trial_spawner_required_player_range(pos, 20);
        })
    })
    .await;

    for expected in [
        worldly(world_order::Order::SetRaidOmenLevel(v1::RaidOmenLevel {
            raid: 2,
            level: 4,
        })),
        worldly(world_order::Order::EditTrialSpawner(v1::TrialSpawnerEdit {
            pos: Some(v1::BlockPos { x: 1, y: 2, z: 3 }),
            cooldown_length: Some(300),
            required_player_range: None,
        })),
        worldly(world_order::Order::EditTrialSpawner(v1::TrialSpawnerEdit {
            pos: Some(v1::BlockPos { x: 1, y: 2, z: 3 }),
            cooldown_length: None,
            required_player_range: Some(20),
        })),
    ] {
        assert_eq!(called.session.hear().await, expected);
    }
    called.finished().await;
}

#[tokio::test]
async fn offline_players_raids_and_trial_spawners_are_read() {
    let target = Uuid::from_u128(5);
    let mut called = calling(|player| {
        Box::pin(async move {
            let target = Uuid::from_u128(5);
            let server = player.server();
            let record = server.get_offline_player(target).await.unwrap();
            assert_eq!(record.name.as_deref(), Some("Alex"));
            assert_eq!(
                (record.first_played_ms, record.last_played_ms),
                (1000, 2000)
            );
            assert!(record.has_played_before && !record.online);
            let listed = server.get_offline_players().await.unwrap();
            assert_eq!(listed[0].name, "Alex");
            assert!(!listed[0].online);
            let world = player.world.info();
            let raids = world.get_raids().await.unwrap();
            assert_eq!(raids[0].raid.id, 3);
            assert_eq!(raids[0].raid.bad_omen_level, 2);
            assert_eq!(raids[0].heroes, vec![Uuid::from_u128(HERO)]);
            let trial = world
                .get_trial_spawner(BlockPos { x: 1, y: 2, z: 3 })
                .await
                .unwrap();
            assert_eq!(trial.state, "cooldown");
            assert_eq!(
                (trial.cooldown_length, trial.required_player_range),
                (100, 14)
            );
            assert_eq!(trial.remaining_cooldown, 55);
            assert_eq!(trial.normal.total_mobs, 6.0);
            assert_eq!(trial.ominous_config.total_mobs, 12.0);
            assert_eq!(trial.tracked_players, vec![target]);
        })
    })
    .await;

    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::OfflinePlayer(target.to_string()))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::OfflinePlayer(v1::OfflineInfo {
            uuid: target.to_string(),
            name: Some("Alex".to_owned()),
            first_played_ms: 1000,
            last_played_ms: 2000,
            has_played_before: true,
            online: false,
        })),
    ));
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::OfflinePlayers(v1::Empty {}))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::OfflinePlayers(v1::OfflineList {
            players: vec![v1::OfflineEntry {
                uuid: target.to_string(),
                name: "Alex".to_owned(),
                online: false,
            }],
        })),
    ));
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::Raids(v1::Empty {}))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::Raids(v1::RaidList {
            raids: vec![v1::RaidInfo {
                raid: Some(v1::RaidRef {
                    id: 3,
                    world: "minecraft:overworld".to_owned(),
                    center: Some(v1::BlockPos { x: 8, y: 64, z: 8 }),
                    status: "ongoing".to_owned(),
                    started: true,
                    active_ticks: 10,
                    bad_omen_level: 2,
                    spawned_groups: 1,
                    total_groups: 3,
                    total_health: 20.0,
                }),
                heroes: vec![Uuid::from_u128(HERO).to_string()],
            }],
        })),
    ));
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::TrialSpawner(v1::BlockPos {
            x: 1,
            y: 2,
            z: 3
        }))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::TrialSpawner(v1::TrialSpawnerInfo {
            state: "cooldown".to_owned(),
            ominous: false,
            cooldown_length: 100,
            required_player_range: 14,
            remaining_cooldown: 55,
            tracked_players: vec![target.to_string()],
            tracked_entities: Vec::new(),
            normal: Some(config(6.0)),
            ominous_config: Some(config(12.0)),
        })),
    ));
    called.finished().await;
}
