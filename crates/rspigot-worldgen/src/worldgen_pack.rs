use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rspigot_core::dimension_rules::{GameplayRules, register_gameplay_rules};
use rspigot_core::worlds::{register_dimension_spawns, register_dimension_template};
use rspigot_data::multi_noise::overworld_biomes;
use rspigot_data::spawns::{DimensionSpawns, SpawnCount};
use rspigot_domain::Identifier;
use rspigot_domain::bed::{BedRule, Rule};
use rspigot_domain::world::{CoordinateScale, Dimension, WorldHeight};
use rspigot_domain::world_clock::{self, ClockSpec};
use serde_json::{Map, Value, json};

use crate::carver::Carver;
use crate::datapack;
use crate::flat::{FlatGenerator, FlatSettings};
use crate::overworld::features::bodies::Compiler;
use crate::overworld::features::place::Modifier;
use crate::overworld::surface_rules::unsupported_in_rule;
use crate::structures::{LoadIssue, install_roots};
use crate::terrain::{check_function, check_settings};

const SETTINGS: [(&str, &str); 3] = [
    ("minecraft:overworld", "normal"),
    ("minecraft:large_biomes", "large_biomes"),
    ("minecraft:amplified", "amplified"),
];

const VANILLA_TYPES: [&str; 4] = [
    "minecraft:overworld",
    "minecraft:overworld_caves",
    "minecraft:the_nether",
    "minecraft:the_end",
];

const VANILLA_DIMENSIONS: [&str; 2] = ["minecraft:the_nether", "minecraft:the_end"];

const VANILLA_ROOT_RULES: [&str; 3] = ["minecraft:overworld", "minecraft:nether", "minecraft:end"];

const VANILLA_RULES: [(&str, &str); 5] = [
    ("minecraft:bedrock_floor", "bedrock_floor"),
    ("minecraft:overworld/surface", "surface"),
    ("minecraft:overworld/underground", "underground"),
    ("minecraft:nether", "nether"),
    ("minecraft:end", "end"),
];

const VANILLA_VEINS: [(&str, &str); 2] = [
    (
        "minecraft:overworld/copper_ore_vein",
        "minecraft:copper_ore",
    ),
    (
        "minecraft:overworld/iron_ore_vein",
        "minecraft:deepslate_iron_ore",
    ),
];

const WORLD_PRESET_OVERWORLD: &str = "minecraft:overworld";

const MATERIAL_DEPTH: usize = 32;

const UNSUPPORTED_FOLDERS: [(&str, &str); 2] = [
    (
        "multi_noise_biome_source_parameter_list",
        "biome climate parameters are compiled into the server",
    ),
    (
        "block_state_provider",
        "block state providers are compiled into the server",
    ),
];

mod biome_data;
mod clocks;
#[cfg(test)]
mod keys;

use crate::dimension_type_data::DimensionTypeData;
pub(crate) use biome_data::BiomeData;

type Source = (Value, PathBuf);
type Table = BTreeMap<String, Source>;

#[derive(Debug, Default)]
pub(crate) struct Overlay {
    noises: Table,
    functions: Table,
    settings: Table,
    biomes: Table,
    placed: Table,
    configured: Table,
    carvers: Table,
    dimensions: Table,
    dimension_types: Table,
    world_clocks: Table,
    flat_presets: Table,
    world_presets: Table,
    timelines: Table,
    material_rules: Table,
    material_conditions: Table,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PackGenerator {
    Noise(String),
    SingleBiome(String),
    Flat(FlatSettings),
    Debug,
}

static INSTALLED: OnceLock<Installed> = OnceLock::new();

#[derive(Debug, Default)]
struct Installed {
    overlay: BTreeMap<&'static str, Vec<(String, Value)>>,
    generators: BTreeMap<String, PackGenerator>,
    settings: BTreeSet<String>,
    biomes: BTreeMap<String, BiomeData>,
    types: BTreeMap<String, DimensionTypeData>,
    flat_presets: BTreeMap<String, FlatSettings>,
}

pub(crate) fn type_data(type_id: &str) -> Option<DimensionTypeData> {
    crate::dimension_type_data::vanilla(type_id)
        .or_else(|| INSTALLED.get()?.types.get(type_id).cloned())
}

pub(crate) fn flat_preset(id: &str) -> Option<FlatSettings> {
    if let Some(found) = INSTALLED.get().and_then(|data| data.flat_presets.get(id)) {
        return Some(found.clone());
    }
    crate::flat_presets::VANILLA_PRESETS
        .iter()
        .find(|preset| preset.id == id)
        .map(crate::flat_presets::VanillaPreset::settings)
}

pub(crate) fn flat_preset_ids() -> Vec<String> {
    let mut ids: BTreeSet<String> = crate::flat_presets::VANILLA_PRESETS
        .iter()
        .map(|preset| preset.id.to_owned())
        .collect();
    if let Some(data) = INSTALLED.get() {
        ids.extend(data.flat_presets.keys().cloned());
    }
    ids.into_iter().collect()
}

pub(crate) fn biome_data(id: &str) -> Option<&'static BiomeData> {
    INSTALLED.get()?.biomes.get(id)
}

pub(crate) fn apply(base: &mut Value) {
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    for (section, entries) in &installed.overlay {
        merge_section(base, section, entries);
    }
}

pub(crate) fn generator(id: &str) -> Option<PackGenerator> {
    let installed = INSTALLED.get()?;
    match installed.generators.get(id) {
        Some(PackGenerator::Noise(settings)) => {
            Some(PackGenerator::Noise(terrain_key(settings).to_owned()))
        }
        Some(other) => Some(other.clone()),
        None if installed.settings.contains(id) => {
            Some(PackGenerator::Noise(terrain_key(id).to_owned()))
        }
        None => None,
    }
}

fn terrain_key(settings: &str) -> &str {
    SETTINGS
        .iter()
        .find(|(name, _)| *name == settings)
        .map_or(settings, |(_, key)| key)
}

