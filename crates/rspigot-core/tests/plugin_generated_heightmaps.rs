use rspigot_core::plugins::generation::heightmaps_of;
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::worlds::{GeneratorSpec, LayerSpec, WorldKind, WorldSpec};
use rspigot_domain::ChunkPos;
use rspigot_domain::chunk::HeightmapKind;
use rspigot_worldgen::WorldGenerator;

fn flat(layers: &[(&str, u32)]) -> WorldSpec {
    WorldSpec {
        name: "maps".to_owned(),
        kind: WorldKind::Overworld,
        seed: 3,
        generator: GeneratorSpec::Flat {
            layers: layers
                .iter()
                .map(|(block, height)| LayerSpec {
                    block: (*block).to_owned(),
                    height: *height,
                })
                .collect(),
            biome: None,
        },
        structures: false,
        persist: false,
    }
}

#[test]
fn the_maps_of_a_column_match_the_ones_the_flat_generator_writes() {
    for layers in [
        vec![("minecraft:bedrock", 1), ("minecraft:water", 4)],
        vec![
            ("minecraft:bedrock", 1),
            ("minecraft:dirt", 2),
            ("minecraft:grass_block", 1),
        ],
        vec![("minecraft:stone", 3), ("minecraft:short_grass", 1)],
    ] {
        let spec = flat(&layers);
        let generator = WorldGenerator::for_world(&spec).expect("a flat generator");
        let column = generator.generate(&spec.dimension(), ChunkPos::new(0, 0));
        let computed = heightmaps_of(&column);
        for kind in HeightmapKind::ALL {
            assert_eq!(
                computed.get(kind),
                column.heightmaps.get(kind),
                "{kind:?} for {layers:?}"
            );
        }
    }
}
