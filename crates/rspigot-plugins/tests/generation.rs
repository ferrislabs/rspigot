use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rspigot_core::chunks::{ChunkJob, ChunkPool, ChunkResult, ChunkWorkers, HeldSaves, Priority};
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::plugins::ToPlugin;
use rspigot_core::ports::{
    ChunkGenerator as Port, ChunkStore, ClientLink, EntityStore, StoreError,
};
use rspigot_domain::chunk::{ChunkColumn, HeightmapKind};
use rspigot_domain::text::Component;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, ChunkPos, Identifier, Vec3};
use rspigot_nbt::Compound;
use rspigot_plugin::{
    BlockType, ChunkData, ChunkGenerator, GeneratorWorld, Plugin, Position, Server, listeners,
    provide, run_with_generators,
};
use rspigot_plugin_protocol::PROTOCOL_VERSION;
use rspigot_plugin_protocol::v1::plugin_host_client::PluginHostClient;
use rspigot_plugin_protocol::v1::{self, from_plugin, to_plugin};
use rspigot_plugins::{GeneratorHub, HostOptions, PluginGenerator, Roster, serve_supervised};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::Streaming;
use tonic::transport::Endpoint;

const SEED: i64 = 4242;
const GENERATED: &str = "Generated";
const DISK: &str = "Disk";
const SHORT_DEADLINE: Duration = Duration::from_millis(400);
const GENEROUS: Duration = Duration::from_secs(20);
const MARKER_HEIGHT: u16 = 129;
const STONE_HEIGHT: u16 = 128;

struct NoLink;

impl ClientLink for NoLink {
    fn send(&self, _event: ClientEvent) {}

    fn disconnect(&self, _reason: Component) {}

    fn is_connected(&self) -> bool {
        false
    }
}

struct Errors(Mutex<Vec<String>>);

struct Record<'a>(&'a mut String);

impl tracing::field::Visit for Record<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.push_str(&format!("{}={value:?} ", field.name()));
    }
}

impl tracing::Subscriber for &'static Errors {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() == tracing::Level::ERROR
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut line = String::new();
        event.record(&mut Record(&mut line));
        self.0.lock().unwrap().push(line);
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

fn errors() -> &'static Errors {
    static ERRORS: OnceLock<&'static Errors> = OnceLock::new();
    ERRORS.get_or_init(|| {
        let errors: &'static Errors = Box::leak(Box::new(Errors(Mutex::new(Vec::new()))));
        let _ = tracing::subscriber::set_global_default(errors);
        errors
    })
}

fn logged_errors_naming(generator: &str) -> usize {
    errors()
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|line| {
            line.contains(&format!("generator={generator:?}")) || line.contains(generator)
        })
        .count()
}

#[derive(Default)]
struct MemoryStore {
    chunks: Mutex<HashMap<(i32, i32), ChunkColumn>>,
}

impl ChunkStore for MemoryStore {
    fn load(&self, _: &Identifier, pos: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
        Ok(self.chunks.lock().unwrap().get(&(pos.x, pos.z)).cloned())
    }

    fn save(&self, _: &Identifier, chunk: &ChunkColumn) -> Result<(), StoreError> {
        let pos = chunk.pos();
        self.chunks
            .lock()
            .unwrap()
            .insert((pos.x, pos.z), chunk.clone());
        Ok(())
    }

    fn flush(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

impl EntityStore for MemoryStore {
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

struct Pattern {
    asked: Arc<AtomicUsize>,
}

impl ChunkGenerator for Pattern {
    fn generate(&self, world: &GeneratorWorld, _: i32, _: i32, data: &mut ChunkData) {
        self.asked.fetch_add(1, Ordering::SeqCst);
        data.fill((0, world.min_y, 0), (16, 64, 16), BlockType::Stone);
        data.set_block(0, 64, 0, BlockType::GoldBlock);
        data.fill_biome("minecraft:desert");
    }
}

const MOSAIC: [BlockType; 5] = [
    BlockType::Stone,
    BlockType::Dirt,
    BlockType::GoldBlock,
    BlockType::Glowstone,
    BlockType::Netherrack,
];
const MOSAIC_BIOMES: [&str; 3] = ["minecraft:plains", "minecraft:desert", "minecraft:swamp"];

struct Mosaic;

impl ChunkGenerator for Mosaic {
    fn generate(&self, _: &GeneratorWorld, _: i32, _: i32, data: &mut ChunkData) {
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..16 {
                    data.set_block(x, y, z, MOSAIC[(x + 3 * y + 7 * z) as usize % MOSAIC.len()]);
                    data.set_biome(
                        x,
                        y,
                        z,
                        MOSAIC_BIOMES[((x / 4) + (y / 4) + (z / 4)) as usize % 3],
                    );
                }
            }
        }
    }
}

struct Pinned;

impl ChunkGenerator for Pinned {
    fn generate(&self, _: &GeneratorWorld, _: i32, _: i32, _: &mut ChunkData) {}

