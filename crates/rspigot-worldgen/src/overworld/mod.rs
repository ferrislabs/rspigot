pub(crate) mod features;
mod freeze;
pub(crate) mod region;
mod surface_random;
pub(crate) mod surface_rules;

use rspigot_domain::chunk::{ChunkColumn, HeightmapKind};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, Vec3};

use crate::buffer::ChunkBuffer;
use crate::carver::{self, Carvers};
use crate::climate::{BiomeSource, ClimateScratch};
use crate::resources::{BlockKind, Palette, Resources, biome_id};
use crate::structures::{Engine, Library};
use crate::terrain::{Cell, Terrain, climate_of, surface_rule_of, variant_key};
use rspigot_data::multi_noise::{ClimateVariant, overworld_biomes};
use std::cell::RefCell;

pub(crate) use features::Features;
use freeze::{FreezeContext, freeze_top_layer};
pub(crate) use region::{ChunkBiomes, Region, TerrainChunk};
pub(crate) use surface_rules::{Bounds, ColumnInput, SurfaceSystem};

const SPAWN_STEP: i32 = 8;
const SPAWN_RINGS: i32 = 200;

const CACHE_CAPACITY: usize = 192;

pub(crate) type TerrainKey = (i32, i32, i32, u32, i32);

type TerrainCell = Arc<OnceLock<Arc<TerrainChunk>>>;

#[derive(Debug)]
pub(crate) struct TerrainCache {
    map: HashMap<TerrainKey, TerrainCell>,
    order: VecDeque<TerrainKey>,
    capacity: usize,
}

impl TerrainCache {
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub(crate) fn get(&self, key: &TerrainKey) -> Option<Arc<TerrainChunk>> {
        self.map.get(key).and_then(|cell| cell.get().cloned())
    }

