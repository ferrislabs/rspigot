use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use rspigot_core::pack_data::registry_overlay::{RUNTIME_DIRECTORIES, SYNCED_DIRECTORIES};
use rspigot_core::pack_data::tag_directories;
use rspigot_core::ports::{
    DATA_PACK_FORMAT, PackContents, PackExtras, PackFile, PackMeta, PackRegistryFile, PackTag,
};
use rspigot_domain::Identifier;

use crate::pack_meta::parse_meta as parse_own_meta;

pub const MAX_ENTRIES: usize = 100_000;
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;

const MCMETA: &str = "pack.mcmeta";

pub struct VirtualPack {
    pub name: String,
    files: BTreeMap<String, String>,
}

fn safe_path(name: &str) -> Option<&str> {
    if name.is_empty() || name.starts_with('/') || name.contains('\\') || name.contains(':') {
        return None;
    }
    if name
        .split('/')
        .any(|part| part.is_empty() || part == ".." || part == ".")
    {
        return None;
    }
    Some(name)
}

fn data_file(path: &str) -> bool {
    path.ends_with(".json") || path.ends_with(".mcfunction")
}

fn wanted(path: &str) -> bool {
    if path == MCMETA {
        return true;
    }
    if !data_file(path) {
        return false;
    }
    let mut parts = path.split('/');
    match (parts.next(), parts.next()) {
        (Some("data"), Some(_)) => true,
        (Some(_), Some("data")) => parts.next().is_some(),
        _ => false,
    }
}

fn read_tree(base: &Path, relative: &str, files: &mut BTreeMap<String, String>) {
    let entries = match std::fs::read_dir(base) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            tracing::warn!("Could not list {}: {error}", base.display());
            return;
        }
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let child = format!("{relative}/{name}");
        if path.is_dir() {
            read_tree(&path, &child, files);
        } else if data_file(&name) {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    files.insert(child, text);
                }
                Err(error) => tracing::warn!("Could not read {}: {error}", path.display()),
            }
        }
    }
}

pub fn from_folder(name: String, folder: &Path) -> Option<VirtualPack> {
    let meta_path = folder.join(MCMETA);
    if !meta_path.is_file() {
        tracing::warn!("Datapack folder {name} has no {MCMETA}, skipping it");
        return None;
    }
    let meta = match std::fs::read_to_string(&meta_path) {
        Ok(text) => text,
        Err(error) => {
            tracing::warn!("Could not read {}: {error}", meta_path.display());
            return None;
        }
    };
    let mut files = BTreeMap::new();
    files.insert(MCMETA.to_owned(), meta);
    read_tree(&folder.join("data"), "data", &mut files);
    let entries = std::fs::read_dir(folder).ok()?;
    for entry in entries.filter_map(Result::ok) {
        let directory = entry.file_name().to_string_lossy().into_owned();
        if directory != "data" && entry.path().is_dir() {
            read_tree(
                &entry.path().join("data"),
                &format!("{directory}/data"),
                &mut files,
            );
        }
    }
    Some(VirtualPack { name, files })
}

pub fn read_zip(name: String, path: &Path) -> Option<VirtualPack> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) => {
            tracing::warn!("Could not open {}: {error}", path.display());
            return None;
        }
    };
    let mut archive = match zip::ZipArchive::new(file) {
        Ok(archive) => archive,
        Err(error) => {
            tracing::warn!("Could not read the zip {}: {error}", path.display());
            return None;
        }
    };
    if archive.len() > MAX_ENTRIES {
        tracing::warn!(
            "Skipping {}: more than {MAX_ENTRIES} entries",
            path.display()
        );
        return None;
    }
    let mut files = BTreeMap::new();
    let mut total = 0_u64;
    for index in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry.name().to_owned();
        let Some(clean) = safe_path(&entry_name) else {
            tracing::warn!(
                "Skipping the unsafe entry {entry_name} in {}",
                path.display()
            );
            continue;
        };
        if !wanted(clean) {
            continue;
        }
        if entry.size() > MAX_FILE_BYTES {
            tracing::warn!("Skipping {entry_name} in {}: too large", path.display());
            continue;
        }
        let mut bytes = Vec::new();
        if entry
            .by_ref()
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 > MAX_FILE_BYTES
        {
            tracing::warn!(
                "Skipping {entry_name} in {}: unreadable or too large",
                path.display()
            );
            continue;
        }
        total += bytes.len() as u64;
        if total > MAX_TOTAL_BYTES {
            tracing::warn!(
                "Skipping {}: more than {MAX_TOTAL_BYTES} bytes of data",
                path.display()
            );
            return None;
        }
        match String::from_utf8(bytes) {
            Ok(text) => {
                files.insert(clean.to_owned(), text);
            }
            Err(_) => tracing::warn!("Skipping {entry_name} in {}: not UTF-8", path.display()),
        }
    }
    files
        .contains_key(MCMETA)
        .then_some(VirtualPack { name, files })
}