fn merge_section(base: &mut Value, section: &str, entries: &[(String, Value)]) {
    for (id, value) in entries {
        match section {
            "functions" => put(base, &["terrain", "functions"], id, value.clone()),
            "variants" => {
                let existing = base
                    .get_mut("terrain")
                    .and_then(|terrain| terrain.get_mut("variants"))
                    .and_then(|variants| variants.get_mut(id.as_str()))
                    .and_then(Value::as_object_mut);
                match (existing, value.as_object()) {
                    (Some(variant), Some(fields)) => {
                        for (key, field) in fields {
                            variant.insert(key.clone(), field.clone());
                        }
                    }
                    (None, _) => put(base, &["terrain", "variants"], id, value.clone()),
                    _ => {}
                }
            }
            "biomes" => {
                if let Some(entry) = base
                    .get_mut("biomes")
                    .and_then(|biomes| biomes.get_mut(id.as_str()))
                    .and_then(Value::as_object_mut)
                    && let Some(fields) = value.as_object()
                {
                    for (key, field) in fields {
                        entry.insert(key.clone(), field.clone());
                    }
                }
            }
            other => put(base, &[other], id, value.clone()),
        }
    }
}

fn put(base: &mut Value, path: &[&str], id: &str, value: Value) {
    let mut node = base;
    for key in path {
        if node.get(*key).is_none_or(|child| !child.is_object()) {
            node[*key] = Value::Object(Map::new());
        }
        node = &mut node[*key];
    }
    node[id] = value;
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "json") {
            out.push(path);
        }
    }
}

fn read_folder(
    base: &Path,
    namespace: &str,
    folder: &str,
    table: &mut Table,
    issues: &mut Vec<LoadIssue>,
) {
    let root = base.join(folder);
    let mut found = Vec::new();
    files(&root, &mut found);
    for path in found {
        let relative = path.strip_prefix(&root).unwrap_or(&path).with_extension("");
        let parts: Vec<String> = relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect();
        let id = format!("{namespace}:{}", parts.join("/"));
        match fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string()))
        {
            Ok(value) => {
                table.insert(id, (value, path));
            }
            Err(error) => issues.push(LoadIssue::new(&path, error)),
        }
    }
}

impl Overlay {
    fn read(roots: &[PathBuf], issues: &mut Vec<LoadIssue>) -> Self {
        let mut overlay = Self::default();
        for root in roots {
            let Ok(namespaces) = fs::read_dir(root.join("data")) else {
                continue;
            };
            let mut namespaces: Vec<PathBuf> = namespaces
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .collect();
            namespaces.sort();
            for base in namespaces {
                let namespace = base
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let worldgen = base.join("worldgen");
                let read =
                    |dir: &Path, folder: &str, table: &mut Table, issues: &mut Vec<LoadIssue>| {
                        read_folder(dir, &namespace, folder, table, issues);
                    };
                read(&worldgen, "noise", &mut overlay.noises, issues);
                read(
                    &worldgen,
                    "density_function",
                    &mut overlay.functions,
                    issues,
                );
                read(&worldgen, "noise_settings", &mut overlay.settings, issues);
                read(&worldgen, "biome", &mut overlay.biomes, issues);
                read(&worldgen, "placed_feature", &mut overlay.placed, issues);
                read(&worldgen, "feature", &mut overlay.configured, issues);
                read(&worldgen, "carver", &mut overlay.carvers, issues);
                read(&worldgen, "configured_carver", &mut overlay.carvers, issues);
                read(
                    &worldgen,
                    "material_rule",
                    &mut overlay.material_rules,
                    issues,
                );
                read(
                    &worldgen,
                    "material_condition",
                    &mut overlay.material_conditions,
                    issues,
                );
                read(&base, "dimension", &mut overlay.dimensions, issues);
                for (folder, reason) in UNSUPPORTED_FOLDERS {
                    let mut ignored = Table::new();
                    read(&worldgen, folder, &mut ignored, issues);
                    for (id, (_, path)) in ignored {
                        issues.push(LoadIssue::new(
                            &path,
                            format!("{id} cannot override worldgen: {reason}"),
                        ));
                    }
                }
                read(
                    &worldgen,
                    "flat_level_generator_preset",
                    &mut overlay.flat_presets,
                    issues,
                );
                read(
                    &worldgen,
                    "world_preset",
                    &mut overlay.world_presets,
                    issues,
                );
                read(&base, "world_clock", &mut overlay.world_clocks, issues);
                read(&base, "timeline", &mut overlay.timelines, issues);
                read(
                    &base,
                    "dimension_type",
                    &mut overlay.dimension_types,
                    issues,
                );
            }
        }
        overlay
    }

    fn drop_entry(table: &mut Table, id: &str, issues: &mut Vec<LoadIssue>, reason: String) {
        if let Some((_, path)) = table.remove(id) {
            issues.push(LoadIssue::new(&path, reason));
        }
    }

    fn validate_noises(&mut self, issues: &mut Vec<LoadIssue>) {
        let bad: Vec<(String, String)> = self
            .noises
            .iter()
            .filter_map(|(id, (value, _))| noise_entry(id, value).err().map(|e| (id.clone(), e)))
            .collect();
        for (id, reason) in bad {
            Self::drop_entry(&mut self.noises, &id, issues, reason);
        }
    }

    fn validate_carvers(&mut self, issues: &mut Vec<LoadIssue>) {
        let bad: Vec<(String, String)> = self
            .carvers
            .iter()
            .filter_map(|(id, (value, _))| Carver::parse(value).err().map(|e| (id.clone(), e)))
            .collect();
        for (id, reason) in bad {
            Self::drop_entry(
                &mut self.carvers,
                &id,
                issues,
                format!("carver {id}: {reason}"),
            );
        }
    }

    fn validate_biomes(&mut self, issues: &mut Vec<LoadIssue>) {
        let bad: Vec<(String, String)> = self
            .biomes
            .iter()
            .filter_map(|(id, (value, _))| biome_entry(value).err().map(|e| (id.clone(), e)))
            .collect();
        for (id, reason) in bad {
            Self::drop_entry(
                &mut self.biomes,
                &id,
                issues,
                format!("biome {id}: {reason}"),
            );
        }
    }

