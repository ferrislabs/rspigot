mod common;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use common::*;
use crossbeam_channel::{Receiver, unbounded};
use rspigot_core::commands::Weather;
use rspigot_core::events::PlayerInput;
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::plugins::events::PlayerRespawnPatch;
use rspigot_core::plugins::{
    ActionError, ActionErrorKind, Answer, BlockOrder, EventPatch, FromPlugin, Location, Order,
    PlayerOrder, Question, ServerOrder, ToPlugin, WorldOrder, WorldState,
};
use rspigot_core::ports::{ChunkStore, EntityStore, StoreError};
use rspigot_core::server::Server;
use rspigot_core::worlds::{
    GeneratorName, GeneratorSpec, LayerSpec, MAX_CREATED_WORLDS, WorldKind, WorldSpec, WorldsChange,
};
use rspigot_domain::ChunkPos;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::{BlockPos, Identifier, Vec3};
use rspigot_nbt::Compound;
use rspigot_worldgen::WorldGenerator;

fn factory(server: &mut Server<Link>, spec: &WorldSpec) -> Result<(), String> {
    let generator = WorldGenerator::for_world(spec)?;
    server.load_world(spec, Arc::new(generator), Arc::new(NoStore));
    Ok(())
}

fn key(name: &str) -> Identifier {
    Identifier::parse(&format!("rspigot:{name}")).expect("a valid identifier")
}

fn spec(name: &str, generator: GeneratorSpec) -> WorldSpec {
    WorldSpec {
        name: name.to_owned(),
        kind: WorldKind::Overworld,
        seed: 42,
        generator,
        structures: false,
        persist: true,
    }
}

fn layers() -> GeneratorSpec {
    GeneratorSpec::Flat {
        layers: vec![
            LayerSpec {
                block: "minecraft:bedrock".to_owned(),
                height: 1,
            },
            LayerSpec {
                block: "minecraft:stone".to_owned(),
                height: 3,
            },
        ],
        biome: None,
    }
}

fn scene_with_worlds() -> (Scene, Receiver<WorldsChange>) {
    let (sink, changes) = unbounded();
    let server = configured(|_| {})
        .with_world_factory(factory)
        .with_worlds_sink(sink);
    (scene_on(server, &["Alice"], Vec::new()), changes)
}

fn act(s: &mut Scene, order: Order) -> Answer {
    let request = next_request();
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

fn next_request() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(50_000);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn create(s: &mut Scene, spec: WorldSpec) -> Answer {
    act(s, Order::Server(ServerOrder::CreateWorld(spec)))
}

fn failure(answer: Answer) -> ActionError {
    match answer {
        Answer::Failed(error) => error,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn in_world(name: &str, order: Order) -> Order {
    Order::InWorld {
        world: key(name),
        order: Box::new(order),
    }
}

fn block_in(s: &mut Scene, name: &str, pos: BlockPos) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let answer = s.ask(Question::InWorld {
            world: key(name),
            question: Box::new(Question::Block(pos)),
        });
        match answer {
            Answer::Block(state) => return state.kind,
            Answer::NotFound if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            other => panic!("expected the block, got {other:?}"),
        }
    }
}

fn state_of(s: &mut Scene, name: &str) -> WorldState {
    match s.ask(Question::InWorld {
        world: key(name),
        question: Box::new(Question::World),
    }) {
        Answer::World(state) => state,
        other => panic!("expected a world state, got {other:?}"),
    }
}

fn biome_in(s: &mut Scene, name: &str, pos: BlockPos) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let answer = s.ask(Question::InWorld {
            world: key(name),
            question: Box::new(Question::BlockInfo(pos)),
        });
        match answer {
            Answer::BlockInfo(info) => return info.biome,
            Answer::NotFound if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            other => panic!("expected the block info, got {other:?}"),
        }
    }
}

fn listed(s: &mut Scene) -> Vec<WorldState> {
    match s.ask(Question::Worlds) {
        Answer::Worlds(worlds) => worlds,
        other => panic!("expected the worlds, got {other:?}"),
    }
}

