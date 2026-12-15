use rspigot_plugin_protocol::v1;

use crate::{BlockState, BlockType, Dimension, Position};

pub const MAX_GENERATOR_NAME_LENGTH: usize = 64;
const SECTION_EDGE: usize = 16;
const SECTION_BLOCKS: usize = 4096;
const SECTION_BIOMES: usize = 64;
const DEFAULT_BIOME: &str = "minecraft:plains";
const MIN_INDEX_BITS: u32 = 1;
const WORD_BITS: u32 = 64;

pub fn is_generator_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_GENERATOR_NAME_LENGTH
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-.".contains(&byte)
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratorWorld {
    pub name: String,
    pub seed: i64,
    pub dimension: Dimension,
    pub min_y: i32,
    pub height: u32,
}

pub trait ChunkGenerator: Send + Sync + 'static {
    fn generate(&self, world: &GeneratorWorld, x: i32, z: i32, data: &mut ChunkData);

    fn fixed_spawn(&self) -> Option<Position> {
        None
    }
}

#[derive(Debug, Clone)]
struct BlockSection {
    palette: Vec<BlockState>,
    cells: Option<Box<[u16; SECTION_BLOCKS]>>,
}

#[derive(Debug, Clone)]
struct BiomeSection {
    palette: Vec<String>,
    cells: Option<Box<[u8; SECTION_BIOMES]>>,
}

#[derive(Debug, Clone)]
pub struct ChunkData {
    min_y: i32,
    blocks: Vec<BlockSection>,
    biomes: Vec<BiomeSection>,
}

fn air() -> BlockState {
    BlockState {
        kind: BlockType::Air,
        properties: Vec::new(),
    }
}

fn block_cell(x: usize, y: usize, z: usize) -> usize {
    (y << 8) | (z << 4) | x
}

fn biome_cell(x: usize, y: usize, z: usize) -> usize {
    ((y >> 2) << 4) | ((z >> 2) << 2) | (x >> 2)
}

impl ChunkData {
    pub fn new(world: &GeneratorWorld) -> Self {
        let count = (world.height as usize).div_ceil(SECTION_EDGE);
        Self {
            min_y: world.min_y,
            blocks: (0..count)
                .map(|_| BlockSection {
                    palette: vec![air()],
                    cells: None,
                })
                .collect(),
            biomes: (0..count)
                .map(|_| BiomeSection {
                    palette: vec![DEFAULT_BIOME.to_owned()],
                    cells: None,
                })
                .collect(),
        }
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.min_y + (self.blocks.len() * SECTION_EDGE) as i32
    }

    fn locate(&self, x: i32, y: i32, z: i32) -> Option<(usize, usize, usize, usize)> {
        let inside = |value: i32| usize::try_from(value).ok().filter(|v| *v < SECTION_EDGE);
        let (x, z) = (inside(x)?, inside(z)?);
        let relative = usize::try_from(y.checked_sub(self.min_y)?).ok()?;
        let section = relative / SECTION_EDGE;
        (section < self.blocks.len()).then_some((section, x, relative % SECTION_EDGE, z))
    }

    pub fn set_block(&mut self, x: i32, y: i32, z: i32, block: BlockType) {
        self.set_state(
            x,
            y,
            z,
            &BlockState {
                kind: block,
                properties: Vec::new(),
            },
        );
    }

    pub fn set_state(&mut self, x: i32, y: i32, z: i32, state: &BlockState) {
        let Some((section, x, y, z)) = self.locate(x, y, z) else {
            return;
        };
        self.blocks[section].set(block_cell(x, y, z), state);
    }

    pub fn fill(&mut self, from: (i32, i32, i32), to: (i32, i32, i32), block: BlockType) {
        self.fill_state(
            from,
            to,
            &BlockState {
                kind: block,
                properties: Vec::new(),
            },
        );
    }