    fn merged(&self) -> Value {
        let mut value = datapack::embedded();
        let mut installed = Installed::default();
        self.fill(&mut installed);
        for (section, entries) in &installed.overlay {
            merge_section(&mut value, section, entries);
        }
        value
    }

    fn fill(&self, installed: &mut Installed) {
        let table =
            |table: &Table, convert: &dyn Fn(&str, &Value) -> Value| -> Vec<(String, Value)> {
                table
                    .iter()
                    .map(|(id, (value, _))| (id.clone(), convert(id, value)))
                    .collect()
            };
        let same = |_: &str, value: &Value| value.clone();
        let overlay = &mut installed.overlay;
        overlay.insert(
            "noises",
            table(&self.noises, &|id, value| {
                noise_entry(id, value).unwrap_or(Value::Null)
            }),
        );
        overlay.insert("functions", table(&self.functions, &same));
        overlay.insert("variants", self.variant_entries());
        overlay.insert(
            "biomes",
            table(&self.biomes, &|_, value| {
                biome_entry(value).unwrap_or(Value::Null)
            }),
        );
        overlay.insert("placed", table(&self.placed, &same));
        overlay.insert("configured", table(&self.configured, &same));
        overlay.insert("carvers", table(&self.carvers, &same));
    }

    fn variant_entries(&self) -> Vec<(String, Value)> {
        self.settings
            .iter()
            .filter_map(|(name, (value, _))| {
                Some((
                    terrain_key(name).to_owned(),
                    self.settings_entry(value).ok()?,
                ))
            })
            .collect()
    }

    fn lift_inline_settings(&mut self) {
        let presets: Vec<(String, Source)> = self
            .world_presets
            .iter()
            .filter_map(|(id, (value, path))| {
                let overworld = value.get("dimensions")?.get(WORLD_PRESET_OVERWORLD)?;
                match dimension_settings(overworld) {
                    Ok(Setting::Inline(settings)) => {
                        Some((inline_id(id), (settings.clone(), path.clone())))
                    }
                    _ => None,
                }
            })
            .collect();
        self.settings.extend(presets);
        let inline: Vec<(String, Source)> = self
            .dimensions
            .iter()
            .filter_map(|(id, (value, path))| match dimension_settings(value) {
                Ok(Setting::Inline(settings)) => {
                    Some((inline_id(id), (settings.clone(), path.clone())))
                }
                _ => None,
            })
            .collect();
        self.settings.extend(inline);
    }

    pub(crate) fn clock_spec(&self) -> ClockSpec {
        clocks::merge(&self.world_clocks, &self.timelines, &mut Vec::new())
    }

    fn validate_timelines(&mut self, issues: &mut Vec<LoadIssue>) {
        let mut failed = Vec::new();
        clocks::merge(&self.world_clocks, &self.timelines, &mut failed);
        for (id, reason) in failed {
            Self::drop_entry(
                &mut self.timelines,
                &id,
                issues,
                format!("timeline {id}: {reason}"),
            );
        }
    }

    fn validate_dimension_types(&mut self, issues: &mut Vec<LoadIssue>) {
        let clock_ids = self.clock_spec().clocks;
        let bad: Vec<(String, String)> = self
            .dimension_types
            .iter()
            .filter_map(|(id, (value, _))| {
                let reason = if VANILLA_TYPES.contains(&id.as_str()) {
                    "dimension types of the game are compiled into the server".to_owned()
                } else {
                    dimension_template(value, 63)
                        .and_then(|_| gameplay_rules_of(value))
                        .and_then(|_| known_clock(value, &clock_ids))
                        .err()?
                };
                Some((id.clone(), reason))
            })
            .collect();
        for (id, reason) in bad {
            Self::drop_entry(
                &mut self.dimension_types,
                &id,
                issues,
                format!("dimension type {id} cannot be used: {reason}"),
            );
        }
    }

    fn validate_functions(&mut self, issues: &mut Vec<LoadIssue>) {
        loop {
            let merged = self.merged();
            let terrain = &merged["terrain"]["functions"];
            let failed: Vec<(String, String)> = self
                .functions
                .keys()
                .filter_map(|id| {
                    check_function(terrain, &merged["noises"], id)
                        .err()
                        .map(|reason| (id.clone(), reason))
                })
                .collect();
            if failed.is_empty() {
                return;
            }
            for (id, reason) in failed {
                Self::drop_entry(&mut self.functions, &id, issues, reason);
            }
        }
    }

    fn validate_settings(&mut self, issues: &mut Vec<LoadIssue>) {
        let names: Vec<String> = self.settings.keys().cloned().collect();
        for name in names {
            if name.starts_with("minecraft:") && !SETTINGS.iter().any(|(known, _)| *known == name) {
                Self::drop_entry(
                    &mut self.settings,
                    &name,
                    issues,
                    format!(
                        "noise settings {name} is not one of minecraft:overworld, minecraft:large_biomes or minecraft:amplified, which are the only vanilla ones the server can override"
                    ),
                );
                continue;
            }
            let Some((value, _)) = self.settings.get(&name) else {
                continue;
            };
            let checked = self.settings_entry(value).and_then(|entry| {
                let merged = self.merged();
                check_settings(&merged["terrain"]["functions"], &merged["noises"], &entry)
            });
            if let Err(reason) = checked {
                Self::drop_entry(
                    &mut self.settings,
                    &name,
                    issues,
                    format!("noise settings {name}: {reason}"),
                );
                continue;
            }
            self.check_surface_rule(&name, issues);
        }
    }