fn under<'a>(
    files: &'a BTreeMap<String, &'a str>,
    directory: &'a str,
    extension: &'a str,
) -> impl Iterator<Item = PackFile> + 'a {
    files.iter().filter_map(move |(path, text)| {
        let rest = path.strip_prefix("data/")?;
        let (namespace, inner) = rest.split_once('/')?;
        let inner = inner.strip_prefix(directory)?.strip_prefix('/')?;
        let stem = inner.strip_suffix(extension)?;
        let Ok(id) = Identifier::parse(&format!("{namespace}:{stem}")) else {
            tracing::warn!("Skipping {path}: not a valid resource name");
            return None;
        };
        Some(PackFile {
            id,
            text: (*text).to_owned(),
        })
    })
}

impl VirtualPack {
    fn layered(&self, meta: &PackMeta) -> BTreeMap<String, &str> {
        let mut view: BTreeMap<String, &str> = self
            .files
            .iter()
            .filter(|(path, _)| path.starts_with("data/"))
            .map(|(path, text)| (path.clone(), text.as_str()))
            .collect();
        for overlay in &meta.overlays {
            if !overlay.formats.contains(DATA_PACK_FORMAT) {
                continue;
            }
            let prefix = format!("{}/data/", overlay.directory);
            for (path, text) in &self.files {
                if let Some(rest) = path.strip_prefix(&prefix) {
                    view.insert(format!("data/{rest}"), text.as_str());
                }
            }
        }
        view
    }

    pub fn contents(
        &self,
        parse_meta: impl Fn(&str) -> Result<PackMeta, String>,
    ) -> Option<PackContents> {
        let meta = match parse_meta(self.files.get(MCMETA)?) {
            Ok(meta) => meta,
            Err(error) => {
                tracing::warn!("Could not read {MCMETA} of {}: {error}", self.name);
                return None;
            }
        };
        if !meta.is_compatible(DATA_PACK_FORMAT) {
            tracing::warn!(
                "Datapack {} does not declare support for format {}.{}, loading it anyway",
                self.name,
                DATA_PACK_FORMAT.0,
                DATA_PACK_FORMAT.1
            );
        }
        let files = self.layered(&meta);
        let mut tags = Vec::new();
        for registry in tag_directories() {
            tags.extend(
                under(&files, &format!("tags/{registry}"), ".json").map(|file| PackTag {
                    registry: registry.to_owned(),
                    file,
                }),
            );
        }
        Some(PackContents {
            name: self.name.clone(),
            meta,
            functions: under(&files, "function", ".mcfunction").collect(),
            function_tags: under(&files, "tags/function", ".json").collect(),
            predicates: under(&files, "predicate", ".json").collect(),
            loot_tables: under(&files, "loot_table", ".json").collect(),
            item_modifiers: under(&files, "item_modifier", ".json").collect(),
            tags,
        })
    }

