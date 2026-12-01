mod common;

use common::*;
use rspigot_core::commands::Weather;
use rspigot_core::events::{ClientEvent, GameEvent};
use rspigot_core::plugins::{Order, PlayerAction, PlayerOrder, WorldOrder};

fn set_weather(s: &mut Scene, weather: Weather) {
    s.act(Order::World(WorldOrder::SetWeather(weather)));
}

fn weather_events(player: &Player) -> Vec<GameEvent> {
    player
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::GameEvent(
                event @ (GameEvent::StartRaining
                | GameEvent::StopRaining
                | GameEvent::RainLevelChange(_)
                | GameEvent::ThunderLevelChange(_)),
            ) => Some(event),
            _ => None,
        })
        .collect()
}

fn rain_levels(events: &[GameEvent]) -> Vec<f32> {
    events
        .iter()
        .filter_map(|event| match event {
            GameEvent::RainLevelChange(level) => Some(*level),
            _ => None,
        })
        .collect()
}

fn thunder_levels(events: &[GameEvent]) -> Vec<f32> {
    events
        .iter()
        .filter_map(|event| match event {
            GameEvent::ThunderLevelChange(level) => Some(*level),
            _ => None,
        })
        .collect()
}

fn count(events: &[GameEvent], wanted: &GameEvent) -> usize {
    events.iter().filter(|event| *event == wanted).count()
}

fn per_tick_rain(s: &mut Scene, ticks: u32) -> Vec<Vec<GameEvent>> {
    let alice = s.players[0].clone();
    (0..ticks)
        .map(|_| {
            s.tick(1);
            weather_events(&alice)
        })
        .collect()
}

#[test]
fn the_rain_level_rises_by_one_hundredth_each_tick_then_stops_at_one() {
    let mut s = scene(&["Alice"]);
    set_weather(&mut s, Weather::Rain);
    let ticks = per_tick_rain(&mut s, 110);
    let levels: Vec<f32> = ticks
        .iter()
        .flat_map(|events| rain_levels(events))
        .collect();
    assert!(levels.len() >= 100);
    assert!((levels[0] - 0.01).abs() < 1e-6);
    for pair in levels.windows(2) {
        assert!(pair[1] > pair[0]);
        assert!((pair[1] - pair[0] - 0.01).abs() < 1e-4 || pair[1] == 1.0);
    }
    assert_eq!(*levels.last().unwrap(), 1.0);
    assert!(levels.len() <= 101);
    assert!(ticks[105..].iter().all(|events| events.is_empty()));
    for events in &ticks {
        assert!(rain_levels(events).len() <= 1);
    }
}

#[test]
fn the_rain_level_falls_by_one_hundredth_each_tick_when_the_rain_stops() {
    let mut s = scene(&["Alice"]);
    set_weather(&mut s, Weather::Rain);
    per_tick_rain(&mut s, 110);
    set_weather(&mut s, Weather::Clear);
    let ticks = per_tick_rain(&mut s, 110);
    let levels: Vec<f32> = ticks
        .iter()
        .flat_map(|events| rain_levels(events))
        .collect();
    assert!((levels[0] - 0.99).abs() < 1e-4);
    for pair in levels.windows(2) {
        assert!(pair[1] < pair[0]);
    }
    assert_eq!(*levels.last().unwrap(), 0.0);
    assert!(ticks[105..].iter().all(|events| events.is_empty()));
}

#[test]
fn the_thunder_level_fades_in_and_out_like_the_rain() {
    let mut s = scene(&["Alice"]);
    set_weather(&mut s, Weather::Thunder);
    let ticks = per_tick_rain(&mut s, 110);
    let up: Vec<f32> = ticks
        .iter()
        .flat_map(|events| thunder_levels(events))
        .collect();
    assert!((up[0] - 0.01).abs() < 1e-6);
    assert_eq!(*up.last().unwrap(), 1.0);
    set_weather(&mut s, Weather::Clear);
    let ticks = per_tick_rain(&mut s, 110);
    let down: Vec<f32> = ticks
        .iter()
        .flat_map(|events| thunder_levels(events))
        .collect();
    assert!((down[0] - 0.99).abs() < 1e-4);
    assert_eq!(*down.last().unwrap(), 0.0);
}