    fn report_unsupported_features(&self, issues: &mut Vec<LoadIssue>) {
        let merged = self.merged();
        let object = |key: &str| {
            merged
                .get(key)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default()
        };
        let (placed, configured) = (object("placed"), object("configured"));
        let mut compiler = Compiler::new(&placed, &configured);
        for (id, (value, path)) in &self.configured {
            if !compiler.is_supported(value) {
                let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
                issues.push(LoadIssue::new(
                    path,
                    format!(
                        "configured feature {id} has the unsupported type {kind:?}, it will place nothing"
                    ),
                ));
            }
        }
        for (id, (value, path)) in &self.placed {
            let modifiers = value
                .get("placement")
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            for modifier in modifiers {
                if !Modifier::compile(modifier).is_supported() {
                    let kind = modifier.get("type").and_then(Value::as_str).unwrap_or("");
                    issues.push(LoadIssue::new(
                        path,
                        format!(
                            "placed feature {id} has the unsupported placement modifier {kind:?}, it is ignored"
                        ),
                    ));
                }
            }
        }
    }

    fn check_surface_rule(&mut self, name: &str, issues: &mut Vec<LoadIssue>) {
        let Some((value, path)) = self.settings.get(name) else {
            return;
        };
        let (key, rule) = match value.get("surface_rule") {
            Some(rule) => ("surface_rule", rule.clone()),
            None => match self.material_rule_of(value) {
                Some(Ok(rule)) => ("material_rule", rule),
                Some(Err(reason)) => {
                    let path = path.clone();
                    self.drop_rule(name, "material_rule");
                    issues.push(LoadIssue::new(
                        &path,
                        format!(
                            "noise settings {name}: the material rule is not applied and the default one stays: {reason}"
                        ),
                    ));
                    return;
                }
                None => return,
            },
        };
        let merged = self.merged();
        let found = unsupported_in_rule(&rule, &merged["noises"]);
        if found.is_empty() {
            return;
        }
        let path = path.clone();
        self.drop_rule(name, key);
        issues.push(LoadIssue::new(
            &path,
            format!(
                "noise settings {name}: the surface rule uses {}, the rule is not applied and the default one stays",
                found.join(", ")
            ),
        ));
    }

    fn drop_rule(&mut self, name: &str, key: &str) {
        if let Some((value, _)) = self.settings.get_mut(name)
            && let Some(map) = value.as_object_mut()
        {
            map.remove(key);
        }
    }

    fn material_rule_of(&self, settings: &Value) -> Option<Result<Value, String>> {
        let node = settings.get("material_rule")?;
        if node
            .as_str()
            .is_some_and(|name| VANILLA_ROOT_RULES.contains(&name))
        {
            return None;
        }
        let mut veins = Vec::new();
        Some(resolve_material(
            node,
            &self.material_rules,
            &self.material_conditions,
            &mut veins,
        ))
    }

    fn settings_entry(&self, value: &Value) -> Result<Value, String> {
        let mut entry = settings_entry(value)?;
        if entry.get("surface_rule").is_none()
            && let Some(node) = value.get("material_rule")
            && !node
                .as_str()
                .is_some_and(|name| VANILLA_ROOT_RULES.contains(&name))
        {
            let mut veins = Vec::new();
            if let Ok(rule) = resolve_material(
                node,
                &self.material_rules,
                &self.material_conditions,
                &mut veins,
            ) {
                entry["surface_rule"] = rule;
                entry["ore_veins"] = Value::Array(veins);
            }
        }
        Ok(entry)
    }

    fn validate_carver_lists(&mut self, issues: &mut Vec<LoadIssue>) {
        loop {
            let merged = self.merged();
            let bad: Vec<(String, String)> = ["minecraft:plains", "minecraft:nether_wastes"]
                .iter()
                .filter_map(|biome| {
                    crate::carver::Carvers::for_biome(&merged, biome)
                        .err()
                        .map(|reason| ((*biome).to_owned(), reason))
                })
                .collect();
            if bad.is_empty() {
                return;
            }
            for (biome, reason) in bad {
                if self.biomes.contains_key(&biome) {
                    Self::drop_entry(
                        &mut self.biomes,
                        &biome,
                        issues,
                        format!("biome {biome}: {reason}"),
                    );
                } else {
                    let carvers: Vec<String> = self.carvers.keys().cloned().collect();
                    for id in carvers {
                        Self::drop_entry(&mut self.carvers, &id, issues, reason.clone());
                    }
                }
            }
        }
    }

    fn generators(&self, issues: &mut Vec<LoadIssue>) -> BTreeMap<String, PackGenerator> {
        let mut generators = BTreeMap::new();
        for (id, (value, path)) in &self.dimensions {
            match dimension_settings(value) {
                Ok(Setting::Named(settings))
                    if self.settings.contains_key(settings)
                        || SETTINGS.iter().any(|(name, _)| *name == settings) =>
                {
                    generators.insert(id.clone(), PackGenerator::Noise(settings.to_owned()));
                }
                Ok(Setting::Inline(_)) if self.settings.contains_key(&inline_id(id)) => {
                    generators.insert(id.clone(), PackGenerator::Noise(inline_id(id)));
                }
                Ok(Setting::Inline(_)) => {}
                Ok(Setting::Direct(generator)) => {
                    generators.insert(id.clone(), generator);
                }
                Ok(Setting::Named(settings)) => issues.push(LoadIssue::new(
                    path,
                    format!("dimension {id} uses noise settings {settings}, which the server cannot generate"),
                )),
                Err(reason) => issues.push(LoadIssue::new(path, format!("dimension {id}: {reason}"))),
            }
        }
        self.world_preset_generators(&mut generators, issues);
        generators
    }

    fn world_preset_generators(
        &self,
        generators: &mut BTreeMap<String, PackGenerator>,
        issues: &mut Vec<LoadIssue>,
    ) {
        for (id, (value, path)) in &self.world_presets {
            match self.world_preset_generator(id, value) {
                Ok(generator) => {
                    generators.insert(id.clone(), generator);
                }
                Err(reason) => {
                    issues.push(LoadIssue::new(path, format!("world preset {id}: {reason}")))
                }
            }
        }
    }

