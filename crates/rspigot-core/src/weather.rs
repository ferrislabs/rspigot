use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use crate::commands::Weather;
use crate::config::LevelData;
use crate::events::{ClientEvent, GameEvent};
use crate::ports::ClientLink;
use crate::server::{Audience, Server};
use rspigot_domain::player::PlayerId;

const RAIN_DELAY: (i32, i32) = (12_000, 180_000);
const RAIN_DURATION: (i32, i32) = (12_000, 24_000);
const THUNDER_DELAY: (i32, i32) = (12_000, 180_000);
const THUNDER_DURATION: (i32, i32) = (3_600, 15_600);
const WEATHER_SALT: u64 = 0x57EA_7E12_C1C1_E5A1;

fn weather_rng(game_time: i64) -> StdRng {
    StdRng::seed_from_u64((game_time as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ WEATHER_SALT)
}

fn sample(rng: &mut impl Rng, (low, high): (i32, i32)) -> i32 {
    rng.random_range(low..=high)
}

fn count_down(
    time: &mut i32,
    on: &mut bool,
    rng: &mut impl Rng,
    delay: (i32, i32),
    duration: (i32, i32),
) {
    if *time > 0 {
        *time -= 1;
        if *time == 0 {
            *on = !*on;
        }
    } else {
        *time = sample(rng, if *on { duration } else { delay });
    }
}

pub(crate) fn advance(level: &mut LevelData, rng: &mut impl Rng) -> (bool, bool) {
    let mut raining = level.raining;
    let mut thundering = level.thundering;
    if level.clear_weather_time > 0 {
        level.clear_weather_time -= 1;
        level.thunder_time = i32::from(!thundering);
        level.rain_time = i32::from(!raining);
        return (false, false);
    }
    count_down(
        &mut level.thunder_time,
        &mut thundering,
        rng,
        THUNDER_DELAY,
        THUNDER_DURATION,
    );
    count_down(
        &mut level.rain_time,
        &mut raining,
        rng,
        RAIN_DELAY,
        RAIN_DURATION,
    );
    (raining, thundering)
}

pub(crate) fn set_cycle(
    level: &mut LevelData,
    rng: &mut impl Rng,
    weather: Weather,
    duration: Option<i32>,
) {
    let (clear, rain) = match weather {
        Weather::Clear => (duration.unwrap_or_else(|| sample(rng, RAIN_DELAY)), 0),
        Weather::Rain => (0, duration.unwrap_or_else(|| sample(rng, RAIN_DURATION))),
        Weather::Thunder => (0, duration.unwrap_or_else(|| sample(rng, THUNDER_DURATION))),
    };
    level.clear_weather_time = clear;
    level.rain_time = rain;
    level.thunder_time = rain;
}

const FADE_STEP: f32 = 0.01;
const RAIN_THRESHOLD: f32 = 0.2;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Fade {
    pub(crate) was_raining: bool,
    pub(crate) raining_now: bool,
    pub(crate) rain_changed: bool,
    pub(crate) thunder_changed: bool,
}

pub(crate) fn prepare(level: &mut LevelData) {
    level.rain_level = if level.raining { 1.0 } else { 0.0 };
    level.thunder_level = if level.thundering { 1.0 } else { 0.0 };
}

fn fade_toward(value: &mut f32, up: bool) -> bool {
    let before = *value;
    let step = if up { FADE_STEP } else { -FADE_STEP };
    *value = (before + step).clamp(0.0, 1.0);
    *value != before
}

pub(crate) fn fade(level: &mut LevelData) -> Fade {
    let was_raining = level.rain_level > RAIN_THRESHOLD;
    let rain_changed = fade_toward(&mut level.rain_level, level.raining);
    let thunder_changed = fade_toward(&mut level.thunder_level, level.thundering);
    Fade {
        was_raining,
        raining_now: level.rain_level > RAIN_THRESHOLD,
        rain_changed,
        thunder_changed,
    }
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn tick_weather(&mut self) {
        if !self.world.dimension.can_have_weather() {
            return;
        }
        if self.config.rules.advance_weather {
            let mut rng = weather_rng(self.world.level.game_time);
            let (raining, thundering) = advance(&mut self.world.level, &mut rng);
            if raining != self.world.level.raining || thundering != self.world.level.thundering {
                self.change_weather(raining, thundering);
            }
        }
        let step = fade(&mut self.world.level);
        self.send_fade(step);
    }

    fn send_fade(&mut self, step: Fade) {
        if !step.rain_changed && !step.thunder_changed && step.was_raining == step.raining_now {
            return;
        }
        let key = self.world.dimension.key.clone();
        let rain = self.world.level.rain_level;
        let thunder = self.world.level.thunder_level;
        let mut events = Vec::with_capacity(3);
        if step.was_raining != step.raining_now {
            events.push(ClientEvent::GameEvent(if step.raining_now {
                GameEvent::StartRaining
            } else {
                GameEvent::StopRaining
            }));
        }
        if step.rain_changed {
            events.push(ClientEvent::GameEvent(GameEvent::RainLevelChange(rain)));
        }
        if step.thunder_changed {
            events.push(ClientEvent::GameEvent(GameEvent::ThunderLevelChange(
                thunder,
            )));
        }
        let viewers: Vec<PlayerId> = self
            .players
            .iter()
            .filter(|(id, player)| player.dim == key && !self.plugins.views.has_weather(**id))
            .map(|(id, _)| *id)
            .collect();
        for event in events {
            for id in &viewers {
                self.push(Audience::One(*id), event.clone());
            }
        }
    }

    pub(crate) fn command_weather(&mut self, weather: Weather, duration: Option<i32>) {
        let mut rng = weather_rng(self.world.level.game_time);
        set_cycle(&mut self.world.level, &mut rng, weather, duration);
        self.change_weather(weather != Weather::Clear, weather == Weather::Thunder);
    }

    pub(crate) fn reset_weather_cycle(&mut self) {
        self.world.level.rain_time = 0;
        self.world.level.thunder_time = 0;
        self.change_weather(false, false);
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::config::GameConfig;
    use crate::status::StatusBoard;
    use crate::world_state::tests::Quiet;

    fn rain_time_after_ticks(advance_weather: bool) -> i32 {
        let mut config = GameConfig {
            chunk_workers: 1,
            spawn_chunk_radius: 1,
            ..GameConfig::default()
        };
        config.rules.advance_weather = advance_weather;
        let level = LevelData {
            rain_time: 10,
            thunder_time: 10,
            ..LevelData::default()
        };
        let mut server: Server<Quiet> = Server::new(
            config,
            level,
            Arc::new(Quiet),
            Arc::new(Quiet),
            StatusBoard::new(1),
        );
        server.wait_for_spawn(Duration::from_secs(10));
        for _ in 0..3 {
            server.tick_weather();
        }
        server.world.level.rain_time
    }

    #[test]
    fn the_advance_weather_rule_freezes_the_natural_cycle() {
        assert_eq!(rain_time_after_ticks(true), 7);
        assert_eq!(rain_time_after_ticks(false), 10);
    }

    fn rng() -> StdRng {
        StdRng::seed_from_u64(7)
    }

    #[test]
    fn the_rain_timer_counts_down_then_flips_the_rain_and_draws_a_duration() {
        let mut level = LevelData {
            rain_time: 2,
            thunder_time: 5,
            ..LevelData::default()
        };
        let mut rng = rng();
        assert_eq!(advance(&mut level, &mut rng), (false, false));
        assert_eq!(level.rain_time, 1);
        assert_eq!(advance(&mut level, &mut rng), (true, false));
        assert_eq!(level.rain_time, 0);
        level.raining = true;
        assert_eq!(advance(&mut level, &mut rng), (true, false));
        assert!((12_000..=24_000).contains(&level.rain_time));
    }

    #[test]
    fn the_rain_flips_back_when_the_duration_runs_out() {
        let mut level = LevelData {
            raining: true,
            rain_time: 1,
            thunder_time: 5,
            ..LevelData::default()
        };
        assert_eq!(advance(&mut level, &mut rng()), (false, false));
        assert_eq!(level.rain_time, 0);
        level.raining = false;
        advance(&mut level, &mut rng());
        assert!((12_000..=180_000).contains(&level.rain_time));
    }

    #[test]
    fn a_thunderstorm_draws_its_duration_from_the_thunder_range() {
        let mut level = LevelData {
            thundering: true,
            rain_time: 5,
            ..LevelData::default()
        };
        advance(&mut level, &mut rng());
        assert!((3_600..=15_600).contains(&level.thunder_time));
    }

    #[test]
    fn the_clear_weather_time_keeps_the_sky_clear_while_it_counts_down() {
        let mut level = LevelData {
            raining: true,
            thundering: true,
            clear_weather_time: 2,
            rain_time: 1,
            thunder_time: 1,
            ..LevelData::default()
        };
        let mut rng = rng();
        assert_eq!(advance(&mut level, &mut rng), (false, false));
        assert_eq!(level.clear_weather_time, 1);
        assert_eq!((level.rain_time, level.thunder_time), (0, 0));
        level.raining = false;
        level.thundering = false;
        assert_eq!(advance(&mut level, &mut rng), (false, false));
        assert_eq!(level.clear_weather_time, 0);
        assert_eq!((level.rain_time, level.thunder_time), (1, 1));
        assert_eq!(advance(&mut level, &mut rng), (true, true));
    }

    #[test]
    fn a_command_with_a_duration_sets_the_timers() {
        let mut level = LevelData::default();
        set_cycle(&mut level, &mut rng(), Weather::Clear, Some(100));
        assert_eq!(
            (
                level.clear_weather_time,
                level.rain_time,
                level.thunder_time
            ),
            (100, 0, 0)
        );
        set_cycle(&mut level, &mut rng(), Weather::Rain, Some(200));
        assert_eq!(
            (
                level.clear_weather_time,
                level.rain_time,
                level.thunder_time
            ),
            (0, 200, 200)
        );
        set_cycle(&mut level, &mut rng(), Weather::Thunder, Some(300));
        assert_eq!(
            (
                level.clear_weather_time,
                level.rain_time,
                level.thunder_time
            ),
            (0, 300, 300)
        );
    }

    #[test]
    fn a_command_without_a_duration_draws_the_vanilla_range() {
        let mut level = LevelData::default();
        for seed in 0..50 {
            let mut rng = StdRng::seed_from_u64(seed);
            set_cycle(&mut level, &mut rng, Weather::Clear, None);
            assert!((12_000..=180_000).contains(&level.clear_weather_time));
            set_cycle(&mut level, &mut rng, Weather::Rain, None);
            assert!((12_000..=24_000).contains(&level.rain_time));
            set_cycle(&mut level, &mut rng, Weather::Thunder, None);
            assert!((3_600..=15_600).contains(&level.thunder_time));
        }
    }

    #[test]
    fn prepare_starts_a_raining_or_thundering_world_at_full_level() {
        let mut level = LevelData {
            raining: true,
            ..LevelData::default()
        };
        prepare(&mut level);
        assert_eq!((level.rain_level, level.thunder_level), (1.0, 0.0));
        level.thundering = true;
        prepare(&mut level);
        assert_eq!((level.rain_level, level.thunder_level), (1.0, 1.0));
        level.raining = false;
        level.thundering = false;
        prepare(&mut level);
        assert_eq!((level.rain_level, level.thunder_level), (0.0, 0.0));
    }

    #[test]
    fn fade_moves_the_levels_by_one_hundredth_toward_the_flags() {
        let mut level = LevelData {
            raining: true,
            ..LevelData::default()
        };
        let fade_one = fade(&mut level);
        assert_eq!(level.rain_level, 0.01);
        assert_eq!(level.thunder_level, 0.0);
        assert!(fade_one.rain_changed);
        assert!(!fade_one.thunder_changed);
        level.thundering = true;
        fade(&mut level);
        assert_eq!(level.rain_level, 0.02);
        assert_eq!(level.thunder_level, 0.01);
        level.raining = false;
        level.thundering = false;
        fade(&mut level);
        assert_eq!(level.rain_level, 0.02 - 0.01);
        assert_eq!(level.thunder_level, 0.0);
    }

    #[test]
    fn fade_clamps_the_levels_between_zero_and_one() {
        let mut level = LevelData {
            raining: true,
            thundering: true,
            rain_level: 0.995,
            thunder_level: 1.0,
            ..LevelData::default()
        };
        let top = fade(&mut level);
        assert_eq!((level.rain_level, level.thunder_level), (1.0, 1.0));
        assert!(top.rain_changed);
        assert!(!top.thunder_changed);
        let again = fade(&mut level);
        assert!(!again.rain_changed && !again.thunder_changed);
        level.raining = false;
        level.thundering = false;
        level.rain_level = 0.004;
        level.thunder_level = 0.0;
        let bottom = fade(&mut level);
        assert_eq!((level.rain_level, level.thunder_level), (0.0, 0.0));
        assert!(bottom.rain_changed);
        assert!(!bottom.thunder_changed);
    }

    #[test]
    fn fade_reports_the_crossing_of_the_one_fifth_threshold() {
        let mut level = LevelData {
            raining: true,
            rain_level: 0.2,
            ..LevelData::default()
        };
        let up = fade(&mut level);
        assert!(!up.was_raining && up.raining_now);
        let steady = fade(&mut level);
        assert!(steady.was_raining && steady.raining_now);
        level.raining = false;
        level.rain_level = 0.21;
        let down = fade(&mut level);
        assert!(down.was_raining && !down.raining_now);
    }
}
