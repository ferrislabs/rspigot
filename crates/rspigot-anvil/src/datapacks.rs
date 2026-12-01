use std::path::{Path, PathBuf};

use rspigot_core::ports::{DatapackError, DatapackSource, PackContents, PackExtras};

pub(crate) use crate::pack_meta::parse_meta;
use crate::zip_packs::{from_folder, read_zip};

const MCMETA: &str = "pack.mcmeta";

#[derive(Debug, Clone)]
pub struct DirectoryDatapacks {
    root: PathBuf,
}

impl DirectoryDatapacks {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl DatapackSource for DirectoryDatapacks {
    fn read_packs(&self) -> Result<Vec<PackContents>, DatapackError> {
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut folders: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    tracing::warn!(
                        "Skipping an unreadable entry in {}: {error}",
                        self.root.display()
                    );
                    continue;
                }
            };
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !(path.is_dir() || is_zip(&path)) {
                continue;
            }
            folders.push((name, path));
        }
        folders.sort_by(|a, b| a.0.cmp(&b.0));
        let mut packs = Vec::new();
        for (name, path) in folders {
            let pack = if path.is_dir() {
                from_folder(name, &path).and_then(|pack| pack.contents(parse_meta))
            } else {
                read_zip(name, &path).and_then(|pack| pack.contents(parse_meta))
            };
            packs.extend(pack);
        }
        Ok(packs)
    }

    fn read_extras(&self) -> Result<Vec<PackExtras>, DatapackError> {
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut extras = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                if path.join(MCMETA).is_file() {
                    extras.extend(from_folder(name, &path).map(|pack| pack.extras()));
                }
            } else if is_zip(&path) {
                extras.extend(read_zip(name, &path).map(|pack| pack.extras()));
            }
        }
        extras.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(extras)
    }

    fn create_pack(&self, name: &str, meta: &str) -> Result<bool, DatapackError> {
        let folder = self.root.join(name);
        if folder.exists() {
            return Ok(false);
        }
        std::fs::create_dir_all(&self.root)?;
        std::fs::create_dir(&folder)?;
        std::fs::create_dir(folder.join("data"))?;
        std::fs::write(folder.join(MCMETA), meta)?;
        Ok(true)
    }
}