    fn world_preset_generator(&self, id: &str, value: &Value) -> Result<PackGenerator, String> {
        let dimensions = value
            .get("dimensions")
            .and_then(Value::as_object)
            .ok_or("missing dimensions")?;
        let overworld = dimensions
            .get(WORLD_PRESET_OVERWORLD)
            .ok_or("missing the minecraft:overworld dimension")?;
        for (name, dimension) in dimensions {
            if name != WORLD_PRESET_OVERWORLD {
                dimension_settings(dimension).map_err(|reason| format!("{name}: {reason}"))?;
            }
        }
        match dimension_settings(overworld)? {
            Setting::Named(settings)
                if self.settings.contains_key(settings)
                    || SETTINGS.iter().any(|(name, _)| *name == settings) =>
            {
                Ok(PackGenerator::Noise(settings.to_owned()))
            }
            Setting::Named(settings) => Err(format!(
                "noise settings {settings} cannot be generated by the server"
            )),
            Setting::Inline(_) if self.settings.contains_key(&inline_id(id)) => {
                Ok(PackGenerator::Noise(inline_id(id)))
            }
            Setting::Inline(_) => Err("the inline noise settings are not valid".to_owned()),
            Setting::Direct(generator) => Ok(generator),
        }
    }

    fn templates(
        &self,
        generators: &BTreeMap<String, PackGenerator>,
        issues: &mut Vec<LoadIssue>,
    ) -> Vec<(String, Dimension, DimensionSpawns, GameplayRules)> {
        let mut templates = Vec::new();
        for (id, generator) in generators {
            let Some((value, path)) = self.dimensions.get(id) else {
                continue;
            };
            let sea_level = match generator {
                PackGenerator::Noise(settings) => self.settings.get(settings),
                _ => None,
            }
            .and_then(|(value, _)| settings_entry(value).ok())
            .and_then(|entry| entry["sea_level"].as_i64())
            .unwrap_or(63) as i32;
            let kind = value.get("type").unwrap_or(&Value::Null);
            let made = match kind {
                Value::Object(_) => dimension_template(kind, sea_level).map(Some),
                Value::String(name) if name == "minecraft:overworld_caves" => {
                    let mut caves = Dimension::overworld();
                    caves.dimension_type = Identifier::minecraft("overworld_caves");
                    caves.has_ceiling = true;
                    Ok(Some(caves))
                }
                Value::String(name) if name == "minecraft:the_nether" => {
                    Ok(Some(Dimension::nether()))
                }
                Value::String(name) if name == "minecraft:the_end" => Ok(Some(Dimension::end())),
                Value::String(name) if VANILLA_TYPES.contains(&name.as_str()) => Ok(None),
                Value::String(name) => match self.dimension_types.get(name) {
                    Some((found, _)) => dimension_template(found, sea_level).map(|mut found| {
                        if let Ok(parsed) = Identifier::parse(name) {
                            found.dimension_type = parsed;
                        }
                        Some(found)
                    }),
                    None => Err(format!("unknown dimension type {name}")),
                },
                _ => Err("missing dimension type".to_owned()),
            };
            match made {
                Ok(Some(mut template)) => {
                    if kind.is_object()
                        && let Ok(parsed) = Identifier::parse(id)
                    {
                        template.dimension_type = parsed;
                    }
                    let source = match kind {
                        Value::Object(_) => Some(kind),
                        Value::String(name) => {
                            self.dimension_types.get(name).map(|(found, _)| found)
                        }
                        _ => None,
                    };
                    let rules = match source.map(gameplay_rules_of) {
                        Some(Err(reason)) => {
                            issues.push(LoadIssue::new(path, format!("dimension {id}: {reason}")));
                            continue;
                        }
                        Some(Ok(rules)) => rules,
                        None => GameplayRules::default(),
                    };
                    let spawns = dimension_spawns(source, template.has_ceiling);
                    templates.push((id.clone(), template, spawns, rules));
                }
                Ok(None) => {}
                Err(reason) => {
                    issues.push(LoadIssue::new(path, format!("dimension {id}: {reason}")))
                }
            }
        }
        templates
    }

    fn into_installed(self, generators: BTreeMap<String, PackGenerator>) -> Installed {
        let mut installed = Installed {
            generators,
            settings: self.settings.keys().cloned().collect(),
            ..Installed::default()
        };
        self.fill(&mut installed);
        installed.biomes = self.biome_data();
        installed.types = self.type_data(&installed.generators);
        installed.flat_presets = self.flat_preset_settings();
        installed
    }

    fn type_data(
        &self,
        generators: &BTreeMap<String, PackGenerator>,
    ) -> BTreeMap<String, DimensionTypeData> {
        let mut types = BTreeMap::new();
        let mut put = |id: &str, value: &Value| {
            let height = value
                .get("height")
                .and_then(Value::as_i64)
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(0);
            if let Ok(data) = DimensionTypeData::read(value, height) {
                types.insert(id.to_owned(), data);
            }
        };
        for (id, (value, _)) in &self.dimension_types {
            put(id, value);
        }
        for id in generators.keys() {
            if let Some((dimension, _)) = self.dimensions.get(id)
                && let Some(kind @ Value::Object(_)) = dimension.get("type")
            {
                put(id, kind);
            }
        }
        types
    }

    fn flat_preset_settings(&self) -> BTreeMap<String, FlatSettings> {
        self.flat_presets
            .iter()
            .filter_map(|(id, (value, _))| Some((id.clone(), flat_preset_entry(value).ok()?)))
            .collect()
    }

    fn validate_flat_presets(&mut self, issues: &mut Vec<LoadIssue>) {
        let bad: Vec<(String, String)> = self
            .flat_presets
            .iter()
            .filter_map(|(id, (value, _))| flat_preset_entry(value).err().map(|e| (id.clone(), e)))
            .collect();
        for (id, reason) in bad {
            Self::drop_entry(
                &mut self.flat_presets,
                &id,
                issues,
                format!("flat preset {id}: {reason}"),
            );
        }
    }

    fn biome_data(&self) -> BTreeMap<String, BiomeData> {
        self.biomes
            .iter()
            .filter_map(|(id, (value, _))| Some((id.clone(), biome_data::read(value).ok()?)))
            .collect()
    }
}

fn number(value: &Value, key: &str) -> Result<f64, String> {
    value
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("missing number {key}"))
}