    pub fn extras(&self) -> PackExtras {
        let files = match self.files.get(MCMETA).map(|text| parse_own_meta(text)) {
            Some(Ok(meta)) => self.layered(&meta),
            _ => self.layered(&PackMeta::default()),
        };
        let mut registries = Vec::new();
        for registry in SYNCED_DIRECTORIES.iter().chain(RUNTIME_DIRECTORIES) {
            registries.extend(
                under(&files, registry, ".json").map(|file| PackRegistryFile {
                    registry: (*registry).to_owned(),
                    file,
                }),
            );
        }
        PackExtras {
            name: self.name.clone(),
            registries,
            advancements: under(&files, "advancement", ".json").collect(),
            recipes: under(&files, "recipe", ".json").collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use rspigot_core::ports::DatapackSource;

    use super::*;
    use crate::DirectoryDatapacks;
    use crate::testutil::TempDir;

    fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        for (name, bytes) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
    }

    const META: &[u8] = br#"{"pack":{"description":"Z","pack_format":94}}"#;

    #[test]
    fn a_zipped_pack_is_read_like_a_folder_for_contents_and_extras() {
        let dir = TempDir::new("zip");
        zip_of(
            &dir.path().join("zipped.zip"),
            &[
                ("pack.mcmeta", META),
                ("data/t/function/hi.mcfunction", b"say hi"),
                ("data/t/advancement/a/b.json", b"{}"),
                ("data/t/recipe/r.json", b"{}"),
                ("data/t/dialog/d.json", b"{}"),
                ("data/t/tags/function/load.json", b"{\"values\":[]}"),
                ("readme.txt", b"ignored"),
            ],
        );
        std::fs::create_dir_all(dir.path().join("a_folder/data")).unwrap();
        std::fs::write(dir.path().join("a_folder/pack.mcmeta"), META).unwrap();
        let source = DirectoryDatapacks::new(dir.path());
        let packs = source.read_packs().unwrap();
        let names: Vec<&str> = packs.iter().map(|pack| pack.name.as_str()).collect();
        assert_eq!(names, ["a_folder", "zipped.zip"]);
        let zipped = &packs[1];
        assert_eq!(zipped.meta.description, "Z");
        assert_eq!(zipped.functions[0].id.as_str(), "t:hi");
        assert_eq!(zipped.function_tags[0].id.as_str(), "t:load");
        let extras = source.read_extras().unwrap();
        let zipped = extras
            .iter()
            .find(|pack| pack.name == "zipped.zip")
            .unwrap();
        assert_eq!(zipped.advancements[0].id.as_str(), "t:a/b");
        assert_eq!(zipped.recipes[0].id.as_str(), "t:r");
        assert_eq!(zipped.registries[0].registry, "dialog");
    }

    #[test]
    fn zipped_and_folder_tags_of_synced_and_static_registries_are_read() {
        let dir = TempDir::new("ziptags");
        let tags: [(&str, &[u8]); 4] = [
            ("potion", br#"{"values":["minecraft:water"]}"#),
            ("instrument", br#"{"values":[]}"#),
            ("dialog", br#"{"values":[]}"#),
            ("timeline", br#"{"values":[]}"#),
        ];
        let names: Vec<String> = tags
            .iter()
            .map(|(registry, _)| format!("data/t/tags/{registry}/x.json"))
            .collect();
        let mut entries: Vec<(&str, &[u8])> = vec![("pack.mcmeta", META)];
        for (name, (_, text)) in names.iter().zip(tags.iter()) {
            entries.push((name.as_str(), text));
        }
        zip_of(&dir.path().join("zipped.zip"), &entries);
        for (name, (_, text)) in names.iter().zip(tags.iter()) {
            let path = dir.path().join("folder").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::write(dir.path().join("folder/pack.mcmeta"), META).unwrap();
        let packs = DirectoryDatapacks::new(dir.path()).read_packs().unwrap();
        assert_eq!(packs.len(), 2);
        for pack in &packs {
            let mut registries: Vec<&str> =
                pack.tags.iter().map(|tag| tag.registry.as_str()).collect();
            registries.sort_unstable();
            assert_eq!(
                registries,
                ["dialog", "instrument", "potion", "timeline"],
                "{}",
                pack.name
            );
            assert!(pack.tags.iter().all(|tag| tag.file.id.as_str() == "t:x"));
        }
    }

    #[test]
    fn unsafe_names_oversized_entries_and_pack_less_zips_are_skipped() {
        let dir = TempDir::new("zipbad");
        let huge = vec![b' '; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
        zip_of(
            &dir.path().join("bad.zip"),
            &[
                ("pack.mcmeta", META),
                ("data/t/function/ok.mcfunction", b"say ok"),
                ("data/../../evil/function/x.mcfunction", b"say evil"),
                ("/data/t/function/abs.mcfunction", b"say abs"),
                ("data/t/function/back\\slash.mcfunction", b"say bs"),
                ("data/t/function/huge.mcfunction", &huge),
            ],
        );
        zip_of(
            &dir.path().join("nometa.zip"),
            &[("data/t/function/a.mcfunction", b"x")],
        );
        std::fs::write(dir.path().join("broken.zip"), b"not a zip").unwrap();
        let packs = DirectoryDatapacks::new(dir.path()).read_packs().unwrap();
        assert_eq!(packs.len(), 1);
        let ids: Vec<&str> = packs[0].functions.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["t:ok"]);
    }

    #[test]
    fn a_zip_overlay_replaces_files_by_declared_order_and_skips_other_formats() {
        let dir = TempDir::new("zipoverlay");
        let mcmeta: &[u8] = br#"{"pack":{"pack_format":121},"overlays":{"entries":[
            {"directory":"o1","min_format":100,"max_format":130},
            {"directory":"o2","min_format":200,"max_format":210},
            {"directory":"o3","formats":[110,125]}]}}"#;
        zip_of(
            &dir.path().join("z.zip"),
            &[
                ("pack.mcmeta", mcmeta),
                ("data/ns/function/f.mcfunction", b"say root"),
                ("o1/data/ns/function/f.mcfunction", b"say o1"),
                ("o1/data/ns/function/only1.mcfunction", b"say only1"),
                ("o2/data/ns/function/f.mcfunction", b"say o2"),
                ("o2/data/ns/function/never.mcfunction", b"say never"),
                ("o3/data/ns/function/f.mcfunction", b"say o3"),
                ("data/ns/recipe/r.json", b"{\"root\":true}"),
                ("o1/data/ns/recipe/r.json", b"{\"o1\":true}"),
                ("o3/data/ns/dialog/d.json", b"{}"),
            ],
        );
        let source = DirectoryDatapacks::new(dir.path());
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
        assert_eq!(extras[0].recipes[0].text, "{\"o1\":true}");
        assert_eq!(extras[0].registries[0].registry, "dialog");
    }
}