    fn cell(&mut self, key: TerrainKey) -> TerrainCell {
        if let Some(cell) = self.map.get(&key) {
            return Arc::clone(cell);
        }
        let cell = TerrainCell::default();
        self.map.insert(key, Arc::clone(&cell));
        self.order.push_back(key);
        while self.order.len() > self.capacity.max(1) {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
        cell
    }

    pub(crate) fn insert(&mut self, key: TerrainKey, chunk: Arc<TerrainChunk>) {
        let cell = self.cell(key);
        let _ = cell.set(chunk);
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Overworld {
    seed: u64,
    terrain: Arc<Terrain>,
    carvers: Arc<Carvers>,
    source: Arc<BiomeSource>,
    placed: Arc<[PlacedBiome]>,
    surface: Arc<SurfaceSystem>,
    features: Arc<Features>,
    cache: Arc<Mutex<TerrainCache>>,
    heights: Arc<Mutex<HeightCache>>,
    structures: Arc<Engine>,
    structures_on: bool,
    cells: Arc<Mutex<CellCache>>,
    spawned: Arc<Mutex<Spawned>>,
}

type Spawned = HashMap<(i32, i32), Vec<rspigot_nbt::Compound>>;

pub(crate) type ColumnHeights = [(i32, i32); 256];

#[derive(Debug, Default)]
pub(crate) struct CellCache {
    map: HashMap<(i32, i32), Arc<Vec<Cell>>>,
    order: VecDeque<(i32, i32)>,
}

#[derive(Debug, Default)]
pub(crate) struct HeightCache {
    map: HashMap<(i32, i32), Arc<ColumnHeights>>,
    order: VecDeque<(i32, i32)>,
}

#[derive(Debug, Clone, Copy)]
struct PlacedBiome {
    id: BiomeId,
}

impl Overworld {
    pub(crate) fn new(seed: u64, variant: ClimateVariant, palette: &Palette) -> Self {
        Self::with_library(seed, variant, palette, Library::current())
    }

    pub(crate) fn with_library(
        seed: u64,
        variant: ClimateVariant,
        palette: &Palette,
        library: &'static Library,
    ) -> Self {
        Self::build(seed, variant, variant_key(variant), palette, library)
    }

    pub(crate) fn with_terrain_key(seed: u64, key: &str, palette: &Palette) -> Self {
        Self::build(seed, climate_of(key), key, palette, Library::current())
    }

    fn build(
        seed: u64,
        variant: ClimateVariant,
        terrain_key: &str,
        palette: &Palette,
        library: &'static Library,
    ) -> Self {
        Self::build_with(seed, variant, terrain_key, palette, library, None)
    }

    pub(crate) fn with_fixed_biome(seed: u64, biome: &str, palette: &Palette) -> Option<Self> {
        let wanted = biome.strip_prefix("minecraft:").unwrap_or(biome);
        let index = overworld_biomes()
            .iter()
            .position(|name| name.strip_prefix("minecraft:").unwrap_or(name) == wanted)?;
        Some(Self::build_with(
            seed,
            ClimateVariant::Normal,
            "normal",
            palette,
            Library::current(),
            Some(index as u8),
        ))
    }

    fn build_with(
        seed: u64,
        variant: ClimateVariant,
        terrain_key: &str,
        palette: &Palette,
        library: &'static Library,
        fixed: Option<u8>,
    ) -> Self {
        let mut source = BiomeSource::new(seed as i64, variant);
        if let Some(index) = fixed {
            source = source.with_fixed(index);
        }
        let source = Arc::new(source);
        let probe = OverworldProbe {
            source: &source,
            scratch: RefCell::new(source.scratch()),
        };
        Self {
            seed,
            terrain: Arc::new(Terrain::with_key(seed as i64, terrain_key)),
            carvers: Arc::new(Carvers::overworld()),
            source: source.clone(),
            placed: overworld_biomes()
                .iter()
                .map(|name| PlacedBiome { id: biome_id(name) })
                .collect(),
            surface: Arc::new(SurfaceSystem::with_rule(
                seed as i64,
                palette,
                surface_rule_of(terrain_key),
            )),
            features: Arc::new(Features::compile(overworld_biomes())),
            cache: Arc::new(Mutex::new(TerrainCache::with_capacity(CACHE_CAPACITY))),
            heights: Arc::new(Mutex::new(HeightCache::default())),
            structures: Arc::new(Engine::new(seed as i64, &probe, library)),
            structures_on: true,
            cells: Arc::default(),
            spawned: Arc::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_carvers(mut self, carvers: Carvers) -> Self {
        self.carvers = Arc::new(carvers);
        self.cache = Arc::new(Mutex::new(TerrainCache::with_capacity(CACHE_CAPACITY)));
        self
    }

    pub(crate) fn surface_and_floor(&self, x: i32, z: i32) -> (i32, i32) {
        let cached = self
            .heights
            .lock()
            .ok()
            .and_then(|cache| cache.map.get(&(x >> 4, z >> 4)).cloned());
        match cached {
            Some(heights) => heights[(((z & 15) << 4) | (x & 15)) as usize],
            None => self
                .terrain
                .surface_and_floor(&mut self.terrain.sampler(), x, z),
        }
    }

    pub(crate) fn column_heights(&self, cx: i32, cz: i32) -> Arc<ColumnHeights> {
        if let Some(found) = self
            .heights
            .lock()
            .ok()
            .and_then(|cache| cache.map.get(&(cx, cz)).cloned())
        {
            return found;
        }
        let min_y = self.terrain.min_y();
        let mut sampler = self.terrain.sampler();
        let cells = self.terrain.fill(&mut sampler, cx * 16, cz * 16);
        let mut heights = [(min_y, min_y); 256];
        for (index, cell) in cells.iter().enumerate() {
            let (slot, y) = (index & 255, min_y + (index >> 8) as i32);
            match cell {
                Cell::Air => {}
                Cell::Default => heights[slot] = (y + 1, y + 1),
                Cell::Water | Cell::Lava => heights[slot].0 = y + 1,
            }
        }
        let heights = Arc::new(heights);
        if let Ok(mut cache) = self.heights.lock()
            && cache.map.insert((cx, cz), heights.clone()).is_none()
        {
            cache.order.push_back((cx, cz));
            while cache.order.len() > 256 {
                if let Some(old) = cache.order.pop_front() {
                    cache.map.remove(&old);
                }
            }
        }
        heights
    }

    pub(crate) fn base_cells(&self, cx: i32, cz: i32) -> Arc<Vec<Cell>> {
        if let Some(found) = self
            .cells
            .lock()
            .ok()
            .and_then(|cache| cache.map.get(&(cx, cz)).cloned())
        {
            return found;
        }
        let mut sampler = self.terrain.sampler();
        let cells = Arc::new(self.terrain.fill(&mut sampler, cx * 16, cz * 16));
        if let Ok(mut cache) = self.cells.lock()
            && cache.map.insert((cx, cz), cells.clone()).is_none()
        {
            cache.order.push_back((cx, cz));
            while cache.order.len() > 16 {
                if let Some(old) = cache.order.pop_front() {
                    cache.map.remove(&old);
                }
            }
        }
        cells
    }

    pub(crate) fn biome_probe(&self) -> OverworldProbe<'_> {
        OverworldProbe {
            source: &self.source,
            scratch: RefCell::new(self.source.scratch()),
        }
    }

    fn column_height(&self, dimension: &Dimension, x: i32, z: i32) -> i32 {
        let cells = self.terrain.column(x, z);
        cells
            .iter()
            .rposition(|cell| *cell == Cell::Default)
            .map_or(dimension.height.min_y, |index| {
                self.terrain.min_y() + index as i32
            })
    }

    pub(crate) fn terrain_cached(
        &self,
        resources: &Resources,
        dimension: &Dimension,
        pos: ChunkPos,
        scratch: &mut ClimateScratch,
    ) -> Arc<TerrainChunk> {
        let key = (
            pos.x,
            pos.z,
            dimension.height.min_y,
            dimension.height.height,
            dimension.sea_level,
        );
        let cell = match self.cache.lock() {
            Ok(mut cache) => Some(cache.cell(key)),
            Err(_) => None,
        };
        let mut compute = || {
            let mut biomes = ChunkBiomes::new(dimension.height);
            let buffer = self.terrain(resources, dimension, pos, &mut biomes, scratch);
            let hint: [i32; 256] = [dimension.height.max_y() + 1; 256];
            Arc::new(TerrainChunk::new(buffer, biomes, hint, dimension.height))
        };
        match cell {
            Some(cell) => Arc::clone(cell.get_or_init(compute)),
            None => compute(),
        }
    }

    pub(crate) fn terrain(
        &self,
        resources: &Resources,
        dimension: &Dimension,
        pos: ChunkPos,
        biomes: &mut ChunkBiomes,
        scratch: &mut ClimateScratch,
    ) -> ChunkBuffer {
        let palette = &resources.blocks;
        let height = dimension.height;
        let sea_level = dimension.sea_level;
        let min_y = height.min_y;
        let (x0, z0) = (pos.x * 16, pos.z * 16);
        let terrain = &*self.terrain;
        let mut sampler = terrain.sampler();
        if self.structures_on {
            let probe = self.biome_probe();
            sampler.set_beardifier(self.structures.beardifier(
                &self.ground(dimension),
                &probe,
                (pos.x, pos.z),
            ));
        }
        let cells = terrain.fill(&mut sampler, x0, z0);
        let levels = terrain.chunk_surface_levels(&mut sampler, x0, z0);
        let mut buffer = ChunkBuffer::new(height);
        let mut tops = [min_y - 1; 256];
        let (stone, water, lava) = (
            palette[BlockKind::Stone],
            palette[BlockKind::Water],
            palette[BlockKind::Lava],
        );
        for (index, cell) in cells.iter().enumerate() {
            let (i, yy) = (index & 255, (index >> 8) as i32);
            let y = terrain.min_y() + yy;
            let state = match cell {
                Cell::Air => continue,
                Cell::Default => stone,
                Cell::Water => water,
                Cell::Lava => lava,
            };
            if y < min_y || y > height.max_y() {
                continue;
            }
            buffer.set(i & 15, y, i >> 4, state);
            tops[i] = tops[i].max(y);
        }
        let sampler = RefCell::new(sampler);
        let vein = |x: i32, y: i32, z: i32| terrain.vein(&mut sampler.borrow_mut(), x, y, z);
        let bounds = Bounds {
            min_y,
            max_y: height.max_y(),
            sea_level,
        };
        let surface_height = |i: usize| tops[i] + 1;
        let cells = RefCell::new((biomes, scratch));
        for (i, top) in tops.iter().copied().enumerate() {
            let (x, z) = (i & 15, i >> 4);
            let gradient = (
                surface_height((z << 4) | (x + 1).min(15))
                    - surface_height((z << 4) | x.saturating_sub(1)),
                surface_height(((z + 1).min(15) << 4) | x)
                    - surface_height((z.saturating_sub(1) << 4) | x),
            );
            self.surface.column(ColumnInput {
                bounds,
                buffer: &mut buffer,
                x,
                z,
                world_x: x0 + x as i32,
                world_z: z0 + z as i32,
                top,
                gradient,
                preliminary: Some(levels[i].floor() as i32),
                vein: Some(&vein),
                biome_at: |y| {
                    let mut guard = cells.borrow_mut();
                    let (biomes, scratch) = &mut *guard;
                    biomes.get(&self.source, scratch, pos, x, y, z)
                },
            });
        }
        let context = carver::Context {
            min_y: terrain.min_y(),
            depth: terrain.depth(),
        };
        let mask = self.carvers.mask(self.seed as i64, context, (pos.x, pos.z));
        if !mask.is_empty() {
            let mut sampler = sampler.borrow_mut();
            let mut carving = terrain.carving(&mut sampler, x0, z0);
            carver::apply(&mask, &mut buffer, (x0, z0), |x, y, z| {
                carving
                    .substance(&mut sampler, x, y, z)
                    .map(|fluid| match fluid {
                        crate::terrain::Fluid::Air => palette[BlockKind::Air],
                        crate::terrain::Fluid::Water => water,
                        crate::terrain::Fluid::Lava => lava,
                    })
            });
        }
        buffer
    }

    pub(crate) fn generate(
        &self,
        resources: &Resources,
        dimension: &Dimension,
        pos: ChunkPos,
    ) -> ChunkColumn {
        let palette = &resources.blocks;
        let height = dimension.height;
        let sea_level = dimension.sea_level;
        let min_y = height.min_y;
        let mut region = Region::new(self, resources, dimension, pos);
        let probe = self.biome_probe();
        let starts = self.starts_here(dimension, &probe, pos);
        self.features.decorate(
            &mut region,
            self.seed as i64,
            &self.surface,
            Some((&self.structures, &starts)),
        );
        let block_entities = std::mem::take(&mut region.block_entities);
        let spawned = crate::structures::spawned_entities(std::mem::take(&mut region.entities));
        if !spawned.is_empty()
            && let Ok(mut pending) = self.spawned.lock()
        {
            pending.insert((pos.x, pos.z), spawned);
        }
        let (mut buffer, indices) = region.finish();
        let biome_index = |x: usize, y: i32, z: usize| {
            let layer = ((y.clamp(min_y, height.max_y()) - min_y) >> 2) as usize;
            indices[layer * 16 + ((z >> 2) << 2) + (x >> 2)]
        };
        let scan_from = height.max_y();
        freeze_top_layer(
            &mut buffer,
            &FreezeContext {
                system: &self.surface,
                classifier: &resources.classifier,
                palette,
                sea_level,
                scan_from,
            },
            pos,
            biome_index,
        );
        let stored: Vec<BiomeId> = indices
            .iter()
            .map(|index| self.placed[usize::from(*index)].id)
            .collect();
        let mut column = buffer.finish_layered(pos, &stored, &resources.classifier);
        crate::structures::attach(&mut column, &block_entities, &starts, pos);
        column
    }

    pub(crate) fn disable_structures(&mut self) {
        self.structures_on = false;
    }

    #[cfg(test)]
    pub(crate) fn potential_structure_chunk(
        &self,
        set: &str,
        x: i32,
        z: i32,
    ) -> Option<(i32, i32)> {
        self.structures.potential_chunk(set, x, z)
    }

    pub(crate) fn override_structure_salts(&mut self, salts: &[(&str, i32)]) {
        if let Some(engine) = Arc::get_mut(&mut self.structures) {
            engine.override_salts(salts);
        }
    }

    pub(crate) fn nearest_stronghold(&self, from: Vec3) -> Option<Vec3> {
        if !self.structures_on {
            return None;
        }
        let chunks = self
            .structures
            .stronghold_chunks_parallel(&|| self.biome_probe());
        let (x, z) = nearest_chunk(chunks, from)?;
        Some(Vec3::new(
            f64::from(x) * 16.0 + 8.0,
            STRONGHOLD_Y,
            f64::from(z) * 16.0 + 8.0,
        ))
    }

    pub(crate) fn nearest_structures(
        &self,
        dimension: &Dimension,
        from: Vec3,
        ids: &[String],
    ) -> Option<(String, Vec3)> {
        if !self.structures_on {
            return None;
        }
        let wanted: Vec<String> = ids
            .iter()
            .map(|id| id.strip_prefix("minecraft:").unwrap_or(id).to_owned())
            .collect();
        let (name, at) = self.structures.nearest_start(
            &self.locate_ground(dimension),
            &|| self.biome_probe(),
            &wanted,
            (from.x.floor() as i32, from.z.floor() as i32),
            STRUCTURE_SEARCH_RADIUS,
        )?;
        Some((
            format!("minecraft:{name}"),
            Vec3::new(f64::from(at.0), f64::from(at.1), f64::from(at.2)),
        ))
    }

    #[cfg(test)]
    pub(crate) fn engine(&self) -> &Engine {
        &self.structures
    }

    pub(crate) fn knows_structure(&self, id: &str) -> bool {
        self.structures_on
            && self
                .structures
                .knows(id.strip_prefix("minecraft:").unwrap_or(id))
    }

    pub(crate) fn nearest_biome(
        &self,
        dimension: &Dimension,
        from: Vec3,
        wanted: &[String],
    ) -> Option<(String, Vec3)> {
        use crate::structures::BiomeProbe;
        let probe = self.biome_probe();
        let search = crate::locate::Search {
            sample: |qx, qy, qz| probe.at(qx, qy, qz),
            names: overworld_biomes(),
            min_y: dimension.height.min_y,
            max_y: dimension.height.max_y(),
        };
        let (name, at) = search.closest(
            wanted,
            (
                from.x.floor() as i32,
                from.y.floor() as i32,
                from.z.floor() as i32,
            ),
            crate::locate::BIOME_RADIUS,
        )?;
        Some((
            name,
            Vec3::new(f64::from(at.0), f64::from(at.1), f64::from(at.2)),
        ))
    }

    pub(crate) fn place_structure(
        &self,
        dimension: &Dimension,
        id: &str,
        pos: BlockPos,
    ) -> Result<Vec<rspigot_core::ports::PlacedBlock>, rspigot_core::ports::PlaceFailure> {
        use rspigot_core::ports::PlaceFailure;
        let name = id.strip_prefix("minecraft:").unwrap_or(id);
        if !self.structures_on || !self.structures.knows(name) {
            return Err(PlaceFailure::Failed);
        }
        let probe = self.biome_probe();
        let start = self
            .structures
            .start_at(
                &self.ground(dimension),
                &probe,
                name,
                (pos.x >> 4, pos.z >> 4),
            )
            .ok_or(PlaceFailure::Failed)?;
        crate::placing::placed(dimension, crate::structures::start_blocks(&start))
    }

    fn starts_here(
        &self,
        dimension: &Dimension,
        probe: &impl crate::structures::BiomeProbe,
        pos: ChunkPos,
    ) -> Vec<Arc<crate::structures::Start>> {
        if !self.structures_on {
            return Vec::new();
        }
        self.structures
            .starts_near(&self.ground(dimension), probe, (pos.x, pos.z))
    }

    pub(crate) fn structure_entities(
        &self,
        dimension: &Dimension,
        pos: ChunkPos,
    ) -> Vec<rspigot_nbt::Compound> {
        let probe = self.biome_probe();
        let starts = self.starts_here(dimension, &probe, pos);
        let mut entities = crate::structures::chunk_entities(&starts, (pos.x, pos.z));
        if let Ok(mut pending) = self.spawned.lock()
            && let Some(extra) = pending.remove(&(pos.x, pos.z))
        {
            entities.extend(extra);
        }
        entities
    }

    pub(crate) fn spawn_point(&self, resources: &Resources, dimension: &Dimension) -> Vec3 {
        let sea_level = dimension.sea_level;
        for ring in 0..=SPAWN_RINGS {
            for (dx, dz) in ring_offsets(ring) {
                let (x, z) = (dx * SPAWN_STEP, dz * SPAWN_STEP);
                let top = self.column_height(dimension, x, z);
                let dry = top >= sea_level && top <= sea_level + 35;
                if dry && let Some(spawn) = self.standing_spot(resources, dimension, x, z) {
                    return spawn;
                }
            }
        }
        Vec3::new(0.5, f64::from(sea_level + 1), 0.5)
    }

    fn standing_spot(
        &self,
        resources: &Resources,
        dimension: &Dimension,
        x: i32,
        z: i32,
    ) -> Option<Vec3> {
        let palette = &resources.blocks;
        let column = self.generate(resources, dimension, BlockPos::new(x, 0, z).chunk());
        let top = i32::from(
            column
                .heightmaps
                .get(HeightmapKind::MotionBlocking)?
                .get((x & 15) as usize, (z & 15) as usize),
        );
        if top == 0 {
            return None;
        }
        let mut ground_y = dimension.height.min_y + top - 1;
        let mut block = column.block(BlockPos::new(x, ground_y, z))?;
        if block == palette[BlockKind::SnowLayer] {
            ground_y -= 1;
            block = column.block(BlockPos::new(x, ground_y, z))?;
        }
        let natural = [
            BlockKind::GrassBlock,
            BlockKind::SnowyGrassBlock,
            BlockKind::Sand,
            BlockKind::Sandstone,
            BlockKind::Stone,
            BlockKind::Dirt,
            BlockKind::Gravel,
            BlockKind::SnowBlock,
            BlockKind::Clay,
        ];
        natural.iter().any(|b| palette[*b] == block).then(|| {
            Vec3::new(
                f64::from(x) + 0.5,
                f64::from(ground_y + 1),
                f64::from(z) + 0.5,
            )
        })
    }
}

pub(crate) struct OverworldProbe<'a> {
    source: &'a BiomeSource,
    scratch: RefCell<ClimateScratch>,
}

impl crate::structures::BiomeProbe for OverworldProbe<'_> {
    fn at(&self, qx: i32, qy: i32, qz: i32) -> u8 {
        self.source
            .biome_index(&mut self.scratch.borrow_mut(), qx, qy, qz)
    }

    fn at_after(&self, qx: i32, qy: i32, qz: i32, last: &mut Option<usize>) -> u8 {
        self.source
            .biome_index_after(&mut self.scratch.borrow_mut(), last, qx, qy, qz)
    }

    fn id(&self, name: &str) -> Option<u8> {
        overworld_biomes()
            .iter()
            .position(|candidate| candidate.strip_prefix("minecraft:") == Some(name))
            .map(|index| index as u8)
    }
}

#[derive(Clone, Copy)]
enum HeightSource {
    Chunk,
    Column,
}

pub(crate) struct OverworldGround<'a> {
    overworld: &'a Overworld,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    heights: HeightSource,
}

impl crate::structures::Ground for OverworldGround<'_> {
    fn first_free_height(&self, x: i32, z: i32, heightmap: crate::structures::Heightmap) -> i32 {
        let (surface, floor) = match self.heights {
            HeightSource::Chunk => {
                self.overworld.column_heights(x >> 4, z >> 4)[(((z & 15) << 4) | (x & 15)) as usize]
            }
            HeightSource::Column => self.overworld.surface_and_floor(x, z),
        };
        match heightmap {
            crate::structures::Heightmap::WorldSurfaceWg => surface,
            crate::structures::Heightmap::OceanFloorWg => floor,
        }
    }

