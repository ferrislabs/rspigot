mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Floor, Link, NoStore, Player, Saves, join};
use rspigot_core::block_editors::{StructureEdit, StructureMode, StructureUpdate};
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{ClientEvent, Inbound, PlayerInput};
use rspigot_core::ports::{
    ChunkGenerator, PlaceFailure, PlaceRequest, PlacedBlock, TemplateMirror, TemplateRotation,
};
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BlockPos, BlockStateId, ChunkPos, Vec3};
use rspigot_nbt::{Compound, Tag};

#[derive(Default)]
struct Asked {
    saved: Mutex<Vec<(Compound, BlockPos)>>,
    named: Mutex<Vec<String>>,
}

struct Builder(Arc<Asked>);

impl ChunkGenerator for Builder {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        Floor.generate(dimension, pos)
    }

    fn spawn_point(&self, dimension: &Dimension) -> Vec3 {
        Floor.spawn_point(dimension)
    }

    fn place(
        &self,
        _: &Dimension,
        request: &PlaceRequest,
    ) -> Result<Vec<PlacedBlock>, PlaceFailure> {
        match request {
            PlaceRequest::SavedTemplate { data, pos, .. } => {
                self.0.saved.lock().unwrap().push(((**data).clone(), *pos));
                Ok(vec![PlacedBlock {
                    pos: *pos,
                    state: BlockStateId(1),
                }])
            }
            PlaceRequest::Template { id, pos, .. } => {
                self.0.named.lock().unwrap().push(id.clone());
                Ok(vec![PlacedBlock {
                    pos: *pos,
                    state: BlockStateId(1),
                }])
            }
            _ => Err(PlaceFailure::Failed),
        }
    }
}

struct Scene {
    server: Server<Link>,
    alice: Player,
    asked: Arc<Asked>,
}

fn scene(saves: Option<&Arc<Saves>>) -> Scene {
    let asked = Arc::new(Asked::default());
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        ..GameConfig::default()
    };
    let data = LevelData {
        spawn_mobs: false,
        day_time: 18_000,
        ..LevelData::default()
    };
    let mut server = Server::new(
        config,
        data,
        Arc::new(NoStore),
        Arc::new(Builder(Arc::clone(&asked))),
        StatusBoard::new(20),
    );
    if let Some(saves) = saves {
        server = server.with_player_store(Arc::clone(saves));
    }
    server.wait_for_spawn(Duration::from_secs(10));
    server.start(Duration::from_secs(10));
    let alice = join(&mut server, "Alice");
    server.deliver();
    let mut scene = Scene {
        server,
        alice,
        asked,
    };
    scene.console("op Alice");
    scene.console("gamemode creative Alice");
    scene.alice.link.take();
    scene
}

impl Scene {
    fn console(&mut self, line: &str) {
        self.server.handle(Inbound::Console(line.to_owned()));
        self.server.deliver();
    }

    fn messages(&self) -> Vec<String> {
        self.alice
            .link
            .take()
            .into_iter()
            .filter_map(|event| match event {
                ClientEvent::SystemChat { message, .. } => Some(message.plain_text()),
                _ => None,
            })
            .collect()
    }

    fn edit(&mut self, edit: StructureEdit) {
        self.server.handle(Inbound::Input {
            player: self.alice.id,
            input: PlayerInput::SetStructureBlock(Box::new(edit)),
        });
        self.server.deliver();
    }

