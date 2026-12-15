mod common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use common::*;
use crossbeam_channel::{Receiver, unbounded};
use rspigot_blocks::BlockKind;
use rspigot_core::events::Inbound;
use rspigot_core::plugins::{
    Answer, BlockOrder, FromPlugin, Order, Question, ServerOrder, ToPlugin, WorldOrder,
};
use rspigot_core::ports::{ChunkGenerator, ChunkStore, EntityStore, StoreError};
use rspigot_core::server::Server;
use rspigot_core::worlds::{GeneratorSpec, WorldKind, WorldSpec, WorldsChange};
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::poi::PoiChunkData;
use rspigot_domain::{BlockPos, ChunkPos, Identifier, Vec3};
use rspigot_nbt::Compound;
use rspigot_worldgen::WorldGenerator;

static NEXT_REQUEST: AtomicU64 = AtomicU64::new(70_000);

const EDITED: BlockPos = BlockPos::new(3, -60, 3);
const STORED: BlockPos = BlockPos::new(5, -50, 5);

#[derive(Default)]
struct Recorder {
    writes: Mutex<Vec<String>>,
    stored: Mutex<Option<ChunkColumn>>,
}

impl Recorder {
    fn writes(&self) -> Vec<String> {
        self.writes.lock().unwrap().clone()
    }

    fn note(&self, what: &str) {
        self.writes.lock().unwrap().push(what.to_owned());
    }
}

impl ChunkStore for Recorder {
    fn load(&self, _: &Identifier, pos: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .as_ref()
            .filter(|column| column.pos() == pos)
            .cloned())
    }

    fn save(&self, _: &Identifier, _: &ChunkColumn) -> Result<(), StoreError> {
        self.note("chunk");
        Ok(())
    }

    fn flush(&self) -> Result<(), StoreError> {
        self.note("flush");
        Ok(())
    }
}

impl EntityStore for Recorder {
    fn load_entities(
        &self,
        _: &Identifier,
        _: ChunkPos,
    ) -> Result<Option<Vec<Compound>>, StoreError> {
        Ok(None)
    }

    fn save_entities(&self, _: &Identifier, _: ChunkPos, _: &[Compound]) -> Result<(), StoreError> {
        self.note("entities");
        Ok(())
    }

    fn save_poi(&self, _: &Identifier, _: ChunkPos, _: &PoiChunkData) -> Result<(), StoreError> {
        self.note("poi");
        Ok(())
    }

    fn save_world_data(&self, _: &Identifier, _: &str, _: &Compound) -> Result<(), StoreError> {
        self.note("data");
        Ok(())
    }
}

macro_rules! recorded {
    ($store:ident, $factory:ident) => {
        static $store: OnceLock<Arc<Recorder>> = OnceLock::new();

        fn $factory(server: &mut Server<Link>, spec: &WorldSpec) -> Result<(), String> {
            let generator = WorldGenerator::for_world(spec)?;
            let store = $store.get_or_init(|| Arc::new(Recorder::default()));
            server.load_world(spec, Arc::new(generator), Arc::clone(store));
            Ok(())
        }
    };
}

recorded!(STORE_TRANSIENT, factory_transient);
recorded!(STORE_PERSISTENT, factory_persistent);
recorded!(STORE_TEMPLATE, factory_template);

fn key() -> Identifier {
    Identifier::parse("rspigot:arena").expect("a valid identifier")
}

fn spec(persist: bool) -> WorldSpec {
    WorldSpec {
        name: "arena".to_owned(),
        kind: WorldKind::Overworld,
        seed: 42,
        generator: GeneratorSpec::Void,
        structures: false,
        persist,
    }
}

fn scene_with(
    factory: fn(&mut Server<Link>, &WorldSpec) -> Result<(), String>,
) -> (Scene, Receiver<WorldsChange>) {
    let (sink, changes) = unbounded();
    let server = configured(|_| {})
        .with_world_factory(factory)
        .with_worlds_sink(sink);
    (scene_on(server, &["Alice"], Vec::new()), changes)
}

fn act(s: &mut Scene, order: Order) -> Answer {
    let request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
    common::order(&mut s.server, 1, FromPlugin::Action { request, order });
    s.plugin
        .received()
        .into_iter()
        .find_map(|message| match message {
            ToPlugin::Answer {
                request: answered,
                answer,
            } if answered == request => Some(answer),
            _ => None,
        })
        .expect("the server answers the action")
}