    pub fn fill_state(&mut self, from: (i32, i32, i32), to: (i32, i32, i32), state: &BlockState) {
        let clamp = |value: i32, high: i32| value.clamp(0, high);
        let (x0, x1) = (
            clamp(from.0, SECTION_EDGE as i32),
            clamp(to.0, SECTION_EDGE as i32),
        );
        let (z0, z1) = (
            clamp(from.2, SECTION_EDGE as i32),
            clamp(to.2, SECTION_EDGE as i32),
        );
        let top = (self.blocks.len() * SECTION_EDGE) as i32;
        let (y0, y1) = (
            clamp(from.1.saturating_sub(self.min_y), top),
            clamp(to.1.saturating_sub(self.min_y), top),
        );
        if x0 >= x1 || y0 >= y1 || z0 >= z1 {
            return;
        }
        let edge = SECTION_EDGE as i32;
        for section in (y0 / edge)..=((y1 - 1) / edge) {
            let base = section * edge;
            let (low, high) = ((y0 - base).max(0), (y1 - base).min(edge));
            let whole = (x0, x1) == (0, edge) && (z0, z1) == (0, edge) && (low, high) == (0, edge);
            let target = &mut self.blocks[section as usize];
            if whole {
                target.palette = vec![state.clone()];
                target.cells = None;
                continue;
            }
            for y in low..high {
                for z in z0..z1 {
                    for x in x0..x1 {
                        target.set(block_cell(x as usize, y as usize, z as usize), state);
                    }
                }
            }
        }
    }

    pub fn block(&self, x: i32, y: i32, z: i32) -> BlockState {
        let Some((section, x, y, z)) = self.locate(x, y, z) else {
            return air();
        };
        self.blocks[section].get(block_cell(x, y, z)).clone()
    }

    pub fn set_biome(&mut self, x: i32, y: i32, z: i32, biome: &str) {
        let Some((section, x, y, z)) = self.locate(x, y, z) else {
            return;
        };
        self.biomes[section].set(biome_cell(x, y, z), biome);
    }

    pub fn fill_biome(&mut self, biome: &str) {
        for section in &mut self.biomes {
            section.palette = vec![biome.to_owned()];
            section.cells = None;
        }
    }

    pub fn biome(&self, x: i32, y: i32, z: i32) -> &str {
        let Some((section, x, y, z)) = self.locate(x, y, z) else {
            return DEFAULT_BIOME;
        };
        self.biomes[section].get(biome_cell(x, y, z))
    }

    pub(crate) fn into_wire(self, request: u64) -> v1::GeneratedChunk {
        v1::GeneratedChunk {
            request,
            sections: self
                .blocks
                .iter()
                .zip(&self.biomes)
                .map(|(blocks, biomes)| v1::GeneratedSection {
                    blocks: Some(blocks.to_wire()),
                    biomes: Some(biomes.to_wire()),
                })
                .collect(),
            failure: None,
        }
    }
}

impl BlockSection {
    fn index_of(&mut self, state: &BlockState) -> u16 {
        let index = self
            .palette
            .iter()
            .position(|known| known == state)
            .unwrap_or_else(|| {
                self.palette.push(state.clone());
                self.palette.len() - 1
            });
        u16::try_from(index).unwrap_or(u16::MAX)
    }

    fn set(&mut self, cell: usize, state: &BlockState) {
        let index = self.index_of(state);
        match &mut self.cells {
            Some(cells) => cells[cell] = index,
            None if self.palette.len() == 1 => {}
            None => {
                let mut cells = Box::new([0u16; SECTION_BLOCKS]);
                cells[cell] = index;
                self.cells = Some(cells);
            }
        }
    }

    fn get(&self, cell: usize) -> &BlockState {
        match &self.cells {
            Some(cells) => &self.palette[usize::from(cells[cell])],
            None => &self.palette[0],
        }
    }

    fn to_wire(&self) -> v1::GeneratedBlocks {
        let (palette, indices) = compact(
            &self.palette,
            self.cells.as_deref().map(|cells| {
                cells
                    .iter()
                    .map(|index| usize::from(*index))
                    .collect::<Vec<_>>()
            }),
        );
        v1::GeneratedBlocks {
            palette: palette.iter().map(BlockState::to_wire).collect(),
            indices,
        }
    }
}

impl BiomeSection {
    fn set(&mut self, cell: usize, biome: &str) {
        let index = self
            .palette
            .iter()
            .position(|known| known == biome)
            .unwrap_or_else(|| {
                self.palette.push(biome.to_owned());
                self.palette.len() - 1
            });
        let index = u8::try_from(index).unwrap_or(u8::MAX);
        match &mut self.cells {
            Some(cells) => cells[cell] = index,
            None if self.palette.len() == 1 => {}
            None => {
                let mut cells = Box::new([0u8; SECTION_BIOMES]);
                cells[cell] = index;
                self.cells = Some(cells);
            }
        }
    }

    fn get(&self, cell: usize) -> &str {
        match &self.cells {
            Some(cells) => &self.palette[usize::from(cells[cell])],
            None => &self.palette[0],
        }
    }