    fn fixed_spawn(&self) -> Option<Position> {
        Some(Position {
            x: 12.5,
            y: 70.0,
            z: -3.5,
        })
    }
}

struct Meeting(Arc<Barrier>);

impl ChunkGenerator for Meeting {
    fn generate(&self, _: &GeneratorWorld, _: i32, _: i32, data: &mut ChunkData) {
        self.0.wait();
        data.fill((0, 0, 0), (16, 8, 16), BlockType::Stone);
    }
}

#[derive(Plugin)]
#[plugin(name = "painter", version = "1.0.0")]
struct Painter;

#[listeners]
impl Painter {
    async fn on_enable(&self, server: &Server) {
        server.message.broadcast("ready");
    }
}

struct Stage {
    address: SocketAddr,
    hub: GeneratorHub,
    heard: mpsc::UnboundedReceiver<()>,
    _stop: watch::Sender<bool>,
}

impl Stage {
    async fn start() -> Self {
        errors();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (inbound, inbox) = crossbeam_channel::unbounded::<Inbound<NoLink>>();
        let (stop, stopped) = watch::channel(false);
        let (witness, heard) = mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for message in inbox {
                match message {
                    Inbound::PluginConnected { outbox, .. } => {
                        outbox.send(ToPlugin::Accepted);
                        std::mem::forget(outbox);
                    }
                    Inbound::PluginMessage { .. } => {
                        let _ = witness.send(());
                    }
                    _ => {}
                }
            }
        });
        let hub = GeneratorHub::default();
        let mut options = HostOptions::new(None);
        options.generators = hub.clone();
        tokio::spawn(serve_supervised(
            listener,
            options,
            Roster::new(Vec::new()),
            inbound,
            stopped,
        ));
        Self {
            address,
            hub,
            heard,
            _stop: stop,
        }
    }

    fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    async fn ready(&mut self) {
        tokio::time::timeout(Duration::from_secs(10), self.heard.recv())
            .await
            .expect("the plugin announced itself")
            .expect("the host is running");
    }
}

fn workers(generator: PluginGenerator) -> (ChunkPool, ChunkWorkers, Arc<MemoryStore>) {
    let pool = ChunkPool::new(2);
    let store = Arc::new(MemoryStore::default());
    let attached = pool.attach(Arc::clone(&store), Arc::new(generator));
    (pool, attached, store)
}

fn arena() -> Arc<Dimension> {
    let mut dimension = Dimension::overworld();
    dimension.key = Identifier::parse("rspigot:arena").unwrap();
    Arc::new(dimension)
}

struct Loaded {
    chunk: ChunkColumn,
    source: String,
    read_only: bool,
}

fn ask(workers: &ChunkWorkers, dimension: &Arc<Dimension>, pos: ChunkPos) {
    workers.submit(
        Priority(1),
        ChunkJob::Load {
            dimension: Arc::clone(dimension),
            pos,
            mobs: None,
            held: HeldSaves::default(),
        },
    );
}

fn next_loaded(workers: &ChunkWorkers) -> Loaded {
    match workers.results().recv_timeout(Duration::from_secs(30)) {
        Ok(ChunkResult::Loaded {
            chunk,
            source,
            read_only,
            ..
        }) => Loaded {
            chunk: *chunk,
            source: format!("{source:?}"),
            read_only,
        },
        _ => panic!("expected a loaded chunk"),
    }
}

fn load(workers: &ChunkWorkers, dimension: &Arc<Dimension>, pos: ChunkPos) -> Loaded {
    ask(workers, dimension, pos);
    next_loaded(workers)
}