fn in_arena(order: Order) -> Order {
    Order::InWorld {
        world: key(),
        order: Box::new(order),
    }
}

fn ask_arena(s: &mut Scene, question: Question) -> Answer {
    s.ask(Question::InWorld {
        world: key(),
        question: Box::new(question),
    })
}

fn wait_for_arena_block(s: &mut Scene, pos: BlockPos) -> String {
    for _ in 0..1000 {
        if let Answer::Block(state) = ask_arena(s, Question::Block(pos)) {
            return state.kind;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the block never answered");
}

fn busy_arena(s: &mut Scene, persist: bool) {
    assert_eq!(
        act(s, Order::Server(ServerOrder::CreateWorld(spec(persist)))),
        Answer::WorldCreated("rspigot:arena".to_owned())
    );
    wait_for_arena_block(s, EDITED);
    s.act(in_arena(Order::Block {
        pos: EDITED,
        order: BlockOrder::Set("minecraft:gold_block".to_owned()),
    }));
    let spawned = ask_arena(
        s,
        Question::Spawn {
            kind: "minecraft:pig".to_owned(),
            position: Vec3::new(3.5, -59.0, 3.5),
        },
    );
    assert!(matches!(spawned, Answer::Spawned(_)), "{spawned:?}");
    s.act(in_arena(Order::World(WorldOrder::Save)));
}

fn retire_and_shut_down(s: Scene, changes: &Receiver<WorldsChange>) {
    let mut s = s;
    assert_eq!(
        act(
            &mut s,
            in_arena(Order::World(WorldOrder::Delete { files: false }))
        ),
        Answer::Done
    );
    let retired = changes
        .try_iter()
        .last()
        .and_then(|change| change.retired)
        .expect("a retirement was published");
    retired.wait();
    let Scene { server, .. } = s;
    let (sender, inbox) = unbounded::<Inbound<Link>>();
    sender.send(Inbound::Shutdown).unwrap();
    server.run(&inbox);
}

#[test]
fn a_world_that_does_not_persist_records_no_write_of_any_kind() {
    let (mut s, changes) = scene_with(factory_transient);
    busy_arena(&mut s, false);
    retire_and_shut_down(s, &changes);
    let store = STORE_TRANSIENT.get().expect("the store was created");
    assert_eq!(store.writes(), Vec::<String>::new());
}

#[test]
fn a_world_that_persists_records_its_writes() {
    let (mut s, changes) = scene_with(factory_persistent);
    busy_arena(&mut s, true);
    retire_and_shut_down(s, &changes);
    let store = STORE_PERSISTENT.get().expect("the store was created");
    let writes = store.writes();
    assert!(writes.iter().any(|write| write == "chunk"), "{writes:?}");
    assert!(writes.iter().any(|write| write == "entities"), "{writes:?}");
}

#[test]
fn a_world_that_does_not_persist_still_loads_the_chunks_on_disk() {
    let store = STORE_TEMPLATE.get_or_init(|| Arc::new(Recorder::default()));
    let template = spec(false);
    let generator = WorldGenerator::for_world(&template).expect("a generator");
    let mut column = generator.generate(&template.dimension(), STORED.chunk());
    column.set_block(STORED, BlockKind::DiamondBlock.default_state());
    *store.stored.lock().unwrap() = Some(column);
    let (mut s, _changes) = scene_with(factory_template);
    assert_eq!(
        act(&mut s, Order::Server(ServerOrder::CreateWorld(spec(false)))),
        Answer::WorldCreated("rspigot:arena".to_owned())
    );
    assert_eq!(
        wait_for_arena_block(&mut s, STORED),
        "minecraft:diamond_block"
    );
    assert_eq!(store.writes(), Vec::<String>::new());
}

#[test]
fn the_world_state_tells_whether_the_world_persists() {
    for (persist, factory) in [
        (
            false,
            factory_transient as fn(&mut Server<Link>, &WorldSpec) -> Result<(), String>,
        ),
        (true, factory_persistent),
    ] {
        let (mut s, _changes) = scene_with(factory);
        assert!(matches!(
            act(
                &mut s,
                Order::Server(ServerOrder::CreateWorld(spec(persist)))
            ),
            Answer::WorldCreated(_)
        ));
        let Answer::World(state) = ask_arena(&mut s, Question::World) else {
            panic!("expected a world state");
        };
        assert_eq!(state.persist, persist);
    }
}