fn flat_in(biome: Option<&str>) -> GeneratorSpec {
    let GeneratorSpec::Flat { layers, .. } = layers() else {
        unreachable!();
    };
    GeneratorSpec::Flat {
        layers,
        biome: biome.map(str::to_owned),
    }
}

fn travel(s: &mut Scene, world: &str) {
    let player = s.players[0].id;
    s.act(Order::Player {
        player,
        order: PlayerOrder::TeleportTo {
            world: world.to_owned(),
            position: Vec3::new(0.5, 80.0, 0.5),
            rotation: None,
        },
    });
}

#[test]
fn a_void_world_has_no_blocks() {
    let (mut s, _) = scene_with_worlds();
    assert_eq!(
        create(&mut s, spec("void", GeneratorSpec::Void)),
        Answer::WorldCreated("rspigot:void".to_owned())
    );
    for pos in [
        BlockPos::new(8, 63, 8),
        BlockPos::new(8, 0, 8),
        BlockPos::new(-9, -60, 5),
    ] {
        assert_eq!(block_in(&mut s, "void", pos), "minecraft:air", "{pos:?}");
    }
}

#[test]
fn a_flat_world_has_the_requested_layers() {
    let (mut s, _) = scene_with_worlds();
    create(&mut s, spec("flat", layers()));
    assert_eq!(
        block_in(&mut s, "flat", BlockPos::new(3, -64, 3)),
        "minecraft:bedrock"
    );
    for y in -63..=-61 {
        assert_eq!(
            block_in(&mut s, "flat", BlockPos::new(3, y, 3)),
            "minecraft:stone"
        );
    }
    assert_eq!(
        block_in(&mut s, "flat", BlockPos::new(3, -60, 3)),
        "minecraft:air"
    );
}

#[test]
fn deleting_a_world_with_a_player_is_refused() {
    let (mut s, _) = scene_with_worlds();
    create(&mut s, spec("arena", layers()));
    travel(&mut s, "rspigot:arena");
    assert_eq!(
        s.server.player_dimension(s.players[0].id),
        Some(key("arena"))
    );
    let refused = failure(act(
        &mut s,
        in_world("arena", Order::World(WorldOrder::Delete { files: false })),
    ));
    assert_eq!(refused.kind, ActionErrorKind::IncompatibleState);
    travel(&mut s, "minecraft:overworld");
    assert_eq!(
        act(
            &mut s,
            in_world("arena", Order::World(WorldOrder::Delete { files: false })),
        ),
        Answer::Done
    );
    let gone = s.ask(Question::InWorld {
        world: key("arena"),
        question: Box::new(Question::World),
    });
    assert_eq!(gone, Answer::NotFound);
}

#[test]
fn the_default_world_cannot_be_deleted() {
    let (mut s, _) = scene_with_worlds();
    let refused = failure(act(
        &mut s,
        Order::World(WorldOrder::Delete { files: true }),
    ));
    assert_eq!(refused.kind, ActionErrorKind::IncompatibleState);
}

#[test]
fn deleting_with_files_asks_the_adapter_to_erase_them() {
    let (mut s, changes) = scene_with_worlds();
    create(&mut s, spec("arena", layers()));
    assert_eq!(
        act(
            &mut s,
            in_world("arena", Order::World(WorldOrder::Delete { files: true })),
        ),
        Answer::Done
    );
    let last = changes.try_iter().last().expect("a change was published");
    assert!(last.worlds.is_empty());
    assert_eq!(last.erased, Some(key("arena")));
    assert!(last.retired.is_some());
}

#[test]
fn unloading_a_world_publishes_its_retirement_without_erasing() {
    let (mut s, changes) = scene_with_worlds();
    create(&mut s, spec("arena", layers()));
    assert_eq!(
        act(
            &mut s,
            in_world("arena", Order::World(WorldOrder::Delete { files: false })),
        ),
        Answer::Done
    );
    let last = changes.try_iter().last().expect("a change was published");
    assert_eq!(last.erased, None);
    assert!(last.retired.is_some());
}

