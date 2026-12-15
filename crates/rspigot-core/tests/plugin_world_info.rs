mod common;

use common::*;
use rspigot_core::plugins::{
    Answer, BorderOrder, ExtraAnswer, ExtraQuestion, Order, Question, ServerConfigView,
    WorldAction, WorldInfoView, WorldOrder,
};
use rspigot_domain::ChunkPos;
use rspigot_domain::chunk::HeightmapKind;
use rspigot_domain::player::GameMode;

const FLOOR_TOP: i32 = 63;
const UNLOAD_TICKS: u32 = 400;

fn world(s: &mut Scene, action: WorldAction) {
    s.act(Order::World(WorldOrder::Action(action)));
}

fn info(s: &mut Scene) -> WorldInfoView {
    match s.ask(Question::Extra(ExtraQuestion::WorldInfo)) {
        Answer::Extra(ExtraAnswer::WorldInfo(info)) => info,
        other => panic!("expected a world info, got {other:?}"),
    }
}

fn config(s: &mut Scene) -> ServerConfigView {
    match s.ask(Question::Extra(ExtraQuestion::ServerConfig)) {
        Answer::Extra(ExtraAnswer::ServerConfig(config)) => config,
        other => panic!("expected a server config, got {other:?}"),
    }
}

fn height(s: &mut Scene, x: i32, z: i32, kind: HeightmapKind) -> i32 {
    match s.ask(Question::Extra(ExtraQuestion::Height { x, z, kind })) {
        Answer::Extra(ExtraAnswer::Count(y)) => y,
        other => panic!("expected a height, got {other:?}"),
    }
}

fn tickets(s: &mut Scene) -> Vec<ChunkPos> {
    match s.ask(Question::Extra(ExtraQuestion::ChunkTickets)) {
        Answer::Extra(ExtraAnswer::ChunkTickets(held)) => held,
        other => panic!("expected tickets, got {other:?}"),
    }
}

fn loaded(s: &mut Scene, pos: ChunkPos) -> bool {
    match s.ask(Question::Extra(ExtraQuestion::Chunk { pos, load: false })) {
        Answer::Extra(ExtraAnswer::Chunk { loaded, .. }) => loaded,
        other => panic!("expected a chunk, got {other:?}"),
    }
}

#[test]
fn every_heightmap_reports_the_top_block_of_the_floor() {
    let mut s = scene(&["Alice"]);
    for kind in HeightmapKind::ALL {
        assert_eq!(height(&mut s, 3, -5, kind), FLOOR_TOP, "{kind:?}");
    }
}

#[test]
fn a_height_in_an_unloaded_chunk_loads_it() {
    let mut s = scene(&["Alice"]);
    assert_eq!(
        height(&mut s, 640, 640, HeightmapKind::MotionBlocking),
        FLOOR_TOP
    );
}

#[test]
fn the_world_info_gives_the_height_range_sea_level_and_weather_timers() {
    let mut s = scene(&["Alice"]);
    let view = info(&mut s);
    assert_eq!(view.min_height, -64);
    assert_eq!(view.max_height, 320);
    assert_eq!(view.sea_level, 63);

    world(&mut s, WorldAction::SetWeatherDuration(1200));
    world(&mut s, WorldAction::SetThunderDuration(700));
    world(&mut s, WorldAction::SetClearWeatherDuration(300));
    let view = info(&mut s);
    assert_eq!(
        (
            view.weather_duration,
            view.thunder_duration,
            view.clear_weather_duration
        ),
        (1200, 700, 300)
    );
}

#[test]
fn the_world_info_reports_the_border_the_plugin_set() {
    let mut s = scene(&["Alice"]);
    world(
        &mut s,
        WorldAction::Border(BorderOrder::Resize {
            size: 80.0,
            ticks: 0,
        }),
    );
    world(
        &mut s,
        WorldAction::Border(BorderOrder::SetCenter { x: 10.0, z: -4.0 }),
    );
    world(
        &mut s,
        WorldAction::Border(BorderOrder::SetDamageAmount(1.5)),
    );
    world(
        &mut s,
        WorldAction::Border(BorderOrder::SetDamageBuffer(2.0)),
    );
    world(
        &mut s,
        WorldAction::Border(BorderOrder::SetWarningDistance(9)),
    );
    world(&mut s, WorldAction::Border(BorderOrder::SetWarningTime(40)));

    let border = info(&mut s).border;

    assert_eq!(border.size, 80.0);
    assert_eq!(border.center, (10.0, -4.0));
    assert_eq!(border.damage_amount, 1.5);
    assert_eq!(border.damage_buffer, 2.0);
    assert_eq!(border.warning_distance, 9);
    assert_eq!(border.warning_time, 40);
}

