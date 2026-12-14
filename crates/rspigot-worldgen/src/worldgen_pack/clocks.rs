use std::collections::BTreeMap;

use rspigot_domain::world_clock::{ClockSpec, MarkerSpec, TimelineSpec, TrackSpec};
use serde_json::Value;

fn marker_of(id: &str, value: &Value) -> Result<MarkerSpec, String> {
    let (ticks, show_in_commands) = match value {
        Value::Number(number) => (number.as_i64(), false),
        Value::Object(map) => (
            map.get("ticks").and_then(Value::as_i64),
            match map.get("show_in_commands") {
                None => false,
                Some(flag) => flag.as_bool().ok_or_else(|| {
                    format!("time marker {id}: show_in_commands is not a boolean")
                })?,
            },
        ),
        _ => (None, false),
    };
    Ok(MarkerSpec {
        id: id.to_owned(),
        ticks: ticks.ok_or_else(|| format!("time marker {id} has no integer ticks"))?,
        show_in_commands,
    })
}

fn tracks_of(value: Option<&Value>) -> Result<Vec<TrackSpec>, String> {
    let Some(tracks) = value else {
        return Ok(Vec::new());
    };
    let map = tracks.as_object().ok_or("tracks is not an object")?;
    let mut out = Vec::new();
    for (id, track) in map {
        let frames = track
            .get("keyframes")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("track {id} has no keyframes"))?;
        let mut keyframes = Vec::new();
        let mut textual = true;
        for frame in frames {
            let ticks = frame
                .get("ticks")
                .and_then(Value::as_i64)
                .ok_or_else(|| format!("track {id}: a keyframe has no integer ticks"))?;
            match frame.get("value") {
                Some(Value::String(text)) => keyframes.push((ticks, text.clone())),
                Some(_) => textual = false,
                None => return Err(format!("track {id}: a keyframe has no value")),
            }
        }
        if textual {
            keyframes.sort_by_key(|(ticks, _)| *ticks);
            out.push(TrackSpec {
                id: id.clone(),
                keyframes,
            });
        }
    }
    Ok(out)
}

pub(crate) fn timeline_of(
    id: &str,
    value: &Value,
    clocks: &[String],
) -> Result<TimelineSpec, String> {
    let clock = value
        .get("clock")
        .and_then(Value::as_str)
        .ok_or("missing clock")?;
    if !clocks.iter().any(|known| known == clock) {
        return Err(format!("unknown world clock {clock}"));
    }
    let period_ticks = match value.get("period_ticks") {
        None => None,
        Some(raw) => Some(
            raw.as_i64()
                .filter(|ticks| *ticks > 0)
                .ok_or_else(|| format!("period_ticks {raw} is not a positive integer"))?,
        ),
    };
    let mut markers = Vec::new();
    if let Some(map) = value.get("time_markers") {
        let map = map.as_object().ok_or("time_markers is not an object")?;
        for (marker, info) in map {
            markers.push(marker_of(marker, info)?);
        }
    }
    Ok(TimelineSpec {
        id: id.to_owned(),
        clock: clock.to_owned(),
        period_ticks,
        markers,
        tracks: tracks_of(value.get("tracks"))?,
    })
}

pub(crate) fn merge(
    clocks: &BTreeMap<String, (Value, std::path::PathBuf)>,
    timelines: &BTreeMap<String, (Value, std::path::PathBuf)>,
    failed: &mut Vec<(String, String)>,
) -> ClockSpec {
    let mut spec = ClockSpec::vanilla();
    for id in clocks.keys() {
        spec.put_clock(id);
    }
    for (id, (value, _)) in timelines {
        match timeline_of(id, value, &spec.clocks) {
            Ok(timeline) => spec.put_timeline(timeline),
            Err(reason) => failed.push((id.clone(), reason)),
        }
    }
    spec
}
