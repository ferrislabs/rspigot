use std::sync::{Arc, OnceLock};

use rspigot_anvil::AnvilStore;
use rspigot_core::ports::ClientLink;
use rspigot_core::server::Server;
use rspigot_core::worlds::{GeneratorSpec, WorldSpec};
use rspigot_domain::Identifier;
use rspigot_domain::world::Dimension;
use rspigot_plugins::GeneratorHub;
use rspigot_worldgen::WorldGenerator;

use crate::world_generator::WorldGen;

struct Worlds {
    store: Arc<AnvilStore>,
    generator: Arc<WorldGenerator>,
    plugins: GeneratorHub,
}

static WORLDS: OnceLock<Worlds> = OnceLock::new();

pub fn install(store: Arc<AnvilStore>, generator: Arc<WorldGenerator>, plugins: GeneratorHub) {
    let _ = WORLDS.set(Worlds {
        store,
        generator,
        plugins,
    });
}

pub fn create<L: ClientLink>(server: &mut Server<L>, spec: &WorldSpec) -> Result<(), String> {
    let worlds = WORLDS
        .get()
        .ok_or_else(|| "the world store is not available".to_owned())?;
    require_provider(&worlds.plugins, spec)?;
    restore(server, spec)
}

fn require_provider(plugins: &GeneratorHub, spec: &WorldSpec) -> Result<(), String> {
    match &spec.generator {
        GeneratorSpec::Plugin(name) if !plugins.provides(name.as_str()) => Err(format!(
            "no plugin provides the world generator {}",
            name.as_str()
        )),
        _ => Ok(()),
    }
}

pub fn restore<L: ClientLink>(server: &mut Server<L>, spec: &WorldSpec) -> Result<(), String> {
    let worlds = WORLDS
        .get()
        .ok_or_else(|| "the world store is not available".to_owned())?;
    let generator = prepare(&worlds.store, &worlds.plugins, spec)?;
    server.load_world(spec, Arc::new(generator), Arc::clone(&worlds.store));
    Ok(())
}

fn prepare(
    store: &AnvilStore,
    plugins: &GeneratorHub,
    spec: &WorldSpec,
) -> Result<WorldGen, String> {
    if spec.persist {
        store
            .lock_dimension(&spec.key())
            .map_err(|error| error.to_string())?;
    }
    let generator = match &spec.generator {
        GeneratorSpec::Plugin(name) => {
            WorldGen::Plugin(plugins.generator(name.as_str(), spec.seed))
        }
        _ => WorldGen::Native(Box::new(WorldGenerator::for_world(spec)?)),
    };
    store.register_dimension_height(spec.key(), spec.dimension().height);
    Ok(generator)
}