fn is_zip(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use rspigot_core::functions::FunctionLibrary;
    use rspigot_domain::Identifier;

    use super::*;
    use crate::testutil::TempDir;

    fn write(root: &Path, relative: &str, contents: &[u8]) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn meta(root: &Path, pack: &str) {
        write(
            root,
            &format!("{pack}/pack.mcmeta"),
            br#"{"pack":{"description":"Pack","min_format":[94,1],"max_format":[95,0]}}"#,
        );
    }

    #[test]
    fn create_pack_writes_a_folder_once() {
        let dir = TempDir::new("create-pack");
        let source = DirectoryDatapacks::new(dir.path());
        assert!(source.create_pack("mine", r#"{"pack":{}}"#).unwrap());
        assert!(!source.create_pack("mine", "{}").unwrap());
        assert!(dir.path().join("mine/pack.mcmeta").is_file());
        assert!(dir.path().join("mine/data").is_dir());
    }

    #[derive(Default, Clone)]
    struct Warnings(Arc<Mutex<Vec<String>>>);

    impl tracing::Subscriber for Warnings {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= tracing::Level::WARN
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            struct Message(String);
            impl tracing::field::Visit for Message {
                fn record_debug(
                    &mut self,
                    field: &tracing::field::Field,
                    value: &dyn std::fmt::Debug,
                ) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            let mut message = Message(String::new());
            event.record(&mut message);
            self.0.lock().unwrap().push(message.0);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    #[test]
    fn a_missing_folder_has_no_packs() {
        let dir = TempDir::new("packs-none");
        let source = DirectoryDatapacks::new(dir.path().join("datapacks"));
        assert!(source.read_packs().unwrap().is_empty());
    }

    #[test]
    fn packs_come_alphabetically_and_a_later_pack_overrides_a_function() {
        let dir = TempDir::new("packs-two");
        let root = dir.path();
        meta(root, "b-second");
        meta(root, "a-first");
        write(
            root,
            "a-first/data/t/function/shared.mcfunction",
            b"say first",
        );
        write(root, "a-first/data/t/function/only_a.mcfunction", b"say a");
        write(
            root,
            "a-first/data/t/function/deep/nested.mcfunction",
            b"say nested",
        );
        write(
            root,
            "a-first/data/t/tags/function/group.json",
            br#"{"values":["t:shared"]}"#,
        );
        write(
            root,
            "b-second/data/t/function/shared.mcfunction",
            b"say second",
        );
        write(
            root,
            "b-second/data/minecraft/tags/function/load.json",
            br#"{"values":["t:shared"]}"#,
        );
        write(root, "notes.txt", b"ignored");
        let packs = DirectoryDatapacks::new(root).read_packs().unwrap();
        let names: Vec<&str> = packs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["a-first", "b-second"]);
        assert_eq!(packs[0].meta.description, "Pack");
        assert_eq!(packs[0].meta.min_format, Some(94));
        let ids: Vec<String> = packs[0]
            .functions
            .iter()
            .map(|f| f.id.to_string())
            .collect();
        assert_eq!(ids, ["t:deep/nested", "t:only_a", "t:shared"]);
        assert_eq!(packs[0].function_tags[0].id.to_string(), "t:group");
        let library = FunctionLibrary::build(&packs);
        let shared = library
            .function(&Identifier::parse("t:shared").unwrap())
            .unwrap();
        assert_eq!(shared.commands(None).unwrap(), ["say second"]);
        assert!(
            library
                .function(&Identifier::parse("t:only_a").unwrap())
                .is_some()
        );
        assert_eq!(
            library
                .tag(&Identifier::parse("minecraft:load").unwrap())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn an_unreadable_file_logs_a_warning_and_loading_goes_on() {
        let dir = TempDir::new("packs-bad");
        let root = dir.path();
        meta(root, "a");
        write(root, "a/data/t/function/good.mcfunction", b"say ok");
        write(
            root,
            "a/data/t/function/binary.mcfunction",
            &[0xff, 0xfe, 0x00],
        );
        write(root, "a/data/t/function/Upper.mcfunction", b"say bad name");
        write(root, "broken/pack.mcmeta", b"{not json");
        write(root, "bare/data/t/function/x.mcfunction", b"say x");
        let warnings = Warnings::default();
        let packs = tracing::subscriber::with_default(warnings.clone(), || {
            DirectoryDatapacks::new(root).read_packs().unwrap()
        });
        assert_eq!(packs.len(), 1);
        let ids: Vec<String> = packs[0]
            .functions
            .iter()
            .map(|f| f.id.to_string())
            .collect();
        assert_eq!(ids, ["t:good"]);
        let logged = warnings.0.lock().unwrap().join("\n");
        assert!(logged.contains("binary.mcfunction"), "{logged}");
        assert!(logged.contains("Upper.mcfunction"), "{logged}");
        assert!(logged.contains("broken"), "{logged}");
        assert!(logged.contains("bare"), "{logged}");
    }

    #[test]
    fn predicates_loot_tables_and_registry_tags_are_read_with_their_registry() {
        let dir = TempDir::new("packs-data");
        let root = dir.path();
        meta(root, "a");
        write(root, "a/data/t/predicate/deep/p.json", b"{}");
        write(root, "a/data/t/loot_table/blocks/stone.json", b"{}");
        write(root, "a/data/t/item_modifier/deep/m.json", b"[]");
        write(root, "a/data/t/tags/block/group.json", b"{}");
        write(root, "a/data/t/tags/worldgen/biome/warm.json", b"{}");
        write(root, "a/data/t/tags/nonsense/other.json", b"{}");
        let packs = DirectoryDatapacks::new(root).read_packs().unwrap();
        let pack = &packs[0];
        assert_eq!(pack.predicates[0].id.to_string(), "t:deep/p");
        assert_eq!(pack.loot_tables[0].id.to_string(), "t:blocks/stone");
        assert_eq!(pack.item_modifiers[0].id.to_string(), "t:deep/m");
        let tags: Vec<(&str, String)> = pack
            .tags
            .iter()
            .map(|tag| (tag.registry.as_str(), tag.file.id.to_string()))
            .collect();
        assert_eq!(
            tags,
            [
                ("block", "t:group".to_owned()),
                ("worldgen/biome", "t:warm".to_owned())
            ]
        );
    }

    const OVERLAY_META: &[u8] =
        br#"{"pack":{"description":"O","pack_format":121},"overlays":{"entries":[
        {"directory":"o1","min_format":100,"max_format":130},
        {"directory":"o2","min_format":200,"max_format":210},
        {"directory":"o3","min_format":110,"max_format":125}]}}"#;

    #[test]
    fn a_folder_overlay_replaces_a_file_and_a_non_applicable_one_is_not_loaded() {
        let dir = TempDir::new("packs-overlay");
        let root = dir.path();
        write(root, "p/pack.mcmeta", OVERLAY_META);
        write(root, "p/data/ns/function/f.mcfunction", b"say root");
        write(root, "p/data/ns/function/keep.mcfunction", b"say keep");
        write(root, "p/o1/data/ns/function/f.mcfunction", b"say o1");
        write(root, "p/o2/data/ns/function/f.mcfunction", b"say o2");
        write(root, "p/o2/data/ns/function/never.mcfunction", b"say never");
        let packs = DirectoryDatapacks::new(root).read_packs().unwrap();
        let texts: Vec<(String, &str)> = packs[0]
            .functions
            .iter()
            .map(|f| (f.id.to_string(), f.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                ("ns:f".to_owned(), "say o1"),
                ("ns:keep".to_owned(), "say keep")
            ]
        );
    }

    #[test]
    fn the_last_declared_applicable_overlay_wins_and_extras_follow_the_same_rule() {
        let dir = TempDir::new("packs-overlay-last");
        let root = dir.path();
        write(root, "p/pack.mcmeta", OVERLAY_META);
        write(root, "p/data/ns/function/f.mcfunction", b"say root");
        write(root, "p/o1/data/ns/function/f.mcfunction", b"say o1");
        write(root, "p/o3/data/ns/function/f.mcfunction", b"say o3");
        write(root, "p/o1/data/ns/function/only1.mcfunction", b"say only1");
        write(root, "p/data/ns/recipe/r.json", b"{\"root\":true}");
        write(root, "p/o1/data/ns/recipe/r.json", b"{\"o1\":true}");
        write(root, "p/o3/data/ns/recipe/r.json", b"{\"o3\":true}");
        write(root, "p/o1/data/ns/advancement/a.json", b"{}");
        write(root, "p/o1/data/ns/dialog/d.json", b"{}");
        write(root, "p/o2/data/ns/recipe/skipped.json", b"{}");
        let source = DirectoryDatapacks::new(root);
        let packs = source.read_packs().unwrap();
        let texts: Vec<(String, &str)> = packs[0]
            .functions
            .iter()
            .map(|f| (f.id.to_string(), f.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                ("ns:f".to_owned(), "say o3"),
                ("ns:only1".to_owned(), "say only1")
            ]
        );
        let extras = source.read_extras().unwrap();
        assert_eq!(extras.len(), 1);
        assert_eq!(extras[0].recipes.len(), 1);
        assert_eq!(extras[0].recipes[0].text, "{\"o3\":true}");
        assert_eq!(extras[0].advancements[0].id.as_str(), "ns:a");
        assert_eq!(extras[0].registries[0].registry, "dialog");
    }

    #[test]
    fn a_pack_without_overlays_reads_the_same_extras_as_before() {
        let dir = TempDir::new("packs-extras-plain");
        let root = dir.path();
        meta(root, "a");
        write(root, "a/data/ns/recipe/r.json", b"{}");
        write(root, "a/data/ns/advancement/x/y.json", b"{}");
        write(root, ".hidden/pack.mcmeta", b"{}");
        let extras = DirectoryDatapacks::new(root).read_extras().unwrap();
        assert_eq!(extras.len(), 1);
        assert_eq!(extras[0].name, "a");
        assert_eq!(extras[0].recipes[0].id.as_str(), "ns:r");
        assert_eq!(extras[0].advancements[0].id.as_str(), "ns:x/y");
    }
}
