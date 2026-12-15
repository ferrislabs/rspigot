use rspigot_core::ports::{ChunkGenerator, PlaceFailure, PlaceRequest, PlacedBlock, TemplateInfo};
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{ChunkPos, Vec3};
use rspigot_nbt::Compound;
use rspigot_plugins::PluginGenerator;
use rspigot_worldgen::WorldGenerator;

pub enum WorldGen {
    Native(Box<WorldGenerator>),
    Plugin(PluginGenerator),
}

impl ChunkGenerator for WorldGen {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        match self {
            Self::Native(generator) => generator.generate(dimension, pos),
            Self::Plugin(generator) => generator.generate(dimension, pos),
        }
    }

    fn spawn_point(&self, dimension: &Dimension) -> Vec3 {
        match self {
            Self::Native(generator) => generator.spawn_point(dimension),
            Self::Plugin(generator) => generator.spawn_point(dimension),
        }
    }

    fn spawns_original_mobs(&self, dimension: &Dimension) -> bool {
        match self {
            Self::Native(generator) => generator.spawns_original_mobs(dimension),
            Self::Plugin(generator) => generator.spawns_original_mobs(dimension),
        }
    }

    fn structure_entities(&self, dimension: &Dimension, pos: ChunkPos) -> Vec<Compound> {
        match self {
            Self::Native(generator) => generator.structure_entities(dimension, pos),
            Self::Plugin(generator) => generator.structure_entities(dimension, pos),
        }
    }

    fn nearest_stronghold(&self, dimension: &Dimension, from: Vec3) -> Option<Vec3> {
        match self {
            Self::Native(generator) => generator.nearest_stronghold(dimension, from),
            Self::Plugin(generator) => generator.nearest_stronghold(dimension, from),
        }
    }

    fn nearest_structure(
        &self,
        dimension: &Dimension,
        from: Vec3,
        structure_id: &str,
    ) -> Option<(String, Vec3)> {
        match self {
            Self::Native(generator) => generator.nearest_structure(dimension, from, structure_id),
            Self::Plugin(generator) => generator.nearest_structure(dimension, from, structure_id),
        }
    }

    fn nearest_structures(
        &self,
        dimension: &Dimension,
        from: Vec3,
        structure_ids: &[String],
    ) -> Option<(String, Vec3)> {
        match self {
            Self::Native(generator) => generator.nearest_structures(dimension, from, structure_ids),
            Self::Plugin(generator) => generator.nearest_structures(dimension, from, structure_ids),
        }
    }

    fn knows_structure(&self, dimension: &Dimension, structure_id: &str) -> bool {
        match self {
            Self::Native(generator) => generator.knows_structure(dimension, structure_id),
            Self::Plugin(generator) => generator.knows_structure(dimension, structure_id),
        }
    }

    fn nearest_biome(
        &self,
        dimension: &Dimension,
        from: Vec3,
        biomes: &[String],
    ) -> Option<(String, Vec3)> {
        match self {
            Self::Native(generator) => generator.nearest_biome(dimension, from, biomes),
            Self::Plugin(generator) => generator.nearest_biome(dimension, from, biomes),
        }
    }

    fn place(
        &self,
        dimension: &Dimension,
        request: &PlaceRequest,
    ) -> Result<Vec<PlacedBlock>, PlaceFailure> {
        match self {
            Self::Native(generator) => generator.place(dimension, request),
            Self::Plugin(generator) => generator.place(dimension, request),
        }
    }

    fn template_names(&self) -> Vec<String> {
        match self {
            Self::Native(generator) => generator.template_names(),
            Self::Plugin(generator) => generator.template_names(),
        }
    }

    fn template_info(&self, id: &str) -> Option<TemplateInfo> {
        match self {
            Self::Native(generator) => generator.template_info(id),
            Self::Plugin(generator) => generator.template_info(id),
        }
    }
}

#[cfg(test)]
mod tests {
    use rspigot_core::worlds::{GeneratorName, GeneratorSpec, WorldKind, WorldSpec};
    use rspigot_plugins::GeneratorHub;

    use super::*;

    fn spec(generator: GeneratorSpec) -> WorldSpec {
        WorldSpec {
            name: "arena".to_owned(),
            kind: WorldKind::Overworld,
            seed: 7,
            generator,
            structures: false,
            persist: false,
        }
    }

    #[test]
    fn a_native_generator_answers_through_the_enum_like_the_generator_alone() {
        let world = spec(GeneratorSpec::Void);
        let alone = WorldGenerator::for_world(&world).unwrap();
        let wrapped = WorldGen::Native(Box::new(WorldGenerator::for_world(&world).unwrap()));
        let dimension = world.dimension();
        assert_eq!(
            wrapped.spawn_point(&dimension),
            alone.spawn_point(&dimension)
        );
        assert_eq!(
            wrapped.generate(&dimension, ChunkPos::new(0, 0)),
            alone.generate(&dimension, ChunkPos::new(0, 0))
        );
    }

    #[test]
    fn a_plugin_generator_that_nobody_provides_serves_an_unsaved_empty_chunk() {
        let world = spec(GeneratorSpec::Plugin(
            GeneratorName::parse("nobody").unwrap(),
        ));
        let wrapped = WorldGen::Plugin(GeneratorHub::default().generator("nobody", world.seed));
        let dimension = world.dimension();
        let column = wrapped.generate(&dimension, ChunkPos::new(2, 2));
        assert!(rspigot_core::plugins::generation::is_failed_column(&column));
        assert!(!wrapped.spawns_original_mobs(&dimension));
        assert!(
            wrapped
                .structure_entities(&dimension, ChunkPos::new(2, 2))
                .is_empty()
        );
    }
}
