mod fake_host;

use std::sync::{Arc, Barrier};

use fake_host::*;
use rspigot_plugin::{
    BlockType, ChunkData, ChunkGenerator, Error, GeneratorWorld, Plugin, Position, listeners,
    provide, run_with_generators,
};
use rspigot_plugin_protocol::v1::{self, from_plugin, to_plugin};

#[derive(Plugin)]
#[plugin(name = "painter", version = "1.0.0")]
struct Painter;

#[listeners]
impl Painter {}

struct Stripes;

impl ChunkGenerator for Stripes {
    fn generate(&self, world: &GeneratorWorld, x: i32, z: i32, data: &mut ChunkData) {
        data.fill((0, world.min_y, 0), (16, 64, 16), BlockType::Stone);
        data.set_block(0, 64, 0, BlockType::GoldBlock);
        data.set_biome(0, 64, 0, "minecraft:desert");
        if x == 9 && z == 9 {
            panic!("a broken generator");
        }
    }

    fn fixed_spawn(&self) -> Option<Position> {
        Some(Position {
            x: 0.5,
            y: 70.0,
            z: 0.5,
        })
    }
}

struct Meeting(Arc<Barrier>);

impl ChunkGenerator for Meeting {
    fn generate(&self, _: &GeneratorWorld, _: i32, _: i32, data: &mut ChunkData) {
        self.0.wait();
        data.set_block(0, 0, 0, BlockType::Stone);
    }
}

fn request(id: u64, generator: &str, x: i32, z: i32) -> to_plugin::Body {
    to_plugin::Body::GenerateChunk(v1::GenerateChunk {
        request: id,
        generator: generator.to_owned(),
        world: "rspigot:arena".to_owned(),
        seed: 5,
        dimension: v1::WorldDimension::Overworld as i32,
        min_y: -64,
        height: 384,
        x,
        z,
    })
}

async fn generated(session: &mut Session) -> v1::GeneratedChunk {
    match session.hear().await {
        from_plugin::Body::Generated(chunk) => chunk,
        other => panic!("expected a generated chunk, heard {other:?}"),
    }
}

#[tokio::test]
async fn a_plugin_registers_its_generators_with_their_fixed_spawn_after_it_is_accepted() {
    let mut host = Host::start().await;
    tokio::spawn(run_with_generators(
        Painter,
        host.url.clone(),
        None,
        provide("stripes", Stripes).and("meeting", Meeting(Arc::new(Barrier::new(1)))),
    ));
    let mut session = host.knock().await.accept();
    let mut registered = Vec::new();
    for _ in 0..2 {
        match session.hear().await {
            from_plugin::Body::RegisterGenerator(spec) => registered.push(spec),
            other => panic!("expected a registration, heard {other:?}"),
        }
    }
    registered.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(
        registered,
        vec![
            v1::RegisterGenerator {
                name: "meeting".to_owned(),
                spawn: None
            },
            v1::RegisterGenerator {
                name: "stripes".to_owned(),
                spawn: Some(v1::Vec3 {
                    x: 0.5,
                    y: 70.0,
                    z: 0.5
                })
            },
        ]
    );
}

#[tokio::test]
async fn a_requested_chunk_comes_back_as_palettes_and_packed_indices() {
    let mut host = Host::start().await;
    tokio::spawn(run_with_generators(
        Painter,
        host.url.clone(),
        None,
        provide("stripes", Stripes),
    ));
    let mut session = host.knock().await.accept();
    session.hear().await;
    session.say(request(11, "stripes", 1, 2));
    let chunk = generated(&mut session).await;
    assert_eq!(chunk.request, 11);
    assert_eq!(chunk.failure, None);
    assert_eq!(chunk.sections.len(), 24);
    let stone = |section: &v1::GeneratedSection| {
        let blocks = section.blocks.as_ref().unwrap();
        (blocks.palette.len(), blocks.indices.len())
    };
    assert_eq!(stone(&chunk.sections[0]), (1, 0));
    assert_eq!(
        chunk.sections[0].blocks.as_ref().unwrap().palette[0].block,
        "minecraft:stone"
    );
    assert_eq!(stone(&chunk.sections[23]), (1, 0));
    assert_eq!(
        chunk.sections[23].blocks.as_ref().unwrap().palette[0].block,
        "minecraft:air"
    );
    assert_eq!(stone(&chunk.sections[8]), (2, 64));
    let marked = chunk.sections[8].blocks.as_ref().unwrap();
    assert_eq!(marked.palette[0].block, "minecraft:gold_block");
    assert_eq!(marked.palette[1].block, "minecraft:air");
    let biomes = chunk.sections[8].biomes.as_ref().unwrap();
    assert_eq!(biomes.palette, ["minecraft:desert", "minecraft:plains"]);
    assert_eq!(biomes.indices, [u64::MAX << 1]);
}

