mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::chunks::ChunkManagerConfig;
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::plugins::{Answer, Question};
use rspigot_core::ports::{ChunkGenerator, ChunkStore, EntityStore, StoreError};
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::{BlockEntity, ChunkColumn};
use rspigot_domain::world::Dimension;
use rspigot_domain::{BlockPos, ChunkPos, Identifier};
use rspigot_nbt::{Compound, Tag};

const HOME: ChunkPos = ChunkPos::new(0, 0);
const WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Disk {
    chunks: Mutex<HashMap<ChunkPos, ChunkColumn>>,
}

impl Disk {
    fn chunk(&self, pos: ChunkPos) -> Option<ChunkColumn> {
        self.chunks.lock().unwrap().get(&pos).cloned()
    }

    fn put(&self, chunk: ChunkColumn) {
        self.chunks.lock().unwrap().insert(chunk.pos(), chunk);
    }
}

impl ChunkStore for Disk {
    fn load(&self, _: &Identifier, pos: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
        Ok(self.chunk(pos))
    }

    fn save(&self, _: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
        self.put(chunk.clone());
        Ok(())
    }

    fn flush(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

impl EntityStore for Disk {
    fn load_entities(
        &self,
        _: &Identifier,
        _: ChunkPos,
    ) -> Result<Option<Vec<Compound>>, StoreError> {
        Ok(None)
    }

    fn save_entities(&self, _: &Identifier, _: ChunkPos, _: &[Compound]) -> Result<(), StoreError> {
        Ok(())
    }
}

fn scene_over(disk: &Arc<Disk>) -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        chunks: ChunkManagerConfig {
            unload_delay_ticks: 1,
            ..ChunkManagerConfig::default()
        },
        ..GameConfig::default()
    };
    let level = LevelData {
        spawn_mobs: false,
        ..LevelData::default()
    };
    let mut server: Server<Link> = Server::new(
        config,
        level,
        Arc::clone(disk),
        Arc::new(Floor),
        StatusBoard::new(20),
    );
    server.wait_for_spawn(WAIT);
    scene_on(server, &[], Vec::new())
}

const HOPPER: BlockPos = BlockPos::new(3, 64, 3);
const CHEST: BlockPos = BlockPos::new(4, 64, 3);
const CRAFTER: BlockPos = BlockPos::new(8, 64, 8);
const COOLDOWN_KEY: &str = "TransferCooldown";
const CRAFTING_KEY: &str = "crafting_ticks_remaining";

fn items(count: u8) -> Tag {
    Tag::List(
        (0..count)
            .map(|slot| {
                Tag::Compound(
                    Compound::new()
                        .with("Slot", slot as i8)
                        .with("id", "minecraft:stone")
                        .with("count", 1_i32),
                )
            })
            .collect(),
    )
}

fn furnished(hopper: Compound, crafter: Option<(bool, Compound)>) -> ChunkColumn {
    let mut chunk = Floor.generate(&Dimension::overworld(), HOME);
    chunk.set_block(
        HOPPER,
        BlockKind::Hopper
            .default_state()
            .with_property("facing", "east")
            .expect("facing"),
    );
    chunk.set_block_entity(BlockEntity {
        pos: HOPPER,
        kind: Identifier::minecraft("hopper"),
        data: hopper,
    });
    chunk.set_block(CHEST, BlockKind::Chest.default_state());
    chunk.set_block_entity(BlockEntity {
        pos: CHEST,
        kind: Identifier::minecraft("chest"),
        data: Compound::new().with("Items", Tag::List(Vec::new())),
    });
    if let Some((crafting, data)) = crafter {
        let state = BlockKind::Crafter
            .default_state()
            .with_property("crafting", if crafting { "true" } else { "false" })
            .and_then(|state| state.with_property("triggered", "true"))
            .expect("crafter");
        chunk.set_block(CRAFTER, state);
        chunk.set_block_entity(BlockEntity {
            pos: CRAFTER,
            kind: Identifier::minecraft("crafter"),
            data,
        });
    }
    chunk
}

fn hopper_world(cooldown: Option<i32>, held: u8) -> Arc<Disk> {
    let mut data = Compound::new().with("Items", items(held));
    if let Some(value) = cooldown {
        data.insert(COOLDOWN_KEY, value);
    }
    let disk = Arc::new(Disk::default());
    disk.put(furnished(data, None));
    disk
}

fn save_all(s: &mut Scene) {
    assert_eq!(
        execute(&mut s.server, CommandSender::Console, "save-all flush"),
        CommandOutcome::Success
    );
    s.server.deliver();
}

