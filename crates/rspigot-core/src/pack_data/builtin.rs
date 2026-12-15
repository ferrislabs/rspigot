use std::sync::OnceLock;

use rspigot_domain::Identifier;

use super::builtin_files::TRADE_REBALANCE;
use super::registry_overlay::{RUNTIME_DIRECTORIES, SYNCED_DIRECTORIES};
use super::tag_directories;
use crate::functions::{BUILT_IN_PACKS, built_in_contents_name};
use crate::ports::{PackContents, PackExtras, PackFile, PackRegistryFile, PackTag};

const NAMESPACE: &str = "minecraft";
const LOOT_TABLE_DIR: &str = "loot_table";
const TAGS_DIR: &str = "tags";

type Files = &'static [(&'static str, &'static str)];

fn files_of(id: &str) -> Files {
    match id {
        "trade_rebalance" => TRADE_REBALANCE,
        _ => &[],
    }
}

fn file_of(rest: &str, text: &str) -> Option<PackFile> {
    let id = Identifier::parse(&format!("{NAMESPACE}:{rest}")).ok()?;
    Some(PackFile {
        id,
        text: text.to_owned(),
    })
}

fn under<'a>(path: &'a str, directory: &str) -> Option<&'a str> {
    path.strip_prefix(directory)?.strip_prefix('/')
}

fn build(id: &str) -> (PackContents, PackExtras) {
    let name = built_in_contents_name(id);
    let mut contents = PackContents {
        name: name.clone(),
        ..PackContents::default()
    };
    let mut extras = PackExtras {
        name,
        ..PackExtras::default()
    };
    let directories: Vec<&str> = tag_directories().collect();
    for (path, text) in files_of(id) {
        if let Some(rest) = under(path, LOOT_TABLE_DIR) {
            contents.loot_tables.extend(file_of(rest, text));
            continue;
        }
        if let Some(rest) = under(path, TAGS_DIR) {
            let runtime = RUNTIME_DIRECTORIES
                .iter()
                .find(|directory| under(path, directory).is_some());
            if let Some(directory) = runtime {
                let inner = under(path, directory).unwrap_or(rest);
                extras
                    .registries
                    .extend(file_of(inner, text).map(|file| PackRegistryFile {
                        registry: (*directory).to_owned(),
                        file,
                    }));
                continue;
            }
            let registry = directories
                .iter()
                .filter(|directory| under(rest, directory).is_some())
                .max_by_key(|directory| directory.len());
            if let Some(registry) = registry {
                let inner = under(rest, registry).unwrap_or(rest);
                contents
                    .tags
                    .extend(file_of(inner, text).map(|file| PackTag {
                        registry: (*registry).to_owned(),
                        file,
                    }));
            }
            continue;
        }
        let registry = SYNCED_DIRECTORIES
            .iter()
            .chain(RUNTIME_DIRECTORIES)
            .find(|directory| under(path, directory).is_some());
        if let Some(registry) = registry {
            let inner = under(path, registry).unwrap_or(path);
            extras
                .registries
                .extend(file_of(inner, text).map(|file| PackRegistryFile {
                    registry: (*registry).to_owned(),
                    file,
                }));
        }
    }
    (contents, extras)
}

fn all() -> &'static [(PackContents, PackExtras)] {
    static BUILT: OnceLock<Vec<(PackContents, PackExtras)>> = OnceLock::new();
    BUILT.get_or_init(|| BUILT_IN_PACKS.iter().map(|pack| build(pack.id)).collect())
}

pub fn built_in_contents() -> Vec<PackContents> {
    all().iter().map(|(contents, _)| contents.clone()).collect()
}

pub fn built_in_extras() -> Vec<PackExtras> {
    all().iter().map(|(_, extras)| extras.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trade_rebalance_splits_into_tables_tags_and_trade_registries() {
        let (contents, extras) = build("trade_rebalance");
        assert_eq!(contents.loot_tables.len(), 5);
        assert_eq!(contents.tags.len(), 7);
        assert!(
            contents
                .tags
                .iter()
                .all(|tag| tag.registry == "enchantment")
        );
        let count = |registry: &str| {
            extras
                .registries
                .iter()
                .filter(|entry| entry.registry == registry)
                .count()
        };
        assert_eq!(count("tags/villager_trade"), 10);
        assert_eq!(count("villager_trade"), 81);
    }

    #[test]
    fn the_embedded_trade_rebalance_files_are_those_of_the_jar() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../re/server/data/minecraft/datapacks/trade_rebalance/data/minecraft");
        if !base.is_dir() {
            return;
        }
        let mut seen = 0;
        let mut pending = vec![base.clone()];
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(&directory).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                let name = path.strip_prefix(&base).unwrap().with_extension("");
                let name = name.to_string_lossy();
                let embedded = TRADE_REBALANCE
                    .iter()
                    .find(|(known, _)| *known == name)
                    .map(|(_, text)| *text);
                let shipped = std::fs::read_to_string(&path).ok();
                assert_eq!(embedded, shipped.as_deref(), "{name}");
                seen += 1;
            }
        }
        assert_eq!(seen, TRADE_REBALANCE.len());
    }

    #[test]
    fn the_packs_without_data_are_empty() {
        let (contents, extras) = build("minecart_improvements");
        assert!(contents.loot_tables.is_empty() && contents.tags.is_empty());
        assert!(extras.registries.is_empty());
    }
}
