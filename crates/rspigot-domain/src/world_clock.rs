use std::sync::{PoisonError, RwLock};

pub const OVERWORLD: &str = "minecraft:overworld";
pub const THE_END: &str = "minecraft:the_end";
pub const CLOCKS: [&str; 2] = [OVERWORLD, THE_END];

pub const MIN_RATE: f32 = 1.0e-5;
pub const MAX_RATE: f32 = 1000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockRuntime {
    pub partial_tick: f32,
    pub rate: f32,
    pub paused: bool,
}

impl Default for ClockRuntime {
    fn default() -> Self {
        Self {
            partial_tick: 0.0,
            rate: 1.0,
            paused: false,
        }
    }
}

impl ClockRuntime {
    pub fn network_rate(&self) -> f32 {
        if self.paused { 0.0 } else { self.rate }
    }

    pub fn advance(&mut self) -> i64 {
        if self.paused {
            return 0;
        }
        self.partial_tick += self.rate;
        let whole = self.partial_tick.floor();
        self.partial_tick -= whole;
        whole as i64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeMarker {
    pub id: &'static str,
    pub ticks: i64,
    pub show_in_commands: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextKeyframe {
    pub ticks: i64,
    pub value: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextTrack {
    pub id: &'static str,
    pub keyframes: &'static [TextKeyframe],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
    pub id: &'static str,
    pub clock: &'static str,
    pub period_ticks: Option<i64>,
    pub markers: &'static [TimeMarker],
    pub tracks: &'static [TextTrack],
}

pub const WAKE_UP_MARKER: &str = "minecraft:wake_up_from_sleep";
pub const VILLAGER_ACTIVITY_TRACK: &str = "minecraft:gameplay/villager_activity";
pub const BABY_VILLAGER_ACTIVITY_TRACK: &str = "minecraft:gameplay/baby_villager_activity";

const fn frame(ticks: i64, value: &'static str) -> TextKeyframe {
    TextKeyframe { ticks, value }
}

const fn marker(id: &'static str, ticks: i64, show_in_commands: bool) -> TimeMarker {
    TimeMarker {
        id,
        ticks,
        show_in_commands,
    }
}

pub const TIMELINES: [Timeline; 4] = [
    Timeline {
        id: "minecraft:day",
        clock: OVERWORLD,
        period_ticks: Some(24_000),
        markers: &[
            marker("minecraft:day", 1000, true),
            marker("minecraft:midnight", 18_000, true),
            marker("minecraft:night", 13_000, true),
            marker("minecraft:noon", 6000, true),
            marker("minecraft:roll_village_siege", 18_000, false),
            marker("minecraft:wake_up_from_sleep", 0, false),
        ],
        tracks: &[],
    },
    Timeline {
        id: "minecraft:early_game",
        clock: OVERWORLD,
        period_ticks: None,
        markers: &[],
        tracks: &[],
    },
    Timeline {
        id: "minecraft:moon",
        clock: OVERWORLD,
        period_ticks: Some(192_000),
        markers: &[],
        tracks: &[],
    },
    Timeline {
        id: "minecraft:villager_schedule",
        clock: OVERWORLD,
        period_ticks: Some(24_000),
        markers: &[],
        tracks: &[
            TextTrack {
                id: BABY_VILLAGER_ACTIVITY_TRACK,
                keyframes: &[
                    frame(10, "minecraft:idle"),
                    frame(3000, "minecraft:play"),
                    frame(6000, "minecraft:idle"),
                    frame(10_000, "minecraft:play"),
                    frame(12_000, "minecraft:rest"),
                ],
            },
            TextTrack {
                id: VILLAGER_ACTIVITY_TRACK,
                keyframes: &[
                    frame(10, "minecraft:idle"),
                    frame(2000, "minecraft:work"),
                    frame(9000, "minecraft:meet"),
                    frame(11_000, "minecraft:idle"),
                    frame(12_000, "minecraft:rest"),
                ],
            },
        ],
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockData {
    pub clocks: &'static [&'static str],
    pub timelines: &'static [Timeline],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkerSpec {
    pub id: String,
    pub ticks: i64,
    pub show_in_commands: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackSpec {
    pub id: String,
    pub keyframes: Vec<(i64, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineSpec {
    pub id: String,
    pub clock: String,
    pub period_ticks: Option<i64>,
    pub markers: Vec<MarkerSpec>,
    pub tracks: Vec<TrackSpec>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClockSpec {
    pub clocks: Vec<String>,
    pub timelines: Vec<TimelineSpec>,
}

fn leak_str(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

impl ClockSpec {
    pub fn vanilla() -> Self {
        Self {
            clocks: VANILLA.clocks.iter().map(|id| (*id).to_owned()).collect(),
            timelines: VANILLA
                .timelines
                .iter()
                .map(|timeline| TimelineSpec {
                    id: timeline.id.to_owned(),
                    clock: timeline.clock.to_owned(),
                    period_ticks: timeline.period_ticks,
                    markers: timeline
                        .markers
                        .iter()
                        .map(|marker| MarkerSpec {
                            id: marker.id.to_owned(),
                            ticks: marker.ticks,
                            show_in_commands: marker.show_in_commands,
                        })
                        .collect(),
                    tracks: timeline
                        .tracks
                        .iter()
                        .map(|track| TrackSpec {
                            id: track.id.to_owned(),
                            keyframes: track
                                .keyframes
                                .iter()
                                .map(|key| (key.ticks, key.value.to_owned()))
                                .collect(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    pub fn put_clock(&mut self, id: &str) {
        if !self.clocks.iter().any(|known| known == id) {
            self.clocks.push(id.to_owned());
        }
    }

    pub fn put_timeline(&mut self, timeline: TimelineSpec) {
        match self
            .timelines
            .iter_mut()
            .find(|known| known.id == timeline.id)
        {
            Some(known) => *known = timeline,
            None => self.timelines.push(timeline),
        }
    }

    pub fn build(&self) -> ClockData {
        let clocks: Vec<&'static str> = self.clocks.iter().map(|id| leak_str(id)).collect();
        let timelines: Vec<Timeline> = self
            .timelines
            .iter()
            .map(|timeline| {
                let markers: Vec<TimeMarker> = timeline
                    .markers
                    .iter()
                    .map(|marker| TimeMarker {
                        id: leak_str(&marker.id),
                        ticks: marker.ticks,
                        show_in_commands: marker.show_in_commands,
                    })
                    .collect();
                let tracks: Vec<TextTrack> = timeline
                    .tracks
                    .iter()
                    .map(|track| {
                        let keyframes: Vec<TextKeyframe> = track
                            .keyframes
                            .iter()
                            .map(|(ticks, value)| frame(*ticks, leak_str(value)))
                            .collect();
                        TextTrack {
                            id: leak_str(&track.id),
                            keyframes: Box::leak(keyframes.into_boxed_slice()),
                        }
                    })
                    .collect();
                Timeline {
                    id: leak_str(&timeline.id),
                    clock: leak_str(&timeline.clock),
                    period_ticks: timeline.period_ticks,
                    markers: Box::leak(markers.into_boxed_slice()),
                    tracks: Box::leak(tracks.into_boxed_slice()),
                }
            })
            .collect();
        ClockData {
            clocks: Box::leak(clocks.into_boxed_slice()),
            timelines: Box::leak(timelines.into_boxed_slice()),
        }
    }
}

pub const VANILLA: ClockData = ClockData {
    clocks: &CLOCKS,
    timelines: &TIMELINES,
};

static PUBLISHED: RwLock<Option<ClockData>> = RwLock::new(None);

pub fn install(data: ClockData) {
    *PUBLISHED.write().unwrap_or_else(PoisonError::into_inner) = Some(data);
}

pub fn current() -> ClockData {
    PUBLISHED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .unwrap_or(VANILLA)
}

pub fn normalize(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

pub fn clock_known(id: &str) -> bool {
    current().clock_known(id)
}

pub fn timeline(id: &str) -> Option<&'static Timeline> {
    current().timeline(id)
}

pub fn marker_of(clock: &str, marker_id: &str) -> Option<(&'static Timeline, &'static TimeMarker)> {
    current().marker_of(clock, marker_id)
}

pub fn shown_markers() -> impl Iterator<Item = &'static str> {
    current()
        .timelines
        .iter()
        .flat_map(|timeline| timeline.markers)
        .filter(|marker| marker.show_in_commands)
        .map(|marker| marker.id)
}

pub fn track_of(clock: &str, track_id: &str) -> Option<&'static TextTrack> {
    current().track_of(clock, track_id)
}

pub fn wake_up_target(clock: &str, total_ticks: i64) -> Option<i64> {
    current().wake_up_target(clock, total_ticks)
}

pub fn wake_up_occurs(clock: &str, total_ticks: i64) -> bool {
    current().wake_up_occurs(clock, total_ticks)
}

impl ClockData {
    pub fn clock_known(&self, id: &str) -> bool {
        let id = normalize(id);
        self.clocks.contains(&id.as_str())
    }

    pub fn timeline(&self, id: &str) -> Option<&'static Timeline> {
        let id = normalize(id);
        self.timelines.iter().find(|timeline| timeline.id == id)
    }

    pub fn marker_of(
        &self,
        clock: &str,
        marker_id: &str,
    ) -> Option<(&'static Timeline, &'static TimeMarker)> {
        let marker_id = normalize(marker_id);
        self.timelines
            .iter()
            .filter(|timeline| timeline.clock == clock)
            .find_map(|timeline| {
                timeline
                    .markers
                    .iter()
                    .find(|marker| marker.id == marker_id)
                    .map(|marker| (timeline, marker))
            })
    }

    pub fn track_of(&self, clock: &str, track_id: &str) -> Option<&'static TextTrack> {
        self.timelines
            .iter()
            .filter(|timeline| timeline.clock == clock)
            .find_map(|timeline| timeline.tracks.iter().find(|track| track.id == track_id))
    }

    pub fn wake_up_occurs(&self, clock: &str, total_ticks: i64) -> bool {
        self.marker_of(clock, WAKE_UP_MARKER)
            .is_some_and(|(timeline, marker)| timeline.current_ticks(total_ticks) == marker.ticks)
    }

    pub fn wake_up_target(&self, clock: &str, total_ticks: i64) -> Option<i64> {
        let (timeline, marker) = self.marker_of(clock, WAKE_UP_MARKER)?;
        timeline.next_occurrence(total_ticks, marker.ticks)
    }
}

impl Timeline {
    pub fn current_ticks(&self, total: i64) -> i64 {
        match self.period_ticks {
            Some(period) => total.rem_euclid(period),
            None => total,
        }
    }

    pub fn period_count(&self, total: i64) -> i64 {
        match self.period_ticks {
            Some(period) => total.div_euclid(period),
            None => 0,
        }
    }

    pub fn next_occurrence(&self, total: i64, marker_ticks: i64) -> Option<i64> {
        match self.period_ticks {
            Some(period) => {
                let here = total.div_euclid(period) * period + marker_ticks;
                Some(if here > total { here } else { here + period })
            }
            None => (marker_ticks > total).then_some(marker_ticks),
        }
    }

    pub fn ticks_until(&self, total: i64, marker_ticks: i64) -> i64 {
        match self.period_ticks {
            Some(period) => (marker_ticks - total).rem_euclid(period),
            None => marker_ticks - total,
        }
    }
}

pub fn wrap(ticks: i64) -> i32 {
    (ticks % i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_clock_advances_by_its_rate_with_a_fractional_carry() {
        let mut clock = ClockRuntime::default();
        assert_eq!(clock.advance(), 1);
        clock.rate = 0.5;
        assert_eq!(
            [clock.advance(), clock.advance(), clock.advance()],
            [0, 1, 0]
        );
        clock.rate = 3.0;
        assert_eq!(clock.advance(), 3);
        clock.paused = true;
        assert_eq!(clock.advance(), 0);
    }

    #[test]
    fn markers_resolve_in_their_timeline_and_move_forward() {
        let (day, noon) = marker_of(OVERWORLD, "noon").unwrap();
        assert_eq!(noon.ticks, 6000);
        assert_eq!(day.ticks_until(1000, noon.ticks), 5000);
        assert_eq!(day.ticks_until(7000, noon.ticks), 23_000);
        assert_eq!(day.ticks_until(6000, noon.ticks), 0);
        assert_eq!(day.current_ticks(30_000), 6000);
        assert_eq!(day.period_count(30_000), 1);
        assert!(marker_of(THE_END, "noon").is_none());
        assert!(timeline("moon").is_some());
        assert_eq!(shown_markers().count(), 4);
    }

    fn demo() -> ClockData {
        let mut spec = ClockSpec::vanilla();
        spec.put_clock("demo:slow");
        spec.put_timeline(TimelineSpec {
            id: "demo:cycle".to_owned(),
            clock: "demo:slow".to_owned(),
            period_ticks: Some(2000),
            markers: vec![MarkerSpec {
                id: WAKE_UP_MARKER.to_owned(),
                ticks: 1500,
                show_in_commands: false,
            }],
            tracks: vec![TrackSpec {
                id: VILLAGER_ACTIVITY_TRACK.to_owned(),
                keyframes: vec![
                    (0, "minecraft:work".to_owned()),
                    (900, "minecraft:rest".to_owned()),
                ],
            }],
        });
        spec.build()
    }

    #[test]
    fn the_vanilla_spec_builds_back_to_the_compiled_tables() {
        let built = ClockSpec::vanilla().build();
        assert_eq!(built.clocks, VANILLA.clocks);
        assert_eq!(built.timelines, VANILLA.timelines);
    }

    #[test]
    fn the_wake_up_marker_of_the_overworld_clock_is_the_next_midnight_boundary() {
        assert_eq!(VANILLA.wake_up_target(OVERWORLD, 13_000), Some(24_000));
        assert_eq!(VANILLA.wake_up_target(OVERWORLD, 0), Some(24_000));
        assert_eq!(VANILLA.wake_up_target(OVERWORLD, 47_999), Some(48_000));
        assert_eq!(VANILLA.wake_up_target(THE_END, 100), None);
    }

    #[test]
    fn a_clock_from_data_gives_its_own_wake_up_time() {
        let data = demo();
        assert!(data.clock_known("demo:slow"));
        assert_eq!(data.wake_up_target("demo:slow", 100), Some(1500));
        assert_eq!(data.wake_up_target("demo:slow", 1500), Some(3500));
        assert_eq!(data.wake_up_target("demo:slow", 1999), Some(3500));
        assert_eq!(data.wake_up_target(OVERWORLD, 100), Some(24_000));
        assert_eq!(data.wake_up_target("demo:other", 100), None);
    }

    #[test]
    fn the_wake_up_marker_occurs_exactly_on_its_tick() {
        assert!(VANILLA.wake_up_occurs(OVERWORLD, 48_000));
        assert!(!VANILLA.wake_up_occurs(OVERWORLD, 48_001));
        assert!(!VANILLA.wake_up_occurs(THE_END, 0));
        assert!(demo().wake_up_occurs("demo:slow", 3500));
    }

    #[test]
    fn an_unperiodic_timeline_wakes_only_before_its_marker() {
        let timeline = Timeline {
            id: "demo:once",
            clock: "demo:slow",
            period_ticks: None,
            markers: &[],
            tracks: &[],
        };
        assert_eq!(timeline.next_occurrence(10, 50), Some(50));
        assert_eq!(timeline.next_occurrence(50, 50), None);
    }

    #[test]
    fn tracks_are_found_by_clock_and_id() {
        let data = demo();
        let track = data.track_of("demo:slow", VILLAGER_ACTIVITY_TRACK).unwrap();
        assert_eq!(track.keyframes[1].value, "minecraft:rest");
        let vanilla = data.track_of(OVERWORLD, VILLAGER_ACTIVITY_TRACK).unwrap();
        assert_eq!(vanilla.keyframes[1].ticks, 2000);
        assert!(data.track_of(THE_END, VILLAGER_ACTIVITY_TRACK).is_none());
    }
}
