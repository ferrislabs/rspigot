use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use rspigot_core::ports::{ChunkStore, EntityStore, StoreError};
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::poi::PoiChunkData;
use rspigot_domain::world::WorldHeight;
use rspigot_domain::{ChunkPos, Identifier};
use rspigot_nbt::{Compound, Tag, read_named, write_named};

use crate::chunk;
use crate::compression::Compression;
use crate::datafix::{self, DataKind};
use crate::error::AnvilError;
use crate::layout::DimensionLayout;
use crate::level::{optional_saved_data, update_saved_data};
use crate::lock::SessionLock;
use crate::region::{
    ChunkBody, RegionFile, StoredChunk, needs_external, region_file_name, stage_external,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnvilOptions {
    pub compression: Compression,
    pub max_open_regions: usize,
    pub sync_writes: bool,
}

impl Default for AnvilOptions {
    fn default() -> Self {
        Self {
            compression: Compression::Zlib,
            max_open_regions: 256,
            sync_writes: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Storage {
    Chunks,
    Entities,
    Poi,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RegionKey {
    storage: Storage,
    dimension: Identifier,
    x: i32,
    z: i32,
}

type Region = Mutex<Option<RegionFile>>;

#[derive(Debug)]
struct Slot {
    region: Arc<Region>,
    used: u64,
}

#[derive(Debug, Default)]
struct RegionCache {
    slots: HashMap<RegionKey, Slot>,
    clock: u64,
}

#[derive(Debug)]
pub struct AnvilStore {
    root: PathBuf,
    layout: DimensionLayout,
    options: AnvilOptions,
    heights: Mutex<Vec<(Identifier, WorldHeight)>>,
    cache: Mutex<RegionCache>,
    frozen: Mutex<HashSet<(Identifier, ChunkPos)>>,
    quarantined: Mutex<HashSet<(Storage, Identifier, ChunkPos)>>,
    locks: Mutex<HashMap<PathBuf, SessionLock>>,
}

impl AnvilStore {
    pub fn open(world_root: &Path, layout: DimensionLayout) -> Result<Self, StoreError> {
        Self::open_with(world_root, layout, AnvilOptions::default())
    }

    pub fn open_with(
        world_root: &Path,
        layout: DimensionLayout,
        mut options: AnvilOptions,
    ) -> Result<Self, StoreError> {
        options.max_open_regions = options.max_open_regions.max(1);
        let mut worlds = Vec::new();
        for dimension in ["overworld", "the_nether", "the_end"] {
            let dimension = Identifier::minecraft(dimension);
            layout
                .region_dir(world_root, &dimension)
                .map_err(AnvilError::into_store_io)?;
            layout
                .entities_dir(world_root, &dimension)
                .map_err(AnvilError::into_store_io)?;
            layout
                .poi_dir(world_root, &dimension)
                .map_err(AnvilError::into_store_io)?;
            let world = layout
                .world_dir(world_root, &dimension)
                .map_err(AnvilError::into_store_io)?;
            worlds.push(world);
        }
        let mut locks = HashMap::new();
        for world in worlds {
            if let Entry::Vacant(slot) = locks.entry(world) {
                let lock = SessionLock::acquire(slot.key()).map_err(AnvilError::into_store_io)?;
                slot.insert(lock);
            }
        }
        Ok(Self {
            root: world_root.to_path_buf(),
            layout,
            options,
            heights: Mutex::new(vec![
                (Identifier::minecraft("overworld"), WorldHeight::OVERWORLD),
                (Identifier::minecraft("the_nether"), WorldHeight::NETHER),
                (Identifier::minecraft("the_end"), WorldHeight::END),
            ]),
            cache: Mutex::new(RegionCache::default()),
            frozen: Mutex::new(HashSet::new()),
            quarantined: Mutex::new(HashSet::new()),
            locks: Mutex::new(locks),
        })
    }

    pub fn lock_dimension(&self, dimension: &Identifier) -> Result<(), StoreError> {
        self.ensure_locked(dimension)
            .map_err(AnvilError::into_store_io)
    }

    fn ensure_locked(&self, dimension: &Identifier) -> Result<(), AnvilError> {
        let world = self.layout.world_dir(&self.root, dimension)?;
        let mut locks = self.locks.lock();
        if let Entry::Vacant(slot) = locks.entry(world) {
            let lock = SessionLock::acquire(slot.key())?;
            slot.insert(lock);
        }
        Ok(())
    }

    fn owns_base_world(&self, world: &Path) -> bool {
        ["overworld", "the_nether", "the_end"].iter().any(|name| {
            self.layout
                .world_dir(&self.root, &Identifier::minecraft(name))
                .is_ok_and(|base| base == world)
        })
    }

    pub fn with_dimension_height(self, dimension: Identifier, height: WorldHeight) -> Self {
        self.register_dimension_height(dimension, height);
        self
    }

    pub fn register_dimension_height(&self, dimension: Identifier, height: WorldHeight) {
        let mut heights = self.heights.lock();
        match heights.iter_mut().find(|(known, _)| *known == dimension) {
            Some(entry) => entry.1 = height,
            None => heights.push((dimension, height)),
        }
    }

    pub fn world_root(&self) -> &Path {
        &self.root
    }

    pub fn layout(&self) -> DimensionLayout {
        self.layout
    }

    pub fn options(&self) -> AnvilOptions {
        self.options
    }

    pub fn cached_regions(&self) -> usize {
        self.cache.lock().slots.len()
    }

    pub fn erase_dimension(&self, dimension: &Identifier) -> Result<(), StoreError> {
        let folder = self
            .layout
            .dimension_dir(&self.root, dimension)
            .map_err(|error| StoreError::Io(std::io::Error::other(error.to_string())))?;
        let closing: Vec<Arc<Region>> = {
            let mut cache = self.cache.lock();
            let keys: Vec<RegionKey> = cache
                .slots
                .keys()
                .filter(|key| key.dimension == *dimension)
                .cloned()
                .collect();
            keys.into_iter()
                .filter_map(|key| cache.slots.remove(&key))
                .map(|slot| slot.region)
                .collect()
        };
        for region in closing {
            close_region(region);
        }
        let world = self
            .layout
            .world_dir(&self.root, dimension)
            .map_err(AnvilError::into_store_io)?;
        if !self.owns_base_world(&world) {
            let released = self.locks.lock().remove(&world);
            if let Some(lock) = released {
                let lock_path = lock.path().to_path_buf();
                drop(lock);
                match std::fs::remove_file(&lock_path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(StoreError::Io(error)),
                }
            }
        }
        match std::fs::remove_dir_all(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(StoreError::Io(error)),
        }
        let mut parent = folder.parent();
        for _ in 0..3 {
            let Some(path) = parent else { break };
            if std::fs::remove_dir(path).is_err() {
                break;
            }
            parent = path.parent();
        }
        Ok(())
    }

    pub fn exists(&self, dimension: &Identifier, pos: ChunkPos) -> Result<bool, StoreError> {
        self.chunk_exists(dimension, pos)
            .map_err(|error| error.into_store(pos))
    }

    fn chunk_exists(&self, dimension: &Identifier, pos: ChunkPos) -> Result<bool, AnvilError> {
        let region = self.acquire(Storage::Chunks, dimension, pos);
        let mut guard = region.lock();
        if guard.is_none() {
            let path = self.region_path(Storage::Chunks, dimension, pos)?;
            *guard = RegionFile::open(&path, false, self.options.sync_writes)?;
        }
        Ok(guard.as_ref().is_some_and(|file| file.has_chunk(pos)))
    }

    fn height_for(&self, dimension: &Identifier) -> Option<WorldHeight> {
        self.heights
            .lock()
            .iter()
            .find(|(known, _)| known == dimension)
            .map(|(_, height)| *height)
    }

    fn acquire(&self, storage: Storage, dimension: &Identifier, pos: ChunkPos) -> Arc<Region> {
        let key = RegionKey {
            storage,
            dimension: dimension.clone(),
            x: pos.x >> 5,
            z: pos.z >> 5,
        };
        let mut evicted = Vec::new();
        let region = {
            let mut cache = self.cache.lock();
            cache.clock += 1;
            let tick = cache.clock;
            if let Some(slot) = cache.slots.get_mut(&key) {
                slot.used = tick;
                return Arc::clone(&slot.region);
            }
            let region: Arc<Region> = Arc::new(Mutex::new(None));
            cache.slots.insert(
                key,
                Slot {
                    region: Arc::clone(&region),
                    used: tick,
                },
            );
            while cache.slots.len() > self.options.max_open_regions {
                let victim = cache
                    .slots
                    .iter()
                    .filter(|(_, slot)| Arc::strong_count(&slot.region) == 1)
                    .min_by_key(|(_, slot)| slot.used)
                    .map(|(key, _)| key.clone());
                match victim.and_then(|key| cache.slots.remove(&key)) {
                    Some(slot) => evicted.push(slot.region),
                    None => break,
                }
            }
            region
        };
        for region in evicted {
            close_region(region);
        }
        region
    }

    fn region_path(
        &self,
        storage: Storage,
        dimension: &Identifier,
        pos: ChunkPos,
    ) -> Result<PathBuf, AnvilError> {
        let dir = match storage {
            Storage::Chunks => self.layout.region_dir(&self.root, dimension)?,
            Storage::Entities => self.layout.entities_dir(&self.root, dimension)?,
            Storage::Poi => self.layout.poi_dir(&self.root, dimension)?,
        };
        Ok(dir.join(region_file_name(pos)))
    }

    fn read_stored(
        &self,
        storage: Storage,
        dimension: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<StoredChunk>, AnvilError> {
        let region = self.acquire(storage, dimension, pos);
        let mut guard = region.lock();
        if guard.is_none() {
            let path = self.region_path(storage, dimension, pos)?;
            *guard = RegionFile::open(&path, false, self.options.sync_writes)?;
        }
        match guard.as_mut() {
            Some(file) => file.read(pos),
            None => Ok(None),
        }
    }

    fn load_chunk(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<ChunkColumn>, AnvilError> {
        let height = self.height_for(dimension);
        self.read_decoded(Storage::Chunks, dimension, pos, |bytes| {
            chunk::decode(bytes, pos, height)
        })
        .map(Option::flatten)
    }

    fn read_decoded<T>(
        &self,
        storage: Storage,
        dimension: &Identifier,
        pos: ChunkPos,
        decode: impl FnOnce(&[u8]) -> Result<T, AnvilError>,
    ) -> Result<Option<T>, AnvilError> {
        let stored = match self.read_stored(storage, dimension, pos) {
            Ok(Some(stored)) => stored,
            Ok(None) => return Ok(None),
            Err(error) => {
                if error.is_version() {
                    self.freeze(dimension, pos);
                } else if let Ok(Some(raw)) = self.raw_sectors(storage, dimension, pos) {
                    self.quarantine(storage, dimension, pos, &raw);
                }
                return Err(error);
            }
        };
        let decoded = Compression::from_id(stored.compression_id)
            .ok_or(AnvilError::UnsupportedCompression(stored.compression_id))
            .and_then(|compression| compression.decompress(&stored.data))
            .and_then(|bytes| decode(&bytes));
        match decoded {
            Ok(value) => Ok(Some(value)),
            Err(error) => {
                if error.is_version() {
                    self.freeze(dimension, pos);
                } else {
                    let mut copy = Vec::with_capacity(stored.data.len() + 5);
                    copy.extend_from_slice(&(stored.data.len() as i32 + 1).to_be_bytes());
                    copy.push(stored.compression_id);
                    copy.extend_from_slice(&stored.data);
                    self.quarantine(storage, dimension, pos, &copy);
                }
                Err(error)
            }
        }
    }

    fn raw_sectors(
        &self,
        storage: Storage,
        dimension: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<Vec<u8>>, AnvilError> {
        let region = self.acquire(storage, dimension, pos);
        let mut guard = region.lock();
        match guard.as_mut() {
            Some(file) => file.raw_sectors(pos),
            None => Ok(None),
        }
    }

    fn freeze(&self, dimension: &Identifier, pos: ChunkPos) {
        self.frozen.lock().insert((dimension.clone(), pos));
    }

    fn is_frozen(&self, dimension: &Identifier, pos: ChunkPos) -> bool {
        let frozen = self.frozen.lock();
        !frozen.is_empty() && frozen.contains(&(dimension.clone(), pos))
    }

    fn quarantine(&self, storage: Storage, dimension: &Identifier, pos: ChunkPos, bytes: &[u8]) {
        if !self
            .quarantined
            .lock()
            .insert((storage, dimension.clone(), pos))
        {
            return;
        }
        let result = self
            .region_path(storage, dimension, pos)
            .map_err(|error| std::io::Error::other(error.to_string()))
            .and_then(|path| {
                let dir = path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join("corrupted");
                write_quarantine(&dir, pos, bytes)
            });
        match result {
            Ok(path) => {
                tracing::warn!(path = %path.display(), ?pos, "unreadable chunk data copied to quarantine");
            }
            Err(error) => {
                tracing::error!(%error, ?pos, "failed to copy unreadable chunk data to quarantine");
            }
        }
    }

    fn load_entity_chunk(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<Vec<Compound>>, AnvilError> {
        self.read_decoded(Storage::Entities, dimension, pos, |bytes| {
            decode_entities(bytes, pos)
        })
    }

    fn save_entity_chunk(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
        entities: &[Compound],
    ) -> Result<(), AnvilError> {
        if self.is_frozen(dimension, pos) {
            tracing::debug!(?pos, "skipping entity save at a frozen position");
            return Ok(());
        }
        self.ensure_locked(dimension)?;
        if entities.is_empty() {
            let region = self.acquire(Storage::Entities, dimension, pos);
            let mut guard = region.lock();
            if guard.is_none() {
                let path = self.region_path(Storage::Entities, dimension, pos)?;
                *guard = RegionFile::open(&path, false, self.options.sync_writes)?;
            }
            return match guard.as_mut() {
                Some(file) => file.clear(pos),
                None => Ok(()),
            };
        }
        let mut root = Compound::new()
            .with("DataVersion", chunk::DATA_VERSION)
            .with(
                "Entities",
                Tag::List(entities.iter().cloned().map(Tag::Compound).collect()),
            )
            .with("Position", Tag::IntArray(vec![pos.x, pos.z]));
        rspigot_domain::bundle::strip_runtime_selection(&mut root);
        let mut bytes = Vec::with_capacity(1024);
        write_named(&mut bytes, "", &root);
        self.write_bytes(Storage::Entities, dimension, pos, &bytes)
    }

    fn load_poi_chunk(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<PoiChunkData>, AnvilError> {
        self.read_decoded(Storage::Poi, dimension, pos, crate::poi::decode)
    }

    fn save_poi_chunk(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
        data: &PoiChunkData,
    ) -> Result<(), AnvilError> {
        if self.is_frozen(dimension, pos) {
            tracing::debug!(?pos, "skipping poi save at a frozen position");
            return Ok(());
        }
        self.ensure_locked(dimension)?;
        if data.is_empty() {
            let region = self.acquire(Storage::Poi, dimension, pos);
            let mut guard = region.lock();
            if guard.is_none() {
                let path = self.region_path(Storage::Poi, dimension, pos)?;
                *guard = RegionFile::open(&path, false, self.options.sync_writes)?;
            }
            return match guard.as_mut() {
                Some(file) => file.clear(pos),
                None => Ok(()),
            };
        }
        self.write_bytes(Storage::Poi, dimension, pos, &crate::poi::encode(data))
    }

    fn write_bytes(
        &self,
        storage: Storage,
        dimension: &Identifier,
        pos: ChunkPos,
        bytes: &[u8],
    ) -> Result<(), AnvilError> {
        self.ensure_locked(dimension)?;
        let compression = self.options.compression;
        let data = compression.compress(bytes)?;
        let path = self.region_path(storage, dimension, pos)?;
        let staged = if needs_external(data.len()) {
            let dir = path.parent().unwrap_or_else(|| Path::new("."));
            Some(stage_external(dir, pos, &data)?)
        } else {
            None
        };
        let result = self.commit(
            storage,
            dimension,
            pos,
            &path,
            compression.id(),
            &data,
            staged.as_deref(),
        );
        if result.is_err()
            && let Some(staged) = &staged
        {
            let _ = std::fs::remove_file(staged);
        }
        result
    }

    fn save_chunk(&self, dimension: &Identifier, column: &ChunkColumn) -> Result<(), AnvilError> {
        let pos = column.pos();
        if self.is_frozen(dimension, pos) {
            tracing::debug!(?pos, "skipping chunk save at a frozen position");
            return Ok(());
        }
        if let Some(expected) = self.height_for(dimension)
            && expected != column.height()
        {
            return Err(AnvilError::corrupt(format!(
                "chunk height {:?} does not match the height {expected:?} of {dimension}",
                column.height()
            )));
        }
        self.write_bytes(Storage::Chunks, dimension, pos, &chunk::encode(column))
    }

    #[allow(clippy::too_many_arguments)]
    fn commit(
        &self,
        storage: Storage,
        dimension: &Identifier,
        pos: ChunkPos,
        path: &Path,
        compression_id: u8,
        data: &[u8],
        staged: Option<&Path>,
    ) -> Result<(), AnvilError> {
        let region = self.acquire(storage, dimension, pos);
        let mut guard = region.lock();
        if guard.is_none() {
            *guard = RegionFile::open(path, true, self.options.sync_writes)?;
        }
        let body = match staged {
            Some(staged) => ChunkBody::Staged(staged),
            None => ChunkBody::Inline(data),
        };
        match guard.as_mut() {
            Some(file) => file.write(pos, compression_id, body),
            None => Err(AnvilError::corrupt("region file could not be created")),
        }
    }
}

fn decode_entities(bytes: &[u8], pos: ChunkPos) -> Result<Vec<Compound>, AnvilError> {
    let mut input = bytes;
    let (_, root) = read_named(&mut input)?;
    let root = datafix::upgrade_checked(DataKind::Entity, root)?.compound;
    if let Some([x, z]) = root
        .get_int_array("Position")
        .map(|p| [p.first(), p.get(1)])
        && (x.copied(), z.copied()) != (Some(pos.x), Some(pos.z))
    {
        tracing::error!(
            "Entity chunk file at {pos:?} is in the wrong location. (Expected {pos:?}, got [{:?}, {:?}])",
            x,
            z
        );
    }
    let entities = root
        .get_list("Entities")
        .map(|list| list.iter().filter_map(Tag::as_compound).cloned().collect())
        .unwrap_or_default();
    Ok(entities)
}

fn write_quarantine(dir: &Path, pos: ChunkPos, bytes: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let mut n = 0u32;
    loop {
        let path = dir.join(format!("c.{}.{}.{n}.bin", pos.x, pos.z));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(bytes)?;
                file.sync_all()?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(error) => return Err(error),
        }
    }
}

fn close_region(region: Arc<Region>) {
    let Ok(region) = Arc::try_unwrap(region) else {
        return;
    };
    if let Some(mut file) = region.into_inner()
        && file.is_dirty()
        && let Err(error) = file.sync_all()
    {
        tracing::warn!(%error, "failed to sync an evicted region file");
    }
}

impl ChunkStore for AnvilStore {
    fn load(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<ChunkColumn>, StoreError> {
        self.load_chunk(dimension, pos)
            .map_err(|error| error.into_store(pos))
    }

    fn save(&self, dimension: &Identifier, column: &ChunkColumn) -> Result<(), StoreError> {
        self.save_chunk(dimension, column)
            .map_err(|error| error.into_store(column.pos()))
    }

    fn flush(&self) -> Result<(), StoreError> {
        let regions: Vec<Arc<Region>> = self
            .cache
            .lock()
            .slots
            .values()
            .map(|slot| Arc::clone(&slot.region))
            .collect();
        let mut failure = None;
        for region in regions {
            let mut guard = region.lock();
            if let Some(file) = guard.as_mut()
                && file.is_dirty()
                && let Err(error) = file.sync_all()
            {
                failure.get_or_insert(error);
            }
        }
        failure.map_or(Ok(()), |error| Err(error.into_store_io()))
    }
}

impl EntityStore for AnvilStore {
    fn load_entities(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<Vec<Compound>>, StoreError> {
        self.load_entity_chunk(dimension, pos)
            .map_err(|error| error.into_store(pos))
    }

    fn save_entities(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
        entities: &[Compound],
    ) -> Result<(), StoreError> {
        self.save_entity_chunk(dimension, pos, entities)
            .map_err(|error| error.into_store(pos))
    }

    fn load_poi(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
    ) -> Result<Option<PoiChunkData>, StoreError> {
        self.load_poi_chunk(dimension, pos)
            .map_err(|error| error.into_store(pos))
    }

    fn save_poi(
        &self,
        dimension: &Identifier,
        pos: ChunkPos,
        data: &PoiChunkData,
    ) -> Result<(), StoreError> {
        self.save_poi_chunk(dimension, pos, data)
            .map_err(|error| error.into_store(pos))
    }

    fn load_world_data(
        &self,
        dimension: &Identifier,
        name: &str,
    ) -> Result<Option<Compound>, StoreError> {
        let folder = self
            .layout
            .dimension_dir(&self.root, dimension)
            .map_err(AnvilError::into_store_io)?;
        Ok(optional_saved_data(&folder, name))
    }

    fn save_world_data(
        &self,
        dimension: &Identifier,
        name: &str,
        data: &Compound,
    ) -> Result<(), StoreError> {
        self.lock_dimension(dimension)?;
        let folder = self
            .layout
            .dimension_dir(&self.root, dimension)
            .map_err(AnvilError::into_store_io)?;
        update_saved_data(&folder, name, |stored| {
            stored.clone_from(data);
            true
        })
        .map(drop)
        .map_err(AnvilError::into_store_io)
    }
}

impl Drop for AnvilStore {
    fn drop(&mut self) {
        if let Err(error) = self.flush() {
            tracing::warn!(%error, "failed to flush the chunk store on drop");
        }
    }
}
