mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::ports::{ChunkStore, EntityStore, StoreError};
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::{BlockPos, ChunkPos, Identifier};
use rspigot_entities::EntityKind;
use rspigot_nbt::{Compound, Tag};

const FAR: BlockPos = BlockPos::new(408, 64, 408);

fn run(s: &mut Scene, line: &str) -> CommandOutcome {
    let outcome = execute(&mut s.server, CommandSender::Console, line);
    s.server.deliver();
    outcome
}

fn far_scene() -> Scene {
    let server = configured_level(
        |config| {
            config.simulation_distance = 1;
            config.rules.random_tick_speed = 1_000;
        },
        |_| {},
    );
    let mut s = scene_on(server, &["Alice"], Vec::new());
    assert_eq!(
        run(&mut s, "forceload add 400 400"),
        CommandOutcome::Success
    );
    s.server.wait_for_spawn(Duration::from_secs(10));
    assert!(
        s.server.block_state_at(FAR).is_some(),
        "the chunk never loaded"
    );
    s
}

#[test]
fn a_forced_chunk_far_from_players_simulates_its_entities() {
    let mut s = far_scene();
    run(
        &mut s,
        "summon minecraft:item 408.5 70 408.5 {Item:{id:\"minecraft:stone\",count:1}}",
    );
    let before = s.server.entities_of(EntityKind::Item)[0].position.y;
    s.tick(20);
    let after = s.server.entities_of(EntityKind::Item)[0].position.y;
    assert!(after < before - 0.5, "{before} -> {after}");
}

#[test]
fn a_forced_chunk_far_from_players_runs_random_ticks() {
    let mut s = far_scene();
    run(
        &mut s,
        "setblock 408 64 408 minecraft:oak_leaves[distance=7,persistent=false]",
    );
    for _ in 0..40 {
        s.tick(1);
        if s.server
            .block_state_at(FAR)
            .is_some_and(|state| state.is_air())
        {
            return;
        }
    }
    panic!("the leaves never decayed");
}

const TICKETS: &str = "chunk_tickets";
const LEGACY: &str = "chunks";
const FAR_CHUNK: ChunkPos = ChunkPos::new(25, 25);

#[derive(Default)]
struct Disk {
    chunks: Mutex<HashMap<ChunkPos, ChunkColumn>>,
    data: Mutex<HashMap<String, Compound>>,
}

impl Disk {
    fn named(&self, name: &str) -> Option<Compound> {
        self.data.lock().unwrap().get(name).cloned()
    }

    fn seed(&self, name: &str, data: Compound) {
        self.data.lock().unwrap().insert(name.to_owned(), data);
    }
}

impl ChunkStore for Disk {
    fn load(&self, _: &Identifier, pos: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
        Ok(self.chunks.lock().unwrap().get(&pos).cloned())
    }

    fn save(&self, _: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
        self.chunks
            .lock()
            .unwrap()
            .insert(chunk.pos(), chunk.clone());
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

    fn load_world_data(&self, _: &Identifier, name: &str) -> Result<Option<Compound>, StoreError> {
        Ok(self.named(name))
    }

    fn save_world_data(
        &self,
        _: &Identifier,
        name: &str,
        data: &Compound,
    ) -> Result<(), StoreError> {
        self.seed(name, data.clone());
        Ok(())
    }
}

fn scene_over(disk: &Arc<Disk>) -> Scene {
    let mut server: Server<Link> = Server::new(
        GameConfig {
            view_distance: 3,
            chunk_workers: 2,
            spawn_protection: 0,
            simulation_distance: 1,
            ..GameConfig::default()
        },
        LevelData {
            spawn_mobs: false,
            forced_chunks: disk.named(TICKETS).or_else(|| disk.named(LEGACY)),
            ..LevelData::default()
        },
        Arc::clone(disk),
        Arc::new(Floor),
        StatusBoard::new(20),
    );
    server.wait_for_spawn(Duration::from_secs(10));
    scene_on(server, &[], Vec::new())
}

fn save_all(s: &mut Scene) {
    run(s, "save-all flush");
    for _ in 0..50 {
        s.tick(1);
    }
}

fn forced_ticket(kind: &str, pos: ChunkPos, ticks_left: i64) -> Tag {
    Tag::Compound(
        Compound::new()
            .with("type", kind)
            .with("level", 31)
            .with("ticks_left", ticks_left)
            .with("chunk_pos", Tag::IntArray(vec![pos.x, pos.z])),
    )
}

fn far_loaded(s: &mut Scene) -> bool {
    s.tick(2);
    s.server.block_state_at(FAR).is_some()
}

#[test]
fn a_forced_chunk_is_saved_in_the_chunk_tickets_file_and_survives_a_restart() {
    let disk = Arc::new(Disk::default());
    let mut first = scene_over(&disk);
    assert_eq!(
        run(&mut first, "forceload add 400 400"),
        CommandOutcome::Success
    );
    save_all(&mut first);
    let written = disk.named(TICKETS).expect("the chunk_tickets file");
    let tickets = written.get_list("tickets").expect("tickets");
    assert_eq!(
        tickets,
        [forced_ticket("minecraft:forced", FAR_CHUNK, 0)].as_slice()
    );
    assert!(disk.named(LEGACY).is_none());
    drop(first);
    let mut second = scene_over(&disk);
    assert!(far_loaded(&mut second));
}

#[test]
fn a_world_with_only_the_legacy_chunks_file_keeps_its_forced_chunks_and_migrates_them() {
    let disk = Arc::new(Disk::default());
    disk.seed(
        LEGACY,
        Compound::new().with("Forced", Tag::LongArray(vec![(25_i64 << 32) | 25])),
    );
    let mut s = scene_over(&disk);
    assert!(far_loaded(&mut s));
    save_all(&mut s);
    let written = disk.named(TICKETS).expect("the chunk_tickets file");
    assert_eq!(
        written.get_list("tickets"),
        Some([forced_ticket("minecraft:forced", FAR_CHUNK, 0)].as_slice())
    );
    assert!(!written.contains_key("Forced"));
}

#[test]
fn a_chunk_tickets_file_written_by_vanilla_loads_and_keeps_its_other_tickets() {
    let disk = Arc::new(Disk::default());
    let portal = forced_ticket("minecraft:portal", ChunkPos::new(3, 3), 120);
    disk.seed(
        TICKETS,
        Compound::new().with(
            "tickets",
            Tag::List(vec![
                forced_ticket("minecraft:forced", FAR_CHUNK, 0),
                portal.clone(),
            ]),
        ),
    );
    let mut s = scene_over(&disk);
    assert!(far_loaded(&mut s));
    save_all(&mut s);
    let written = disk.named(TICKETS).expect("the chunk_tickets file");
    let tickets = written.get_list("tickets").expect("tickets");
    assert_eq!(tickets.len(), 2);
    assert!(tickets.contains(&portal));
    assert!(tickets.contains(&forced_ticket("minecraft:forced", FAR_CHUNK, 0)));
}