    fn min_y(&self) -> i32 {
        self.min_y
    }

    fn max_y(&self) -> i32 {
        self.max_y
    }

    fn base(&self, x: i32, y: i32, z: i32) -> crate::structures::Base {
        use crate::structures::Base;
        if y < self.min_y || y > self.max_y {
            return Base::Air;
        }
        let cells = self.overworld.base_cells(x >> 4, z >> 4);
        let index = (((y - self.min_y) * 16 + (z & 15)) * 16 + (x & 15)) as usize;
        match cells.get(index) {
            Some(Cell::Default) => Base::Solid,
            Some(Cell::Water) => Base::Water,
            Some(Cell::Lava) => Base::Lava,
            _ => Base::Air,
        }
    }

    fn cold(&self, biome: u8, x: i32, y: i32, z: i32) -> bool {
        !self
            .overworld
            .surface
            .warm_enough_to_rain(biome, x, y, z, self.sea_level)
    }
}

impl Overworld {
    pub(crate) fn ground(&self, dimension: &Dimension) -> OverworldGround<'_> {
        self.ground_with(dimension, HeightSource::Chunk)
    }

    pub(crate) fn locate_ground(&self, dimension: &Dimension) -> OverworldGround<'_> {
        self.ground_with(dimension, HeightSource::Column)
    }

    fn ground_with(&self, dimension: &Dimension, heights: HeightSource) -> OverworldGround<'_> {
        OverworldGround {
            overworld: self,
            min_y: dimension.height.min_y,
            max_y: dimension.height.max_y(),
            sea_level: dimension.sea_level,
            heights,
        }
    }
}