#[tokio::test]
async fn a_generator_that_panics_or_is_unknown_answers_with_a_failure_not_silence() {
    let mut host = Host::start().await;
    tokio::spawn(run_with_generators(
        Painter,
        host.url.clone(),
        None,
        provide("stripes", Stripes),
    ));
    let mut session = host.knock().await.accept();
    session.hear().await;
    session.say(request(1, "stripes", 9, 9));
    let panicked = generated(&mut session).await;
    assert_eq!(panicked.request, 1);
    assert!(
        panicked
            .failure
            .is_some_and(|reason| reason.contains("panicked"))
    );
    assert!(panicked.sections.is_empty());
    session.say(request(2, "nothing", 0, 0));
    let unknown = generated(&mut session).await;
    assert_eq!(unknown.request, 2);
    assert!(
        unknown
            .failure
            .is_some_and(|reason| reason.contains("nothing"))
    );
    session.say(request(3, "stripes", 0, 0));
    assert_eq!(generated(&mut session).await.failure, None);
}

#[tokio::test]
async fn two_requests_are_generated_at_the_same_time() {
    let mut host = Host::start().await;
    tokio::spawn(run_with_generators(
        Painter,
        host.url.clone(),
        None,
        provide("meeting", Meeting(Arc::new(Barrier::new(2)))),
    ));
    let mut session = host.knock().await.accept();
    session.hear().await;
    session.say(request(1, "meeting", 0, 0));
    session.say(request(2, "meeting", 1, 0));
    let mut answered = vec![
        generated(&mut session).await.request,
        generated(&mut session).await.request,
    ];
    answered.sort_unstable();
    assert_eq!(answered, [1, 2]);
}

#[tokio::test]
async fn a_bad_or_repeated_generator_name_stops_the_plugin_before_it_connects() {
    for generators in [
        provide("Not A Name", Stripes).and("other", Stripes),
        provide("same", Stripes).and("same", Stripes),
    ] {
        let ended = run_with_generators(Painter, "http://127.0.0.1:1".to_owned(), None, generators)
            .await
            .unwrap_err();
        assert!(matches!(ended, Error::Generators(_)), "{ended}");
    }
}

#[test]
fn chunk_data_reads_back_what_was_set_and_ignores_what_is_outside_the_chunk() {
    let world = GeneratorWorld {
        name: "arena".to_owned(),
        seed: 1,
        dimension: rspigot_plugin::Dimension::Overworld,
        min_y: -64,
        height: 384,
    };
    let mut data = ChunkData::new(&world);
    assert_eq!(data.block(3, 10, 3).kind, BlockType::Air);
    data.set_block(3, 10, 3, BlockType::Dirt);
    data.set_block(16, 10, 3, BlockType::Dirt);
    data.set_block(3, 320, 3, BlockType::Dirt);
    data.set_block(3, -65, 3, BlockType::Dirt);
    assert_eq!(data.block(3, 10, 3).kind, BlockType::Dirt);
    assert_eq!(data.block(16, 10, 3).kind, BlockType::Air);
    assert_eq!((data.min_y(), data.max_y()), (-64, 320));
    data.fill((0, 0, 0), (4, 4, 4), BlockType::Stone);
    assert_eq!(data.block(3, 3, 3).kind, BlockType::Stone);
    assert_eq!(data.block(4, 3, 3).kind, BlockType::Air);
    assert_eq!(data.block(3, 4, 3).kind, BlockType::Air);
    assert_eq!(data.biome(1, 1, 1), "minecraft:plains");
    data.set_biome(5, 5, 5, "minecraft:desert");
    assert_eq!(data.biome(4, 4, 4), "minecraft:desert");
    assert_eq!(data.biome(8, 4, 4), "minecraft:plains");
    data.fill_biome("minecraft:swamp");
    assert_eq!(data.biome(4, 4, 4), "minecraft:swamp");
}