#[test]
fn start_raining_is_sent_once_when_the_level_first_passes_one_fifth() {
    let mut s = scene(&["Alice"]);
    set_weather(&mut s, Weather::Rain);
    let ticks = per_tick_rain(&mut s, 110);
    let all: Vec<GameEvent> = ticks.iter().flatten().cloned().collect();
    assert_eq!(count(&all, &GameEvent::StartRaining), 1);
    assert_eq!(count(&all, &GameEvent::StopRaining), 0);
    let first = ticks
        .iter()
        .position(|events| events.contains(&GameEvent::StartRaining))
        .unwrap();
    assert!((19..=21).contains(&first));
    assert!(rain_levels(&ticks[first])[0] > 0.2);
    assert!(rain_levels(&ticks[first - 1])[0] <= 0.2);
}

#[test]
fn stop_raining_is_sent_once_when_the_level_falls_back_under_one_fifth() {
    let mut s = scene(&["Alice"]);
    set_weather(&mut s, Weather::Rain);
    per_tick_rain(&mut s, 110);
    set_weather(&mut s, Weather::Clear);
    let ticks = per_tick_rain(&mut s, 110);
    let all: Vec<GameEvent> = ticks.iter().flatten().cloned().collect();
    assert_eq!(count(&all, &GameEvent::StopRaining), 1);
    assert_eq!(count(&all, &GameEvent::StartRaining), 0);
    let at = ticks
        .iter()
        .position(|events| events.contains(&GameEvent::StopRaining))
        .unwrap();
    assert!(rain_levels(&ticks[at])[0] <= 0.2);
}

#[test]
fn the_fade_continues_while_the_weather_cycle_is_frozen() {
    let mut s = scene_on(
        configured(|config| config.rules.advance_weather = false),
        &["Alice"],
        Vec::new(),
    );
    set_weather(&mut s, Weather::Rain);
    let ticks = per_tick_rain(&mut s, 110);
    let levels: Vec<f32> = ticks
        .iter()
        .flat_map(|events| rain_levels(events))
        .collect();
    assert_eq!(*levels.last().unwrap(), 1.0);
    assert!(levels.len() >= 100);
}

#[test]
fn a_player_joining_at_half_rain_receives_the_current_levels() {
    let mut s = scene(&["Alice"]);
    set_weather(&mut s, Weather::Rain);
    per_tick_rain(&mut s, 50);
    let bob = arrive(&mut s.server, "Bob");
    s.server.deliver();
    let events = weather_events(&bob);
    assert_eq!(events[0], GameEvent::StartRaining);
    match events[1] {
        GameEvent::RainLevelChange(level) => assert!((level - 0.5).abs() < 0.02),
        ref other => panic!("expected the rain level, got {other:?}"),
    }
    assert_eq!(events[2], GameEvent::ThunderLevelChange(0.0));
}

#[test]
fn a_player_joining_under_one_fifth_of_rain_receives_no_rain_start() {
    let mut s = scene(&["Alice"]);
    set_weather(&mut s, Weather::Rain);
    per_tick_rain(&mut s, 10);
    let bob = arrive(&mut s.server, "Bob");
    s.server.deliver();
    assert!(weather_events(&bob).is_empty());
}

#[test]
fn a_world_loaded_raining_starts_at_full_rain_level() {
    let server = configured_level(|_| {}, |level| level.raining = true);
    let mut s = scene_on(server, &[], Vec::new());
    let bob = arrive(&mut s.server, "Bob");
    s.server.deliver();
    let events = weather_events(&bob);
    assert_eq!(
        events,
        [
            GameEvent::StartRaining,
            GameEvent::RainLevelChange(1.0),
            GameEvent::ThunderLevelChange(0.0)
        ]
    );
}

#[test]
fn a_world_loaded_thundering_starts_at_full_thunder_level() {
    let server = configured_level(
        |_| {},
        |level| {
            level.raining = true;
            level.thundering = true;
        },
    );
    let mut s = scene_on(server, &[], Vec::new());
    let bob = arrive(&mut s.server, "Bob");
    s.server.deliver();
    assert_eq!(thunder_levels(&weather_events(&bob)), [1.0]);
}

#[test]
fn a_player_with_a_personal_weather_receives_no_fade() {
    let mut s = scene(&["Alice", "Bob"]);
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    s.act(to(
        &alice,
        PlayerOrder::Action(PlayerAction::SetWeather(Weather::Clear)),
    ));
    s.tick(1);
    alice.link.take();
    bob.link.take();
    set_weather(&mut s, Weather::Rain);
    s.tick(30);
    let seen = weather_events(&alice);
    assert_eq!(count(&seen, &GameEvent::StartRaining), 0, "{seen:?}");
    assert!(
        rain_levels(&seen).iter().all(|level| *level == 0.0),
        "{seen:?}"
    );
    assert!(!rain_levels(&weather_events(&bob)).is_empty());
}