struct SlowStore {
    saved: Mutex<Vec<ChunkPos>>,
}

impl SlowStore {
    fn new() -> Self {
        Self {
            saved: Mutex::new(Vec::new()),
        }
    }

    fn has_saved(&self, pos: ChunkPos) -> bool {
        self.saved.lock().unwrap().contains(&pos)
    }
}

impl ChunkStore for SlowStore {
    fn load(&self, _: &Identifier, _: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
        Ok(None)
    }

    fn save(&self, _: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
        std::thread::sleep(Duration::from_millis(200));
        self.saved.lock().unwrap().push(chunk.pos());
        Ok(())
    }

    fn flush(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

impl EntityStore for SlowStore {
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

macro_rules! slow_factory {
    ($store:ident, $factory:ident) => {
        static $store: OnceLock<Arc<SlowStore>> = OnceLock::new();

        fn $factory(server: &mut Server<Link>, spec: &WorldSpec) -> Result<(), String> {
            let generator = WorldGenerator::for_world(spec)?;
            let store = $store.get_or_init(|| Arc::new(SlowStore::new()));
            server.load_world(spec, Arc::new(generator), Arc::clone(store));
            Ok(())
        }
    };
}

slow_factory!(STORE_UNLOAD, factory_unload);
slow_factory!(STORE_RECREATE, factory_recreate);
slow_factory!(STORE_SHUTDOWN, factory_shutdown);

const EDITED: BlockPos = BlockPos::new(3, -60, 3);

fn scene_with_slow(
    factory: fn(&mut Server<Link>, &WorldSpec) -> Result<(), String>,
) -> (Scene, Receiver<WorldsChange>) {
    let (sink, changes) = unbounded();
    let server = configured(|_| {})
        .with_world_factory(factory)
        .with_worlds_sink(sink);
    (scene_on(server, &["Alice"], Vec::new()), changes)
}

fn edited_arena(s: &mut Scene) {
    create(s, spec("arena", layers()));
    block_in(s, "arena", EDITED);
    s.act(in_world(
        "arena",
        Order::Block {
            pos: EDITED,
            order: BlockOrder::Set("minecraft:gold_block".to_owned()),
        },
    ));
    assert_eq!(block_in(s, "arena", EDITED), "minecraft:gold_block");
}

fn unload_arena(s: &mut Scene) -> Duration {
    let started = Instant::now();
    assert_eq!(
        act(
            s,
            in_world("arena", Order::World(WorldOrder::Delete { files: false })),
        ),
        Answer::Done
    );
    started.elapsed()
}

#[test]
fn unloading_a_world_returns_before_its_slow_saves_finish() {
    let (mut s, changes) = scene_with_slow(factory_unload);
    edited_arena(&mut s);
    let store = STORE_UNLOAD.get().expect("the store was created");
    let took = unload_arena(&mut s);
    assert!(took < Duration::from_millis(100), "{took:?}");
    let retired = changes
        .try_iter()
        .last()
        .and_then(|change| change.retired)
        .expect("a retirement was published");
    retired.wait();
    assert!(retired.is_done());
    assert!(store.has_saved(EDITED.chunk()));
}

#[test]
fn recreating_an_unloaded_world_waits_for_its_pending_saves() {
    let (mut s, _changes) = scene_with_slow(factory_recreate);
    edited_arena(&mut s);
    let store = STORE_RECREATE.get().expect("the store was created");
    unload_arena(&mut s);
    assert!(matches!(
        create(&mut s, spec("arena", layers())),
        Answer::WorldCreated(_)
    ));
    assert!(store.has_saved(EDITED.chunk()));
}

#[test]
fn server_shutdown_waits_for_the_pools_in_retirement() {
    let (mut s, _changes) = scene_with_slow(factory_shutdown);
    edited_arena(&mut s);
    let store = STORE_SHUTDOWN.get().expect("the store was created");
    unload_arena(&mut s);
    let Scene { server, .. } = s;
    let (sender, inbox) = unbounded::<Inbound<Link>>();
    sender.send(Inbound::Shutdown).unwrap();
    server.run(&inbox);
    assert!(store.has_saved(EDITED.chunk()));
}

#[test]
fn a_created_world_survives_a_restart() {
    let (mut s, changes) = scene_with_worlds();
    create(&mut s, spec("arena", layers()));
    let saved = changes.try_iter().last().expect("the list was published");
    assert_eq!(saved.worlds, vec![spec("arena", layers())]);
    assert_eq!(saved.erased, None);
    drop(s);
    let mut server = configured(|_| {}).with_world_factory(factory);
    server.restore_worlds(saved.worlds);
    let mut s = scene_on(server, &["Alice"], Vec::new());
    assert_eq!(
        block_in(&mut s, "arena", BlockPos::new(3, -64, 3)),
        "minecraft:bedrock"
    );
    assert_eq!(state_of(&mut s, "arena").seed, 42);
}

fn refusing_plugin_generators(server: &mut Server<Link>, spec: &WorldSpec) -> Result<(), String> {
    match &spec.generator {
        GeneratorSpec::Plugin(name) => Err(format!("no plugin provides {}", name.as_str())),
        _ => factory(server, spec),
    }
}

fn plugin_world() -> WorldSpec {
    spec(
        "islands",
        GeneratorSpec::Plugin(GeneratorName::parse("islands").expect("a name")),
    )
}

#[test]
fn a_restored_world_goes_through_the_restoring_factory_not_the_creating_one() {
    let mut server = configured(|_| {}).with_world_factory(refusing_plugin_generators);
    server.restore_worlds_with(
        |server, spec| {
            server.load_world(
                spec,
                Arc::new(WorldGenerator::for_world(&spec_without_plugin(spec))?),
                Arc::new(NoStore),
            );
            Ok(())
        },
        vec![plugin_world()],
    );
    let mut s = scene_on(server, &["Alice"], Vec::new());
    assert_eq!(state_of(&mut s, "islands").seed, 42);
    let refused = failure(create(&mut s, spec("other", plugin_world().generator)));
    assert_eq!(refused.kind, ActionErrorKind::InvalidArgument);
}

fn spec_without_plugin(spec: &WorldSpec) -> WorldSpec {
    WorldSpec {
        generator: GeneratorSpec::Void,
        ..spec.clone()
    }
}

#[test]
fn names_must_be_valid_and_unique() {
    let (mut s, _) = scene_with_worlds();
    for bad in ["", "Arena", "a b", "../x", "x:y"] {
        let refused = failure(create(&mut s, spec(bad, GeneratorSpec::Void)));
        assert_eq!(refused.kind, ActionErrorKind::InvalidArgument, "{bad:?}");
    }
    create(&mut s, spec("arena", GeneratorSpec::Void));
    let refused = failure(create(&mut s, spec("arena", GeneratorSpec::Void)));
    assert_eq!(refused.kind, ActionErrorKind::InvalidArgument);
}

#[test]
fn the_number_of_created_worlds_is_limited() {
    let (mut s, _) = scene_with_worlds();
    for index in 0..MAX_CREATED_WORLDS {
        let name = format!("w{index}");
        assert!(matches!(
            create(&mut s, spec(&name, GeneratorSpec::Void)),
            Answer::WorldCreated(_)
        ));
    }
    let refused = failure(create(&mut s, spec("extra", GeneratorSpec::Void)));
    assert_eq!(refused.kind, ActionErrorKind::LimitReached);
}

#[test]
fn orders_and_reads_target_the_world_they_name() {
    let (mut s, _) = scene_with_worlds();
    create(&mut s, spec("arena", GeneratorSpec::Void));
    s.act(in_world(
        "arena",
        Order::World(WorldOrder::SetWeather(Weather::Rain)),
    ));
    assert!(state_of(&mut s, "arena").raining);
    let Answer::World(default) = s.ask(Question::World) else {
        panic!("expected the default world");
    };
    assert!(!default.raining);
    assert_eq!(state_of(&mut s, "arena").name, "arena");
}

#[test]
fn a_player_travels_between_worlds_and_back() {
    let (mut s, _) = scene_with_worlds();
    create(&mut s, spec("arena", layers()));
    let alice = s.players[0].clone();
    travel(&mut s, "rspigot:arena");
    assert_eq!(s.server.player_dimension(alice.id), Some(key("arena")));
    let respawns = |events: &[ClientEvent]| {
        events
            .iter()
            .filter(|event| matches!(event, ClientEvent::Respawn { .. }))
            .count()
    };
    assert_eq!(respawns(&alice.link.take()), 1);
    travel(&mut s, "minecraft:overworld");
    assert_eq!(
        s.server.player_dimension(alice.id),
        Some(Identifier::minecraft("overworld"))
    );
    assert_eq!(respawns(&alice.link.take()), 1);
}

fn stream_until(s: &mut Scene, player: &Player, wanted: rspigot_domain::ChunkPos) -> bool {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        s.tick(1);
        std::thread::sleep(Duration::from_millis(10));
        send_input(
            &mut s.server,
            player,
            PlayerInput::ChunkBatchReceived {
                chunks_per_tick: 9.0,
            },
        );
        if player
            .link
            .take()
            .iter()
            .any(|event| matches!(event, ClientEvent::Chunk { chunk, .. } if chunk.pos() == wanted))
        {
            return true;
        }
    }
    false
}

fn dead_in_arena() -> (Scene, Player) {
    let (sink, _changes) = unbounded();
    let server = configured(|_| {})
        .with_world_factory(factory)
        .with_worlds_sink(sink);
    let mut s = scene_on(
        server,
        &["Alice"],
        vec![deciding(1, rspigot_core::plugins::EventKind::PlayerRespawn)],
    );
    create(&mut s, spec("arena", layers()));
    travel(&mut s, "rspigot:arena");
    let alice = s.players[0].clone();
    let streamed = stream_until(&mut s, &alice, chunk_of(Vec3::new(0.5, 80.0, 0.5)));
    assert!(streamed, "the chunks were sent before the death");
    s.act(to(&alice, PlayerOrder::SetHealth(0.0)));
    assert_eq!(s.server.player_is_dead(alice.id), Some(true));
    alice.link.take();
    (s, alice)
}

fn chunk_of(position: Vec3) -> rspigot_domain::ChunkPos {
    rspigot_domain::BlockPos::new(
        position.x.floor() as i32,
        position.y.floor() as i32,
        position.z.floor() as i32,
    )
    .chunk()
}

fn respawn_in_arena(position: Vec3) -> Vec<ClientEvent> {
    let (mut s, alice) = dead_in_arena();
    send_input(&mut s.server, &alice, PlayerInput::Respawn);
    let asked = last_asked(&s.plugin, rspigot_core::plugins::EventKind::PlayerRespawn);
    let there = Location {
        world: "rspigot:arena".to_owned(),
        position,
        rotation: rspigot_domain::Rotation::default(),
    };
    rule_on(
        &mut s.server,
        1,
        asked.id,
        false,
        Some(EventPatch::PlayerRespawn(PlayerRespawnPatch {
            respawn_location: Some(there),
        })),
    );
    let mut events = alice.link.take();
    let deadline = Instant::now() + Duration::from_secs(20);
    let wanted = chunk_of(position);
    while Instant::now() < deadline
        && !events
            .iter()
            .any(|event| matches!(event, ClientEvent::Chunk { chunk, .. } if chunk.pos() == wanted))
    {
        s.tick(1);
        std::thread::sleep(Duration::from_millis(10));
        send_input(
            &mut s.server,
            &alice,
            PlayerInput::ChunkBatchReceived {
                chunks_per_tick: 9.0,
            },
        );
        events.extend(alice.link.take());
    }
    assert_eq!(s.server.player_is_dead(alice.id), Some(false));
    assert_eq!(s.server.player_dimension(alice.id), Some(key("arena")));
    events
}

fn assert_respawned_in_arena(events: &[ClientEvent], position: Vec3) {
    let respawn = events
        .iter()
        .position(|event| matches!(event, ClientEvent::Respawn { .. }))
        .expect("a respawn packet");
    let ClientEvent::Respawn { spawn, .. } = &events[respawn] else {
        unreachable!();
    };
    assert_eq!(spawn.dimension.key, key("arena"));
    let spawn_point = Vec3::new(0.5, 64.0, 0.5);
    for event in events {
        if let ClientEvent::Teleport { position: at, .. } = event {
            assert_ne!(*at, spawn_point, "no teleport to the overworld spawn");
        }
    }
    let wanted = chunk_of(position);
    assert!(
        events[respawn..].iter().any(
            |event| matches!(event, ClientEvent::Chunk { chunk, .. } if chunk.pos() == wanted)
        ),
        "the chunk around the respawn position is sent again"
    );
}

#[test]
fn a_respawn_inside_a_created_world_stays_in_it() {
    let position = Vec3::new(40.5, -59.0, 40.5);
    assert_respawned_in_arena(&respawn_in_arena(position), position);
}

#[test]
fn a_respawn_at_the_world_origin_sends_the_chunks_again() {
    let position = Vec3::new(0.5, -59.0, 0.5);
    assert_respawned_in_arena(&respawn_in_arena(position), position);
}

#[test]
fn the_world_list_names_the_current_world_first_then_the_created_ones() {
    let (mut s, _) = scene_with_worlds();
    let before = listed(&mut s);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].key, Identifier::minecraft("overworld"));
    create(&mut s, spec("zeta", layers()));
    create(&mut s, spec("arena", layers()));
    let worlds = listed(&mut s);
    let keys: Vec<_> = worlds.iter().map(|world| world.key.clone()).collect();
    assert_eq!(
        keys,
        vec![
            Identifier::minecraft("overworld"),
            key("arena"),
            key("zeta")
        ]
    );
    assert_eq!(worlds[1].name, "arena");
    assert_eq!(worlds[2].name, "zeta");
    assert_eq!(
        act(
            &mut s,
            in_world("arena", Order::World(WorldOrder::Delete { files: false })),
        ),
        Answer::Done
    );
    assert_eq!(
        act(
            &mut s,
            in_world("zeta", Order::World(WorldOrder::Delete { files: false })),
        ),
        Answer::Done
    );
    let after = listed(&mut s);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].key, Identifier::minecraft("overworld"));
}

