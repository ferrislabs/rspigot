use std::collections::{BTreeMap, BTreeSet};

use rspigot_data::registries;
use rspigot_data::tags::{TagOverlay, static_tag};

use super::registry_overlay::RegistryOverlay;
use crate::functions::{Reference, TagEntry, TagFile};
use crate::ports::PackContents;

const STRUCTURE_REGISTRY: &str = "minecraft:worldgen/structure";
const WORLD_PRESET_REGISTRY: &str = "minecraft:worldgen/world_preset";
const FEATURE_REGISTRY: &str = "minecraft:worldgen/feature";
const OPEN_REGISTRIES: [&str; 3] = [STRUCTURE_REGISTRY, WORLD_PRESET_REGISTRY, FEATURE_REGISTRY];
const WORLD_PRESETS: [&str; 6] = [
    "minecraft:normal",
    "minecraft:flat",
    "minecraft:large_biomes",
    "minecraft:amplified",
    "minecraft:single_biome_surface",
    "minecraft:debug_all_block_states",
];

pub fn tag_directories() -> impl Iterator<Item = &'static str> {
    let mut seen = BTreeSet::new();
    registries::static_registry_ids()
        .chain(registries::SYNCED.iter().map(|registry| registry.id))
        .chain(OPEN_REGISTRIES)
        .filter_map(|id| id.strip_prefix("minecraft:"))
        .filter(|id| seen.insert(*id))
        .collect::<Vec<_>>()
        .into_iter()
}

fn known_registry(registry: &str) -> bool {
    registries::static_entries(registry).is_some()
        || registries::synced_entries(registry).is_some()
        || OPEN_REGISTRIES.contains(&registry)
}

fn open_index(registry: &str, id: &str, definitions: &Definitions) -> Option<u32> {
    let position = match registry {
        STRUCTURE_REGISTRY => crate::structure_ids::STRUCTURES
            .iter()
            .position(|known| *known == id),
        WORLD_PRESET_REGISTRY => WORLD_PRESETS.iter().position(|known| *known == id),
        FEATURE_REGISTRY => {
            let mut names = BTreeSet::new();
            for definition in definitions.values() {
                for entry in &definition.entries {
                    if let Reference::Function(name) = &entry.reference {
                        names.insert(name.to_string());
                    }
                }
            }
            names.iter().position(|known| known == id)
        }
        _ => None,
    };
    position.and_then(|index| u32::try_from(index).ok())
}

fn nested_static(registry: &str, name: &str) -> Option<Vec<u32>> {
    if let Some(ids) = static_tag(registry, name) {
        return Some(ids.to_vec());
    }
    if registry != STRUCTURE_REGISTRY {
        return None;
    }
    let mut names = Vec::new();
    crate::locate::expand_structure_tag(name, 0, &mut names);
    if names.is_empty() {
        return None;
    }
    Some(
        names
            .iter()
            .filter_map(|member| open_index(registry, member, &Definitions::new()))
            .collect(),
    )
}

fn entry_index(
    registry: &str,
    id: &str,
    overlay: Option<&RegistryOverlay>,
    definitions: &Definitions,
) -> Option<u32> {
    if let Some(index) = open_index(registry, id, definitions) {
        return Some(index);
    }
    if let Some(index) = registries::static_index(registry, id) {
        return Some(index);
    }
    let vanilla = registries::synced_entries(registry)?;
    if let Some(index) = registries::synced_index(registry, id) {
        return Some(index);
    }
    let added = overlay?
        .entries(registry)
        .iter()
        .filter(|entry| !vanilla.contains(&entry.id.as_str()));
    let position = added
        .map(|entry| entry.id.as_str())
        .position(|name| name == id)?;
    u32::try_from(vanilla.len() + position).ok()
}

#[derive(Debug, Default)]
struct Definition {
    replaced: bool,
    entries: Vec<TagEntry>,
}

type Definitions = BTreeMap<String, Definition>;

#[derive(Debug, Default)]
pub struct TagSources(BTreeMap<String, Definitions>);

impl TagSources {
    pub fn parse(packs: &[&PackContents]) -> Self {
        let mut by_registry: BTreeMap<String, Definitions> = BTreeMap::new();
        for pack in packs {
            for tag in &pack.tags {
                let registry = format!("minecraft:{}", tag.registry);
                if !known_registry(&registry) {
                    tracing::warn!(
                        "Skipping tag {} of unknown registry {} in pack {}",
                        tag.file.id,
                        tag.registry,
                        pack.name
                    );
                    continue;
                }
                match TagFile::parse(&tag.file.text) {
                    Ok(file) => {
                        let definition = by_registry
                            .entry(registry)
                            .or_default()
                            .entry(tag.file.id.to_string())
                            .or_default();
                        if file.replace {
                            definition.replaced = true;
                            definition.entries.clear();
                        }
                        definition.entries.extend(file.entries);
                    }
                    Err(error) => tracing::warn!(
                        "Failed to load tag {} ({}) from pack {}: {error}",
                        tag.file.id,
                        tag.registry,
                        pack.name
                    ),
                }
            }
        }
        Self(by_registry)
    }

