mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::chunks::ChunkManagerConfig;
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::Inbound;
use rspigot_core::plugins::{Answer, BlockOrder, Order, Question};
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

#[derive(Clone, Copy)]
struct Rig {
    x: i32,
    z: i32,
}

const NEAR: Rig = Rig { x: 3, z: 3 };
const FAR: Rig = Rig { x: 403, z: 403 };

impl Rig {
    fn piston(self) -> BlockPos {
        BlockPos::new(self.x, 64, self.z)
    }

    fn power(self) -> BlockPos {
        BlockPos::new(self.x, 64, self.z - 1)
    }

    fn at(self, dx: i32) -> BlockPos {
        BlockPos::new(self.x + dx, 64, self.z)
    }
}

fn put(s: &mut Scene, pos: BlockPos, kind: &str, properties: &[(&str, &str)]) {
    s.act(Order::Block {
        pos,
        order: BlockOrder::SetWith {
            kind: kind.to_owned(),
            properties: properties
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        },
    });
}

fn kind_at(s: &mut Scene, pos: BlockPos) -> String {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state.kind,
        other => panic!("expected a block, got {other:?}"),
    }
}

fn prop(s: &mut Scene, pos: BlockPos, name: &str) -> String {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state
            .properties
            .into_iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
            .unwrap_or_default(),
        other => panic!("expected a block, got {other:?}"),
    }
}

fn piston(s: &mut Scene, rig: Rig, kind: &str) {
    put(
        s,
        rig.piston(),
        kind,
        &[("facing", "east"), ("extended", "false")],
    );
}

fn save_all(s: &mut Scene) {
    assert_eq!(
        execute(&mut s.server, CommandSender::Console, "save-all flush"),
        CommandOutcome::Success
    );
    s.server.deliver();
}

fn restart(first: Scene, disk: &Arc<Disk>) -> Scene {
    drop(first);
    scene_over(disk)
}

fn pushing(s: &mut Scene, rig: Rig) {
    put(s, rig.at(1), "minecraft:stone", &[]);
    piston(s, rig, "minecraft:piston");
    put(s, rig.power(), "minecraft:redstone_block", &[]);
    s.tick(1);
    assert_eq!(kind_at(s, rig.at(1)), "minecraft:moving_piston");
}

fn pushed_arrives(s: &mut Scene, rig: Rig) {
    s.tick(6);
    assert_eq!(kind_at(s, rig.at(2)), "minecraft:stone");
    assert_eq!(kind_at(s, rig.at(1)), "minecraft:piston_head");
    assert_eq!(prop(s, rig.piston(), "extended"), "true");
}

fn pulling(s: &mut Scene, rig: Rig) {
    put(s, rig.at(1), "minecraft:stone", &[]);
    piston(s, rig, "minecraft:sticky_piston");
    put(s, rig.power(), "minecraft:redstone_block", &[]);
    s.tick(8);
    assert_eq!(kind_at(s, rig.at(2)), "minecraft:stone");
    put(s, rig.power(), "minecraft:air", &[]);
    s.tick(1);
    assert_eq!(kind_at(s, rig.at(1)), "minecraft:moving_piston");
}

fn pulled_arrives(s: &mut Scene, rig: Rig) {
    s.tick(6);
    assert_eq!(kind_at(s, rig.at(1)), "minecraft:stone");
    assert_eq!(kind_at(s, rig.at(2)), "minecraft:air");
    assert_eq!(prop(s, rig.piston(), "extended"), "false");
}

#[test]
fn a_pushed_block_in_transit_arrives_after_a_save_and_restart() {
    let disk = Arc::new(Disk::default());
    let mut first = scene_over(&disk);
    pushing(&mut first, NEAR);
    save_all(&mut first);
    let mut second = restart(first, &disk);
    assert_eq!(kind_at(&mut second, NEAR.at(2)), "minecraft:moving_piston");
    pushed_arrives(&mut second, NEAR);
}

#[test]
fn a_block_pulled_by_a_sticky_piston_arrives_after_a_save_and_restart() {
    let disk = Arc::new(Disk::default());
    let mut first = scene_over(&disk);
    pulling(&mut first, NEAR);
    save_all(&mut first);
    let mut second = restart(first, &disk);
    pulled_arrives(&mut second, NEAR);
}

#[test]
fn the_world_stopping_during_a_move_does_not_lose_the_block() {
    let disk = Arc::new(Disk::default());
    let mut first = scene_over(&disk);
    pushing(&mut first, NEAR);
    let (sender, inbox) = crossbeam_channel::unbounded::<Inbound<Link>>();
    sender.send(Inbound::Shutdown).unwrap();
    first.server.run(&inbox);
    drop(sender);
    let mut second = scene_over(&disk);
    pushed_arrives(&mut second, NEAR);
}