fn entity_data(disk: &Disk, pos: BlockPos) -> Compound {
    disk.chunk(HOME)
        .and_then(|chunk| chunk.block_entity(pos).map(|entity| entity.data.clone()))
        .unwrap_or_default()
}

fn chest_count(disk: &Disk) -> usize {
    entity_data(disk, CHEST)
        .get_list("Items")
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.as_compound()?.get_i32("count"))
        .sum::<i32>() as usize
}

fn ticks_until_chest_holds(s: &mut Scene, disk: &Disk, wanted: usize) -> u32 {
    for waited in 1..=60 {
        s.tick(1);
        save_all(s);
        if chest_count(disk) >= wanted {
            return waited;
        }
    }
    panic!("the chest never reached {wanted}");
}

fn crafting(s: &mut Scene) -> String {
    match s.ask(Question::Block(CRAFTER)) {
        Answer::Block(state) => state
            .properties
            .into_iter()
            .find(|(key, _)| key == "crafting")
            .map(|(_, value)| value)
            .unwrap_or_default(),
        other => panic!("expected a block, got {other:?}"),
    }
}

#[test]
fn a_hopper_cooldown_survives_a_save_and_restart() {
    let straight = hopper_world(None, 2);
    let mut control = scene_over(&straight);
    ticks_until_chest_holds(&mut control, &straight, 1);
    let expected = ticks_until_chest_holds(&mut control, &straight, 2);
    assert!(expected > 3, "{expected}");
    let disk = hopper_world(None, 2);
    let mut first = scene_over(&disk);
    ticks_until_chest_holds(&mut first, &disk, 1);
    drop(first);
    let mut second = scene_over(&disk);
    let waited = ticks_until_chest_holds(&mut second, &disk, 2);
    assert!(
        waited.abs_diff(expected) <= 1,
        "{waited} against {expected}"
    );
}

#[test]
fn a_hopper_writes_its_transfer_cooldown_as_an_int() {
    let disk = hopper_world(None, 2);
    let mut s = scene_over(&disk);
    ticks_until_chest_holds(&mut s, &disk, 1);
    let written = entity_data(&disk, HOPPER);
    match written.get(COOLDOWN_KEY) {
        Some(Tag::Int(value)) => assert!(*value > 0, "{value}"),
        other => panic!("expected an int cooldown, got {other:?}"),
    }
}

#[test]
fn a_hopper_cooldown_written_by_vanilla_holds_the_first_transfer_back() {
    let disk = hopper_world(Some(6), 1);
    let mut s = scene_over(&disk);
    s.tick(3);
    save_all(&mut s);
    assert_eq!(chest_count(&disk), 0);
    let waited = ticks_until_chest_holds(&mut s, &disk, 1);
    assert!(waited <= 5, "{waited}");
}

fn crafter_world(crafting: bool, left: Option<i32>) -> Arc<Disk> {
    let mut data = Compound::new().with("Items", items(0));
    if let Some(value) = left {
        data.insert(CRAFTING_KEY, value);
    }
    let disk = Arc::new(Disk::default());
    disk.put(furnished(
        Compound::new().with("Items", items(0)),
        Some((crafting, data)),
    ));
    disk
}

#[test]
fn a_crafter_ticks_written_by_vanilla_clear_the_crafting_flag_on_time() {
    let disk = crafter_world(true, Some(5));
    let mut s = scene_over(&disk);
    s.tick(2);
    assert_eq!(crafting(&mut s), "true");
    s.tick(6);
    assert_eq!(crafting(&mut s), "false");
}

#[test]
fn a_crafter_with_ticks_remaining_keeps_them_across_a_save_and_restart() {
    let disk = crafter_world(true, Some(8));
    let mut first = scene_over(&disk);
    s_tick_and_save(&mut first, 2);
    match entity_data(&disk, CRAFTER).get(CRAFTING_KEY) {
        Some(Tag::Int(value)) => assert!((1..8).contains(value), "{value}"),
        other => panic!("expected an int, got {other:?}"),
    }
    drop(first);
    let mut second = scene_over(&disk);
    second.tick(2);
    assert_eq!(crafting(&mut second), "true");
    second.tick(8);
    assert_eq!(crafting(&mut second), "false");
}

fn s_tick_and_save(s: &mut Scene, ticks: u32) {
    s.tick(ticks);
    save_all(s);
}

#[test]
fn a_finished_crafting_writes_zero_ticks_remaining() {
    let disk = crafter_world(true, Some(3));
    let mut s = scene_over(&disk);
    s.tick(8);
    save_all(&mut s);
    assert_eq!(crafting(&mut s), "false");
    assert_eq!(
        entity_data(&disk, CRAFTER).get(CRAFTING_KEY),
        Some(&Tag::Int(0))
    );
}
