use rspigot_domain::chunk::{
    Biomes, Blocks, ChunkColumn, ChunkSection, ChunkStatus, PaletteError, PalettedContainer,
};
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockStateId, ChunkPos};

use super::BlockState;
use super::block::state_with;
pub use super::surface_maps::heightmaps_of;

pub const MAX_BLOCK_PALETTE: usize = 4096;
pub const MAX_BIOME_PALETTE: usize = 64;
const MIN_PACKED_BITS: u8 = 1;
const FALLBACK_BIOME: &str = "minecraft:plains";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedBlocks {
    pub palette: Vec<BlockState>,
    pub indices: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedBiomes {
    pub palette: Vec<String>,
    pub indices: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedSection {
    pub blocks: GeneratedBlocks,
    pub biomes: GeneratedBiomes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedChunk {
    pub sections: Vec<GeneratedSection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationRequest {
    pub generator: String,
    pub world: String,
    pub seed: i64,
    pub dimension: GenerationDimension,
    pub min_y: i32,
    pub height: u32,
    pub x: i32,
    pub z: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationDimension {
    Overworld,
    Nether,
    End,
}

impl GenerationDimension {
    pub fn of(dimension: &Dimension) -> Self {
        match dimension.dimension_type.as_str() {
            "minecraft:the_nether" => Self::Nether,
            "minecraft:the_end" => Self::End,
            _ => Self::Overworld,
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum GenerationError {
    #[error("the reply holds {actual} sections, the world has {expected}")]
    SectionCount { expected: usize, actual: usize },
    #[error("section {section} has an empty {what} palette")]
    EmptyPalette { section: usize, what: &'static str },
    #[error("section {section} has {len} {what} palette entries, at most {max} fit")]
    PaletteTooLarge {
        section: usize,
        what: &'static str,
        len: usize,
        max: usize,
    },
    #[error("section {section} lists the same {what} twice: {entry}")]
    DuplicateEntry {
        section: usize,
        what: &'static str,
        entry: String,
    },
    #[error("section {section} names the unknown block state {state}")]
    UnknownBlockState { section: usize, state: String },
    #[error("section {section} names the unknown biome {biome}")]
    UnknownBiome { section: usize, biome: String },
    #[error("section {section} has indices for a {what} palette of one entry")]
    IndicesForSingleEntry { section: usize, what: &'static str },
    #[error("section {section} has bad {what} indices: {source}")]
    Indices {
        section: usize,
        what: &'static str,
        source: PaletteError,
    },
    #[error("the world has no sections")]
    NoSections,
    #[error("the plugin failed: {0}")]
    Plugin(String),
}

fn describe(state: &BlockState) -> String {
    if state.properties.is_empty() {
        return state.kind.clone();
    }
    let properties: Vec<String> = state
        .properties
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    format!("{}[{}]", state.kind, properties.join(","))
}

pub fn index_bits(palette_len: usize) -> u8 {
    let needed = palette_len.next_power_of_two().trailing_zeros() as u8;
    needed.max(MIN_PACKED_BITS)
}

fn block_container(
    section: usize,
    blocks: &GeneratedBlocks,
) -> Result<PalettedContainer<BlockStateId, Blocks>, GenerationError> {
    let len = blocks.palette.len();
    if len == 0 {
        return Err(GenerationError::EmptyPalette {
            section,
            what: "block",
        });
    }
    if len > MAX_BLOCK_PALETTE {
        return Err(GenerationError::PaletteTooLarge {
            section,
            what: "block",
            len,
            max: MAX_BLOCK_PALETTE,
        });
    }
    let mut states: Vec<BlockStateId> = Vec::with_capacity(len);
    for entry in &blocks.palette {
        let state = state_with(&entry.kind, &entry.properties).map_err(|_| {
            GenerationError::UnknownBlockState {
                section,
                state: describe(entry),
            }
        })?;
        if states.contains(&state) {
            return Err(GenerationError::DuplicateEntry {
                section,
                what: "block state",
                entry: describe(entry),
            });
        }
        states.push(state);
    }
    if len == 1 {
        if !blocks.indices.is_empty() {
            return Err(GenerationError::IndicesForSingleEntry {
                section,
                what: "block",
            });
        }
        return Ok(PalettedContainer::single(states[0]));
    }
    PalettedContainer::from_packed(states, index_bits(len), blocks.indices.clone()).map_err(
        |source| GenerationError::Indices {
            section,
            what: "block",
            source,
        },
    )
}

fn biome_container(
    section: usize,
    biomes: &GeneratedBiomes,
) -> Result<PalettedContainer<BiomeId, Biomes>, GenerationError> {
    let len = biomes.palette.len();
    if len == 0 {
        return Err(GenerationError::EmptyPalette {
            section,
            what: "biome",
        });
    }
    if len > MAX_BIOME_PALETTE {
        return Err(GenerationError::PaletteTooLarge {
            section,
            what: "biome",
            len,
            max: MAX_BIOME_PALETTE,
        });
    }
    let mut ids: Vec<BiomeId> = Vec::with_capacity(len);
    for name in &biomes.palette {
        let full = if name.contains(':') {
            name.clone()
        } else {
            format!("minecraft:{name}")
        };
        let id = rspigot_data::registries::biome_id(&full)
            .map(BiomeId)
            .ok_or_else(|| GenerationError::UnknownBiome {
                section,
                biome: name.clone(),
            })?;
        if ids.contains(&id) {
            return Err(GenerationError::DuplicateEntry {
                section,
                what: "biome",
                entry: name.clone(),
            });
        }
        ids.push(id);
    }
    if len == 1 {
        if !biomes.indices.is_empty() {
            return Err(GenerationError::IndicesForSingleEntry {
                section,
                what: "biome",
            });
        }
        return Ok(PalettedContainer::single(ids[0]));
    }
    PalettedContainer::from_packed(ids, index_bits(len), biomes.indices.clone()).map_err(|source| {
        GenerationError::Indices {
            section,
            what: "biome",
            source,
        }
    })
}

pub fn build_column(
    dimension: &Dimension,
    pos: ChunkPos,
    reply: &GeneratedChunk,
) -> Result<ChunkColumn, GenerationError> {
    let expected = dimension.height.section_count();
    if reply.sections.len() != expected {
        return Err(GenerationError::SectionCount {
            expected,
            actual: reply.sections.len(),
        });
    }
    let sections = reply
        .sections
        .iter()
        .enumerate()
        .map(|(index, section)| {
            Ok(ChunkSection::from_parts(
                block_container(index, &section.blocks)?,
                biome_container(index, &section.biomes)?,
            ))
        })
        .collect::<Result<Vec<_>, GenerationError>>()?;
    let mut column = ChunkColumn::from_sections(pos, dimension.height, sections)
        .ok_or(GenerationError::NoSections)?;
    column.heightmaps = heightmaps_of(&column);
    Ok(column)
}

pub fn failed_column(dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
    let biome = rspigot_data::registries::biome_id(FALLBACK_BIOME).map_or(BiomeId(0), BiomeId);
    let mut column = ChunkColumn::empty(pos, dimension.height, biome);
    column.status = ChunkStatus::Empty;
    column
}

pub fn is_failed_column(column: &ChunkColumn) -> bool {
    column.status == ChunkStatus::Empty
}

#[cfg(test)]
mod tests {
    use rspigot_blocks::BlockKind;
    use rspigot_domain::chunk::HeightmapKind;

    use super::*;

    const PLAINS: &str = "minecraft:plains";

    fn pack(values: &[usize], bits: u8) -> Vec<u64> {
        let per_long = 64 / usize::from(bits);
        let mut words = vec![0u64; values.len().div_ceil(per_long)];
        for (index, value) in values.iter().enumerate() {
            words[index / per_long] |= (*value as u64) << ((index % per_long) * usize::from(bits));
        }
        words
    }

    fn state(name: &str) -> BlockState {
        BlockState {
            kind: name.to_owned(),
            properties: Vec::new(),
        }
    }

    fn uniform(name: &str) -> GeneratedSection {
        GeneratedSection {
            blocks: GeneratedBlocks {
                palette: vec![state(name)],
                indices: Vec::new(),
            },
            biomes: GeneratedBiomes {
                palette: vec![PLAINS.to_owned()],
                indices: Vec::new(),
            },
        }
    }

    fn reply(dimension: &Dimension, name: &str) -> GeneratedChunk {
        GeneratedChunk {
            sections: (0..dimension.height.section_count())
                .map(|_| uniform(name))
                .collect(),
        }
    }

    fn build(reply: &GeneratedChunk) -> Result<ChunkColumn, GenerationError> {
        build_column(&Dimension::overworld(), ChunkPos::new(2, -3), reply)
    }

    fn with_first(section: GeneratedSection) -> GeneratedChunk {
        let mut chunk = reply(&Dimension::overworld(), "minecraft:air");
        chunk.sections[0] = section;
        chunk
    }

    fn marked_section() -> GeneratedSection {
        let mut values = vec![1usize; 4096];
        values[0] = 2;
        values[4095] = 0;
        GeneratedSection {
            blocks: GeneratedBlocks {
                palette: vec![
                    state("minecraft:air"),
                    state("minecraft:stone"),
                    state("minecraft:gold_block"),
                ],
                indices: pack(&values, 2),
            },
            biomes: GeneratedBiomes {
                palette: vec![PLAINS.to_owned(), "minecraft:desert".to_owned()],
                indices: pack(
                    &(0..64)
                        .map(|cell| usize::from(cell == 63))
                        .collect::<Vec<_>>(),
                    1,
                ),
            },
        }
    }

    #[test]
    fn a_reply_of_uniform_sections_becomes_a_column_with_its_heightmaps() {
        let dimension = Dimension::overworld();
        let mut chunk = reply(&dimension, "minecraft:air");
        chunk.sections[0] = uniform("minecraft:stone");
        chunk.sections[3] = uniform("minecraft:stone");
        let column = build(&chunk).expect("a valid reply");
        assert_eq!(column.pos(), ChunkPos::new(2, -3));
        assert_eq!(column.status, ChunkStatus::Full);
        assert_eq!(
            column.sections()[3].block(5, 7, 9),
            BlockKind::Stone.default_state()
        );
        assert_eq!(column.sections()[1].block(5, 7, 9), BlockStateId::AIR);
        let top = 3 * 16 + 16;
        for kind in HeightmapKind::ALL {
            let map = column.heightmaps.get(kind).expect("every map is set");
            assert_eq!(map.get(4, 11), top as u16, "{kind:?}");
        }
    }

    #[test]
    fn a_mixed_section_reads_back_block_for_block_and_cell_for_cell() {
        let column = build(&with_first(marked_section())).expect("a valid reply");
        let section = &column.sections()[0];
        assert_eq!(section.block(0, 0, 0), BlockKind::GoldBlock.default_state());
        assert_eq!(section.block(1, 0, 0), BlockKind::Stone.default_state());
        assert_eq!(section.block(15, 15, 15), BlockStateId::AIR);
        let plains = BiomeId(rspigot_data::registries::biome_id(PLAINS).unwrap());
        let desert = BiomeId(rspigot_data::registries::biome_id("minecraft:desert").unwrap());
        assert_eq!(section.biome(0, 0, 0), plains);
        assert_eq!(section.biome(3, 3, 3), desert);
    }

    #[test]
    fn a_block_state_keeps_its_properties() {
        let log = BlockState {
            kind: "minecraft:oak_log".to_owned(),
            properties: vec![("axis".to_owned(), "x".to_owned())],
        };
        let section = GeneratedSection {
            blocks: GeneratedBlocks {
                palette: vec![log],
                indices: Vec::new(),
            },
            ..uniform("minecraft:air")
        };
        let column = build(&with_first(section)).expect("a valid reply");
        let expected = BlockKind::OakLog
            .state_with(&[("axis", "x")])
            .expect("a log axis");
        assert_eq!(column.sections()[0].block(0, 0, 0), expected);
    }

    #[test]
    fn a_wrong_section_count_is_refused() {
        let mut chunk = reply(&Dimension::overworld(), "minecraft:air");
        chunk.sections.pop();
        assert_eq!(
            build(&chunk),
            Err(GenerationError::SectionCount {
                expected: 24,
                actual: 23
            })
        );
        chunk
            .sections
            .extend([uniform("minecraft:air"), uniform("minecraft:air")]);
        assert!(matches!(
            build(&chunk),
            Err(GenerationError::SectionCount { actual: 25, .. })
        ));
    }

    #[test]
    fn an_unknown_block_or_a_property_the_block_does_not_take_is_refused() {
        let unknown = with_first(uniform("minecraft:not_a_block"));
        assert!(matches!(
            build(&unknown),
            Err(GenerationError::UnknownBlockState { section: 0, .. })
        ));
        let mut section = uniform("minecraft:stone");
        section.blocks.palette[0].properties = vec![("axis".to_owned(), "x".to_owned())];
        assert!(matches!(
            build(&with_first(section)),
            Err(GenerationError::UnknownBlockState { section: 0, .. })
        ));
    }

    #[test]
    fn a_palette_index_past_the_palette_is_refused() {
        let mut section = marked_section();
        let mut values = vec![1usize; 4096];
        values[17] = 3;
        section.blocks.indices = pack(&values, 2);
        assert!(matches!(
            build(&with_first(section)),
            Err(GenerationError::Indices {
                section: 0,
                what: "block",
                source: PaletteError::IndexOutOfRange { index: 3, len: 3 }
            })
        ));
    }

    #[test]
    fn indices_of_the_wrong_length_or_for_a_single_entry_are_refused() {
        let mut short = marked_section();
        short.blocks.indices.pop();
        assert!(matches!(
            build(&with_first(short)),
            Err(GenerationError::Indices {
                source: PaletteError::DataLength { .. },
                ..
            })
        ));
        let mut single = uniform("minecraft:stone");
        single.blocks.indices = vec![0];
        assert_eq!(
            build(&with_first(single)),
            Err(GenerationError::IndicesForSingleEntry {
                section: 0,
                what: "block"
            })
        );
    }

    #[test]
    fn empty_oversized_and_repeated_palettes_are_refused() {
        let mut empty = uniform("minecraft:stone");
        empty.blocks.palette.clear();
        assert!(matches!(
            build(&with_first(empty)),
            Err(GenerationError::EmptyPalette { what: "block", .. })
        ));
        let mut empty_biomes = uniform("minecraft:stone");
        empty_biomes.biomes.palette.clear();
        assert!(matches!(
            build(&with_first(empty_biomes)),
            Err(GenerationError::EmptyPalette { what: "biome", .. })
        ));
        let mut twice = marked_section();
        twice.blocks.palette[2] = state("minecraft:stone");
        assert!(matches!(
            build(&with_first(twice)),
            Err(GenerationError::DuplicateEntry { .. })
        ));
        let mut huge = uniform("minecraft:stone");
        huge.biomes.palette = vec![PLAINS.to_owned(); MAX_BIOME_PALETTE + 1];
        assert!(matches!(
            build(&with_first(huge)),
            Err(GenerationError::PaletteTooLarge { what: "biome", .. })
        ));
    }

    #[test]
    fn an_unknown_biome_is_refused_and_a_bare_name_means_minecraft() {
        let mut section = uniform("minecraft:stone");
        section.biomes.palette = vec!["minecraft:nowhere".to_owned()];
        assert!(matches!(
            build(&with_first(section)),
            Err(GenerationError::UnknownBiome { section: 0, .. })
        ));
        let mut bare = uniform("minecraft:stone");
        bare.biomes.palette = vec!["desert".to_owned()];
        let column = build(&with_first(bare)).expect("a bare biome name");
        let desert = BiomeId(rspigot_data::registries::biome_id("minecraft:desert").unwrap());
        assert_eq!(column.sections()[0].biome(0, 0, 0), desert);
    }

    #[test]
    fn the_nether_height_is_honoured() {
        let nether = Dimension::nether();
        let chunk = reply(&nether, "minecraft:netherrack");
        let column = build_column(&nether, ChunkPos::new(0, 0), &chunk).expect("a valid reply");
        assert_eq!(column.sections().len(), 16);
        assert_eq!(
            build_column(&Dimension::overworld(), ChunkPos::new(0, 0), &chunk),
            Err(GenerationError::SectionCount {
                expected: 24,
                actual: 16
            })
        );
    }

    #[test]
    fn a_failed_column_is_empty_and_marked_so_the_lane_can_keep_it_unsaved() {
        let dimension = Dimension::overworld();
        let column = failed_column(&dimension, ChunkPos::new(1, 1));
        assert!(is_failed_column(&column));
        assert!(column.sections().iter().all(ChunkSection::is_empty));
        let built = build(&reply(&dimension, "minecraft:air")).expect("a valid reply");
        assert!(!is_failed_column(&built));
    }

    #[test]
    fn index_bits_follow_the_palette_length() {
        for (len, bits) in [(2, 1), (3, 2), (4, 2), (5, 3), (16, 4), (17, 5), (4096, 12)] {
            assert_eq!(index_bits(len), bits, "{len}");
        }
    }

    #[test]
    fn the_dimension_kind_follows_the_dimension_type() {
        assert_eq!(
            GenerationDimension::of(&Dimension::overworld()),
            GenerationDimension::Overworld
        );
        assert_eq!(
            GenerationDimension::of(&Dimension::nether()),
            GenerationDimension::Nether
        );
        assert_eq!(
            GenerationDimension::of(&Dimension::end()),
            GenerationDimension::End
        );
    }
}