fn save(workers: &ChunkWorkers, dimension: &Arc<Dimension>, chunk: ChunkColumn) {
    workers.submit(
        Priority(1),
        ChunkJob::Save {
            dimension: Arc::clone(dimension),
            chunk: Arc::new(chunk),
            generation: workers.next_save_generation(),
        },
    );
    loop {
        match workers.results().recv_timeout(Duration::from_secs(10)) {
            Ok(ChunkResult::Saved { .. }) => return,
            Ok(_) => {}
            Err(_) => panic!("the chunk was not saved"),
        }
    }
}

fn sky_light(chunk: &ChunkColumn, x: usize, y: i32, z: usize) -> u8 {
    let index = ((y >> 4) - (chunk.height().min_y >> 4) + 1) as usize;
    chunk.light.sky[index]
        .as_ref()
        .map_or(0, |array| array.get(x, (y & 15) as usize, z))
}

fn gold() -> rspigot_domain::BlockStateId {
    rspigot_blocks::BlockKind::GoldBlock.default_state()
}

fn stone() -> rspigot_domain::BlockStateId {
    rspigot_blocks::BlockKind::Stone.default_state()
}

fn assert_the_pattern(loaded: &Loaded, lit: bool) {
    let chunk = &loaded.chunk;
    let section = &chunk.sections()[8];
    assert_eq!(section.block(0, 0, 0), gold());
    assert_eq!(section.block(1, 0, 0), rspigot_domain::BlockStateId::AIR);
    assert_eq!(chunk.sections()[7].block(5, 15, 5), stone());
    assert_eq!(chunk.sections()[0].block(5, 0, 5), stone());
    let desert = BiomeId(rspigot_data::registries::biome_id("minecraft:desert").unwrap());
    assert_eq!(section.biome(0, 0, 0), desert);
    assert_eq!(chunk.sections()[0].biome(3, 3, 3), desert);
    for kind in HeightmapKind::ALL {
        let map = chunk.heightmaps.get(kind).expect("a heightmap");
        assert_eq!(map.get(0, 0), MARKER_HEIGHT, "{kind:?} at the marker");
        assert_eq!(map.get(7, 7), STONE_HEIGHT, "{kind:?} elsewhere");
    }
    if lit {
        assert_eq!(sky_light(chunk, 0, 65, 0), 15);
        assert_eq!(sky_light(chunk, 7, 100, 7), 15);
        assert_eq!(sky_light(chunk, 7, 64, 7), 15);
        assert_eq!(sky_light(chunk, 7, 10, 7), 0);
    }
}