#[test]
fn a_chunk_unloaded_and_reloaded_during_a_move_finishes_it() {
    let disk = Arc::new(Disk::default());
    let mut s = scene_over(&disk);
    assert_eq!(
        execute(
            &mut s.server,
            CommandSender::Console,
            "forceload add 400 400"
        ),
        CommandOutcome::Success
    );
    s.server.wait_for_spawn(WAIT);
    s.tick(2);
    pushing(&mut s, FAR);
    execute(
        &mut s.server,
        CommandSender::Console,
        "forceload remove 400 400",
    );
    for _ in 0..200 {
        if s.server.block_state_at(FAR.at(1)).is_none() {
            break;
        }
        s.tick(1);
    }
    assert!(s.server.block_state_at(FAR.at(1)).is_none());
    execute(
        &mut s.server,
        CommandSender::Console,
        "forceload add 400 400",
    );
    s.server.wait_for_spawn(WAIT);
    s.tick(1);
    assert!(s.server.block_state_at(FAR.at(1)).is_some());
    pushed_arrives(&mut s, FAR);
}

#[test]
fn a_saved_move_writes_the_vanilla_piston_block_entity() {
    let disk = Arc::new(Disk::default());
    let mut s = scene_over(&disk);
    pushing(&mut s, NEAR);
    save_all(&mut s);
    let chunk = disk.chunk(HOME).expect("saved");
    let stone = chunk.block_entity(NEAR.at(2)).expect("the pushed block");
    assert_eq!(stone.kind.as_str(), "minecraft:piston");
    let state = stone.data.get_compound("blockState").expect("blockState");
    assert_eq!(state.get_str("Name"), Some("minecraft:stone"));
    assert_eq!(stone.data.get("facing"), Some(&Tag::Byte(5)));
    assert!(matches!(stone.data.get("progress"), Some(Tag::Float(_))));
    assert_eq!(stone.data.get("extending"), Some(&Tag::Byte(1)));
    assert_eq!(stone.data.get("source"), Some(&Tag::Byte(0)));
    let head = chunk.block_entity(NEAR.at(1)).expect("the head");
    assert_eq!(head.kind.as_str(), "minecraft:piston");
    assert_eq!(head.data.get("source"), Some(&Tag::Byte(1)));
    let head_state = head.data.get_compound("blockState").expect("blockState");
    assert_eq!(head_state.get_str("Name"), Some("minecraft:piston_head"));
    let properties = head_state.get_compound("Properties").expect("Properties");
    assert_eq!(properties.get_str("facing"), Some("east"));
    assert_eq!(properties.get_str("type"), Some("normal"));
}

#[test]
fn a_finished_move_leaves_no_piston_block_entity_behind() {
    let disk = Arc::new(Disk::default());
    let mut s = scene_over(&disk);
    pushing(&mut s, NEAR);
    pushed_arrives(&mut s, NEAR);
    save_all(&mut s);
    let chunk = disk.chunk(HOME).expect("saved");
    assert!(
        chunk
            .block_entities
            .iter()
            .all(|entity| entity.kind.as_str() != "minecraft:piston")
    );
}

fn moving_chunk(pos: BlockPos, with_entity: Option<Compound>) -> ChunkColumn {
    let mut chunk = Floor.generate(&Dimension::overworld(), pos.chunk());
    let state = BlockKind::MovingPiston
        .default_state()
        .with_property("facing", "east")
        .expect("facing");
    chunk.set_block(pos, state);
    if let Some(data) = with_entity {
        chunk.set_block_entity(BlockEntity {
            pos,
            kind: Identifier::minecraft("piston"),
            data,
        });
    }
    chunk
}

#[test]
fn a_piston_block_entity_written_by_vanilla_resumes_its_move() {
    let disk = Arc::new(Disk::default());
    let at = BlockPos::new(5, 64, 5);
    let data = Compound::new()
        .with(
            "blockState",
            Compound::new()
                .with("Name", "minecraft:oak_log")
                .with("Properties", Compound::new().with("axis", "x")),
        )
        .with("facing", 5_i8)
        .with("progress", 0.5_f32)
        .with("extending", true)
        .with("source", false);
    disk.put(moving_chunk(at, Some(data)));
    let mut s = scene_over(&disk);
    s.tick(6);
    assert_eq!(kind_at(&mut s, at), "minecraft:oak_log");
    assert_eq!(prop(&mut s, at, "axis"), "x");
}

#[test]
fn a_moving_block_with_no_data_is_removed_like_vanilla_does() {
    let disk = Arc::new(Disk::default());
    let at = BlockPos::new(5, 64, 5);
    disk.put(moving_chunk(at, None));
    let mut s = scene_over(&disk);
    s.tick(3);
    assert_eq!(kind_at(&mut s, at), "minecraft:air");
}