pub(crate) fn noise_entry(id: &str, value: &Value) -> Result<Value, String> {
    if value
        .get("normalize")
        .and_then(Value::as_str)
        .unwrap_or("enabled")
        != "enabled"
    {
        return Err(format!("noise {id} uses an unsupported normalization"));
    }
    let modifiers = value
        .get("amplitude_modifiers")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_f64).collect::<Vec<_>>())
        .unwrap_or_default();
    Ok(json!({
        "id": id,
        "base_octave": number(value, "base_octave").map_err(|e| format!("noise {id}: {e}"))? as i64,
        "octave_count": value.get("octave_count").and_then(Value::as_i64).unwrap_or(1),
        "base_amplitude": value.get("base_amplitude").and_then(Value::as_f64).unwrap_or(1.0),
        "amplitude_modifiers": modifiers,
    }))
}

const BIOME_KEPT_KEYS: [&str; 3] = ["downfall", "attributes", "effects"];

fn biome_entry(value: &Value) -> Result<Value, String> {
    let temperature = number(value, "temperature")?;
    let features = value
        .get("features")
        .filter(|features| features.is_array())
        .ok_or("missing features")?;
    biome_data::spawns_of(value.get("attributes"))?;
    let mut entry = json!({
        "temperature": temperature,
        "temperature_modifier": value.get("temperature_modifier").and_then(Value::as_str).unwrap_or("none"),
        "has_precipitation": value.get("has_precipitation").and_then(Value::as_bool).unwrap_or(true),
        "features": features,
        "carvers": value.get("carvers").cloned().unwrap_or_else(|| json!([])),
    });
    for key in BIOME_KEPT_KEYS {
        if let Some(kept) = value.get(key) {
            entry[key] = kept.clone();
        }
    }
    Ok(entry)
}

fn settings_entry(value: &Value) -> Result<Value, String> {
    let noise = value.get("noise").ok_or("missing noise")?;
    for key in ["noise_router", "aquifers"] {
        if value.get(key).is_none() {
            return Err(format!("missing {key}"));
        }
    }
    let mut entry = json!({
        "router": value["noise_router"],
        "aquifers": value["aquifers"],
        "sea_level": number(value, "sea_level")? as i64,
        "min_y": number(noise, "min_y")? as i64,
        "height": number(noise, "height")? as i64,
    });
    if let Some(rule) = value.get("surface_rule") {
        entry["surface_rule"] = rule.clone();
    }
    Ok(entry)
}

enum Setting<'a> {
    Named(&'a str),
    Inline(&'a Value),
    Direct(PackGenerator),
}

fn inline_id(dimension: &str) -> String {
    format!("inline:{dimension}")
}

fn dimension_settings(value: &Value) -> Result<Setting<'_>, String> {
    let generator = value.get("generator").ok_or("missing generator")?;
    let kind = generator.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "minecraft:noise" => noise_generator(value, generator),
        "minecraft:flat" => flat_generator(generator),
        "minecraft:debug" => Ok(Setting::Direct(PackGenerator::Debug)),
        other => Err(format!(
            "generator type {other:?} is not supported, only minecraft:noise, minecraft:flat and minecraft:debug"
        )),
    }
}

fn overworld_settings(generator: &Value) -> Result<Setting<'_>, String> {
    match generator.get("settings") {
        Some(Value::String(name)) => Ok(Setting::Named(name)),
        Some(inline @ Value::Object(_)) => Ok(Setting::Inline(inline)),
        _ => Err("missing noise settings".to_owned()),
    }
}

fn noise_generator<'a>(dimension: &Value, generator: &'a Value) -> Result<Setting<'a>, String> {
    let source = generator
        .get("biome_source")
        .ok_or("missing biome_source")?;
    let source_kind = source.get("type").and_then(Value::as_str).unwrap_or("");
    let preset = source.get("preset").and_then(Value::as_str).unwrap_or("");
    let settings = generator.get("settings").and_then(Value::as_str);
    let dimension_type = dimension.get("type").and_then(Value::as_str);
    match (source_kind, preset) {
        ("minecraft:multi_noise", "minecraft:overworld") => overworld_settings(generator),
        ("minecraft:multi_noise", "minecraft:nether") => paired(
            (settings, "minecraft:nether"),
            (dimension_type, "minecraft:the_nether"),
            "the nether biome source",
        ),
        ("minecraft:the_end", _) => paired(
            (settings, "minecraft:end"),
            (dimension_type, "minecraft:the_end"),
            "the end biome source",
        ),
        ("minecraft:fixed", _) => fixed_biome(source, settings),
        _ => Err(
            "only the multi_noise biome source with the minecraft:overworld or minecraft:nether preset, the_end and fixed are supported"
                .to_owned(),
        ),
    }
}

fn paired<'a>(
    settings: (Option<&str>, &str),
    dimension_type: (Option<&str>, &str),
    source: &str,
) -> Result<Setting<'a>, String> {
    if settings.0 == Some(settings.1) && dimension_type.0 == Some(dimension_type.1) {
        return Ok(Setting::Direct(PackGenerator::Noise(
            "minecraft:overworld".to_owned(),
        )));
    }
    Err(format!(
        "{source} needs the {} noise settings and the {} dimension type",
        settings.1, dimension_type.1
    ))
}

fn fixed_biome<'a>(source: &Value, settings: Option<&str>) -> Result<Setting<'a>, String> {
    if settings != Some("minecraft:overworld") {
        return Err(
            "the fixed biome source needs the minecraft:overworld noise settings".to_owned(),
        );
    }
    let biome = source
        .get("biome")
        .and_then(Value::as_str)
        .ok_or("the fixed biome source is missing its biome")?;
    let wanted = biome.strip_prefix("minecraft:").unwrap_or(biome);
    if !overworld_biomes()
        .iter()
        .any(|name| name.strip_prefix("minecraft:").unwrap_or(name) == wanted)
    {
        return Err(format!("the fixed biome {biome} is not an overworld biome"));
    }
    Ok(Setting::Direct(PackGenerator::SingleBiome(
        biome.to_owned(),
    )))
}