#[test]
fn a_flat_world_takes_the_requested_biome() {
    let (mut s, _) = scene_with_worlds();
    create(&mut s, spec("dunes", flat_in(Some("minecraft:desert"))));
    assert_eq!(
        biome_in(&mut s, "dunes", BlockPos::new(3, -62, 3)),
        "minecraft:desert"
    );
}

#[test]
fn a_flat_world_without_a_biome_stays_in_plains() {
    let (mut s, _) = scene_with_worlds();
    create(&mut s, spec("meadow", flat_in(None)));
    assert_eq!(
        biome_in(&mut s, "meadow", BlockPos::new(3, -62, 3)),
        "minecraft:plains"
    );
}

#[test]
fn an_unknown_flat_biome_is_refused() {
    let (mut s, _) = scene_with_worlds();
    let refused = failure(create(
        &mut s,
        spec("nope", flat_in(Some("minecraft:nope"))),
    ));
    assert_eq!(refused.kind, ActionErrorKind::InvalidArgument);
    assert_eq!(listed(&mut s).len(), 1);
}

#[test]
fn the_large_biomes_and_amplified_presets_create_worlds() {
    let (mut s, _) = scene_with_worlds();
    assert_eq!(
        create(&mut s, spec("wide", GeneratorSpec::LargeBiomes)),
        Answer::WorldCreated("rspigot:wide".to_owned())
    );
    assert_eq!(
        create(&mut s, spec("tall", GeneratorSpec::Amplified)),
        Answer::WorldCreated("rspigot:tall".to_owned())
    );
    assert_eq!(listed(&mut s).len(), 3);
}
