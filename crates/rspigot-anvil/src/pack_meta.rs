use rspigot_core::ports::{FormatRange, PackMeta, PackOverlay, PackVersion};
use serde_json::{Map, Value};

const MINOR_MAX: i32 = i32::MAX;

pub(crate) fn parse_meta(text: &str) -> Result<PackMeta, String> {
    let root: serde_json::Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let pack = root
        .get("pack")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "no pack section".to_owned())?;
    let number = |value: Option<&serde_json::Value>| match value {
        Some(serde_json::Value::Number(number)) => number.as_i64().map(|n| n as i32),
        Some(serde_json::Value::Array(items)) => items
            .first()
            .and_then(serde_json::Value::as_i64)
            .map(|n| n as i32),
        _ => None,
    };
    let description = match pack.get("description") {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Object(object)) => object
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        Some(serde_json::Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| match part {
                serde_json::Value::String(text) => Some(text.as_str()),
                serde_json::Value::Object(object) => {
                    object.get("text").and_then(serde_json::Value::as_str)
                }
                _ => None,
            })
            .collect(),
        _ => String::new(),
    };
    Ok(PackMeta {
        description,
        pack_format: number(pack.get("pack_format")),
        min_format: number(pack.get("min_format")),
        formats: format_range(pack, Some("supported_formats"), true),
        overlays: overlays(&root),
    })
}

fn version(value: &Value, open_minor: bool) -> Option<PackVersion> {
    let component = |value: &Value| value.as_i64().and_then(|n| i32::try_from(n).ok());
    let minor = if open_minor { MINOR_MAX } else { 0 };
    match value {
        Value::Array(items) => match items.as_slice() {
            [major] => Some((component(major)?, minor)),
            [major, minor, ..] => Some((component(major)?, component(minor)?)),
            [] => None,
        },
        other => Some((component(other)?, minor)),
    }
}

fn legacy(value: &Value) -> Option<FormatRange> {
    let (min, max) = match value {
        Value::Array(items) => (items.first()?, items.get(1)?),
        Value::Object(object) => (object.get("min_inclusive")?, object.get("max_inclusive")?),
        single => (single, single),
    };
    let min = version(min, false)?;
    let max = version(max, true)?;
    Some(FormatRange {
        min: (min.0, 0),
        max,
    })
}

fn format_range(
    object: &Map<String, Value>,
    legacy_key: Option<&str>,
    pack_format_fallback: bool,
) -> Option<FormatRange> {
    let min = object.get("min_format");
    let max = object.get("max_format");
    if min.is_some() || max.is_some() {
        return Some(FormatRange {
            min: min
                .and_then(|value| version(value, false))
                .unwrap_or((0, 0)),
            max: max
                .and_then(|value| version(value, true))
                .unwrap_or((i32::MAX, MINOR_MAX)),
        });
    }
    if let Some(range) = legacy_key.and_then(|key| object.get(key)).and_then(legacy) {
        return Some(range);
    }
    if pack_format_fallback {
        return object.get("pack_format").and_then(legacy);
    }
    None
}