    pub fn resolve(&self, overlay: Option<&RegistryOverlay>) -> TagOverlay {
        let mut resolved = TagOverlay::default();
        for (registry, definitions) in &self.0 {
            for name in definitions.keys() {
                let mut stack = vec![name.clone()];
                match resolve(registry, name, definitions, overlay, &mut stack) {
                    Ok(ids) => {
                        let ids: Vec<u32> = ids.into_iter().collect();
                        resolved.insert(registry, name, Vec::leak(ids));
                    }
                    Err(missing) => tracing::warn!(
                        "Couldn't load tag {name} of {registry} as it is missing following references: {missing}"
                    ),
                }
            }
        }
        resolved
    }
}

fn resolve(
    registry: &str,
    name: &str,
    definitions: &Definitions,
    overlay: Option<&RegistryOverlay>,
    stack: &mut Vec<String>,
) -> Result<BTreeSet<u32>, String> {
    let Some(definition) = definitions.get(name) else {
        return nested_static(registry, name)
            .map(|ids| ids.into_iter().collect())
            .ok_or_else(|| format!("#{name}"));
    };
    let mut ids: BTreeSet<u32> = if definition.replaced {
        BTreeSet::new()
    } else {
        nested_static(registry, name)
            .map(|ids| ids.into_iter().collect())
            .unwrap_or_default()
    };
    let mut missing = Vec::new();
    for entry in &definition.entries {
        match &entry.reference {
            Reference::Function(id) => {
                match entry_index(registry, id.as_str(), overlay, definitions) {
                    Some(index) => {
                        ids.insert(index);
                    }
                    None if entry.required => missing.push(id.to_string()),
                    None => {}
                }
            }
            Reference::Tag(nested) => {
                let nested = nested.to_string();
                let known =
                    definitions.contains_key(&nested) || nested_static(registry, &nested).is_some();
                let resolved = if stack.contains(&nested) || !known {
                    Err(format!("#{nested}"))
                } else {
                    stack.push(nested.clone());
                    let resolved = resolve(registry, &nested, definitions, overlay, stack);
                    stack.pop();
                    resolved.map_err(|_| format!("#{nested}"))
                };
                match resolved {
                    Ok(found) => ids.extend(found),
                    Err(text) if entry.required => missing.push(text),
                    Err(_) => {}
                }
            }
        }
    }
    if missing.is_empty() {
        Ok(ids)
    } else {
        Err(missing.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_data::registry_overlay::OverlayEntry;
    use crate::ports::{PackFile, PackTag};

    fn overlay_with(registry: &str, ids: &[&str]) -> RegistryOverlay {
        let mut overlay = RegistryOverlay::default();
        for id in ids {
            overlay.insert(
                registry,
                OverlayEntry {
                    id: (*id).to_owned(),
                    json: "{}".to_owned(),
                    data: None,
                },
            );
        }
        overlay
    }

    fn pack(tags: &[(&str, &str, &str)]) -> PackContents {
        PackContents {
            tags: tags
                .iter()
                .map(|(registry, id, text)| PackTag {
                    registry: (*registry).to_owned(),
                    file: PackFile {
                        id: rspigot_domain::Identifier::parse(id).unwrap(),
                        text: (*text).to_owned(),
                    },
                })
                .collect(),
            ..PackContents::default()
        }
    }

    #[test]
    fn entry_index_uses_the_static_index_for_static_registries() {
        assert_eq!(
            entry_index(
                "minecraft:block",
                "minecraft:stone",
                None,
                &Definitions::new()
            ),
            registries::static_index("minecraft:block", "minecraft:stone")
        );
        assert_eq!(
            entry_index("minecraft:block", "ns:nope", None, &Definitions::new()),
            None
        );
    }

    #[test]
    fn entry_index_uses_the_synced_position_for_vanilla_entries() {
        let entries = registries::synced_entries("minecraft:damage_type").unwrap();
        assert_eq!(
            entry_index(
                "minecraft:damage_type",
                "minecraft:fall",
                None,
                &Definitions::new()
            ),
            registries::synced_index("minecraft:damage_type", "minecraft:fall")
        );
        assert!(entries.len() > 1);
    }

    #[test]
    fn entry_index_appends_overlay_entries_absent_from_vanilla_in_overlay_order() {
        let vanilla = registries::synced_entries("minecraft:banner_pattern").unwrap();
        let overlay = overlay_with(
            "minecraft:banner_pattern",
            &["ns:a", "minecraft:creeper", "ns:b"],
        );
        let base = u32::try_from(vanilla.len()).unwrap();
        assert_eq!(
            entry_index(
                "minecraft:banner_pattern",
                "ns:a",
                Some(&overlay),
                &Definitions::new()
            ),
            Some(base)
        );
        assert_eq!(
            entry_index(
                "minecraft:banner_pattern",
                "ns:b",
                Some(&overlay),
                &Definitions::new()
            ),
            Some(base + 1)
        );
        assert_eq!(
            entry_index(
                "minecraft:banner_pattern",
                "ns:a",
                None,
                &Definitions::new()
            ),
            None
        );
    }

    #[test]
    fn resolve_without_overlay_drops_tags_naming_unknown_synced_entries() {
        let sources = TagSources::parse(&[&pack(&[(
            "banner_pattern",
            "ns:t",
            r#"{"values":["ns:p"]}"#,
        )])]);
        assert!(
            sources
                .resolve(None)
                .get("minecraft:banner_pattern", "ns:t")
                .is_none()
        );
        let overlay = overlay_with("minecraft:banner_pattern", &["ns:p"]);
        let resolved = sources.resolve(Some(&overlay));
        let ids = resolved.get("minecraft:banner_pattern", "ns:t").unwrap();
        assert_eq!(
            ids,
            [u32::try_from(
                registries::synced_entries("minecraft:banner_pattern")
                    .unwrap()
                    .len()
            )
            .unwrap()]
        );
    }

    #[test]
    fn nested_tags_resolve_for_synced_registries() {
        let sources = TagSources::parse(&[&pack(&[
            (
                "damage_type",
                "ns:inner",
                r#"{"values":["minecraft:fall"]}"#,
            ),
            ("damage_type", "ns:outer", r##"{"values":["#ns:inner"]}"##),
        ])]);
        let resolved = sources.resolve(None);
        assert_eq!(
            resolved.get("minecraft:damage_type", "ns:outer"),
            resolved.get("minecraft:damage_type", "ns:inner")
        );
        assert!(resolved.get("minecraft:damage_type", "ns:outer").is_some());
    }

    #[test]
    fn tags_of_registries_rspigot_does_not_know_are_skipped() {
        let sources =
            TagSources::parse(&[&pack(&[("worldgen/surprise", "ns:t", r#"{"values":[]}"#)])]);
        assert!(sources.resolve(None).is_empty());
    }

    #[test]
    fn structure_tags_resolve_names_and_vanilla_structure_tags() {
        let sources = TagSources::parse(&[&pack(&[(
            "worldgen/structure",
            "ns:ruins",
            r##"{"values":["minecraft:igloo","#minecraft:village"]}"##,
        )])]);
        let resolved = sources.resolve(None);
        let ids = resolved.get(STRUCTURE_REGISTRY, "ns:ruins").unwrap();
        let names: Vec<&str> = ids
            .iter()
            .map(|id| crate::structure_ids::STRUCTURES[*id as usize])
            .collect();
        assert!(names.contains(&"minecraft:igloo"));
        assert!(names.contains(&"minecraft:village_plains"));
    }

    #[test]
    fn world_preset_tags_resolve_vanilla_presets_and_drop_unknown_ones() {
        let sources = TagSources::parse(&[&pack(&[
            (
                "worldgen/world_preset",
                "ns:own",
                r#"{"values":["minecraft:flat","minecraft:amplified"]}"#,
            ),
            (
                "worldgen/world_preset",
                "ns:bad",
                r#"{"values":["minecraft:nope"]}"#,
            ),
        ])]);
        let resolved = sources.resolve(None);
        assert_eq!(
            resolved.get(WORLD_PRESET_REGISTRY, "ns:own").unwrap(),
            [1, 3]
        );
        assert!(resolved.get(WORLD_PRESET_REGISTRY, "ns:bad").is_none());
    }

    #[test]
    fn feature_tags_load_with_the_names_they_list() {
        let sources = TagSources::parse(&[&pack(&[(
            "worldgen/feature",
            "ns:flowers",
            r#"{"values":["ns:rose","ns:tulip"]}"#,
        )])]);
        let resolved = sources.resolve(None);
        assert_eq!(
            resolved.get(FEATURE_REGISTRY, "ns:flowers").unwrap().len(),
            2
        );
    }

    #[test]
    fn the_open_registries_are_tag_directories() {
        let directories: Vec<&str> = tag_directories().collect();
        for wanted in [
            "worldgen/structure",
            "worldgen/world_preset",
            "worldgen/feature",
        ] {
            assert!(directories.contains(&wanted), "{wanted}");
        }
    }
}