    fn tick_until(&mut self, mut done: impl FnMut(&mut Self) -> bool) -> bool {
        for _ in 0..400 {
            self.server.tick();
            self.server.deliver();
            if done(self) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    fn is_stone(&mut self, at: BlockPos) -> bool {
        self.console(&format!(
            "execute if block {} {} {} minecraft:stone run tellraw Alice {{\"text\":\"yes\"}}",
            at.x, at.y, at.z
        ));
        self.messages().iter().any(|text| text == "yes")
    }
}

const ORIGIN: BlockPos = BlockPos::new(0, 70, 0);

fn edit(update: StructureUpdate, mode: StructureMode, name: &str) -> StructureEdit {
    StructureEdit {
        pos: ORIGIN,
        update,
        mode,
        name: name.to_owned(),
        offset: [1, 1, 1],
        size: [2, 2, 2],
        mirror: TemplateMirror::None,
        rotation: TemplateRotation::None,
        data: String::new(),
        integrity: 1.0,
        seed: 0,
        ignore_entities: true,
        show_air: false,
        show_bounding_box: true,
        strict: false,
    }
}

fn build_area(scene: &mut Scene, mode: &str) {
    scene.console(&format!(
        "setblock 0 70 0 minecraft:structure_block[mode={mode}]"
    ));
    scene.console("setblock 1 71 1 minecraft:stone");
    scene.console("setblock 2 71 1 minecraft:chest");
    scene.console("data merge block 2 71 1 {Items:[{Slot:0b,id:\"minecraft:stone\",count:3}]}");
    scene.console("setblock 1 72 1 minecraft:structure_void");
    scene.alice.link.take();
}

fn list_len(root: &Compound, key: &str) -> usize {
    root.get_list(key).map_or(0, <[Tag]>::len)
}

#[test]
fn saving_a_structure_block_stores_the_template_and_reports_success() {
    let saves = Arc::new(Saves::default());
    let mut s = scene(Some(&saves));
    build_area(&mut s, "save");
    s.edit(edit(
        StructureUpdate::SaveArea,
        StructureMode::Save,
        "house",
    ));
    let saved = saves.structure("minecraft:house").expect("template saved");
    let size: Vec<i32> = saved
        .get_list("size")
        .expect("size")
        .iter()
        .map(|tag| match tag {
            Tag::Int(n) => *n,
            _ => -1,
        })
        .collect();
    assert_eq!(size, vec![2, 2, 2]);
    let palette: Vec<&str> = saved
        .get_list("palette")
        .expect("palette")
        .iter()
        .filter_map(Tag::as_compound)
        .filter_map(|entry| entry.get_str("Name"))
        .collect();
    assert!(palette.contains(&"minecraft:stone"));
    assert!(palette.contains(&"minecraft:chest"));
    assert!(!palette.contains(&"minecraft:structure_void"));
    let chest = saved
        .get_list("blocks")
        .expect("blocks")
        .iter()
        .filter_map(Tag::as_compound)
        .find_map(|row| row.get_compound("nbt"))
        .expect("the chest keeps its block entity data");
    assert_eq!(chest.get_str("id"), Some("minecraft:chest"));
    assert!(
        chest
            .get_list("Items")
            .is_some_and(|items| !items.is_empty())
    );
    assert!(!chest.contains_key("x") && !chest.contains_key("y") && !chest.contains_key("z"));
    assert_eq!(list_len(&saved, "entities"), 0);
    assert!(
        s.messages()
            .iter()
            .any(|text| text.starts_with("structure_block.save_success"))
    );
}

#[test]
fn saving_without_a_store_or_with_an_invalid_name_reports_failure() {
    let mut without_store = scene(None);
    build_area(&mut without_store, "save");
    without_store.edit(edit(
        StructureUpdate::SaveArea,
        StructureMode::Save,
        "house",
    ));
    assert!(
        without_store
            .messages()
            .iter()
            .any(|text| text.starts_with("structure_block.save_failure"))
    );
    let saves = Arc::new(Saves::default());
    let mut invalid = scene(Some(&saves));
    build_area(&mut invalid, "save");
    invalid.edit(edit(
        StructureUpdate::SaveArea,
        StructureMode::Save,
        "Bad Name!",
    ));
    assert!(
        invalid
            .messages()
            .iter()
            .any(|text| text.starts_with("structure_block.save_failure"))
    );
    assert_eq!(saves.structure("minecraft:Bad Name!"), None);
}

#[test]
fn loading_a_saved_template_places_the_saved_blocks_before_any_datapack_template() {
    let saves = Arc::new(Saves::default());
    let mut s = scene(Some(&saves));
    build_area(&mut s, "save");
    s.edit(edit(
        StructureUpdate::SaveArea,
        StructureMode::Save,
        "house",
    ));
    s.messages();
    s.console("setblock 0 70 0 minecraft:structure_block[mode=load]");
    s.edit(edit(
        StructureUpdate::LoadArea,
        StructureMode::Load,
        "house",
    ));
    let target = BlockPos::new(1, 71, 1);
    assert!(s.tick_until(|scene| scene.asked.saved.lock().unwrap().len() == 1));
    assert!(s.asked.named.lock().unwrap().is_empty());
    assert!(s.tick_until(|scene| scene.is_stone(target)));
    let asked = s.asked.saved.lock().unwrap();
    assert_eq!(asked[0].1, target);
    assert_eq!(list_len(&asked[0].0, "blocks"), 7);
}

#[test]
fn loading_an_unsaved_name_falls_back_to_the_datapack_template() {
    let saves = Arc::new(Saves::default());
    let mut s = scene(Some(&saves));
    s.console("setblock 0 70 0 minecraft:structure_block[mode=load]");
    s.edit(edit(
        StructureUpdate::LoadArea,
        StructureMode::Load,
        "minecraft:igloo/top",
    ));
    assert!(s.tick_until(|scene| scene.asked.named.lock().unwrap().len() == 1));
    assert!(s.asked.saved.lock().unwrap().is_empty());
}

#[test]
fn place_template_prefers_the_saved_world_template() {
    let saves = Arc::new(Saves::default());
    saves.seed_structure(
        "minecraft:house",
        Compound::new()
            .with(
                "size",
                Tag::List(vec![Tag::Int(1), Tag::Int(1), Tag::Int(1)]),
            )
            .with("palette", Tag::List(Vec::new()))
            .with("blocks", Tag::List(Vec::new()))
            .with("entities", Tag::List(Vec::new())),
    );
    let mut s = scene(Some(&saves));
    s.console("place template minecraft:house 5 70 5");
    assert!(s.tick_until(|scene| scene.asked.saved.lock().unwrap().len() == 1));
    assert!(s.asked.named.lock().unwrap().is_empty());
    assert_eq!(s.asked.saved.lock().unwrap()[0].1, BlockPos::new(5, 70, 5));
}

#[test]
fn saving_with_entities_enabled_stores_the_non_player_entities_of_the_area() {
    let saves = Arc::new(Saves::default());
    let mut s = scene(Some(&saves));
    build_area(&mut s, "save");
    s.console("summon minecraft:pig 1.5 71 2.5");
    s.console("summon minecraft:pig 40.5 71 2.5");
    let mut request = edit(StructureUpdate::SaveArea, StructureMode::Save, "zoo");
    request.ignore_entities = false;
    s.edit(request);
    let saved = saves.structure("minecraft:zoo").expect("template saved");
    let entities = saved.get_list("entities").expect("entities");
    assert_eq!(entities.len(), 1);
    let row = entities[0].as_compound().expect("compound");
    let nbt = row.get_compound("nbt").expect("nbt");
    assert_eq!(nbt.get_str("id"), Some("minecraft:pig"));
    assert!(!nbt.contains_key("UUID"));
    let pos: Vec<f64> = row
        .get_list("pos")
        .expect("pos")
        .iter()
        .filter_map(Tag::as_f64)
        .collect();
    assert_eq!(pos, vec![0.5, 0.0, 1.5]);
}