    fn to_wire(&self) -> v1::GeneratedBiomes {
        let (palette, indices) = compact(
            &self.palette,
            self.cells.as_deref().map(|cells| {
                cells
                    .iter()
                    .map(|index| usize::from(*index))
                    .collect::<Vec<_>>()
            }),
        );
        v1::GeneratedBiomes { palette, indices }
    }
}

fn compact<T: Clone>(palette: &[T], cells: Option<Vec<usize>>) -> (Vec<T>, Vec<u64>) {
    let Some(cells) = cells else {
        return (vec![palette[0].clone()], Vec::new());
    };
    let mut remap: Vec<Option<usize>> = vec![None; palette.len()];
    let mut kept: Vec<T> = Vec::new();
    for cell in &cells {
        if remap[*cell].is_none() {
            remap[*cell] = Some(kept.len());
            kept.push(palette[*cell].clone());
        }
    }
    if kept.len() == 1 {
        return (kept, Vec::new());
    }
    let bits = kept
        .len()
        .next_power_of_two()
        .trailing_zeros()
        .max(MIN_INDEX_BITS);
    let per_word = (WORD_BITS / bits) as usize;
    let mut words = vec![0u64; cells.len().div_ceil(per_word)];
    for (position, cell) in cells.iter().enumerate() {
        let index = remap[*cell].unwrap_or(0) as u64;
        words[position / per_word] |= index << ((position % per_word) as u32 * bits);
    }
    (kept, words)
}

pub trait GeneratorSet: Send + Sync + 'static {
    fn declare(&self, into: &mut Vec<v1::RegisterGenerator>);
    fn names(&self, into: &mut Vec<String>);
    fn generate(&self, request: &v1::GenerateChunk) -> Option<v1::GeneratedChunk>;
}

impl GeneratorSet for () {
    fn declare(&self, _: &mut Vec<v1::RegisterGenerator>) {}

    fn names(&self, _: &mut Vec<String>) {}

    fn generate(&self, _: &v1::GenerateChunk) -> Option<v1::GeneratedChunk> {
        None
    }
}

pub struct Provided<G, Rest> {
    name: String,
    generator: G,
    rest: Rest,
}

pub fn provide<G: ChunkGenerator>(name: impl Into<String>, generator: G) -> Provided<G, ()> {
    Provided {
        name: name.into(),
        generator,
        rest: (),
    }
}

impl<G: ChunkGenerator, Rest: GeneratorSet> Provided<G, Rest> {
    pub fn and<Next: ChunkGenerator>(
        self,
        name: impl Into<String>,
        generator: Next,
    ) -> Provided<Next, Self> {
        Provided {
            name: name.into(),
            generator,
            rest: self,
        }
    }
}

fn dimension_of(wire: i32) -> Dimension {
    match v1::WorldDimension::try_from(wire) {
        Ok(v1::WorldDimension::Nether) => Dimension::Nether,
        Ok(v1::WorldDimension::End) => Dimension::End,
        Ok(v1::WorldDimension::Overworld | v1::WorldDimension::Unspecified) | Err(_) => {
            Dimension::Overworld
        }
    }
}

impl<G: ChunkGenerator, Rest: GeneratorSet> GeneratorSet for Provided<G, Rest> {
    fn declare(&self, into: &mut Vec<v1::RegisterGenerator>) {
        into.push(v1::RegisterGenerator {
            name: self.name.clone(),
            spawn: self.generator.fixed_spawn().map(|at| v1::Vec3 {
                x: at.x,
                y: at.y,
                z: at.z,
            }),
        });
        self.rest.declare(into);
    }

    fn names(&self, into: &mut Vec<String>) {
        into.push(self.name.clone());
        self.rest.names(into);
    }

    fn generate(&self, request: &v1::GenerateChunk) -> Option<v1::GeneratedChunk> {
        if request.generator != self.name {
            return self.rest.generate(request);
        }
        let world = GeneratorWorld {
            name: request.world.clone(),
            seed: request.seed,
            dimension: dimension_of(request.dimension),
            min_y: request.min_y,
            height: request.height,
        };
        let mut data = ChunkData::new(&world);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.generator
                .generate(&world, request.x, request.z, &mut data);
        }));
        Some(match outcome {
            Ok(()) => data.into_wire(request.request),
            Err(_) => failure(request.request, "the generator panicked"),
        })
    }
}

pub(crate) fn failure(request: u64, reason: &str) -> v1::GeneratedChunk {
    v1::GeneratedChunk {
        request,
        sections: Vec::new(),
        failure: Some(reason.to_owned()),
    }
}