pub fn provide<L: ClientLink>(server: &mut Server<L>, key: &Identifier) {
    let Some(worlds) = WORLDS.get() else {
        return;
    };
    let dimension = match key.as_str() {
        "minecraft:the_nether" => Dimension::nether(),
        "minecraft:the_end" => Dimension::end(),
        _ => return,
    };
    server.load_dimension(
        key.clone(),
        dimension,
        Arc::clone(&worlds.generator),
        Arc::clone(&worlds.store),
    );
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use rspigot_anvil::DimensionLayout;
    use rspigot_core::config::{GameConfig, LevelData};
    use rspigot_core::events::{ClientEvent, Inbound};
    use rspigot_core::plugins::events::PlayerTeleportCause;
    use rspigot_core::ports::{ChunkStore, EntityStore};
    use rspigot_core::status::StatusBoard;
    use rspigot_domain::chunk::ChunkColumn;
    use rspigot_domain::dragon::spikes::spikes_for_seed;
    use rspigot_domain::player::{ClientSettings, GameProfile, PlayerId};
    use rspigot_domain::text::Component;
    use rspigot_domain::{BlockPos, ChunkPos, Vec3};
    use rspigot_nbt::Compound;

    use super::*;

    const SEED: i64 = 20_261_114;

    #[derive(Clone)]
    struct Mute;

    impl ClientLink for Mute {
        fn send(&self, _: ClientEvent) {}

        fn disconnect(&self, _: Component) {}

        fn is_connected(&self) -> bool {
            true
        }
    }

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn end() -> Identifier {
        Identifier::minecraft("the_end")
    }

    fn open(root: &std::path::Path) -> Arc<AnvilStore> {
        Arc::new(AnvilStore::open(root, DimensionLayout::Spigot).expect("store"))
    }

    fn crystals(entities: &[Compound]) -> usize {
        entities
            .iter()
            .filter(|nbt| nbt.get_str("id") == Some("minecraft:end_crystal"))
            .count()
    }

    fn entries_named(root: &std::path::Path, needle: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let Ok(listing) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in listing.flatten() {
                let path = entry.path();
                if path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().contains(needle))
                {
                    found.push(path.clone());
                }
                pending.push(path);
            }
        }
        found
    }

    fn arena_with(persist: bool) -> WorldSpec {
        WorldSpec {
            name: "arena".to_owned(),
            kind: rspigot_core::worlds::WorldKind::Overworld,
            seed: 7,
            generator: rspigot_core::worlds::GeneratorSpec::Void,
            structures: false,
            persist,
        }
    }

    fn lifetime_of_an_arena(persist: bool) -> Vec<PathBuf> {
        let parent =
            std::env::temp_dir().join(format!("rspigot-arena-{persist}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        let _scratch = Scratch(parent.clone());
        let root = parent.join("world");
        std::fs::create_dir_all(&root).expect("world folder");
        let store = open(&root);
        let generator = Arc::new(WorldGenerator::from_level_type("default", SEED, ""));
        let level = LevelData {
            seed: SEED,
            spawn_mobs: false,
            ..LevelData::default()
        };
        let mut server = Server::new(
            GameConfig {
                chunk_workers: 2,
                spawn_chunk_radius: 1,
                ..GameConfig::default()
            },
            level,
            Arc::clone(&store),
            generator,
            StatusBoard::new(1),
        );
        server.wait_for_spawn(Duration::from_secs(60));
        let spec = arena_with(persist);
        let made = prepare(&store, &GeneratorHub::default(), &spec).expect("the world is prepared");
        server.load_world(&spec, Arc::new(made), Arc::clone(&store));
        for _ in 0..40 {
            server.tick();
        }
        let (sender, inbound) = crossbeam_channel::unbounded::<Inbound<Mute>>();
        sender.send(Inbound::Shutdown).expect("open");
        server.run(&inbound);
        entries_named(&parent, "arena")
    }

    #[test]
    fn a_world_that_does_not_persist_leaves_no_entry_in_the_world_container() {
        assert_eq!(lifetime_of_an_arena(false), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_world_that_persists_leaves_its_folder_and_its_session_lock() {
        assert!(!lifetime_of_an_arena(true).is_empty());
    }

    #[test]
    fn the_end_is_created_on_demand_persists_and_reloads_from_its_own_folder() {
        let parent = std::env::temp_dir().join(format!("rspigot-end-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        let _scratch = Scratch(parent.clone());
        let root = parent.join("world");
        std::fs::create_dir_all(&root).expect("world folder");
        let store = open(&root);
        let generator = Arc::new(WorldGenerator::from_level_type("default", SEED, ""));
        install(
            Arc::clone(&store),
            Arc::clone(&generator),
            GeneratorHub::default(),
        );
        let config = GameConfig {
            chunk_workers: 2,
            spawn_chunk_radius: 4,
            ..GameConfig::default()
        };
        let level = LevelData {
            seed: SEED,
            spawn_mobs: false,
            ..LevelData::default()
        };
        let mut server = Server::new(
            config,
            level,
            Arc::clone(&store),
            Arc::clone(&generator),
            StatusBoard::new(1),
        )
        .with_dimension_provider(provide::<Mute>);
        server.wait_for_spawn(Duration::from_secs(60));
        let id = PlayerId::offline("Alice");
        server.handle(Inbound::Join {
            profile: GameProfile {
                id,
                name: "Alice".to_owned(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: Mute,
            address: [127, 0, 0, 1].into(),
            session: 1,
        });
        server.deliver();
        server.change_dimension(
            id,
            end(),
            Vec3::new(0.0, 0.0, 0.0),
            None,
            PlayerTeleportCause::EndPortal,
        );
        server.deliver();
        assert_eq!(server.player_dimension(id), Some(end()));
        let (sender, inbound) = crossbeam_channel::unbounded::<Inbound<Mute>>();
        sender.send(Inbound::Shutdown).expect("open");
        server.run(&inbound);
        let reopened = &store;
        let region = DimensionLayout::Spigot
            .region_dir(&root, &end())
            .expect("end folder");
        assert!(region.starts_with(&parent) && !region.starts_with(&root));
        assert!(region.ends_with("minecraft/the_end/region"));
        assert!(std::fs::read_dir(&region).expect("region folder").count() > 0);
        let obsidian = rspigot_blocks::BlockKind::Obsidian.default_state();
        let mut saved = 0;
        for spike in spikes_for_seed(SEED) {
            let pos = BlockPos::new(spike.center_x, 0, spike.center_z).chunk();
            let column: ChunkColumn = reopened
                .load(&end(), pos)
                .expect("readable")
                .expect("chunk saved");
            assert_eq!(
                column.block(BlockPos::new(
                    spike.center_x,
                    spike.height - 1,
                    spike.center_z
                )),
                Some(obsidian)
            );
            saved += crystals(
                &reopened
                    .load_entities(&end(), pos)
                    .expect("readable")
                    .unwrap_or_default(),
            );
        }
        assert_eq!(saved, 10);
        let platform = reopened
            .load(&end(), ChunkPos::new(6, 0))
            .expect("readable")
            .expect("platform chunk saved");
        assert_eq!(platform.block(BlockPos::new(100, 48, 0)), Some(obsidian));
    }

    fn arena() -> WorldSpec {
        WorldSpec {
            name: "arena".to_owned(),
            kind: rspigot_core::worlds::WorldKind::Overworld,
            seed: 1,
            generator: rspigot_core::worlds::GeneratorSpec::Void,
            structures: false,
            persist: true,
        }
    }

    #[test]
    fn a_world_of_an_unprovided_plugin_generator_is_refused_at_creation_but_kept_at_restore() {
        let parent = tempfile::tempdir().expect("scratch");
        let store = open(&parent.path().join("world"));
        let generator = Arc::new(WorldGenerator::from_level_type("default", SEED, ""));
        let plugins = GeneratorHub::default();
        let mut server: Server<Mute> = Server::new(
            GameConfig {
                chunk_workers: 2,
                spawn_chunk_radius: 1,
                ..GameConfig::default()
            },
            LevelData {
                seed: SEED,
                spawn_mobs: false,
                ..LevelData::default()
            },
            Arc::clone(&store),
            generator,
            StatusBoard::new(1),
        );
        server.wait_for_spawn(Duration::from_secs(60));
        let spec = WorldSpec {
            name: "ghost".to_owned(),
            generator: rspigot_core::worlds::GeneratorSpec::Plugin(
                rspigot_core::worlds::GeneratorName::parse("nobody-provides-this")
                    .expect("a generator name"),
            ),
            persist: false,
            ..arena_with(false)
        };
        assert_eq!(
            require_provider(&plugins, &spec),
            Err("no plugin provides the world generator nobody-provides-this".to_owned())
        );
        let made = prepare(&store, &plugins, &spec).expect("a world that waits for its plugin");
        assert!(matches!(made, WorldGen::Plugin(_)));
        server.load_world(&spec, Arc::new(made), Arc::clone(&store));
        for _ in 0..20 {
            server.tick();
        }
        assert_eq!(require_provider(&plugins, &arena_with(false)), Ok(()));
    }

    #[test]
    fn a_world_folder_locked_by_another_store_is_refused_then_accepted_after_release() {
        let parent = tempfile::tempdir().expect("scratch");
        let main = open(&parent.path().join("world"));
        let folder = parent.path().join("world_rspigot_arena");
        let other = AnvilStore::open(&folder, DimensionLayout::Vanilla).expect("other store");
        let Err(message) = prepare(&main, &GeneratorHub::default(), &arena()) else {
            panic!("the locked folder must be refused");
        };
        assert!(message.contains("already locked"), "{message}");
        let regions = folder.join("dimensions/rspigot/arena/region");
        let count = std::fs::read_dir(&regions).map_or(0, Iterator::count);
        assert_eq!(count, 0);
        drop(other);
        assert!(prepare(&main, &GeneratorHub::default(), &arena()).is_ok());
    }
}
