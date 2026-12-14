use std::fs;
use std::path::PathBuf;

use rspigot_data::spawns::{SpawnCount, Spawner};
use rspigot_data::{entities, registries, spawns};
use serde_json::{Value, json};

use super::*;

pub(super) const VANILLA_DATA: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../re/server/data/minecraft"
);

pub(super) fn pack(name: &str, files: &[(&str, String)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "rspigot-worldgen-data-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    for (path, content) in files {
        let target = root.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::write(target, content).unwrap_or_else(|e| panic!("{e}"));
    }
    root
}

pub(super) fn load(roots: &[PathBuf]) -> (Overlay, Vec<LoadIssue>) {
    let mut issues = Vec::new();
    let overlay = Overlay::load(roots, &mut issues);
    (overlay, issues)
}

fn biome(extra: Value) -> String {
    let mut value = json!({
        "temperature": 0.8,
        "downfall": 0.4,
        "has_precipitation": true,
        "features": [[]],
        "carvers": [],
        "effects": {"water_color": "#3f76e4"},
    });
    for (key, field) in extra.as_object().into_iter().flatten() {
        value[key] = field.clone();
    }
    value.to_string()
}

fn spawning(entries: Value, costs: Value) -> Value {
    json!({
        "attributes": {
            "minecraft:gameplay/natural_mob_spawns": {
                "modifier": "overlay",
                "argument": {"spawns_by_category": {"creature": entries}, "spawn_costs": costs}
            },
            "minecraft:gameplay/creature_world_gen_spawn_probability": 0.3
        }
    })
}