fn start_painter(stage: &Stage, asked: &Arc<AtomicUsize>) {
    tokio::spawn(run_with_generators(
        Painter,
        stage.url(),
        None,
        provide(
            "pattern",
            Pattern {
                asked: Arc::clone(asked),
            },
        ),
    ));
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work).await.unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_generator_makes_a_chunk_with_exactly_its_pattern_heightmaps_and_sky_light() {
    let mut stage = Stage::start().await;
    let asked = Arc::new(AtomicUsize::new(0));
    start_painter(&stage, &asked);
    stage.ready().await;
    let generator = stage.hub.generator("pattern", SEED);
    let (_pool, workers, _store) = workers(generator);
    let dimension = arena();
    let loaded = blocking(move || load(&workers, &dimension, ChunkPos::new(3, -2))).await;
    assert_eq!(loaded.source, GENERATED);
    assert!(!loaded.read_only);
    assert_eq!(loaded.chunk.pos(), ChunkPos::new(3, -2));
    assert_the_pattern(&loaded, true);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_missing_chunk_is_generated_once_and_a_saved_chunk_is_loaded_not_asked_again() {
    let mut stage = Stage::start().await;
    let asked = Arc::new(AtomicUsize::new(0));
    start_painter(&stage, &asked);
    stage.ready().await;
    let (_pool, workers, store) = workers(stage.hub.generator("pattern", SEED));
    let dimension = arena();
    let counted = Arc::clone(&asked);
    blocking(move || {
        let first = load(&workers, &dimension, ChunkPos::new(0, 0));
        assert_eq!(first.source, GENERATED);
        assert_eq!(counted.load(Ordering::SeqCst), 1);
        save(&workers, &dimension, first.chunk);
        assert_eq!(store.chunks.lock().unwrap().len(), 1);
        let again = load(&workers, &dimension, ChunkPos::new(0, 0));
        assert_eq!(again.source, DISK);
        assert_the_pattern(&again, false);
        assert_eq!(counted.load(Ordering::SeqCst), 1);
        let neighbour = load(&workers, &dimension, ChunkPos::new(1, 0));
        assert_eq!(neighbour.source, GENERATED);
        assert_eq!(counted.load(Ordering::SeqCst), 2);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_chunk_of_many_blocks_and_biomes_arrives_cell_for_cell() {
    let mut stage = Stage::start().await;
    tokio::spawn(run_with_generators(
        Painter,
        stage.url(),
        None,
        provide("mosaic", Mosaic),
    ));
    stage.ready().await;
    let (_pool, workers, _store) = workers(stage.hub.generator("mosaic", SEED));
    let dimension = arena();
    let loaded = blocking(move || load(&workers, &dimension, ChunkPos::new(0, 0))).await;
    assert!(!loaded.read_only);
    let section = &loaded.chunk.sections()[4];
    for x in 0..16usize {
        for z in 0..16usize {
            for y in 0..16usize {
                let kind = MOSAIC[(x + 3 * y + 7 * z) % MOSAIC.len()];
                let expected = rspigot_blocks::BlockKind::from_name(kind.key())
                    .unwrap()
                    .default_state();
                assert_eq!(section.block(x, y, z), expected, "{x} {y} {z}");
                let biome = MOSAIC_BIOMES[((x / 4) + (y / 4) + (z / 4)) % 3];
                let expected = BiomeId(rspigot_data::registries::biome_id(biome).unwrap());
                assert_eq!(section.biome(x / 4, y / 4, z / 4), expected, "{x} {y} {z}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_chunks_are_generated_by_the_plugin_at_the_same_time() {
    let mut stage = Stage::start().await;
    tokio::spawn(run_with_generators(
        Painter,
        stage.url(),
        None,
        provide("meeting", Meeting(Arc::new(Barrier::new(2)))),
    ));
    stage.ready().await;
    let generator = stage.hub.generator("meeting", SEED).with_deadline(GENEROUS);
    let (_pool, workers, _store) = workers(generator);
    let dimension = arena();
    let both = blocking(move || {
        ask(&workers, &dimension, ChunkPos::new(0, 0));
        ask(&workers, &dimension, ChunkPos::new(1, 0));
        [next_loaded(&workers), next_loaded(&workers)]
    })
    .await;
    for loaded in &both {
        assert!(!loaded.read_only);
        assert_eq!(loaded.chunk.sections()[4].block(3, 3, 3), stone());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_generator_with_a_fixed_spawn_gives_it_and_one_without_gives_a_column_at_sea_level() {
    let mut stage = Stage::start().await;
    tokio::spawn(run_with_generators(
        Painter,
        stage.url(),
        None,
        provide("pinned", Pinned).and(
            "free",
            Pattern {
                asked: Arc::new(AtomicUsize::new(0)),
            },
        ),
    ));
    stage.ready().await;
    let dimension = Dimension::overworld();
    assert_eq!(
        stage.hub.generator("pinned", SEED).spawn_point(&dimension),
        Vec3::new(12.5, 70.0, -3.5)
    );
    assert_eq!(
        stage.hub.generator("free", SEED).spawn_point(&dimension),
        Vec3::new(0.5, f64::from(dimension.sea_level), 0.5)
    );
}

struct Raw {
    says: mpsc::UnboundedSender<v1::FromPlugin>,
    hears: Streaming<v1::ToPlugin>,
}

impl Raw {
    async fn connect(stage: &Stage, generator: &str) -> Self {
        let (says, said) = mpsc::unbounded_channel();
        let hello = v1::Hello {
            protocol_version: PROTOCOL_VERSION,
            name: format!("raw-{generator}"),
            version: "0.1.0".to_owned(),
            ..Default::default()
        };
        says.send(plain(from_plugin::Body::Hello(hello))).unwrap();
        let channel = Endpoint::from_shared(stage.url())
            .unwrap()
            .connect()
            .await
            .unwrap();
        let mut hears = PluginHostClient::new(channel)
            .connect(UnboundedReceiverStream::new(said))
            .await
            .unwrap()
            .into_inner();
        let accepted = hears.message().await.unwrap().unwrap();
        assert!(matches!(accepted.body, Some(to_plugin::Body::Accepted(_))));
        says.send(plain(from_plugin::Body::RegisterGenerator(
            v1::RegisterGenerator {
                name: generator.to_owned(),
                spawn: None,
            },
        )))
        .unwrap();
        says.send(plain(from_plugin::Body::Server(v1::ServerOrder {
            order: Some(v1::server_order::Order::Broadcast("ready".to_owned())),
        })))
        .unwrap();
        Self { says, hears }
    }

    async fn request(&mut self) -> v1::GenerateChunk {
        loop {
            let message = tokio::time::timeout(Duration::from_secs(10), self.hears.message())
                .await
                .expect("a request in time")
                .unwrap()
                .expect("the stream is open");
            if let Some(to_plugin::Body::GenerateChunk(request)) = message.body {
                return request;
            }
        }
    }

    fn answer(&self, chunk: v1::GeneratedChunk) {
        self.says
            .send(plain(from_plugin::Body::Generated(chunk)))
            .unwrap();
    }
}

fn plain(body: from_plugin::Body) -> v1::FromPlugin {
    v1::FromPlugin {
        body: Some(body),
        origin: None,
        request: None,
        in_world: None,
    }
}

fn uniform_section(block: &str) -> v1::GeneratedSection {
    v1::GeneratedSection {
        blocks: Some(v1::GeneratedBlocks {
            palette: vec![v1::BlockState {
                block: block.to_owned(),
                properties: Vec::new(),
            }],
            indices: Vec::new(),
        }),
        biomes: Some(v1::GeneratedBiomes {
            palette: vec!["minecraft:plains".to_owned()],
            indices: Vec::new(),
        }),
    }
}

fn reply(request: u64, sections: Vec<v1::GeneratedSection>) -> v1::GeneratedChunk {
    v1::GeneratedChunk {
        request,
        sections,
        failure: None,
    }
}

fn good(request: &v1::GenerateChunk) -> v1::GeneratedChunk {
    reply(
        request.request,
        (0..24)
            .map(|_| uniform_section("minecraft:stone"))
            .collect(),
    )
}

fn broken(request: &v1::GenerateChunk, kind: usize) -> v1::GeneratedChunk {
    let mut sections: Vec<v1::GeneratedSection> = (0..24)
        .map(|_| uniform_section("minecraft:stone"))
        .collect();
    match kind {
        0 => {
            sections.pop();
        }
        1 => sections[3] = uniform_section("minecraft:not_a_block"),
        _ => {
            sections[3] = v1::GeneratedSection {
                blocks: Some(v1::GeneratedBlocks {
                    palette: ["minecraft:air", "minecraft:stone", "minecraft:dirt"]
                        .map(|block| v1::BlockState {
                            block: block.to_owned(),
                            properties: Vec::new(),
                        })
                        .to_vec(),
                    indices: vec![u64::MAX; 128],
                }),
                ..uniform_section("minecraft:air")
            };
        }
    }
    reply(request.request, sections)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_malformed_reply_serves_an_empty_unsaved_chunk_and_the_next_load_asks_again() {
    let mut stage = Stage::start().await;
    let mut raw = Raw::connect(&stage, "malformed").await;
    stage.ready().await;
    let (_pool, workers, _store) = workers(stage.hub.generator("malformed", SEED));
    let workers = Arc::new(workers);
    let dimension = arena();
    for kind in 0..3 {
        let (asking, asked) = (Arc::clone(&workers), Arc::clone(&dimension));
        let outcome =
            tokio::task::spawn_blocking(move || load(&asking, &asked, ChunkPos::new(0, 0)));
        let request = raw.request().await;
        raw.answer(broken(&request, kind));
        let loaded = outcome.await.unwrap();
        assert!(loaded.read_only, "malformed kind {kind}");
        assert_eq!(loaded.source, GENERATED);
        assert!(loaded.chunk.sections().iter().all(|s| s.is_empty()));
    }
    let (asking, asked) = (Arc::clone(&workers), Arc::clone(&dimension));
    let outcome = tokio::task::spawn_blocking(move || load(&asking, &asked, ChunkPos::new(0, 0)));
    let request = raw.request().await;
    raw.answer(good(&request));
    let loaded = outcome.await.unwrap();
    assert!(!loaded.read_only);
    assert_eq!(loaded.chunk.sections()[3].block(1, 1, 1), stone());
    assert!(logged_errors_naming("malformed") >= 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_that_misses_the_deadline_is_cut_off_until_it_registers_again() {
    let mut stage = Stage::start().await;
    let mut raw = Raw::connect(&stage, "slow").await;
    stage.ready().await;
    let (_pool, workers, _store) = workers(
        stage
            .hub
            .generator("slow", SEED)
            .with_deadline(SHORT_DEADLINE),
    );
    let workers = Arc::new(workers);
    let dimension = arena();
    let (asking, asked) = (Arc::clone(&workers), Arc::clone(&dimension));
    let started = Instant::now();
    let outcome = tokio::task::spawn_blocking(move || load(&asking, &asked, ChunkPos::new(4, 4)));
    raw.request().await;
    let loaded = outcome.await.unwrap();
    assert!(started.elapsed() >= SHORT_DEADLINE);
    assert!(loaded.read_only);
    assert!(loaded.chunk.sections().iter().all(|s| s.is_empty()));
    let (asking, asked) = (Arc::clone(&workers), Arc::clone(&dimension));
    let started = Instant::now();
    let cut_off = tokio::task::spawn_blocking(move || load(&asking, &asked, ChunkPos::new(4, 4)))
        .await
        .unwrap();
    assert!(cut_off.read_only);
    assert!(started.elapsed() < SHORT_DEADLINE);
    let mut returned = Raw::connect(&stage, "slow").await;
    stage.ready().await;
    let (asking, asked) = (Arc::clone(&workers), Arc::clone(&dimension));
    let outcome = tokio::task::spawn_blocking(move || load(&asking, &asked, ChunkPos::new(4, 4)));
    let again = returned.request().await;
    returned.answer(good(&again));
    let loaded = outcome.await.unwrap();
    assert!(!loaded.read_only);
    assert_eq!(loaded.chunk.sections()[0].block(1, 1, 1), stone());
    assert!(logged_errors_naming("slow") >= 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_that_is_gone_fails_the_chunk_at_once_and_is_asked_again_when_it_returns() {
    let mut stage = Stage::start().await;
    let mut raw = Raw::connect(&stage, "vanishing").await;
    stage.ready().await;
    let (_pool, workers, _store) = workers(
        stage
            .hub
            .generator("vanishing", SEED)
            .with_deadline(GENEROUS),
    );
    let workers = Arc::new(workers);
    let dimension = arena();
    let (asking, asked) = (Arc::clone(&workers), Arc::clone(&dimension));
    let started = Instant::now();
    let outcome = tokio::task::spawn_blocking(move || load(&asking, &asked, ChunkPos::new(0, 0)));
    raw.request().await;
    drop(raw);
    let loaded = outcome.await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(loaded.read_only);
    assert!(!stage.hub.provides("vanishing"));
    let (asking, asked) = (Arc::clone(&workers), Arc::clone(&dimension));
    let loaded = tokio::task::spawn_blocking(move || load(&asking, &asked, ChunkPos::new(0, 0)))
        .await
        .unwrap();
    assert!(loaded.read_only);
    let mut returned = Raw::connect(&stage, "vanishing").await;
    stage.ready().await;
    let (asking, asked) = (Arc::clone(&workers), Arc::clone(&dimension));
    let outcome = tokio::task::spawn_blocking(move || load(&asking, &asked, ChunkPos::new(0, 0)));
    let request = returned.request().await;
    returned.answer(good(&request));
    let loaded = outcome.await.unwrap();
    assert!(!loaded.read_only);
    assert!(logged_errors_naming("vanishing") >= 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reply_the_plugin_reports_as_failed_serves_a_failed_chunk() {
    let mut stage = Stage::start().await;
    let mut raw = Raw::connect(&stage, "reporting").await;
    stage.ready().await;
    let (_pool, workers, _store) = workers(stage.hub.generator("reporting", SEED));
    let workers = Arc::new(workers);
    let dimension = arena();
    let (asking, asked) = (Arc::clone(&workers), Arc::clone(&dimension));
    let outcome = tokio::task::spawn_blocking(move || load(&asking, &asked, ChunkPos::new(0, 0)));
    let request = raw.request().await;
    raw.answer(v1::GeneratedChunk {
        request: request.request,
        sections: Vec::new(),
        failure: Some("out of ideas".to_owned()),
    });
    assert!(outcome.await.unwrap().read_only);
}