fn valid_directory(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn overlays(root: &Value) -> Vec<PackOverlay> {
    let Some(entries) = root
        .get("overlays")
        .and_then(|section| section.get("entries"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut overlays = Vec::new();
    for entry in entries {
        let Some(object) = entry.as_object() else {
            tracing::warn!("Ignoring an overlay entry that is not an object");
            continue;
        };
        let Some(directory) = object
            .get("directory")
            .and_then(Value::as_str)
            .filter(|name| valid_directory(name))
        else {
            tracing::warn!("Ignoring an overlay entry with a missing or invalid directory");
            continue;
        };
        let Some(formats) = format_range(object, Some("formats"), false) else {
            tracing::warn!("Ignoring the overlay {directory}: no valid format range");
            continue;
        };
        overlays.push(PackOverlay {
            directory: directory.to_owned(),
            formats,
        });
    }
    overlays
}

#[cfg(test)]
mod tests {
    use rspigot_core::ports::{DATA_PACK_FORMAT, FormatRange};

    use super::*;

    const MAX: i32 = i32::MAX;

    fn formats(text: &str) -> Option<FormatRange> {
        parse_meta(text).unwrap().formats
    }

    fn range(min: (i32, i32), max: (i32, i32)) -> Option<FormatRange> {
        Some(FormatRange { min, max })
    }

    #[test]
    fn supported_formats_as_a_pair_gives_an_open_minor_range() {
        let meta =
            parse_meta(r#"{"pack":{"pack_format":15,"supported_formats":[15,121]}}"#).unwrap();
        assert_eq!(meta.formats, range((15, 0), (121, MAX)));
        assert!(meta.is_compatible(DATA_PACK_FORMAT));
    }

    #[test]
    fn supported_formats_as_an_object_gives_an_open_minor_range() {
        let meta = parse_meta(
            r#"{"pack":{"pack_format":15,"supported_formats":{"min_inclusive":15,"max_inclusive":20}}}"#,
        )
        .unwrap();
        assert_eq!(meta.formats, range((15, 0), (20, MAX)));
        assert!(!meta.is_compatible(DATA_PACK_FORMAT));
    }

    #[test]
    fn min_and_max_format_take_an_array_exactly_and_an_integer_as_a_bound() {
        let meta = parse_meta(r#"{"pack":{"min_format":[94,1],"max_format":95}}"#).unwrap();
        assert_eq!(meta.formats, range((94, 1), (95, MAX)));
        assert!(!meta.is_compatible(DATA_PACK_FORMAT));
        assert_eq!(
            formats(r#"{"pack":{"min_format":120,"max_format":[121,0]}}"#),
            range((120, 0), (121, 0))
        );
    }

    #[test]
    fn supported_formats_as_an_integer_and_a_lone_pack_format_are_a_single_major() {
        assert_eq!(
            formats(r#"{"pack":{"pack_format":15,"supported_formats":16}}"#),
            range((16, 0), (16, MAX))
        );
        assert_eq!(
            formats(r#"{"pack":{"pack_format":15}}"#),
            range((15, 0), (15, MAX))
        );
    }

    #[test]
    fn a_pack_without_any_format_is_compatible_with_everything() {
        let meta = parse_meta(r#"{"pack":{"description":"x"}}"#).unwrap();
        assert_eq!(meta.formats, None);
        assert!(meta.is_compatible(DATA_PACK_FORMAT));
    }

    #[test]
    fn existing_fields_keep_their_value() {
        let meta = parse_meta(
            r#"{"pack":{"description":"Pack","min_format":[94,1],"max_format":[95,0],"pack_format":94}}"#,
        )
        .unwrap();
        assert_eq!(meta.description, "Pack");
        assert_eq!(meta.min_format, Some(94));
        assert_eq!(meta.pack_format, Some(94));
    }

    #[test]
    fn overlays_are_read_in_order_with_both_format_styles() {
        let meta = parse_meta(
            r#"{"pack":{"pack_format":15},"overlays":{"entries":[
                {"directory":"o1","min_format":100,"max_format":130},
                {"directory":"o2","formats":[200,210]},
                {"directory":"o3","formats":{"min_inclusive":1,"max_inclusive":2}},
                {"directory":"o4","formats":5}]}}"#,
        )
        .unwrap();
        let seen: Vec<(&str, FormatRange)> = meta
            .overlays
            .iter()
            .map(|overlay| (overlay.directory.as_str(), overlay.formats))
            .collect();
        assert_eq!(
            seen,
            [
                ("o1", range((100, 0), (130, MAX)).unwrap()),
                ("o2", range((200, 0), (210, MAX)).unwrap()),
                ("o3", range((1, 0), (2, MAX)).unwrap()),
                ("o4", range((5, 0), (5, MAX)).unwrap()),
            ]
        );
    }

    #[test]
    fn invalid_overlay_entries_and_directories_are_ignored() {
        let meta = parse_meta(
            r#"{"pack":{},"overlays":{"entries":[
                {"directory":"bad/dir","min_format":1,"max_format":2},
                {"directory":"sp ace","min_format":1,"max_format":2},
                {"directory":"","min_format":1,"max_format":2},
                {"min_format":1,"max_format":2},
                {"directory":"nofmt"},
                7,
                {"directory":"good-1_.x","min_format":1,"max_format":2}]}}"#,
        )
        .unwrap();
        let names: Vec<&str> = meta
            .overlays
            .iter()
            .map(|overlay| overlay.directory.as_str())
            .collect();
        assert_eq!(names, ["good-1_.x"]);
    }
}