fn flat_preset_entry(value: &Value) -> Result<FlatSettings, String> {
    let settings = value.get("settings").ok_or("missing settings")?;
    if !settings.is_object() {
        return Err("settings is not an object".to_owned());
    }
    let parsed = serde_json::from_value::<FlatSettings>(settings.clone())
        .map_err(|error| format!("flat settings: {error}"))?;
    FlatGenerator::new(&parsed, 0).map_err(|error| error.to_string())?;
    Ok(parsed)
}

fn flat_generator(generator: &Value) -> Result<Setting<'_>, String> {
    let raw = generator
        .get("settings")
        .filter(|settings| settings.is_object())
        .ok_or("missing flat settings")?;
    let settings = serde_json::from_value::<FlatSettings>(raw.clone())
        .map_err(|error| format!("flat settings: {error}"))?;
    FlatGenerator::new(&settings, 0).map_err(|error| error.to_string())?;
    Ok(Setting::Direct(PackGenerator::Flat(settings)))
}

fn resolve_material(
    node: &Value,
    rules: &Table,
    conditions: &Table,
    veins: &mut Vec<Value>,
) -> Result<Value, String> {
    resolve_node(node, rules, conditions, veins, 0)
}

fn resolve_reference(
    name: &str,
    rules: &Table,
    conditions: &Table,
    veins: &mut Vec<Value>,
    depth: usize,
) -> Result<Value, String> {
    if depth > MATERIAL_DEPTH {
        return Err(format!("{name} is referenced too deeply, it loops"));
    }
    if let Some((found, _)) = conditions.get(name) {
        return resolve_node(found, rules, conditions, veins, depth + 1);
    }
    if let Some((found, _)) = rules.get(name) {
        return resolve_node(found, rules, conditions, veins, depth + 1);
    }
    if let Some((_, key)) = VANILLA_RULES.iter().find(|(known, _)| *known == name) {
        return datapack::embedded()["surface_rule"]
            .get(*key)
            .cloned()
            .ok_or_else(|| format!("{name} is missing from the compiled rules"));
    }
    if let Some((_, ore)) = VANILLA_VEINS.iter().find(|(known, _)| *known == name) {
        let normal = datapack::embedded();
        let vein = normal["terrain"]["variants"]["normal"]["ore_veins"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|vein| vein["ore_block"] == *ore)
            .cloned()
            .ok_or_else(|| format!("{name} is missing from the compiled rules"))?;
        veins.push(vein);
        return Ok(vein_placeholder());
    }
    Err(format!("unknown material rule or condition {name}"))
}

fn vein_placeholder() -> Value {
    json!({"type": "minecraft:ore_vein"})
}

fn is_vein(node: &Value) -> bool {
    node == &vein_placeholder()
}

fn resolve_node(
    node: &Value,
    rules: &Table,
    conditions: &Table,
    veins: &mut Vec<Value>,
    depth: usize,
) -> Result<Value, String> {
    match node {
        Value::String(name) => resolve_reference(name, rules, conditions, veins, depth),
        Value::Array(items) => items
            .iter()
            .map(|item| resolve_node(item, rules, conditions, veins, depth))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Value::Object(map) => {
            if map.get("type").and_then(Value::as_str) == Some("minecraft:ore_vein") {
                veins.push(node.clone());
                return Ok(vein_placeholder());
            }
            let mut result = Map::new();
            for (key, value) in map {
                let resolved = match key.as_str() {
                    "sequence" | "if_true" | "then_run" | "rule" | "invert" | "condition" => {
                        resolve_node(value, rules, conditions, veins, depth)?
                    }
                    _ => value.clone(),
                };
                result.insert(key.clone(), resolved);
            }
            if let Some(Value::Array(items)) = result.get_mut("sequence") {
                items.retain(|item| !is_vein(item));
            }
            Ok(Value::Object(result))
        }
        other => Ok(other.clone()),
    }
}