#[test]
fn the_server_config_reads_what_the_server_was_started_with() {
    let mut s = scene_on(
        configured(|config| {
            config.view_distance = 6;
            config.simulation_distance = 4;
            config.motd = "hello".to_owned();
            config.allow_flight = true;
            config.allow_nether = false;
            config.allow_end = false;
            config.default_game_mode = GameMode::Creative;
            config.spawn_protection = 7;
            config.hardcore = true;
            config.server_port = 25570;
        }),
        &["Alice"],
        Vec::new(),
    );

    let config = config(&mut s);

    assert_eq!(config.view_distance, 6);
    assert_eq!(config.simulation_distance, 4);
    assert_eq!(config.motd, "hello");
    assert!(config.allow_flight && config.hardcore);
    assert!(!config.allow_nether && !config.allow_end);
    assert_eq!(config.default_game_mode, GameMode::Creative);
    assert_eq!(config.spawn_radius, 7);
    assert_eq!(config.port, 25570);
}

#[test]
fn a_plugin_ticket_keeps_a_far_chunk_loaded_until_it_is_removed() {
    let mut s = scene(&["Alice"]);
    let far = ChunkPos::new(40, 40);
    world(&mut s, WorldAction::AddChunkTicket(far));
    s.server.wait_for_spawn(std::time::Duration::from_secs(10));
    assert_eq!(tickets(&mut s), vec![far]);

    s.tick(UNLOAD_TICKS);
    assert!(loaded(&mut s, far));

    world(&mut s, WorldAction::RemoveChunkTicket(far));
    assert!(tickets(&mut s).is_empty());
    s.tick(UNLOAD_TICKS);
    assert!(!loaded(&mut s, far));
}

#[test]
fn adding_the_same_ticket_twice_holds_it_once() {
    let mut s = scene(&["Alice"]);
    let far = ChunkPos::new(-40, 40);
    world(&mut s, WorldAction::AddChunkTicket(far));
    world(&mut s, WorldAction::AddChunkTicket(far));
    s.server.wait_for_spawn(std::time::Duration::from_secs(10));

    world(&mut s, WorldAction::RemoveChunkTicket(far));
    s.tick(UNLOAD_TICKS);

    assert!(!loaded(&mut s, far));
}

#[test]
fn removing_all_tickets_releases_every_chunk_of_the_plugin() {
    let mut s = scene(&["Alice"]);
    let (a, b) = (ChunkPos::new(40, 0), ChunkPos::new(0, 40));
    world(&mut s, WorldAction::AddChunkTicket(a));
    world(&mut s, WorldAction::AddChunkTicket(b));
    s.server.wait_for_spawn(std::time::Duration::from_secs(10));
    assert_eq!(tickets(&mut s).len(), 2);

    world(&mut s, WorldAction::RemoveChunkTickets);
    s.tick(UNLOAD_TICKS);

    assert!(tickets(&mut s).is_empty());
    assert!(!loaded(&mut s, a) && !loaded(&mut s, b));
}

#[test]
fn the_tickets_of_a_plugin_that_stops_are_released() {
    let mut s = scene(&["Alice"]);
    let far = ChunkPos::new(40, 40);
    world(&mut s, WorldAction::AddChunkTicket(far));
    s.server.wait_for_spawn(std::time::Duration::from_secs(10));
    s.tick(UNLOAD_TICKS);
    assert!(loaded(&mut s, far));

    s.plugin = connect(&mut s.server, 2, "observer");
    s.server
        .handle(rspigot_core::events::Inbound::PluginDisconnected { connection: 1 });
    s.tick(UNLOAD_TICKS);

    let answer = s.ask_on(
        2,
        Question::Extra(ExtraQuestion::Chunk {
            pos: far,
            load: false,
        }),
    );
    assert!(matches!(
        answer,
        Answer::Extra(ExtraAnswer::Chunk { loaded: false, .. })
    ));
}