fn ring_offsets(ring: i32) -> Vec<(i32, i32)> {
    if ring == 0 {
        return vec![(0, 0)];
    }
    let mut offsets = Vec::with_capacity(8 * ring as usize);
    for i in -ring..=ring {
        offsets.push((i, -ring));
        offsets.push((i, ring));
    }
    for i in (-ring + 1)..ring {
        offsets.push((-ring, i));
        offsets.push((ring, i));
    }
    offsets
}

const STRONGHOLD_Y: f64 = 32.0;
const STRUCTURE_SEARCH_RADIUS: i32 = 100;

fn nearest_chunk(chunks: &[(i32, i32)], from: Vec3) -> Option<(i32, i32)> {
    let (bx, by, bz) = (
        from.x.floor() as i64,
        from.y.floor() as i64,
        from.z.floor() as i64,
    );
    chunks.iter().copied().min_by_key(|&(x, z)| {
        let (dx, dy, dz) = (
            i64::from(x) * 16 + 8 - bx,
            i64::from(STRONGHOLD_Y as i32) - by,
            i64::from(z) * 16 + 8 - bz,
        );
        dx * dx + dy * dy + dz * dz
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_stronghold_to_the_origin_is_a_ring_position_and_the_closest() {
        let palette = &Resources::resolve().blocks;
        let mut overworld = Overworld::new(1, ClimateVariant::Normal, palette);
        let probe = overworld.biome_probe();
        let rings = overworld.structures.stronghold_chunks(&probe).to_vec();
        drop(probe);
        assert!(!rings.is_empty());
        let found = overworld.nearest_stronghold(Vec3::ZERO).unwrap();
        assert_eq!(found.y, 32.0);
        let chunk = (
            ((found.x - 8.0) / 16.0) as i32,
            ((found.z - 8.0) / 16.0) as i32,
        );
        assert_eq!(found.x, f64::from(chunk.0) * 16.0 + 8.0);
        assert_eq!(found.z, f64::from(chunk.1) * 16.0 + 8.0);
        assert!(rings.contains(&chunk));
        let distance = |(x, z): (i32, i32)| {
            let (dx, dy, dz) = (i64::from(x) * 16 + 8, 32, i64::from(z) * 16 + 8);
            dx * dx + dy * dy + dz * dz
        };
        assert!(
            rings
                .iter()
                .all(|&other| distance(chunk) <= distance(other))
        );
        overworld.disable_structures();
        assert_eq!(overworld.nearest_stronghold(Vec3::ZERO), None);
    }

    #[test]
    fn nearest_uses_the_chunk_center_not_the_corner() {
        let chunks = [(0, 0), (2, 0)];
        let from = Vec3::new(9.0, 32.0, 8.0);
        assert_eq!(nearest_chunk(&chunks, from), Some((0, 0)));
        let from = Vec3::new(25.0, 32.0, 8.0);
        assert_eq!(nearest_chunk(&chunks, from), Some((2, 0)));
        let from = Vec3::new(20.0, 32.0, 8.0);
        assert_eq!(nearest_chunk(&chunks, from), Some((0, 0)));
        assert_eq!(nearest_chunk(&[], from), None);
    }

    #[test]
    fn rings_cover_each_cell_once() {
        assert_eq!(ring_offsets(0), vec![(0, 0)]);
        for ring in 1..6 {
            let offsets = ring_offsets(ring);
            assert_eq!(offsets.len(), 8 * ring as usize);
            let mut sorted = offsets.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), offsets.len());
            assert!(offsets.iter().all(|(x, z)| x.abs().max(z.abs()) == ring));
        }
    }

    fn open_cells_below(chunk: &TerrainChunk, limit: i32) -> usize {
        let mut open = 0;
        for z in 0..16 {
            for x in 0..16 {
                for y in -63..limit {
                    open += usize::from(chunk.buffer.get(x, y, z).is_air());
                }
            }
        }
        open
    }

    #[test]
    fn carvers_open_caves_and_keep_the_bedrock_floor() {
        let resources = Resources::resolve();
        let palette = &resources.blocks;
        let dimension = Dimension::overworld();
        let carved = Overworld::new(77, ClimateVariant::Normal, palette);
        let plain = carved.clone().with_carvers(Carvers::none());
        let mut scratch = carved.source.scratch();
        let (mut with, mut without) = (0, 0);
        for pos in [
            ChunkPos::new(3, -5),
            ChunkPos::new(4, -5),
            ChunkPos::new(3, -4),
        ] {
            let after = carved.terrain_cached(&resources, &dimension, pos, &mut scratch);
            let before = plain.terrain_cached(&resources, &dimension, pos, &mut scratch);
            with += open_cells_below(&after, 50);
            without += open_cells_below(&before, 50);
            for z in 0..16 {
                for x in 0..16 {
                    assert_eq!(after.buffer.get(x, -64, z), palette[BlockKind::Bedrock]);
                }
            }
        }
        assert!(with > without + 500, "carved {with} vs plain {without}");
    }

    #[test]
    fn chunk_has_bedrock_floor_and_deepslate_below_zero() {
        let resources = Resources::resolve();
        let palette = &resources.blocks;
        let dimension = Dimension::overworld();
        let overworld = Overworld::new(77, ClimateVariant::Normal, palette);
        let mut scratch = overworld.source.scratch();
        let chunk =
            overworld.terrain_cached(&resources, &dimension, ChunkPos::new(3, -5), &mut scratch);
        let mut deepslate = 0;
        let mut stone_deep = 0;
        for z in 0..16 {
            for x in 0..16 {
                assert_eq!(chunk.buffer.get(x, -64, z), palette[BlockKind::Bedrock]);
                for y in -50..-1 {
                    let state = chunk.buffer.get(x, y, z);
                    if state == palette[BlockKind::Deepslate] {
                        deepslate += 1;
                    } else if state == palette[BlockKind::Stone] {
                        stone_deep += 1;
                    }
                }
                assert_ne!(chunk.buffer.get(x, 40, z), palette[BlockKind::Deepslate]);
            }
        }
        assert!(deepslate > 5000, "{deepslate}");
        assert_eq!(stone_deep, 0);
    }

    #[test]
    fn bedrock_floor_matches_the_vanilla_material_rule() {
        let resources = Resources::resolve();
        let palette = &resources.blocks;
        let dimension = Dimension::overworld();
        let overworld = Overworld::new(5, ClimateVariant::Normal, palette);
        let mut scratch = overworld.source.scratch();
        for line in include_str!("bedrock_columns.txt").lines() {
            let mut parts = line.split(' ');
            let _seed = parts.next();
            let x: i32 = parts.next().unwrap().parse().unwrap();
            let z: i32 = parts.next().unwrap().parse().unwrap();
            let expected = parts.next().unwrap();
            let chunk = overworld.terrain_cached(
                &resources,
                &dimension,
                BlockPos::new(x, 0, z).chunk(),
                &mut scratch,
            );
            let wanted: Vec<bool> = expected.chars().map(|c| c == 'b').collect();
            let got: Vec<bool> = (0..wanted.len())
                .map(|i| {
                    chunk
                        .buffer
                        .get((x & 15) as usize, -64 + i as i32, (z & 15) as usize)
                        == palette[BlockKind::Bedrock]
                })
                .collect();
            assert_eq!(got, wanted, "{x} {z}");
        }
    }
}
