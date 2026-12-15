use std::sync::OnceLock;

use rspigot_data::{registries, tags};
use rspigot_domain::BlockStateId;
use rspigot_domain::chunk::{ChunkColumn, Heightmap, HeightmapKind, Heightmaps};

const WORLD_SURFACE: u8 = 1;
const OCEAN_FLOOR: u8 = 2;
const MOTION_BLOCKING: u8 = 4;
const MOTION_BLOCKING_NO_LEAVES: u8 = 8;
const FLUID: u8 = 16;
const LEAVES: u8 = 32;
const SOLID: u8 = WORLD_SURFACE | OCEAN_FLOOR | MOTION_BLOCKING | MOTION_BLOCKING_NO_LEAVES;
const MAP_COUNT: usize = 4;
const AIR_KINDS: [&str; 3] = ["minecraft:air", "minecraft:void_air", "minecraft:cave_air"];
const FLUID_KINDS: [&str; 2] = ["minecraft:water", "minecraft:lava"];
const SNOW: &str = "minecraft:snow";
const SURFACE_ONLY_TAGS: [&str; 4] = [
    "minecraft:replaceable",
    "minecraft:flowers",
    "minecraft:saplings",
    "minecraft:crops",
];
const LEAVES_TAG: &str = "minecraft:leaves";
const BLOCK_REGISTRY: &str = "minecraft:block";

static FLAGS: OnceLock<Box<[u8]>> = OnceLock::new();

fn tag_ids(tag: &str) -> &'static [u32] {
    tags::TAGS
        .iter()
        .find(|registry| registry.registry == BLOCK_REGISTRY)
        .and_then(|registry| registry.tags.iter().find(|(name, _)| *name == tag))
        .map_or(&[], |(_, ids)| *ids)
}

fn build_flags() -> Box<[u8]> {
    let names = registries::static_entries(BLOCK_REGISTRY).unwrap_or(&[]);
    let mut per_block = vec![SOLID; names.len()];
    for tag in SURFACE_ONLY_TAGS {
        for id in tag_ids(tag) {
            if let Some(flags) = per_block.get_mut(*id as usize) {
                *flags = WORLD_SURFACE;
            }
        }
    }
    for id in tag_ids(LEAVES_TAG) {
        if let Some(flags) = per_block.get_mut(*id as usize) {
            *flags = WORLD_SURFACE | OCEAN_FLOOR | MOTION_BLOCKING | LEAVES;
        }
    }
    for (id, name) in names.iter().enumerate() {
        if AIR_KINDS.contains(name) {
            per_block[id] = 0;
        } else if FLUID_KINDS.contains(name) {
            per_block[id] = WORLD_SURFACE | MOTION_BLOCKING | MOTION_BLOCKING_NO_LEAVES | FLUID;
        } else if *name == SNOW {
            per_block[id] = SOLID;
        }
    }
    (0..rspigot_blocks::STATE_COUNT)
        .map(|state| {
            let Ok(state) = u16::try_from(state) else {
                return 0;
            };
            let id = BlockStateId(state);
            let base = id
                .kind()
                .and_then(|kind| per_block.get(usize::from(kind.id().0)))
                .copied()
                .unwrap_or(0);
            let snow = id.kind().map(rspigot_blocks::BlockKind::name) == Some(SNOW);
            if base == SOLID && id.collision_shape().is_empty() && !snow {
                WORLD_SURFACE
            } else {
                base
            }
        })
        .collect()
}

fn flags(state: BlockStateId) -> u8 {
    FLAGS
        .get_or_init(build_flags)
        .get(usize::from(state.0))
        .copied()
        .unwrap_or(0)
}

pub fn heightmaps_of(column: &ChunkColumn) -> Heightmaps {
    let mut maps: [Heightmap; MAP_COUNT] = std::array::from_fn(|_| Heightmap::default());
    for z in 0..16 {
        for x in 0..16 {
            let found = column_heights(column, x, z);
            for (map, value) in maps.iter_mut().zip(found) {
                map.set(x, z, value);
            }
        }
    }
    let [surface, floor, motion, no_leaves] = maps;
    let mut result = Heightmaps::default();
    for (kind, source) in [
        (HeightmapKind::WorldSurfaceWg, &surface),
        (HeightmapKind::WorldSurface, &surface),
        (HeightmapKind::OceanFloorWg, &floor),
        (HeightmapKind::OceanFloor, &floor),
        (HeightmapKind::MotionBlocking, &motion),
        (HeightmapKind::MotionBlockingNoLeaves, &no_leaves),
    ] {
        *result.get_or_insert(kind) = source.clone();
    }
    result
}

