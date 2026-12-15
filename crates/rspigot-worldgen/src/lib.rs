mod buffer;
mod carver;
mod classify;
mod climate;
mod datapack;
mod debug;
mod dimension;
mod dimension_type_data;
mod end;
mod end_spikes;
mod flat;
mod flat_presets;
mod flat_structures;
mod growth;
mod legacy;
mod locate;
mod nether;
mod noise;
mod overworld;
mod placing;
mod resources;
mod simplex;
mod structures;
mod temperature;
mod terrain;
mod void;
mod worldgen_pack;

use rspigot_core::ports::{ChunkGenerator, PlaceFailure, PlaceRequest, PlacedBlock};
use rspigot_core::worlds::{GeneratorSpec, WorldSpec};
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{ChunkPos, Vec3};
use rspigot_nbt::Compound;

pub use debug::DebugGenerator;
pub use dimension_type_data::DimensionTypeData;
pub use flat::{FlatGenerator, FlatLayer, FlatSettings, FlatSettingsError, StructureOverrides};
pub use noise::{NoiseGenerator, NoiseOptions};
pub use structures::{LoadIssue, install_datapacks};
pub use void::VoidGenerator;

pub fn flat_preset(id: &str) -> Option<FlatSettings> {
    worldgen_pack::flat_preset(id)
}

pub fn flat_preset_ids() -> Vec<String> {
    worldgen_pack::flat_preset_ids()
}

pub fn dimension_type_data(type_id: &str) -> Option<DimensionTypeData> {
    worldgen_pack::type_data(type_id)
}

pub fn datapack_biome_spawns(biome: &str) -> Option<&'static rspigot_data::spawns::BiomeSpawns> {
    worldgen_pack::biome_data(biome).map(|data| data.spawns)
}

pub fn datapack_biome_attributes(biome: &str) -> Option<&'static serde_json::Value> {
    worldgen_pack::biome_data(biome).map(|data| &data.attributes)
}

pub fn datapack_biome_effects(biome: &str) -> Option<&'static serde_json::Value> {
    worldgen_pack::biome_data(biome).map(|data| &data.effects)
}

#[derive(Debug, Clone)]
pub enum WorldGenerator {
    Flat(FlatGenerator),
    Void(VoidGenerator),
    Noise(NoiseGenerator),
    Debug(DebugGenerator),
}

impl WorldGenerator {
    pub fn from_level_type(level_type: &str, seed: i64, generator_settings: &str) -> Self {
        let lowered = level_type.trim().to_ascii_lowercase();
        let name = lowered.strip_prefix("minecraft:").unwrap_or(&lowered);
        match name {
            "flat" | "superflat" => {
                let flat = if generator_settings.trim().is_empty() {
                    FlatGenerator::vanilla(seed)
                } else if let Some(settings) = worldgen_pack::flat_preset(generator_settings.trim())
                {
                    FlatGenerator::new(&settings, seed)
                        .unwrap_or_else(|_| FlatGenerator::vanilla(seed))
                } else {
                    FlatGenerator::from_json(generator_settings, seed)
                        .unwrap_or_else(|_| FlatGenerator::vanilla(seed))
                };
                Self::Flat(flat)
            }
            "flat_all_dimensions" => Self::Flat(FlatGenerator::vanilla(seed).in_every_dimension()),
            "void" => Self::Void(VoidGenerator::new(seed)),
            "debug_all_block_states" | "debug" => Self::Debug(DebugGenerator::new(seed)),
            "single_biome_surface" => {
                let biome = serde_json::from_str::<serde_json::Value>(generator_settings)
                    .ok()
                    .and_then(|settings| {
                        settings
                            .get("biome")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| "minecraft:plains".to_owned());
                NoiseGenerator::single_biome(seed, &biome)
                    .or_else(|| NoiseGenerator::single_biome(seed, "minecraft:plains"))
                    .map_or_else(|| Self::Noise(NoiseGenerator::new(seed)), Self::Noise)
            }
            "large_biomes" | "largebiomes" => Self::Noise(NoiseGenerator::with_options(
                seed,
                NoiseOptions::LARGE_BIOMES,
            )),
            "amplified" => Self::Noise(NoiseGenerator::with_options(seed, NoiseOptions::AMPLIFIED)),
            other => worldgen_pack::generator(&lowered)
                .or_else(|| worldgen_pack::generator(other))
                .and_then(|key| Self::from_pack(key, seed, true).ok())
                .unwrap_or_else(|| Self::Noise(NoiseGenerator::new(seed))),
        }
    }
}

impl WorldGenerator {
    #[must_use]
    pub fn with_structure_salts(
        self,
        overworld: &[(&str, i32)],
        nether: &[(&str, i32)],
        end: &[(&str, i32)],
    ) -> Self {
        match self {
            Self::Noise(noise) => Self::Noise(noise.with_structure_salts(overworld, nether, end)),
            Self::Flat(flat) => Self::Flat(flat.with_structure_salts(overworld)),
            other => other,
        }
    }

