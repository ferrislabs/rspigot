use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::*;

fn pack(name: &str, files: &[(&str, String)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "rspigot-worldgen-pack-{}-{name}",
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

fn load(roots: &[PathBuf]) -> (Overlay, Vec<LoadIssue>) {
    let mut issues = Vec::new();
    let overlay = Overlay::load(roots, &mut issues);
    (overlay, issues)
}

fn text(value: Value) -> String {
    value.to_string()
}

fn mentions(issues: &[LoadIssue], needle: &str) -> bool {
    issues.iter().any(|issue| issue.reason.contains(needle))
}

fn embedded_settings() -> Value {
    let data = datapack::embedded();
    let variant = &data["terrain"]["variants"]["normal"];
    json!({
        "noise_router": variant["router"],
        "aquifers": variant["aquifers"],
        "sea_level": 40,
        "noise": {"min_y": variant["min_y"], "height": variant["height"]},
    })
}

#[test]
fn no_pack_data_leaves_the_embedded_data_untouched() {
    let (overlay, issues) = load(&[]);
    assert!(issues.is_empty());
    assert_eq!(overlay.merged(), datapack::embedded());
}

#[test]
fn noise_files_override_and_extend_the_noise_table() {
    let root = pack(
        "noise",
        &[
            (
                "data/demo/worldgen/noise/wobble.json",
                text(
                    json!({"base_octave": -3, "octave_count": 2, "base_amplitude": 1.0, "amplitude_modifiers": [0.5, 1.0]}),
                ),
            ),
            (
                "data/minecraft/worldgen/noise/surface.json",
                text(json!({"base_octave": -7, "octave_count": 3})),
            ),
        ],
    );
    let (overlay, issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let merged = overlay.merged();
    assert_eq!(merged["noises"]["demo:wobble"]["base_octave"], -3);
    assert_eq!(
        merged["noises"]["demo:wobble"]["amplitude_modifiers"],
        json!([0.5, 1.0])
    );
    assert_eq!(merged["noises"]["minecraft:surface"]["base_octave"], -7);
    assert_eq!(merged["noises"]["minecraft:surface"]["octave_count"], 3);
}

#[test]
fn later_packs_win_in_alphabetical_order() {
    let file = |octave: i32| {
        (
            "data/demo/worldgen/noise/wobble.json",
            text(json!({"base_octave": octave})),
        )
    };
    let first = pack("order-a", &[file(-1)]);
    let second = pack("order-b", &[file(-2)]);
    let (overlay, issues) = load(&[first, second]);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(overlay.merged()["noises"]["demo:wobble"]["base_octave"], -2);
}

#[test]
fn malformed_files_are_reported_and_skipped() {
    let root = pack(
        "malformed",
        &[
            (
                "data/demo/worldgen/noise/broken.json",
                "{not json".to_owned(),
            ),
            (
                "data/demo/worldgen/noise/missing.json",
                text(json!({"octave_count": 1})),
            ),
            (
                "data/demo/worldgen/noise/fine.json",
                text(json!({"base_octave": -4})),
            ),
        ],
    );
    let (overlay, issues) = load(&[root]);
    assert_eq!(issues.len(), 2, "{issues:?}");
    let merged = overlay.merged();
    assert!(merged["noises"].get("demo:broken").is_none());
    assert!(merged["noises"].get("demo:missing").is_none());
    assert_eq!(merged["noises"]["demo:fine"]["base_octave"], -4);
}

#[test]
fn density_functions_are_added_and_unsupported_types_are_rejected_by_name() {
    let root = pack(
        "density",
        &[
            (
                "data/demo/worldgen/density_function/flat.json",
                text(json!({"type": "minecraft:add", "argument1": 0.0, "argument2": 1.0})),
            ),
            (
                "data/demo/worldgen/density_function/sum.json",
                text(json!({"type": "minecraft:add", "left": 0.5, "right": "demo:flat2"})),
            ),
            (
                "data/demo/worldgen/density_function/flat2.json",
                text(json!({"type": "minecraft:constant", "argument": 2.0})),
            ),
            (
                "data/demo/worldgen/density_function/island.json",
                text(json!({"type": "minecraft:end_islands"})),
            ),
            (
                "data/demo/worldgen/density_function/uses_island.json",
                text(json!({"type": "minecraft:abs", "input": "demo:island"})),
            ),
        ],
    );
    let (overlay, issues) = load(&[root]);
    let functions = &overlay.merged()["terrain"]["functions"];
    assert!(functions.get("demo:sum").is_some());
    assert!(functions.get("demo:flat2").is_some());
    assert!(functions.get("demo:island").is_none());
    assert!(functions.get("demo:uses_island").is_none());
    assert!(functions.get("demo:flat").is_none());
    assert!(
        mentions(&issues, "density function demo:island"),
        "{issues:?}"
    );
    assert!(mentions(&issues, "end_islands"));
    assert!(mentions(&issues, "density function demo:uses_island"));
}

#[test]
fn functions_naming_an_unknown_noise_are_rejected() {
    let root = pack(
        "unknown-noise",
        &[(
            "data/demo/worldgen/density_function/hum.json",
            text(
                json!({"type": "minecraft:noise", "noise": "demo:nothing", "xz_scale": 1.0, "y_scale": 1.0}),
            ),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert!(
        overlay.merged()["terrain"]["functions"]
            .get("demo:hum")
            .is_none()
    );
    assert!(
        mentions(&issues, "unknown noise demo:nothing"),
        "{issues:?}"
    );
}

#[test]
fn noise_settings_override_the_matching_terrain_variant() {
    let root = pack(
        "settings",
        &[(
            "data/minecraft/worldgen/noise_settings/overworld.json",
            text(embedded_settings()),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let merged = overlay.merged();
    assert_eq!(merged["terrain"]["variants"]["normal"]["sea_level"], 40);
    assert_eq!(merged["terrain"]["variants"]["amplified"]["sea_level"], 63);
}

#[test]
fn noise_settings_with_a_broken_router_are_rejected() {
    let mut settings = embedded_settings();
    settings["noise_router"]["final_density"] = json!({"type": "minecraft:weird_scaled_sampler"});
    let root = pack(
        "settings-bad",
        &[(
            "data/minecraft/worldgen/noise_settings/overworld.json",
            text(settings),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert_eq!(
        overlay.merged()["terrain"]["variants"]["normal"]["sea_level"],
        63
    );
    assert!(mentions(&issues, "weird_scaled_sampler"), "{issues:?}");
}

#[test]
fn vanilla_noise_settings_the_server_cannot_override_are_reported() {
    let root = pack(
        "settings-custom",
        &[(
            "data/minecraft/worldgen/noise_settings/nether.json",
            text(embedded_settings()),
        )],
    );
    let (_, issues) = load(&[root]);
    assert!(mentions(&issues, "minecraft:nether"), "{issues:?}");
}

#[test]
fn carver_files_override_and_invalid_ones_are_rejected() {
    let mut cave = datapack::embedded()["carvers"]["minecraft:cave"].clone();
    cave["probability"] = json!(0.5);
    let root = pack(
        "carver",
        &[
            ("data/minecraft/worldgen/carver/cave.json", text(cave)),
            (
                "data/demo/worldgen/configured_carver/odd.json",
                text(json!({"type": "minecraft:nether", "probability": 1.0})),
            ),
        ],
    );
    let (overlay, issues) = load(&[root]);
    let merged = overlay.merged();
    assert_eq!(merged["carvers"]["minecraft:cave"]["probability"], 0.5);
    assert!(merged["carvers"].get("demo:odd").is_none());
    assert!(mentions(&issues, "unsupported carver type"), "{issues:?}");
}

#[test]
fn biome_files_override_features_and_carver_lists() {
    let mut plains = json!({
        "temperature": 0.8,
        "has_precipitation": true,
        "features": [[], [], [], [], [], [], [], [], [], []],
        "carvers": ["minecraft:cave"],
    });
    plains["temperature_modifier"] = json!("none");
    let root = pack(
        "biome",
        &[("data/minecraft/worldgen/biome/plains.json", text(plains))],
    );
    let (overlay, issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let merged = overlay.merged();
    assert_eq!(
        merged["biomes"]["minecraft:plains"]["carvers"],
        json!(["minecraft:cave"])
    );
    assert_eq!(
        merged["biomes"]["minecraft:plains"]["features"][0],
        json!([])
    );
    let carvers = crate::carver::Carvers::for_biome(&merged, "minecraft:plains");
    assert_eq!(carvers.map(|c| c.len()), Ok(1));
}

#[test]
fn a_biome_naming_a_missing_carver_is_reverted() {
    let plains = json!({
        "temperature": 0.8,
        "features": [[]],
        "carvers": ["demo:missing"],
    });
    let root = pack(
        "biome-bad",
        &[("data/minecraft/worldgen/biome/plains.json", text(plains))],
    );
    let (overlay, issues) = load(&[root]);
    let merged = overlay.merged();
    assert_eq!(
        merged["biomes"]["minecraft:plains"],
        datapack::embedded()["biomes"]["minecraft:plains"]
    );
    assert!(mentions(&issues, "no carver demo:missing"), "{issues:?}");
}

#[test]
fn dimensions_map_to_the_generators_the_engine_can_run() {
    let generator = |settings: &str, preset: &str| {
        text(json!({
            "type": "minecraft:overworld",
            "generator": {
                "type": "minecraft:noise",
                "settings": settings,
                "biome_source": {"type": "minecraft:multi_noise", "preset": preset},
            },
        }))
    };
    let root = pack(
        "dimension",
        &[
            (
                "data/demo/dimension/big.json",
                generator("minecraft:large_biomes", "minecraft:overworld"),
            ),
            (
                "data/demo/dimension/nether.json",
                generator("minecraft:overworld", "minecraft:nether"),
            ),
            (
                "data/demo/dimension/custom.json",
                generator("demo:custom", "minecraft:overworld"),
            ),
            (
                "data/demo/dimension/flat.json",
                text(
                    json!({"type": "minecraft:overworld", "generator": {"type": "minecraft:flat"}}),
                ),
            ),
        ],
    );
    let (overlay, mut issues) = load(&[root]);
    let aliases = overlay.generators(&mut issues);
    assert_eq!(
        aliases.get("demo:big"),
        Some(&PackGenerator::Noise("minecraft:large_biomes".to_owned()))
    );
    assert_eq!(aliases.len(), 1);
    assert_eq!(issues.len(), 3, "{issues:?}");
}

#[test]
fn unsupported_worldgen_folders_are_reported() {
    let root = pack(
        "unsupported",
        &[
            (
                "data/demo/worldgen/multi_noise_biome_source_parameter_list/x.json",
                "{}".to_owned(),
            ),
            ("data/demo/dimension_type/y.json", "{}".to_owned()),
        ],
    );
    let (_, issues) = load(&[root]);
    assert!(
        mentions(&issues, "multi_noise_biome_source_parameter_list")
            || mentions(&issues, "biome climate parameters")
    );
    assert!(mentions(&issues, "dimension type demo:y"), "{issues:?}");
}

fn overworld_dimension(kind: Value, settings: Value) -> String {
    text(json!({
        "type": kind,
        "generator": {
            "type": "minecraft:noise",
            "settings": settings,
            "biome_source": {"type": "minecraft:multi_noise", "preset": "minecraft:overworld"},
        },
    }))
}

fn short_settings() -> Value {
    let mut settings = embedded_settings();
    settings["noise"] = json!({"min_y": 0, "height": 128});
    settings
}

fn short_type() -> String {
    text(json!({
        "has_skylight": true,
        "has_ceiling": true,
        "has_fixed_time": true,
        "min_y": 0,
        "height": 128,
        "ambient_light": 0.5,
        "monster_spawn_block_light_limit": 3,
        "monster_spawn_light_level": {"type": "minecraft:uniform", "min_inclusive": 1, "max_inclusive": 9},
        "attributes": {"minecraft:gameplay/piglins_zombify": false},
    }))
}

#[test]
fn inline_noise_settings_become_a_terrain_variant_of_their_dimension() {
    let root = pack(
        "inline",
        &[
            (
                "data/demo/dimension/caves.json",
                overworld_dimension(json!("demo:short"), short_settings()),
            ),
            ("data/demo/dimension_type/short.json", short_type()),
        ],
    );
    let (overlay, mut issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let aliases = overlay.generators(&mut issues);
    assert_eq!(
        aliases.get("demo:caves"),
        Some(&PackGenerator::Noise("inline:demo:caves".to_owned()))
    );
    let variant = &overlay.merged()["terrain"]["variants"]["inline:demo:caves"];
    assert_eq!(variant["min_y"], 0);
    assert_eq!(variant["height"], 128);
    assert_eq!(variant["sea_level"], 40);
    assert!(issues.is_empty(), "{issues:?}");
}

#[test]
fn a_named_custom_noise_settings_file_is_installed_beside_the_vanilla_ones() {
    let root = pack(
        "named-settings",
        &[
            (
                "data/demo/worldgen/noise_settings/short.json",
                text(short_settings()),
            ),
            (
                "data/demo/dimension/caves.json",
                overworld_dimension(json!("minecraft:overworld"), json!("demo:short")),
            ),
        ],
    );
    let (overlay, mut issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    let aliases = overlay.generators(&mut issues);
    assert_eq!(
        aliases.get("demo:caves"),
        Some(&PackGenerator::Noise("demo:short".to_owned()))
    );
    assert_eq!(terrain_key("demo:short"), "demo:short");
    assert_eq!(terrain_key("minecraft:large_biomes"), "large_biomes");
    let merged = overlay.merged();
    assert_eq!(merged["terrain"]["variants"]["demo:short"]["height"], 128);
    assert_eq!(
        merged["terrain"]["variants"]["normal"],
        datapack::embedded()["terrain"]["variants"]["normal"]
    );
    assert!(issues.is_empty(), "{issues:?}");
}

#[test]
fn invalid_inline_noise_settings_are_reported_and_the_dimension_is_skipped() {
    let mut broken = short_settings();
    broken["noise_router"] = Value::Null;
    let root = pack(
        "inline-broken",
        &[(
            "data/demo/dimension/bad.json",
            overworld_dimension(json!("minecraft:overworld"), broken),
        )],
    );
    let (overlay, mut issues) = load(&[root]);
    assert!(mentions(&issues, "inline:demo:bad"), "{issues:?}");
    let aliases = overlay.generators(&mut issues);
    assert!(aliases.is_empty());
}

#[test]
fn a_custom_dimension_type_gives_the_dimension_its_own_height_and_flags() {
    let root = pack(
        "type-template",
        &[
            (
                "data/demo/dimension/caves.json",
                overworld_dimension(json!("demo:short"), short_settings()),
            ),
            ("data/demo/dimension_type/short.json", short_type()),
        ],
    );
    let (overlay, mut issues) = load(&[root]);
    let aliases = overlay.generators(&mut issues);
    let templates = overlay.templates(&aliases, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(templates.len(), 1);
    let (id, template, spawns, _) = &templates[0];
    assert_eq!(id, "demo:caves");
    assert_eq!(template.height.min_y, 0);
    assert_eq!(template.height.height, 128);
    assert!(template.has_skylight && template.has_ceiling && template.has_fixed_time);
    assert!(!template.piglins_zombify);
    assert_eq!(template.sea_level, 40);
    assert_eq!(template.dimension_type.as_str(), "demo:short");
    assert_eq!(spawns.ambient_light, 0.5);
    assert_eq!(spawns.monster_spawn_block_light_limit, 3);
    assert_eq!(
        spawns.monster_spawn_light,
        rspigot_data::spawns::SpawnCount::Uniform { min: 1, max: 9 }
    );
    assert!(spawns.has_ceiling);
}

#[test]
fn an_inline_dimension_type_is_read_and_a_vanilla_one_needs_no_template() {
    let inline = overworld_dimension(
        serde_json::from_str(&short_type()).unwrap_or_default(),
        short_settings(),
    );
    let vanilla = overworld_dimension(json!("minecraft:overworld"), short_settings());
    let root = pack(
        "type-inline",
        &[
            ("data/demo/dimension/inline.json", inline),
            ("data/demo/dimension/plain.json", vanilla),
        ],
    );
    let (overlay, mut issues) = load(&[root]);
    let aliases = overlay.generators(&mut issues);
    let templates = overlay.templates(&aliases, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].0, "demo:inline");
    assert_eq!(templates[0].1.height.height, 128);
}

#[test]
fn bad_dimension_types_are_reported_by_name() {
    let root = pack(
        "type-bad",
        &[
            (
                "data/demo/dimension_type/odd.json",
                text(json!({"min_y": 5, "height": 100})),
            ),
            ("data/minecraft/dimension_type/overworld.json", short_type()),
            (
                "data/demo/dimension/ghost.json",
                overworld_dimension(json!("demo:missing"), short_settings()),
            ),
        ],
    );
    let (overlay, mut issues) = load(&[root]);
    assert!(mentions(&issues, "dimension type demo:odd"), "{issues:?}");
    assert!(
        mentions(&issues, "dimension type minecraft:overworld"),
        "{issues:?}"
    );
    let aliases = overlay.generators(&mut issues);
    let templates = overlay.templates(&aliases, &mut issues);
    assert!(templates.is_empty());
    assert!(mentions(&issues, "unknown dimension type demo:missing"));
}

#[test]
fn features_and_modifiers_of_an_unknown_type_are_reported() {
    let root = pack(
        "features-unknown",
        &[
            (
                "data/demo/worldgen/feature/odd.json",
                text(json!({"type": "demo:sparkle", "config": {}})),
            ),
            (
                "data/demo/worldgen/feature/fine.json",
                text(
                    json!({"type": "minecraft:block_pile", "state_provider": {"Name": "minecraft:hay_block"}}),
                ),
            ),
            (
                "data/demo/worldgen/placed_feature/odd.json",
                text(
                    json!({"feature": "demo:fine", "placement": [{"type": "demo:warp"}, {"type": "minecraft:count", "count": 2}]}),
                ),
            ),
        ],
    );
    let (_, issues) = load(&[root]);
    assert!(
        mentions(&issues, "configured feature demo:odd"),
        "{issues:?}"
    );
    assert!(
        mentions(&issues, "placement modifier \"demo:warp\""),
        "{issues:?}"
    );
    assert!(!mentions(&issues, "demo:fine"), "{issues:?}");
    assert_eq!(issues.len(), 2, "{issues:?}");
}

fn rule_settings(rule: Value) -> String {
    let mut settings = short_settings();
    settings["surface_rule"] = rule;
    text(settings)
}

#[test]
fn a_surface_rule_in_noise_settings_reaches_the_terrain_variant() {
    let rule = json!({
        "type": "minecraft:sequence",
        "sequence": [{
            "type": "minecraft:condition",
            "if_true": {"type": "minecraft:above_preliminary_surface"},
            "then_run": {"type": "minecraft:block", "result_state": {"Name": "minecraft:sand"}},
        }],
    });
    let root = pack(
        "surface-rule",
        &[(
            "data/demo/worldgen/noise_settings/dunes.json",
            rule_settings(rule.clone()),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(
        overlay.merged()["terrain"]["variants"]["demo:dunes"]["surface_rule"],
        rule
    );
}

#[test]
fn a_surface_rule_with_unsupported_parts_is_reported_and_not_applied() {
    let rule = json!({
        "type": "minecraft:sequence",
        "sequence": [
            {"type": "minecraft:condition",
             "if_true": {"type": "minecraft:temperature"},
             "then_run": {"type": "minecraft:block", "result_state": {"Name": "minecraft:ice"}}},
            {"type": "minecraft:condition",
             "if_true": {"type": "minecraft:noise_threshold", "noise": "demo:ghost", "min_threshold": 0.0, "max_threshold": 1.0},
             "then_run": {"type": "minecraft:block", "result_state": {"Name": "minecraft:sand"}}},
            {"type": "demo:magic"},
        ],
    });
    let root = pack(
        "surface-rule-bad",
        &[(
            "data/demo/worldgen/noise_settings/dunes.json",
            rule_settings(rule),
        )],
    );
    let (overlay, issues) = load(&[root]);
    assert!(
        mentions(&issues, "surface condition \"minecraft:temperature\""),
        "{issues:?}"
    );
    assert!(mentions(&issues, "noise \"demo:ghost\""), "{issues:?}");
    assert!(
        mentions(&issues, "surface rule \"demo:magic\""),
        "{issues:?}"
    );
    assert!(
        overlay.merged()["terrain"]["variants"]["demo:dunes"]
            .get("surface_rule")
            .is_none()
    );
    assert_eq!(
        overlay.merged()["terrain"]["variants"]["demo:dunes"]["height"],
        128
    );
}

#[test]
fn a_custom_router_of_large_biomes_functions_uses_the_large_biomes_climate() {
    let mut settings = short_settings();
    settings["noise_router"]["continents"] = json!("minecraft:overworld_large_biomes/continents");
    let root = pack(
        "climate",
        &[(
            "data/demo/worldgen/noise_settings/wide.json",
            text(settings),
        )],
    );
    let (overlay, _) = load(&[root]);
    let router = overlay.merged()["terrain"]["variants"]["demo:wide"]["router"].to_string();
    assert!(router.contains("overworld_large_biomes/"));
}

fn typed_dimension(name: &str, kind: Value) -> PathBuf {
    pack(
        name,
        &[(
            "data/demo/dimension/probe.json",
            overworld_dimension(kind, short_settings()),
        )],
    )
}

fn inline_type(extra: Value) -> Value {
    let mut base: Value = serde_json::from_str(&short_type()).unwrap_or_default();
    if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), extra) {
        base.extend(extra);
    }
    base
}

type Template = (String, Dimension, DimensionSpawns, GameplayRules);

fn templates_of(name: &str, kind: Value) -> (Vec<Template>, Vec<LoadIssue>) {
    let root = typed_dimension(name, kind);
    let (overlay, mut issues) = load(&[root]);
    let aliases = overlay.generators(&mut issues);
    let templates = overlay.templates(&aliases, &mut issues);
    (templates, issues)
}

#[test]
fn an_inline_coordinate_scale_reaches_the_dimension_template() {
    let (templates, issues) = templates_of(
        "scale-inline",
        inline_type(json!({"coordinate_scale": 3.5})),
    );
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(templates[0].1.coordinate_scale.get(), 3.5);
}

#[test]
fn a_named_coordinate_scale_reaches_the_dimension_template() {
    let root = pack(
        "scale-named",
        &[
            (
                "data/demo/dimension/probe.json",
                overworld_dimension(json!("demo:scaled"), short_settings()),
            ),
            (
                "data/demo/dimension_type/scaled.json",
                text(inline_type(json!({"coordinate_scale": 3.5}))),
            ),
        ],
    );
    let (overlay, mut issues) = load(&[root]);
    let aliases = overlay.generators(&mut issues);
    let templates = overlay.templates(&aliases, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(templates[0].1.coordinate_scale.get(), 3.5);
}

#[test]
fn a_type_without_coordinate_scale_has_scale_one() {
    let (templates, issues) = templates_of("scale-absent", inline_type(json!({})));
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(templates[0].1.coordinate_scale.get(), 1.0);
}

#[test]
fn a_non_positive_coordinate_scale_is_reported_and_gives_no_template() {
    for (index, scale) in [json!(0.0), json!(-2.0), json!("big")]
        .into_iter()
        .enumerate()
    {
        let (templates, issues) = templates_of(
            &format!("scale-bad-{index}"),
            inline_type(json!({"coordinate_scale": scale})),
        );
        assert!(templates.is_empty());
        assert!(mentions(&issues, "coordinate_scale"), "{issues:?}");
    }
}

#[test]
fn a_type_without_attributes_has_the_overworld_rules() {
    assert_eq!(gameplay_rules_of(&json!({})), Ok(GameplayRules::default()));
}

#[test]
fn gameplay_rules_read_the_boolean_attributes() {
    let rules = gameplay_rules_of(&json!({"attributes": {
        "minecraft:gameplay/fast_lava": true,
        "minecraft:gameplay/water_evaporates": true,
        "minecraft:gameplay/respawn_anchor_works": true,
        "minecraft:gameplay/can_start_raid": false,
    }}))
    .unwrap_or_default();
    assert!(rules.fast_lava && rules.water_evaporates && rules.respawn_anchor_works);
    assert!(!rules.can_start_raid);
    assert_eq!(rules.bed_rule, BedRule::CAN_SLEEP_WHEN_DARK);
    assert_eq!(rules.straw_bed_rule, BedRule::DESTROY_ON_LEAVE);
}

#[test]
fn a_bed_rule_object_is_read_with_its_optional_fields_defaulting_to_false() {
    let rules = gameplay_rules_of(&json!({"attributes": {
        "minecraft:gameplay/bed_rule": {
            "can_sleep": "never", "can_set_spawn": "never", "destroy_on_use": true
        },
        "minecraft:gameplay/straw_bed_rule": {
            "can_sleep": "always", "can_set_spawn": "when_dark",
            "error_message": {"translate": "demo.no_sleep"}
        },
    }}))
    .unwrap_or_default();
    assert_eq!(rules.bed_rule, BedRule::DESTROY_ON_USE);
    assert_eq!(rules.straw_bed_rule.can_sleep, Rule::Always);
    assert_eq!(rules.straw_bed_rule.can_set_spawn, Rule::WhenDark);
    assert!(!rules.straw_bed_rule.destroy_on_use && !rules.straw_bed_rule.destroy_on_leave);
    assert_eq!(rules.straw_bed_rule.error_message, Some("demo.no_sleep"));
}

#[test]
fn a_bed_rule_missing_a_mandatory_field_or_with_a_bad_value_is_an_error() {
    let missing = json!({"attributes": {"minecraft:gameplay/bed_rule": {"can_sleep": "never"}}});
    assert!(gameplay_rules_of(&missing).is_err());
    let bad = json!({"attributes": {"minecraft:gameplay/bed_rule": {
        "can_sleep": "sometimes", "can_set_spawn": "never"
    }}});
    assert!(gameplay_rules_of(&bad).is_err());
    let flag = json!({"attributes": {"minecraft:gameplay/fast_lava": "yes"}});
    assert!(gameplay_rules_of(&flag).is_err());
}

#[test]
fn a_custom_type_with_a_broken_bed_rule_is_reported_and_gives_no_template() {
    let (templates, issues) = templates_of(
        "rules-bad",
        inline_type(json!({"attributes": {"minecraft:gameplay/bed_rule": {"can_sleep": "never"}}})),
    );
    assert!(templates.is_empty());
    assert!(mentions(&issues, "can_set_spawn"), "{issues:?}");
}

#[test]
fn a_custom_type_carries_its_rules_in_its_template() {
    let (templates, issues) = templates_of(
        "rules-hot",
        inline_type(json!({"attributes": {
            "minecraft:gameplay/fast_lava": true,
            "minecraft:gameplay/can_start_raid": false,
        }})),
    );
    assert!(issues.is_empty(), "{issues:?}");
    let rules = templates[0].3;
    assert!(rules.fast_lava && !rules.can_start_raid);
}

#[test]
fn registering_rules_of_a_custom_type_reaches_the_registry_but_vanilla_types_are_never_touched() {
    let hot = GameplayRules {
        fast_lava: true,
        water_evaporates: true,
        respawn_anchor_works: true,
        can_start_raid: false,
        ..GameplayRules::default()
    };
    let mut custom = Dimension::overworld();
    custom.dimension_type = Identifier::parse("worldgen_pack_tests:hot").expect("an id");
    register_rules(&custom, hot);
    assert_eq!(
        rspigot_core::dimension_rules::gameplay_rules(&custom.dimension_type),
        hot
    );
    let mut vanilla = Dimension::nether();
    register_rules(&vanilla, GameplayRules::default());
    assert!(rspigot_core::dimension_rules::gameplay_rules(&vanilla.dimension_type).fast_lava);
    vanilla.dimension_type = Identifier::minecraft("overworld");
    register_rules(&vanilla, hot);
    assert_eq!(
        rspigot_core::dimension_rules::gameplay_rules(&vanilla.dimension_type),
        GameplayRules::default()
    );
}

fn dimension_file(kind: &str, generator: Value) -> String {
    text(json!({"type": kind, "generator": generator}))
}

fn generators_of(
    name: &str,
    kind: &str,
    generator: Value,
) -> (BTreeMap<String, PackGenerator>, Vec<LoadIssue>) {
    let root = pack(
        name,
        &[(
            "data/demo/dimension/probe.json",
            dimension_file(kind, generator),
        )],
    );
    let (overlay, mut issues) = load(&[root]);
    let generators = overlay.generators(&mut issues);
    (generators, issues)
}

fn flat_generator(settings: Value) -> Value {
    json!({"type": "minecraft:flat", "settings": settings})
}

#[test]
fn a_flat_dimension_carries_its_layers_and_biome() {
    let (generators, issues) = generators_of(
        "gen-flat",
        "minecraft:overworld",
        flat_generator(json!({
            "biome": "minecraft:desert",
            "layers": [
                {"block": "minecraft:bedrock", "height": 1},
                {"block": "minecraft:stone", "height": 3},
            ],
        })),
    );
    assert!(issues.is_empty(), "{issues:?}");
    let Some(PackGenerator::Flat(settings)) = generators.get("demo:probe") else {
        panic!("{generators:?}");
    };
    assert_eq!(settings.biome, "minecraft:desert");
    assert_eq!(settings.layers.len(), 2);
    assert_eq!(settings.layers[1].height, 3);
}

#[test]
fn a_flat_dimension_keeps_its_features_and_lakes_flags() {
    let (generators, issues) = generators_of(
        "gen-flat-decorated",
        "minecraft:overworld",
        flat_generator(json!({
            "layers": [{"block": "minecraft:stone", "height": 1}],
            "features": true,
            "lakes": true,
        })),
    );
    assert!(issues.is_empty(), "{issues:?}");
    let Some(PackGenerator::Flat(settings)) = generators.get("demo:probe") else {
        panic!("{generators:?}");
    };
    assert!(settings.features && settings.lakes);
}

#[test]
fn a_flat_dimension_with_bad_settings_is_reported_and_skipped() {
    let bad_block = flat_generator(json!({
        "layers": [{"block": "minecraft:not_a_block", "height": 1}],
    }));
    for (name, generator, needle) in [
        ("gen-flat-block", bad_block, "not_a_block"),
        (
            "gen-flat-none",
            json!({"type": "minecraft:flat"}),
            "settings",
        ),
    ] {
        let (generators, issues) = generators_of(name, "minecraft:overworld", generator);
        assert!(generators.is_empty(), "{name}");
        assert!(mentions(&issues, needle), "{name}: {issues:?}");
    }
}

#[test]
fn a_debug_dimension_maps_to_the_debug_generator() {
    let (generators, issues) = generators_of(
        "gen-debug",
        "minecraft:overworld",
        json!({"type": "minecraft:debug"}),
    );
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(generators.get("demo:probe"), Some(&PackGenerator::Debug));
}

#[test]
fn a_fixed_biome_source_with_overworld_settings_is_a_single_biome() {
    let fixed = |settings: &str| {
        json!({
            "type": "minecraft:noise",
            "settings": settings,
            "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:plains"},
        })
    };
    let (generators, issues) = generators_of(
        "gen-fixed",
        "minecraft:overworld",
        fixed("minecraft:overworld"),
    );
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(
        generators.get("demo:probe"),
        Some(&PackGenerator::SingleBiome("minecraft:plains".to_owned()))
    );
    let (generators, issues) = generators_of(
        "gen-fixed-other",
        "minecraft:overworld",
        fixed("minecraft:amplified"),
    );
    assert!(generators.is_empty());
    assert!(mentions(&issues, "fixed"), "{issues:?}");
}

#[test]
fn a_fixed_biome_source_naming_an_unknown_biome_is_reported() {
    let (generators, issues) = generators_of(
        "gen-fixed-unknown",
        "minecraft:overworld",
        json!({
            "type": "minecraft:noise",
            "settings": "minecraft:overworld",
            "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:nowhere"},
        }),
    );
    assert!(generators.is_empty());
    assert!(mentions(&issues, "minecraft:nowhere"), "{issues:?}");
}

fn nether_generator(settings: &str) -> Value {
    json!({
        "type": "minecraft:noise",
        "settings": settings,
        "biome_source": {"type": "minecraft:multi_noise", "preset": "minecraft:nether"},
    })
}

fn end_generator(settings: &str) -> Value {
    json!({
        "type": "minecraft:noise",
        "settings": settings,
        "biome_source": {"type": "minecraft:the_end"},
    })
}

#[test]
fn nether_and_end_settings_need_their_vanilla_dimension_type() {
    for (name, kind, generator) in [
        (
            "gen-nether",
            "minecraft:the_nether",
            nether_generator("minecraft:nether"),
        ),
        (
            "gen-end",
            "minecraft:the_end",
            end_generator("minecraft:end"),
        ),
    ] {
        let (generators, issues) = generators_of(name, kind, generator);
        assert!(issues.is_empty(), "{name}: {issues:?}");
        assert!(
            matches!(generators.get("demo:probe"), Some(PackGenerator::Noise(_))),
            "{name}: {generators:?}"
        );
    }
    for (name, kind, generator) in [
        (
            "gen-nether-bad",
            "minecraft:overworld",
            nether_generator("minecraft:nether"),
        ),
        (
            "gen-end-bad",
            "minecraft:overworld",
            end_generator("minecraft:end"),
        ),
        (
            "gen-nether-end-type",
            "minecraft:the_end",
            nether_generator("minecraft:nether"),
        ),
        (
            "gen-nether-custom",
            "demo:custom",
            nether_generator("minecraft:nether"),
        ),
        (
            "gen-nether-mixed",
            "minecraft:the_nether",
            nether_generator("minecraft:overworld"),
        ),
    ] {
        let (generators, issues) = generators_of(name, kind, generator);
        assert!(generators.is_empty(), "{name}: {generators:?}");
        assert_eq!(issues.len(), 1, "{name}: {issues:?}");
    }
}

#[test]
fn vanilla_nether_and_end_types_give_the_vanilla_dimension_as_template() {
    for (name, kind, generator, expected) in [
        (
            "tpl-nether",
            "minecraft:the_nether",
            nether_generator("minecraft:nether"),
            Dimension::nether(),
        ),
        (
            "tpl-end",
            "minecraft:the_end",
            end_generator("minecraft:end"),
            Dimension::end(),
        ),
    ] {
        let root = pack(
            name,
            &[(
                "data/demo/dimension/probe.json",
                dimension_file(kind, generator),
            )],
        );
        let (overlay, mut issues) = load(&[root]);
        let generators = overlay.generators(&mut issues);
        let templates = overlay.templates(&generators, &mut issues);
        assert!(issues.is_empty(), "{name}: {issues:?}");
        assert_eq!(templates.len(), 1, "{name}");
        assert_eq!(templates[0].1, expected, "{name}");
    }
}

fn material_pack(name: &str, extra: &[(&str, Value)], rule: Value) -> (Overlay, Vec<LoadIssue>) {
    let mut settings = short_settings();
    settings["material_rule"] = rule;
    let mut files = vec![(
        "data/demo/worldgen/noise_settings/dunes.json".to_owned(),
        text(settings),
    )];
    for (path, value) in extra {
        files.push(((*path).to_owned(), text(value.clone())));
    }
    let refs: Vec<(&str, String)> = files
        .iter()
        .map(|(path, content)| (path.as_str(), content.clone()))
        .collect();
    load(&[pack(name, &refs)])
}

fn sand() -> Value {
    json!({"type": "minecraft:block", "result_state": {"Name": "minecraft:sand"}})
}

fn high_condition() -> Value {
    json!({"type": "minecraft:y_above", "anchor": {"absolute": 100}, "surface_depth_multiplier": 0, "add_stone_depth": false})
}

fn demo_surface() -> Value {
    json!({
        "type": "minecraft:sequence",
        "sequence": [
            "minecraft:bedrock_floor",
            {"type": "minecraft:condition", "if_true": "demo:high", "then_run": sand()},
        ],
    })
}

#[test]
fn a_material_rule_reference_is_resolved_inline_into_the_variant_surface_rule() {
    let (overlay, issues) = material_pack(
        "material-ok",
        &[
            (
                "data/demo/worldgen/material_rule/surface.json",
                demo_surface(),
            ),
            (
                "data/demo/worldgen/material_condition/high.json",
                high_condition(),
            ),
        ],
        json!("demo:surface"),
    );
    assert!(issues.is_empty(), "{issues:?}");
    let bedrock = datapack::embedded()["surface_rule"]["bedrock_floor"].clone();
    let variant = &overlay.merged()["terrain"]["variants"]["demo:dunes"];
    assert_eq!(
        variant["surface_rule"],
        json!({
            "type": "minecraft:sequence",
            "sequence": [
                bedrock,
                {"type": "minecraft:condition", "if_true": high_condition(), "then_run": sand()},
            ],
        })
    );
    assert_eq!(variant["ore_veins"], json!([]));
}

#[test]
fn an_ore_vein_rule_is_moved_from_the_tree_to_the_variant_veins() {
    let vein = json!({
        "type": "minecraft:ore_vein",
        "density": "minecraft:overworld/ore_vein/copper_density",
        "filler_block": "minecraft:granite",
        "filler_gap": "minecraft:overworld/ore_vein/gap",
        "ore_block": "minecraft:copper_ore",
        "raw_ore_block": "minecraft:raw_copper_block",
        "raw_ore_chance": 0.02,
        "richness": "minecraft:overworld/ore_vein/richness",
    });
    let rule = json!({
        "type": "minecraft:sequence",
        "sequence": ["demo:vein", "minecraft:overworld/iron_ore_vein", sand()],
    });
    let (overlay, issues) = material_pack(
        "material-vein",
        &[("data/demo/worldgen/material_rule/vein.json", vein.clone())],
        rule,
    );
    assert!(issues.is_empty(), "{issues:?}");
    let variant = &overlay.merged()["terrain"]["variants"]["demo:dunes"];
    assert_eq!(
        variant["surface_rule"],
        json!({"type": "minecraft:sequence", "sequence": [sand()]})
    );
    let veins = variant["ore_veins"].as_array().cloned().unwrap_or_default();
    assert_eq!(veins.len(), 2);
    assert_eq!(veins[0], vein);
    assert_eq!(veins[1]["ore_block"], "minecraft:deepslate_iron_ore");
}

#[test]
fn the_vanilla_root_material_rules_keep_the_default_rule() {
    for (name, root) in [
        ("material-root-overworld", "minecraft:overworld"),
        ("material-root-nether", "minecraft:nether"),
        ("material-root-end", "minecraft:end"),
    ] {
        let (overlay, issues) = material_pack(name, &[], json!(root));
        assert!(issues.is_empty(), "{name}: {issues:?}");
        assert!(
            overlay.merged()["terrain"]["variants"]["demo:dunes"]
                .get("surface_rule")
                .is_none(),
            "{name}"
        );
    }
}

#[test]
fn an_unknown_material_reference_is_reported_and_the_default_rule_stays() {
    for (name, rule) in [
        ("material-unknown", json!("demo:ghost")),
        (
            "material-unknown-nested",
            json!({
                "type": "minecraft:condition",
                "if_true": "demo:ghost",
                "then_run": sand(),
            }),
        ),
        (
            "material-unsupported-vanilla",
            json!("minecraft:bedrock_roof"),
        ),
    ] {
        let (overlay, issues) = material_pack(name, &[], rule);
        assert!(mentions(&issues, "demo:dunes"), "{name}: {issues:?}");
        assert!(mentions(&issues, "material"), "{name}: {issues:?}");
        let variant = &overlay.merged()["terrain"]["variants"]["demo:dunes"];
        assert!(variant.get("surface_rule").is_none(), "{name}");
        assert_eq!(variant["height"], 128, "{name}");
    }
}

#[test]
fn a_cyclic_material_reference_is_reported() {
    let (_, issues) = material_pack(
        "material-cycle",
        &[(
            "data/demo/worldgen/material_rule/loop.json",
            json!({"type": "minecraft:sequence", "sequence": ["demo:loop"]}),
        )],
        json!("demo:loop"),
    );
    assert!(mentions(&issues, "demo:loop"), "{issues:?}");
}

#[test]
fn a_resolved_material_rule_with_unsupported_parts_is_reported_and_dropped() {
    let (overlay, issues) = material_pack(
        "material-unsupported-part",
        &[(
            "data/demo/worldgen/material_rule/magic.json",
            json!({"type": "demo:magic"}),
        )],
        json!("demo:magic"),
    );
    assert!(
        mentions(&issues, "surface rule \"demo:magic\""),
        "{issues:?}"
    );
    assert!(
        overlay.merged()["terrain"]["variants"]["demo:dunes"]
            .get("surface_rule")
            .is_none()
    );
}

#[test]
fn material_folders_are_read_and_no_longer_reported_unread() {
    let (_, issues) = material_pack(
        "material-folders",
        &[
            (
                "data/demo/worldgen/material_rule/surface.json",
                demo_surface(),
            ),
            (
                "data/demo/worldgen/material_condition/high.json",
                high_condition(),
            ),
        ],
        json!("demo:surface"),
    );
    assert!(!mentions(&issues, "cannot override worldgen"), "{issues:?}");
    assert!(
        UNSUPPORTED_FOLDERS
            .iter()
            .all(|(folder, _)| *folder != "material_rule" && *folder != "material_condition")
    );
}