fn column_heights(column: &ChunkColumn, x: usize, z: usize) -> [u16; MAP_COUNT] {
    let mut found = [0u16; MAP_COUNT];
    let mut remaining = SOLID;
    for (index, section) in column.sections().iter().enumerate().rev() {
        if remaining == 0 {
            break;
        }
        if section.is_empty() {
            continue;
        }
        for y in (0..16).rev() {
            let hit = flags(section.block(x, y, z)) & remaining;
            if hit == 0 {
                continue;
            }
            let height = (index * 16 + y + 1) as u16;
            for (bit, slot) in found.iter_mut().enumerate() {
                if hit & (1 << bit) != 0 {
                    *slot = height;
                }
            }
            remaining &= !hit;
            if remaining == 0 {
                break;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use rspigot_blocks::BlockKind;
    use rspigot_domain::chunk::ChunkSection;
    use rspigot_domain::world::Dimension;
    use rspigot_domain::{BiomeId, ChunkPos};

    use super::*;

    fn empty() -> ChunkColumn {
        ChunkColumn::empty(
            ChunkPos::new(0, 0),
            Dimension::overworld().height,
            BiomeId(0),
        )
    }

    fn put(column: &mut ChunkColumn, x: usize, y: usize, z: usize, kind: BlockKind) {
        column.sections_mut()[y >> 4].set_block(x, y & 15, z, kind.default_state());
    }

    fn height(maps: &Heightmaps, kind: HeightmapKind, x: usize, z: usize) -> u16 {
        maps.get(kind).expect("a map").get(x, z)
    }

    #[test]
    fn an_empty_column_has_flat_zero_maps() {
        let maps = heightmaps_of(&empty());
        for kind in HeightmapKind::ALL {
            assert_eq!(height(&maps, kind, 3, 3), 0, "{kind:?}");
        }
    }

    #[test]
    fn water_grass_and_leaves_count_in_their_own_maps() {
        let mut column = empty();
        put(&mut column, 0, 10, 0, BlockKind::Stone);
        put(&mut column, 0, 11, 0, BlockKind::Water);
        put(&mut column, 1, 10, 0, BlockKind::Stone);
        put(&mut column, 1, 11, 0, BlockKind::ShortGrass);
        put(&mut column, 2, 10, 0, BlockKind::Stone);
        put(&mut column, 2, 11, 0, BlockKind::OakLeaves);
        let maps = heightmaps_of(&column);
        assert_eq!(height(&maps, HeightmapKind::OceanFloor, 0, 0), 11);
        assert_eq!(height(&maps, HeightmapKind::WorldSurface, 0, 0), 12);
        assert_eq!(height(&maps, HeightmapKind::MotionBlocking, 0, 0), 12);
        assert_eq!(height(&maps, HeightmapKind::WorldSurface, 1, 0), 12);
        assert_eq!(height(&maps, HeightmapKind::MotionBlocking, 1, 0), 11);
        assert_eq!(height(&maps, HeightmapKind::MotionBlocking, 2, 0), 12);
        assert_eq!(
            height(&maps, HeightmapKind::MotionBlockingNoLeaves, 2, 0),
            11
        );
    }

    #[test]
    fn a_section_without_blocks_is_skipped_and_the_top_block_wins() {
        let mut column = empty();
        put(&mut column, 4, 100, 4, BlockKind::Dirt);
        put(&mut column, 4, 5, 4, BlockKind::Stone);
        let maps = heightmaps_of(&column);
        assert_eq!(height(&maps, HeightmapKind::WorldSurface, 4, 4), 101);
        assert!(column.sections().iter().any(ChunkSection::is_empty));
    }
}