fn dimension_spawns(source: Option<&Value>, has_ceiling: bool) -> DimensionSpawns {
    let light = source.and_then(|value| value.get("monster_spawn_light_level"));
    let count = |value: &Value, key: &str| value.get(key).and_then(Value::as_i64).map(|n| n as i32);
    let monster_spawn_light = match light {
        Some(Value::Number(number)) => SpawnCount::Constant(number.as_i64().unwrap_or(0) as i32),
        Some(object @ Value::Object(_)) => match (
            count(object, "min_inclusive"),
            count(object, "max_inclusive"),
            count(object, "value"),
        ) {
            (Some(min), Some(max), _) => SpawnCount::Uniform { min, max },
            (_, _, Some(value)) => SpawnCount::Constant(value),
            _ => SpawnCount::Uniform { min: 0, max: 7 },
        },
        _ => SpawnCount::Uniform { min: 0, max: 7 },
    };
    DimensionSpawns {
        monster_spawn_light,
        monster_spawn_block_light_limit: source
            .and_then(|value| count(value, "monster_spawn_block_light_limit"))
            .unwrap_or(0),
        ambient_light: source
            .and_then(|value| value.get("ambient_light"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32,
        has_ceiling,
    }
}

fn flag(value: &Value, key: &str, default: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn rule_of(value: &Value, key: &str) -> Result<Rule, String> {
    match value.get(key).and_then(Value::as_str) {
        Some("always") => Ok(Rule::Always),
        Some("when_dark") => Ok(Rule::WhenDark),
        Some("never") => Ok(Rule::Never),
        Some(other) => Err(format!("{key} {other} is not always, when_dark or never")),
        None => Err(format!("bed rule is missing {key}")),
    }
}

fn known_clock(type_json: &Value, clocks: &[String]) -> Result<(), String> {
    match type_json.get("default_clock").and_then(Value::as_str) {
        Some(clock) if !clocks.iter().any(|known| known == clock) => {
            Err(format!("default_clock {clock} is not a world clock"))
        }
        _ => Ok(()),
    }
}

fn bool_of(value: &Value, key: &str, default: bool) -> Result<bool, String> {
    match value.get(key) {
        None => Ok(default),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(format!("{key} is not a boolean")),
    }
}

fn bed_rule_of(value: &Value, name: &str) -> Result<BedRule, String> {
    if !value.is_object() {
        return Err(format!("{name} is not an object"));
    }
    let error_message = value
        .get("error_message")
        .and_then(|message| message.get("translate"))
        .and_then(Value::as_str)
        .map(|key| &*Box::leak(key.to_owned().into_boxed_str()));
    Ok(BedRule {
        can_sleep: rule_of(value, "can_sleep").map_err(|e| format!("{name}: {e}"))?,
        can_set_spawn: rule_of(value, "can_set_spawn").map_err(|e| format!("{name}: {e}"))?,
        destroy_on_use: bool_of(value, "destroy_on_use", false)?,
        destroy_on_leave: bool_of(value, "destroy_on_leave", false)?,
        error_message,
    })
}

fn gameplay_rules_of(type_json: &Value) -> Result<GameplayRules, String> {
    let mut rules = GameplayRules::default();
    let Some(attributes) = type_json.get("attributes") else {
        return Ok(rules);
    };
    rules.fast_lava = bool_of(attributes, "minecraft:gameplay/fast_lava", false)?;
    rules.water_evaporates = bool_of(attributes, "minecraft:gameplay/water_evaporates", false)?;
    rules.respawn_anchor_works =
        bool_of(attributes, "minecraft:gameplay/respawn_anchor_works", false)?;
    rules.can_start_raid = bool_of(attributes, "minecraft:gameplay/can_start_raid", true)?;
    if let Some(bed) = attributes.get("minecraft:gameplay/bed_rule") {
        rules.bed_rule = bed_rule_of(bed, "bed_rule")?;
    }
    if let Some(bed) = attributes.get("minecraft:gameplay/straw_bed_rule") {
        rules.straw_bed_rule = bed_rule_of(bed, "straw_bed_rule")?;
    }
    Ok(rules)
}

fn register_rules(template: &Dimension, rules: GameplayRules) {
    if !VANILLA_TYPES.contains(&template.dimension_type.as_str()) {
        register_gameplay_rules(&template.dimension_type, rules);
    }
}

fn coordinate_scale_of(value: &Value) -> Result<CoordinateScale, String> {
    match value.get("coordinate_scale") {
        None => Ok(CoordinateScale::ONE),
        Some(raw) => raw
            .as_f64()
            .and_then(CoordinateScale::new)
            .ok_or_else(|| format!("coordinate_scale {raw} is not a positive number")),
    }
}

fn dimension_template(value: &Value, sea_level: i32) -> Result<Dimension, String> {
    let int = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_i64)
            .and_then(|number| i32::try_from(number).ok())
            .ok_or_else(|| format!("missing integer {key}"))
    };
    let (min_y, height) = (int("min_y")?, int("height")?);
    DimensionTypeData::read(value, height)?;
    let height = u32::try_from(height).map_err(|_| format!("height {height} is negative"))?;
    let world_height = WorldHeight::new(min_y, height).map_err(|error| error.to_string())?;
    let piglins_zombify = value
        .get("attributes")
        .is_none_or(|attributes| flag(attributes, "minecraft:gameplay/piglins_zombify", true));
    let mut dimension = Dimension::overworld();
    dimension.height = world_height;
    dimension.has_skylight = flag(value, "has_skylight", false);
    dimension.has_ceiling = flag(value, "has_ceiling", false);
    dimension.has_fixed_time = flag(value, "has_fixed_time", false);
    dimension.piglins_zombify = piglins_zombify;
    dimension.sea_level = sea_level;
    dimension.coordinate_scale = coordinate_scale_of(value)?;
    Ok(dimension)
}

impl Overlay {
    pub(crate) fn load(roots: &[PathBuf], issues: &mut Vec<LoadIssue>) -> Self {
        let mut overlay = Self::read(roots, issues);
        overlay.lift_inline_settings();
        overlay.validate_flat_presets(issues);
        overlay.validate_timelines(issues);
        overlay.validate_dimension_types(issues);
        overlay.validate_noises(issues);
        overlay.validate_carvers(issues);
        overlay.validate_biomes(issues);
        overlay.validate_functions(issues);
        overlay.validate_settings(issues);
        overlay.validate_carver_lists(issues);
        overlay.report_unsupported_features(issues);
        overlay
    }
}

pub(crate) fn install(roots: &[PathBuf]) -> Vec<LoadIssue> {
    let mut issues = Vec::new();
    if datapack::loaded() {
        issues.push(LoadIssue::new(
            Path::new("datapacks"),
            "worldgen data was already in use, datapack worldgen overrides were not applied",
        ));
        return issues;
    }
    let overlay = Overlay::load(roots, &mut issues);
    if !overlay.world_clocks.is_empty() || !overlay.timelines.is_empty() {
        world_clock::install(overlay.clock_spec().build());
    }
    let generators = overlay.generators(&mut issues);
    for (id, template, spawns, rules) in overlay.templates(&generators, &mut issues) {
        if let Ok(parsed) = Identifier::parse(&id) {
            register_rules(&template, rules);
            if !VANILLA_DIMENSIONS.contains(&template.dimension_type.as_str()) {
                register_dimension_spawns(&template.dimension_type, spawns);
            }
            register_dimension_template(&parsed, template);
        }
    }
    let installed = overlay.into_installed(generators);
    publish(&installed);
    if INSTALLED.set(installed).is_err() {
        issues.push(LoadIssue::new(
            Path::new("datapacks"),
            "worldgen datapack data is already installed",
        ));
    }
    issues
}

fn publish(installed: &Installed) {
    for (id, data) in &installed.biomes {
        if let Some(biome) = rspigot_data::registries::biome_id(id) {
            rspigot_domain::spawn::register_biome_spawns(biome, data.spawns);
        }
    }
    for (id, data) in &installed.types {
        rspigot_domain::dimension_type_info::register(id, data.published());
    }
}

pub(crate) fn install_from(dir: &Path) -> Vec<LoadIssue> {
    let roots = install_roots(dir);
    if roots.is_empty() {
        return Vec::new();
    }
    install(&roots)
}

#[cfg(test)]
mod data_tests;
#[cfg(test)]
mod tests;