    pub fn for_world(spec: &WorldSpec) -> Result<Self, String> {
        let seed = spec.seed;
        match &spec.generator {
            GeneratorSpec::Plugin(name) => Err(format!(
                "the generator {} belongs to a plugin, not to the server",
                name.as_str()
            )),
            GeneratorSpec::Void => Ok(Self::Void(VoidGenerator::new(seed).in_every_dimension())),
            GeneratorSpec::Flat { layers, biome } => {
                let settings = FlatSettings {
                    biome: biome
                        .clone()
                        .unwrap_or_else(|| "minecraft:plains".to_owned()),
                    layers: layers
                        .iter()
                        .map(|layer| FlatLayer {
                            block: layer.block.clone(),
                            height: layer.height,
                        })
                        .collect(),
                    structure_overrides: FlatSettings::vanilla().structure_overrides,
                    features: false,
                    lakes: false,
                };
                FlatGenerator::new(&settings, seed)
                    .map(|flat| {
                        let flat = flat.in_every_dimension();
                        Self::Flat(if spec.structures {
                            flat
                        } else {
                            flat.without_structures()
                        })
                    })
                    .map_err(|error| error.to_string())
            }
            GeneratorSpec::Vanilla => Ok(Self::noise(seed, NoiseOptions::NORMAL, spec.structures)),
            GeneratorSpec::LargeBiomes => Ok(Self::noise(
                seed,
                NoiseOptions::LARGE_BIOMES,
                spec.structures,
            )),
            GeneratorSpec::Amplified => {
                Ok(Self::noise(seed, NoiseOptions::AMPLIFIED, spec.structures))
            }
            GeneratorSpec::Datapack(id) => {
                let key = match id.as_str() {
                    "minecraft:overworld" => {
                        worldgen_pack::PackGenerator::Noise("normal".to_owned())
                    }
                    "minecraft:large_biomes" => {
                        worldgen_pack::PackGenerator::Noise("large_biomes".to_owned())
                    }
                    "minecraft:amplified" => {
                        worldgen_pack::PackGenerator::Noise("amplified".to_owned())
                    }
                    other => worldgen_pack::generator(other).ok_or_else(|| {
                        format!("no noise settings and biome source named {other}")
                    })?,
                };
                Self::from_pack(key, seed, spec.structures)
            }
        }
    }

    fn from_pack(
        key: worldgen_pack::PackGenerator,
        seed: i64,
        structures: bool,
    ) -> Result<Self, String> {
        match key {
            worldgen_pack::PackGenerator::Noise(key) => Ok(match key.as_str() {
                "normal" => Self::noise(seed, NoiseOptions::NORMAL, structures),
                "large_biomes" => Self::noise(seed, NoiseOptions::LARGE_BIOMES, structures),
                "amplified" => Self::noise(seed, NoiseOptions::AMPLIFIED, structures),
                custom => {
                    let generator = NoiseGenerator::with_terrain_key(seed, custom);
                    Self::Noise(if structures {
                        generator
                    } else {
                        generator.without_structures()
                    })
                }
            }),
            worldgen_pack::PackGenerator::SingleBiome(biome) => {
                NoiseGenerator::single_biome(seed, &biome)
                    .map(|generator| {
                        Self::Noise(if structures {
                            generator
                        } else {
                            generator.without_structures()
                        })
                    })
                    .ok_or_else(|| format!("{biome} is not an overworld biome"))
            }
            worldgen_pack::PackGenerator::Flat(settings) => FlatGenerator::new(&settings, seed)
                .map(|flat| {
                    let flat = flat.in_every_dimension();
                    Self::Flat(if structures {
                        flat
                    } else {
                        flat.without_structures()
                    })
                })
                .map_err(|error| error.to_string()),
            worldgen_pack::PackGenerator::Debug => Ok(Self::Debug(DebugGenerator::new(seed))),
        }
    }