#[test]
fn a_datapack_biome_keeps_its_spawners_costs_effects_and_attributes() {
    let sheep = json!({"type": "minecraft:sheep", "weight": 7, "count": 3});
    let horse = json!({
        "type": "minecraft:horse", "weight": 2,
        "count": {"type": "minecraft:uniform", "min_inclusive": 1, "max_inclusive": 5}
    });
    let costs = json!({"minecraft:pig": {"energy_budget": 0.5, "charge": 0.25}});
    let root = pack(
        "biome-keeps",
        &[(
            "data/demo/worldgen/biome/meadow.json",
            biome(spawning(json!([sheep, horse]), costs)),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let data = overlay.biome_data();
    let kept = &data["demo:meadow"];
    let sheep_id = entities::id("minecraft:sheep").unwrap();
    let horse_id = entities::id("minecraft:horse").unwrap();
    assert_eq!(
        kept.spawns.creature,
        [
            Spawner {
                entity: sheep_id,
                weight: 7,
                count: SpawnCount::Constant(3)
            },
            Spawner {
                entity: horse_id,
                weight: 2,
                count: SpawnCount::Uniform { min: 1, max: 5 }
            }
        ]
    );
    assert!(kept.spawns.monster.is_empty());
    assert_eq!(kept.spawns.creature_probability, 0.3);
    let pig = entities::id("minecraft:pig").unwrap();
    assert_eq!(kept.spawns.cost(pig).map(|c| c.charge), Some(0.25));
    assert_eq!(kept.effects["water_color"], "#3f76e4");
    assert!(
        kept.attributes
            .get("minecraft:gameplay/natural_mob_spawns")
            .is_some()
    );
}

#[test]
fn an_overriding_biome_entry_in_the_merged_data_keeps_the_attributes() {
    let root = pack(
        "biome-merged",
        &[(
            "data/minecraft/worldgen/biome/plains.json",
            biome(spawning(json!([]), json!({}))),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let merged = overlay.merged();
    let plains = &merged["biomes"]["minecraft:plains"];
    assert_eq!(plains["effects"]["water_color"], "#3f76e4");
    assert_eq!(plains["downfall"], 0.4);
    assert!(plains["attributes"]["minecraft:gameplay/natural_mob_spawns"].is_object());
}

#[test]
fn a_biome_spawning_an_unknown_entity_is_reported_and_dropped() {
    let ghost = json!({"type": "demo:ghost", "weight": 1, "count": 1});
    let root = pack(
        "biome-ghost",
        &[(
            "data/demo/worldgen/biome/haunted.json",
            biome(spawning(json!([ghost]), json!({}))),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert!(
        issues
            .iter()
            .any(|issue| issue.reason.contains("unknown entity type demo:ghost")),
        "{issues:?}"
    );
    assert!(overlay.biome_data().is_empty());
}

#[test]
fn every_vanilla_biome_reads_to_the_compiled_spawn_table() {
    let folder = PathBuf::from(VANILLA_DATA).join("worldgen/biome");
    let mut read = 0;
    for entry in fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let data = biome_data::read(&value).unwrap_or_else(|e| panic!("{name}: {e}"));
        let id = registries::biome_id(&format!("minecraft:{name}")).unwrap();
        let compiled = spawns::biome(id);
        assert_eq!(
            data.spawns.creature_probability, compiled.creature_probability,
            "{name}"
        );
        assert_eq!(data.spawns.monster, compiled.monster, "{name}");
        assert_eq!(data.spawns.creature, compiled.creature, "{name}");
        assert_eq!(data.spawns.ambient, compiled.ambient, "{name}");
        assert_eq!(data.spawns.axolotls, compiled.axolotls, "{name}");
        assert_eq!(
            data.spawns.underground_water_creature, compiled.underground_water_creature,
            "{name}"
        );
        assert_eq!(
            data.spawns.water_creature, compiled.water_creature,
            "{name}"
        );
        assert_eq!(data.spawns.water_ambient, compiled.water_ambient, "{name}");
        assert_eq!(data.spawns.misc, compiled.misc, "{name}");
        assert_eq!(data.spawns.costs, compiled.costs, "{name}");
        read += 1;
    }
    assert!(read >= 60, "{read}");
}

fn vanilla_files(folder: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::from(VANILLA_DATA).join(folder)];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "json") {
                let value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                out.push((path.display().to_string(), value));
            }
        }
    }
    assert!(!out.is_empty(), "{folder}");
    out
}

fn unlisted(value: &Value, keys: &keys::Keys, context: &str, found: &mut Vec<String>) {
    for key in value.as_object().into_iter().flat_map(|map| map.keys()) {
        if !keys.knows(key) {
            found.push(format!("{context}: {key}"));
        }
    }
}

#[test]
fn no_key_of_a_vanilla_biome_is_dropped_without_being_listed() {
    let mut found = Vec::new();
    for (path, biome) in vanilla_files("worldgen/biome") {
        unlisted(&biome, &keys::BIOME, &path, &mut found);
        unlisted(&biome["effects"], &keys::BIOME_EFFECTS, &path, &mut found);
        let attributes = &biome["attributes"];
        unlisted(attributes, &keys::BIOME_ATTRIBUTES, &path, &mut found);
        let spawns = &attributes[biome_data::NATURAL_MOB_SPAWNS];
        unlisted(spawns, &keys::NATURAL_MOB_SPAWNS, &path, &mut found);
        unlisted(
            &spawns["argument"],
            &keys::SPAWN_ARGUMENT,
            &path,
            &mut found,
        );
        let categories = spawns["argument"]["spawns_by_category"]
            .as_object()
            .unwrap();
        for spawner in categories
            .values()
            .flat_map(|list| list.as_array().unwrap())
        {
            unlisted(spawner, &keys::SPAWNER, &path, &mut found);
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_spawn_attribute_with_another_modifier_than_overlay_is_reported() {
    let mut spawning = spawning(json!([]), json!({}));
    spawning["attributes"]["minecraft:gameplay/natural_mob_spawns"]["modifier"] = json!("add");
    let root = pack(
        "biome-modifier",
        &[("data/demo/worldgen/biome/odd.json", biome(spawning))],
    );
    let (overlay, issues) = load(&[root]);
    assert!(mentions(&issues, "overlay modifier only"), "{issues:?}");
    assert!(overlay.biome_data().is_empty());
}

fn mentions(issues: &[LoadIssue], needle: &str) -> bool {
    issues.iter().any(|issue| issue.reason.contains(needle))
}

fn type_pack(name: &str, extra: Value) -> PathBuf {
    let mut kind = json!({
        "has_skylight": true,
        "has_ceiling": false,
        "min_y": 0,
        "height": 128,
        "ambient_light": 0.0,
        "monster_spawn_block_light_limit": 0,
        "monster_spawn_light_level": 7,
    });
    for (key, field) in extra.as_object().into_iter().flatten() {
        kind[key] = field.clone();
    }
    pack(
        name,
        &[
            ("data/demo/dimension_type/custom.json", kind.to_string()),
            ("data/demo/world_clock/clock.json", "{}".to_owned()),
        ],
    )
}

#[test]
fn a_custom_dimension_type_carries_the_four_keys_decided_by_id_before() {
    let root = type_pack(
        "type-four",
        json!({
            "logical_height": 64,
            "infiniburn": "#demo:burns",
            "has_ender_dragon_fight": true,
            "default_clock": "demo:clock",
        }),
    );
    let (overlay, issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let data = &overlay.type_data(&BTreeMap::new())["demo:custom"];
    assert_eq!(data.logical_height, 64);
    assert_eq!(data.infiniburn_tag(), "demo:burns");
    assert!(data.has_ender_dragon_fight);
    assert_eq!(data.default_clock.as_deref(), Some("demo:clock"));
}

#[test]
fn a_custom_dimension_type_without_the_four_keys_defaults_to_the_overworld_rules() {
    let (overlay, issues) = load(&[type_pack("type-defaults", json!({}))]);
    assert!(issues.is_empty(), "{issues:?}");
    let data = &overlay.type_data(&BTreeMap::new())["demo:custom"];
    assert_eq!(data.logical_height, 128);
    assert_eq!(data.infiniburn_tag(), "minecraft:infiniburn_overworld");
    assert!(!data.has_ender_dragon_fight);
    assert_eq!(data.default_clock, None);
}

#[test]
fn bad_values_of_the_four_keys_are_reported_and_drop_the_type() {
    for (extra, needle) in [
        (
            json!({"logical_height": 200}),
            "logical_height cannot be higher",
        ),
        (json!({"logical_height": -1}), "is not between"),
        (json!({"infiniburn": "demo:burns"}), "is not a block tag"),
        (json!({"has_ender_dragon_fight": "yes"}), "is not a boolean"),
        (json!({"default_clock": 3}), "is not a world clock id"),
    ] {
        let (overlay, issues) = load(&[type_pack("type-bad", extra)]);
        assert!(mentions(&issues, needle), "{needle}: {issues:?}");
        assert!(overlay.type_data(&BTreeMap::new()).is_empty());
    }
}

#[test]
fn an_inline_dimension_type_is_keyed_by_its_dimension() {
    let root = pack(
        "type-inline",
        &[(
            "data/demo/dimension/probe.json",
            json!({
                "type": {
                    "has_skylight": true, "has_ceiling": false, "min_y": 0, "height": 128,
                    "ambient_light": 0.0, "monster_spawn_block_light_limit": 0,
                    "monster_spawn_light_level": 7, "logical_height": 100,
                    "has_ender_dragon_fight": true
                },
                "generator": {"type": "minecraft:debug"}
            })
            .to_string(),
        )],
    );
    let (overlay, mut issues) = load(&[root]);
    let generators = overlay.generators(&mut issues);
    let data = &overlay.type_data(&generators)["demo:probe"];
    assert_eq!(
        (data.logical_height, data.has_ender_dragon_fight),
        (100, true)
    );
}

#[test]
fn vanilla_dimension_types_read_to_the_values_served_by_id() {
    let mut seen = 0;
    for (path, value) in vanilla_files("dimension_type") {
        let name = std::path::Path::new(&path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let height = value["height"].as_i64().unwrap() as i32;
        let read = crate::dimension_type_data::DimensionTypeData::read(&value, height).unwrap();
        assert_eq!(
            crate::dimension_type_data::vanilla(&format!("minecraft:{name}")),
            Some(read),
            "{name}"
        );
        seen += 1;
    }
    assert_eq!(seen, 4);
}

#[test]
fn no_key_of_a_vanilla_dimension_type_is_dropped_without_being_listed() {
    let mut found = Vec::new();
    for (path, kind) in vanilla_files("dimension_type") {
        unlisted(&kind, &keys::DIMENSION_TYPE, &path, &mut found);
        unlisted(
            &kind["attributes"],
            &keys::DIMENSION_TYPE_ATTRIBUTES,
            &path,
            &mut found,
        );
    }
    assert!(found.is_empty(), "{found:#?}");
}

const WAKE_UP: &str = "minecraft:wake_up_from_sleep";

fn clock_pack(name: &str, timeline: Value) -> PathBuf {
    pack(
        name,
        &[
            ("data/demo/world_clock/slow.json", "{}".to_owned()),
            ("data/demo/timeline/cycle.json", timeline.to_string()),
        ],
    )
}

#[test]
fn a_datapack_clock_and_timeline_give_the_wake_up_time_and_the_villager_day() {
    let root = clock_pack(
        "clock-data",
        json!({
            "clock": "demo:slow",
            "period_ticks": 2000,
            "time_markers": {WAKE_UP: 1500, "demo:noon": {"ticks": 1000, "show_in_commands": true}},
            "tracks": {
                "minecraft:gameplay/villager_activity": {"keyframes": [
                    {"ticks": 0, "value": "minecraft:rest"},
                    {"ticks": 500, "value": "minecraft:work"}
                ]},
                "minecraft:visual/sky_color": {"keyframes": [{"ticks": 0, "value": "#ffffff"}]},
                "minecraft:gameplay/creaking_active": {"keyframes": [{"ticks": 0, "value": true}]}
            }
        }),
    );
    let (overlay, issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let data = overlay.clock_spec().build();
    assert!(data.clock_known("demo:slow"));
    assert!(data.clock_known("minecraft:overworld"));
    assert_eq!(data.wake_up_target("demo:slow", 100), Some(1500));
    assert_eq!(
        data.wake_up_target("minecraft:overworld", 13_000),
        Some(24_000)
    );
    let track = data
        .track_of("demo:slow", "minecraft:gameplay/villager_activity")
        .unwrap();
    assert_eq!(track.keyframes[1].value, "minecraft:work");
    assert!(
        data.track_of("demo:slow", "minecraft:gameplay/creaking_active")
            .is_none()
    );
    let noon = data.marker_of("demo:slow", "demo:noon").unwrap().1;
    assert!(noon.show_in_commands);
}

#[test]
fn a_datapack_timeline_can_replace_the_vanilla_wake_up_marker() {
    let root = pack(
        "clock-override",
        &[(
            "data/minecraft/timeline/day.json",
            json!({
                "clock": "minecraft:overworld",
                "period_ticks": 24000,
                "time_markers": {WAKE_UP: 2000}
            })
            .to_string(),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let data = overlay.clock_spec().build();
    assert_eq!(
        data.wake_up_target("minecraft:overworld", 13_000),
        Some(26_000)
    );
}

#[test]
fn bad_timelines_are_reported_and_dropped() {
    for (timeline, needle) in [
        (
            json!({"clock": "demo:nowhere"}),
            "unknown world clock demo:nowhere",
        ),
        (
            json!({"clock": "demo:slow", "period_ticks": 0}),
            "not a positive integer",
        ),
        (
            json!({"clock": "demo:slow", "time_markers": {"demo:m": "x"}}),
            "no integer ticks",
        ),
        (json!({"period_ticks": 10}), "missing clock"),
    ] {
        let (overlay, issues) = load(&[clock_pack("clock-bad", timeline)]);
        assert!(mentions(&issues, needle), "{needle}: {issues:?}");
        assert_eq!(
            overlay.clock_spec().timelines,
            ClockSpec::vanilla().timelines
        );
    }
}

#[test]
fn a_dimension_type_naming_an_unknown_default_clock_is_reported() {
    let root = pack(
        "type-clock",
        &[(
            "data/demo/dimension_type/custom.json",
            json!({
                "has_skylight": true, "has_ceiling": false, "min_y": 0, "height": 128,
                "ambient_light": 0.0, "monster_spawn_block_light_limit": 0,
                "monster_spawn_light_level": 7, "default_clock": "demo:missing"
            })
            .to_string(),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert!(
        mentions(&issues, "default_clock demo:missing is not a world clock"),
        "{issues:?}"
    );
    assert!(overlay.type_data(&BTreeMap::new()).is_empty());
}

#[test]
fn every_vanilla_timeline_and_clock_reads_to_the_compiled_tables() {
    let compiled = ClockSpec::vanilla();
    let mut clocks = Vec::new();
    for (path, value) in vanilla_files("world_clock") {
        assert_eq!(value, json!({}), "{path}");
        let name = std::path::Path::new(&path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        clocks.push(format!("minecraft:{name}"));
    }
    clocks.sort();
    let mut known = compiled.clocks.clone();
    known.sort();
    assert_eq!(clocks, known);
    let mut seen = 0;
    for (path, value) in vanilla_files("timeline") {
        let name = std::path::Path::new(&path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let id = format!("minecraft:{name}");
        let mut read = clocks::timeline_of(&id, &value, &compiled.clocks).unwrap();
        let mut want = compiled
            .timelines
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .unwrap();
        read.markers.sort_by(|a, b| a.id.cmp(&b.id));
        want.markers.sort_by(|a, b| a.id.cmp(&b.id));
        read.tracks
            .retain(|track| track.id.contains("villager_activity"));
        assert_eq!(read, want, "{name}");
        seen += 1;
    }
    assert_eq!(seen, compiled.timelines.len());
}

#[test]
fn no_key_of_a_vanilla_clock_or_timeline_is_dropped_without_being_listed() {
    let mut found = Vec::new();
    for (path, clock) in vanilla_files("world_clock") {
        unlisted(&clock, &keys::WORLD_CLOCK, &path, &mut found);
    }
    for (path, timeline) in vanilla_files("timeline") {
        unlisted(&timeline, &keys::TIMELINE, &path, &mut found);
        for marker in timeline["time_markers"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.values())
        {
            unlisted(marker, &keys::TIME_MARKER, &path, &mut found);
        }
        for track in timeline["tracks"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.values())
        {
            unlisted(track, &keys::TRACK, &path, &mut found);
            for frame in track["keyframes"].as_array().unwrap() {
                unlisted(frame, &keys::KEYFRAME, &path, &mut found);
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

fn flat_preset_pack(name: &str, preset: Value) -> PathBuf {
    pack(
        name,
        &[(
            "data/demo/worldgen/flat_level_generator_preset/lava.json",
            preset.to_string(),
        )],
    )
}

fn lava_preset() -> Value {
    json!({
        "display": "minecraft:lava_bucket",
        "settings": {
            "biome": "minecraft:desert",
            "features": true,
            "lakes": true,
            "layers": [
                {"block": "minecraft:bedrock", "height": 1},
                {"block": "minecraft:sand", "height": 4}
            ],
            "structure_overrides": ["minecraft:villages"]
        }
    })
}

#[test]
fn a_datapack_flat_preset_is_read_with_features_lakes_and_overrides() {
    let (overlay, issues) = load(&[flat_preset_pack("flat-preset", lava_preset())]);
    assert!(issues.is_empty(), "{issues:?}");
    let settings = &overlay.flat_preset_settings()["demo:lava"];
    assert_eq!(settings.biome, "minecraft:desert");
    assert!(settings.features && settings.lakes);
    assert_eq!(settings.layers.len(), 2);
    assert_eq!(
        settings.structure_overrides,
        Some(crate::flat::StructureOverrides::Many(vec![
            "minecraft:villages".to_owned()
        ]))
    );
}

#[test]
fn bad_flat_presets_are_reported_and_dropped() {
    let mut unknown_block = lava_preset();
    unknown_block["settings"]["layers"][1]["block"] = json!("demo:nothing");
    let mut unknown_biome = lava_preset();
    unknown_biome["settings"]["biome"] = json!("demo:nowhere");
    for (name, preset, needle) in [
        (
            "flat-preset-block",
            unknown_block,
            "unknown block demo:nothing",
        ),
        (
            "flat-preset-biome",
            unknown_biome,
            "unknown biome demo:nowhere",
        ),
        (
            "flat-preset-none",
            json!({"display": "minecraft:stone"}),
            "missing settings",
        ),
    ] {
        let (overlay, issues) = load(&[flat_preset_pack(name, preset)]);
        assert!(mentions(&issues, needle), "{name}: {issues:?}");
        assert!(overlay.flat_preset_settings().is_empty(), "{name}");
    }
}

#[test]
fn the_compiled_vanilla_flat_presets_equal_the_vanilla_files() {
    let mut seen = 0;
    for (path, value) in vanilla_files("worldgen/flat_level_generator_preset") {
        let name = std::path::Path::new(&path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let id = format!("minecraft:{name}");
        let read = flat_preset_entry(&value).unwrap();
        assert_eq!(crate::flat_preset(&id), Some(read), "{id}");
        seen += 1;
    }
    assert_eq!(seen, crate::flat_preset_ids().len());
    assert_eq!(seen, 9);
}

#[test]
fn the_flat_level_type_takes_a_preset_id_as_its_settings() {
    use rspigot_core::ports::ChunkGenerator;
    let generator = crate::WorldGenerator::from_level_type("flat", 1, "minecraft:desert");
    let column = generator.generate(&Dimension::overworld(), rspigot_domain::ChunkPos::new(0, 0));
    let top = column
        .block(rspigot_domain::BlockPos::new(1, -64 + 3 + 52 + 7, 1))
        .and_then(|state| state.kind());
    assert_eq!(top, Some(rspigot_blocks::BlockKind::Sand));
}

#[test]
fn no_key_of_a_vanilla_flat_preset_is_dropped_without_being_listed() {
    let mut found = Vec::new();
    for (path, preset) in vanilla_files("worldgen/flat_level_generator_preset") {
        unlisted(&preset, &keys::FLAT_PRESET, &path, &mut found);
        unlisted(&preset["settings"], &keys::FLAT_SETTINGS, &path, &mut found);
        for layer in preset["settings"]["layers"].as_array().unwrap() {
            unlisted(layer, &keys::FLAT_LAYER, &path, &mut found);
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

fn preset_pack(name: &str, preset: Value) -> PathBuf {
    pack(
        name,
        &[(
            "data/demo/worldgen/world_preset/mine.json",
            preset.to_string(),
        )],
    )
}

fn vanilla_nether_end() -> Value {
    json!({
        "minecraft:the_nether": {
            "type": "minecraft:the_nether",
            "generator": {
                "type": "minecraft:noise",
                "biome_source": {"type": "minecraft:multi_noise", "preset": "minecraft:nether"},
                "settings": "minecraft:nether"
            }
        }
    })
}

fn preset_with(overworld: Value) -> Value {
    let mut dimensions = vanilla_nether_end();
    dimensions["minecraft:overworld"] = overworld;
    json!({"dimensions": dimensions})
}

fn generators_of_preset(
    name: &str,
    preset: Value,
) -> (BTreeMap<String, PackGenerator>, Vec<LoadIssue>) {
    let (overlay, mut issues) = load(&[preset_pack(name, preset)]);
    let generators = overlay.generators(&mut issues);
    (generators, issues)
}

#[test]
fn a_datapack_world_preset_becomes_a_selectable_generator() {
    let flat = preset_with(json!({
        "type": "minecraft:overworld",
        "generator": {"type": "minecraft:flat", "settings": {
            "biome": "minecraft:plains", "features": false, "lakes": false,
            "layers": [{"block": "minecraft:stone", "height": 2}], "structure_overrides": []
        }}
    }));
    let (generators, issues) = generators_of_preset("preset-flat", flat);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(matches!(
        generators.get("demo:mine"),
        Some(PackGenerator::Flat(_))
    ));
    let fixed = preset_with(json!({
        "type": "minecraft:overworld",
        "generator": {
            "type": "minecraft:noise", "settings": "minecraft:overworld",
            "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:plains"}
        }
    }));
    let (generators, issues) = generators_of_preset("preset-fixed", fixed);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(
        generators.get("demo:mine"),
        Some(&PackGenerator::SingleBiome("minecraft:plains".to_owned()))
    );
}

#[test]
fn a_world_preset_with_a_missing_or_unusable_dimension_is_reported() {
    let (generators, issues) = generators_of_preset(
        "preset-no-overworld",
        json!({"dimensions": vanilla_nether_end()}),
    );
    assert!(generators.is_empty());
    assert!(
        mentions(&issues, "missing the minecraft:overworld dimension"),
        "{issues:?}"
    );
    let mut bad = preset_with(json!({
        "type": "minecraft:overworld", "generator": {"type": "minecraft:debug"}
    }));
    bad["dimensions"]["minecraft:the_nether"]["generator"]["type"] = json!("demo:other");
    let (generators, issues) = generators_of_preset("preset-bad-nether", bad);
    assert!(generators.is_empty());
    assert!(mentions(&issues, "minecraft:the_nether"), "{issues:?}");
    let (generators, issues) = generators_of_preset("preset-none", json!({}));
    assert!(generators.is_empty());
    assert!(mentions(&issues, "missing dimensions"), "{issues:?}");
}

#[test]
fn every_vanilla_world_preset_resolves_to_the_generator_the_server_runs() {
    let overlay = Overlay::default();
    let mut seen = 0;
    for (path, value) in vanilla_files("worldgen/world_preset") {
        let name = std::path::Path::new(&path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let generator = overlay
            .world_preset_generator(&format!("minecraft:{name}"), &value)
            .unwrap_or_else(|reason| panic!("{name}: {reason}"));
        let expected = match name.as_str() {
            "normal" => PackGenerator::Noise("minecraft:overworld".to_owned()),
            "amplified" => PackGenerator::Noise("minecraft:amplified".to_owned()),
            "large_biomes" => PackGenerator::Noise("minecraft:large_biomes".to_owned()),
            "debug_all_block_states" => PackGenerator::Debug,
            "single_biome_surface" => PackGenerator::SingleBiome("minecraft:plains".to_owned()),
            "flat" | "flat_all_dimensions" => {
                assert!(matches!(generator, PackGenerator::Flat(_)), "{name}");
                seen += 1;
                continue;
            }
            other => panic!("{other}"),
        };
        assert_eq!(generator, expected, "{name}");
        seen += 1;
    }
    assert_eq!(seen, 7);
}

#[test]
fn no_key_of_a_vanilla_world_preset_is_dropped_without_being_listed() {
    let mut found = Vec::new();
    for (path, preset) in vanilla_files("worldgen/world_preset") {
        unlisted(&preset, &keys::WORLD_PRESET, &path, &mut found);
        for dimension in preset["dimensions"].as_object().unwrap().values() {
            unlisted(dimension, &keys::WORLD_PRESET_DIMENSION, &path, &mut found);
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}
