use rspigot_core::ports::ChunkGenerator;
use rspigot_core::worlds::{GeneratorSpec, LayerSpec, WorldKind, WorldSpec};
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, ChunkPos};

use super::WorldGenerator;

fn spec(generator: GeneratorSpec) -> WorldSpec {
    WorldSpec {
        name: "probe".to_owned(),
        kind: WorldKind::Overworld,
        seed: 7,
        generator,
        structures: false,
        persist: true,
    }
}

fn flat(biome: Option<&str>) -> GeneratorSpec {
    GeneratorSpec::Flat {
        layers: vec![LayerSpec {
            block: "minecraft:stone".to_owned(),
            height: 3,
        }],
        biome: biome.map(str::to_owned),
    }
}

fn biome_at_origin(spec: &WorldSpec) -> BiomeId {
    let generator = WorldGenerator::for_world(spec).expect("a generator");
    let column = generator.generate(&Dimension::overworld(), ChunkPos::new(0, 0));
    column.sections()[0].biome(0, 0, 0)
}

#[test]
fn a_flat_world_uses_the_requested_biome() {
    let desert = rspigot_data::registries::biome_id("minecraft:desert").expect("desert");
    assert_eq!(
        biome_at_origin(&spec(flat(Some("minecraft:desert")))),
        BiomeId(desert)
    );
}

#[test]
fn a_flat_world_without_a_biome_is_plains() {
    let plains = rspigot_data::registries::biome_id("minecraft:plains").expect("plains");
    assert_eq!(biome_at_origin(&spec(flat(None))), BiomeId(plains));
}

#[test]
fn an_unknown_flat_biome_is_an_error() {
    assert!(WorldGenerator::for_world(&spec(flat(Some("minecraft:nope")))).is_err());
}

#[test]
fn the_level_presets_build_noise_generators() {
    for generator in [GeneratorSpec::LargeBiomes, GeneratorSpec::Amplified] {
        assert!(matches!(
            WorldGenerator::for_world(&spec(generator)),
            Ok(WorldGenerator::Noise(_))
        ));
    }
}