    fn noise(seed: i64, options: NoiseOptions, structures: bool) -> Self {
        let generator = NoiseGenerator::with_options(seed, options);
        Self::Noise(if structures {
            generator
        } else {
            generator.without_structures()
        })
    }
}

impl ChunkGenerator for WorldGenerator {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        match self {
            Self::Flat(generator) => generator.generate(dimension, pos),
            Self::Void(generator) => generator.generate(dimension, pos),
            Self::Noise(generator) => generator.generate(dimension, pos),
            Self::Debug(generator) => generator.generate(dimension, pos),
        }
    }

    fn spawn_point(&self, dimension: &Dimension) -> Vec3 {
        match self {
            Self::Flat(generator) => generator.spawn_point(dimension),
            Self::Void(generator) => generator.spawn_point(dimension),
            Self::Noise(generator) => generator.spawn_point(dimension),
            Self::Debug(generator) => generator.spawn_point(dimension),
        }
    }

    fn spawns_original_mobs(&self, dimension: &Dimension) -> bool {
        match self {
            Self::Noise(generator) => generator.spawns_original_mobs(dimension),
            Self::Flat(_) | Self::Void(_) | Self::Debug(_) => false,
        }
    }

    fn structure_entities(&self, dimension: &Dimension, pos: ChunkPos) -> Vec<Compound> {
        match self {
            Self::Flat(generator) => generator.structure_entities(dimension, pos),
            Self::Void(generator) => generator.structure_entities(dimension, pos),
            Self::Noise(generator) => generator.structure_entities(dimension, pos),
            Self::Debug(generator) => generator.structure_entities(dimension, pos),
        }
    }

    fn nearest_structure(
        &self,
        dimension: &Dimension,
        from: Vec3,
        structure_id: &str,
    ) -> Option<(String, Vec3)> {
        match self {
            Self::Noise(generator) => generator.nearest_structure(dimension, from, structure_id),
            Self::Flat(_) | Self::Void(_) | Self::Debug(_) => None,
        }
    }

    fn nearest_structures(
        &self,
        dimension: &Dimension,
        from: Vec3,
        structure_ids: &[String],
    ) -> Option<(String, Vec3)> {
        match self {
            Self::Noise(generator) => generator.nearest_structures(dimension, from, structure_ids),
            Self::Flat(_) | Self::Void(_) | Self::Debug(_) => None,
        }
    }

    fn knows_structure(&self, dimension: &Dimension, structure_id: &str) -> bool {
        match self {
            Self::Noise(generator) => generator.knows_structure(dimension, structure_id),
            Self::Flat(_) | Self::Void(_) | Self::Debug(_) => false,
        }
    }

    fn nearest_biome(
        &self,
        dimension: &Dimension,
        from: Vec3,
        biomes: &[String],
    ) -> Option<(String, Vec3)> {
        match self {
            Self::Noise(generator) => generator.nearest_biome(dimension, from, biomes),
            Self::Flat(_) | Self::Void(_) | Self::Debug(_) => None,
        }
    }

    fn template_names(&self) -> Vec<String> {
        structures::Library::current().blueprint_names()
    }

    fn template_info(&self, id: &str) -> Option<rspigot_core::ports::TemplateInfo> {
        let blueprint = structures::Library::current().blueprint(id)?;
        let (x, y, z) = blueprint.size;
        Some(rspigot_core::ports::TemplateInfo {
            size: [x, y, z],
            blocks: i32::try_from(blueprint.blocks.len()).unwrap_or(i32::MAX),
        })
    }

    fn place(
        &self,
        dimension: &Dimension,
        request: &PlaceRequest,
    ) -> Result<Vec<PlacedBlock>, PlaceFailure> {
        match self {
            Self::Noise(generator) => generator.place(dimension, request),
            Self::Flat(_) | Self::Void(_) | Self::Debug(_) => {
                placing::standalone(dimension, request)
            }
        }
    }

    fn nearest_stronghold(&self, dimension: &Dimension, from: Vec3) -> Option<Vec3> {
        match self {
            Self::Noise(generator) => generator.nearest_stronghold(dimension, from),
            Self::Flat(_) | Self::Void(_) | Self::Debug(_) => None,
        }
    }
}

#[cfg(test)]
mod flat_decoration_tests;
#[cfg(test)]
mod for_world_tests;
#[cfg(test)]
mod world_types_tests;
