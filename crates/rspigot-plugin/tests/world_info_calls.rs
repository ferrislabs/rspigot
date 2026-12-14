mod fake_host;

use fake_host::*;
use rspigot_plugin::{GameMode, HeightMap};
use rspigot_plugin_protocol::v1::{
    self, answer, extra_answer, extra_question, from_plugin, question, world_order,
};

fn worldly(order: world_order::Order) -> from_plugin::Body {
    from_plugin::Body::World(v1::WorldOrder { order: Some(order) })
}

fn extra_query(query: extra_question::Query) -> question::Question {
    question::Question::Extra(v1::ExtraQuestion { query: Some(query) })
}

fn extra_body(body: extra_answer::Answer) -> answer::Body {
    answer::Body::Extra(v1::ExtraAnswer { answer: Some(body) })
}

#[tokio::test]
async fn weather_durations_and_chunk_tickets_go_on_the_wire() {
    let mut called = calling(|player| {
        Box::pin(async move {
            let world = &player.world;
            world.info().set_weather_duration(1200);
            world.info().set_thunder_duration(700);
            world.info().set_clear_weather_duration(300);
            world.chunk_tickets().add(3, -4);
            world.chunk_tickets().remove(3, -4);
            world.chunk_tickets().remove_all();
        })
    })
    .await;

    for expected in [
        worldly(world_order::Order::SetWeatherDuration(1200)),
        worldly(world_order::Order::SetThunderDuration(700)),
        worldly(world_order::Order::SetClearWeatherDuration(300)),
        worldly(world_order::Order::AddChunkTicket(v1::ChunkCoords {
            x: 3,
            z: -4,
        })),
        worldly(world_order::Order::RemoveChunkTicket(v1::ChunkCoords {
            x: 3,
            z: -4,
        })),
        worldly(world_order::Order::RemoveChunkTickets(v1::Empty {})),
    ] {
        assert_eq!(called.session.hear().await, expected);
    }
    called.finished().await;
}

#[tokio::test]
async fn the_world_info_height_tickets_border_and_server_config_are_read() {
    let mut called = calling(|player| {
        Box::pin(async move {
            let world = &player.world;
            let info = world.info().get_state().await.unwrap();
            assert_eq!(
                (info.min_height, info.max_height, info.sea_level),
                (-64, 320, 63)
            );
            assert_eq!(info.weather_duration, 1200);
            assert_eq!(info.border.size, 80.0);
            let y = world
                .info()
                .get_highest_block_y(5, -6, HeightMap::OceanFloor)
                .await
                .unwrap();
            assert_eq!(y, 63);
            assert_eq!(world.chunk_tickets().get().await.unwrap(), vec![(1, 2)]);
            let border = world.border.get_state().await.unwrap();
            assert_eq!(border.warning_distance, 9);
            let config = player.server().get_config().await.unwrap();
            assert_eq!(config.view_distance, 6);
            assert_eq!(config.default_game_mode, GameMode::Creative);
            assert_eq!(config.port, 25565);
        })
    })
    .await;

    let border = v1::BorderInfo {
        center_x: 1.0,
        center_z: 2.0,
        size: 80.0,
        damage_amount: 0.2,
        damage_buffer: 5.0,
        warning_distance: 9,
        warning_time_ticks: 300,
    };
    let info = v1::WorldInfo {
        min_height: -64,
        max_height: 320,
        sea_level: 63,
        weather_duration: 1200,
        thunder_duration: 0,
        clear_weather_duration: 0,
        border: Some(border),
    };
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::WorldInfo(v1::Empty {}))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::WorldInfo(info)),
    ));
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::Height(v1::HeightQuery {
            x: 5,
            z: -6,
            heightmap: v1::Heightmap::OceanFloor as i32,
        }))
    );
    called
        .session
        .say(answer(request, extra_body(extra_answer::Answer::Count(63))));
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::ChunkTickets(v1::Empty {}))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::ChunkTickets(v1::TicketList {
            chunks: vec![v1::ChunkCoords { x: 1, z: 2 }],
        })),
    ));
    let (request, _) = called.session.asked().await;
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::WorldInfo(info)),
    ));
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::ServerConfig(v1::Empty {}))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::ServerConfig(v1::ServerConfig {
            view_distance: 6,
            simulation_distance: 4,
            motd: "hello".to_owned(),
            allow_flight: false,
            allow_nether: true,
            allow_end: true,
            default_game_mode: v1::GameMode::Creative as i32,
            spawn_radius: 16,
            hardcore: false,
            port: 25565,
        })),
    ));
    called.finished().await;
}
