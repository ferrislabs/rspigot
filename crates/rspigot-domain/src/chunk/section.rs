use rspigot_blocks::StateFlags;

use super::paletted::{Biomes, Blocks, PalettedContainer};
use crate::ids::{BiomeId, BlockStateId};

pub const SECTION_VOLUME: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkSection {
    blocks: PalettedContainer<BlockStateId, Blocks>,
    biomes: PalettedContainer<BiomeId, Biomes>,
    non_air: u16,
    ticking: u16,
}

pub fn ticks_randomly(state: BlockStateId) -> bool {
    let flags = state.flags();
    flags.contains(StateFlags::RANDOMLY_TICKS) || flags.contains(StateFlags::LAVA)
}

pub const fn block_index(x: usize, y: usize, z: usize) -> usize {
    (y << 8) | (z << 4) | x
}

pub const fn biome_index(x: usize, y: usize, z: usize) -> usize {
    (y << 4) | (z << 2) | x
}

impl ChunkSection {
    pub fn empty(biome: BiomeId) -> Self {
        Self {
            blocks: PalettedContainer::single(BlockStateId::AIR),
            biomes: PalettedContainer::single(biome),
            non_air: 0,
            ticking: 0,
        }
    }

    pub fn from_parts(
        blocks: PalettedContainer<BlockStateId, Blocks>,
        biomes: PalettedContainer<BiomeId, Biomes>,
    ) -> Self {
        let (non_air, ticking) = count_states(&blocks);
        Self {
            blocks,
            biomes,
            non_air,
            ticking,
        }
    }

    pub fn block(&self, x: usize, y: usize, z: usize) -> BlockStateId {
        self.blocks.get(block_index(x, y, z))
    }

    pub fn set_block(&mut self, x: usize, y: usize, z: usize, state: BlockStateId) -> BlockStateId {
        let old = self.blocks.set(block_index(x, y, z), state);
        match (old.is_air(), state.is_air()) {
            (true, false) => self.non_air += 1,
            (false, true) => self.non_air -= 1,
            _ => {}
        }
        match (ticks_randomly(old), ticks_randomly(state)) {
            (false, true) => self.ticking += 1,
            (true, false) => self.ticking -= 1,
            _ => {}
        }
        old
    }

    pub fn fill(&mut self, state: BlockStateId) {
        self.blocks.fill(state);
        self.non_air = if state.is_air() {
            0
        } else {
            SECTION_VOLUME as u16
        };
        self.ticking = if ticks_randomly(state) {
            SECTION_VOLUME as u16
        } else {
            0
        };
    }

    pub fn biome(&self, x: usize, y: usize, z: usize) -> BiomeId {
        self.biomes.get(biome_index(x, y, z))
    }

    pub fn set_biome(&mut self, x: usize, y: usize, z: usize, biome: BiomeId) {
        self.biomes.set(biome_index(x, y, z), biome);
    }

    pub fn fill_biome(&mut self, biome: BiomeId) {
        self.biomes.fill(biome);
    }

    pub fn blocks(&self) -> &PalettedContainer<BlockStateId, Blocks> {
        &self.blocks
    }

    pub fn biomes(&self) -> &PalettedContainer<BiomeId, Biomes> {
        &self.biomes
    }

    pub fn blocks_mut(&mut self) -> &mut PalettedContainer<BlockStateId, Blocks> {
        &mut self.blocks
    }

    pub fn non_air_count(&self) -> u16 {
        self.non_air
    }

    pub fn ticking_count(&self) -> u16 {
        self.ticking
    }

    pub fn is_randomly_ticking(&self) -> bool {
        self.ticking != 0
    }

    pub fn is_empty(&self) -> bool {
        self.non_air == 0
    }

    pub fn recount(&mut self) {
        (self.non_air, self.ticking) = count_states(&self.blocks);
    }
}

fn count_states(blocks: &PalettedContainer<BlockStateId, Blocks>) -> (u16, u16) {
    if let Some(single) = blocks.single_value() {
        let full = SECTION_VOLUME as u16;
        return (
            if single.is_air() { 0 } else { full },
            if ticks_randomly(single) { full } else { 0 },
        );
    }
    let palette = blocks.palette();
    let air_slots: Vec<bool> = palette.iter().map(|s| s.is_air()).collect();
    let ticking_slots: Vec<bool> = palette.iter().map(|s| ticks_randomly(*s)).collect();
    let mut non_air = 0;
    let mut ticking = 0;
    for i in 0..SECTION_VOLUME {
        let slot = blocks.palette_index(i);
        non_air += u16::from(!air_slots[slot]);
        ticking += u16::from(ticking_slots[slot]);
    }
    (non_air, ticking)
}

#[cfg(test)]
mod tests {
    use rspigot_blocks::BlockKind;

    use super::*;

    #[test]
    fn non_air_count_tracks_changes() {
        let mut s = ChunkSection::empty(BiomeId(0));
        s.set_block(1, 2, 3, BlockStateId(1));
        s.set_block(1, 2, 4, BlockStateId(1));
        assert_eq!(s.non_air_count(), 2);
        s.set_block(1, 2, 3, BlockStateId::AIR);
        assert_eq!(s.non_air_count(), 1);
        assert_eq!(s.block(1, 2, 4), BlockStateId(1));
    }

    #[test]
    fn fill_sets_full_count() {
        let mut s = ChunkSection::empty(BiomeId(0));
        s.fill(BlockStateId(1));
        assert_eq!(s.non_air_count(), 4096);
    }

    fn ticking_state() -> BlockStateId {
        BlockKind::Wheat.default_state()
    }

    #[test]
    fn ticking_count_follows_set_block_for_blocks_and_lava() {
        let mut s = ChunkSection::empty(BiomeId(0));
        assert!(!s.is_randomly_ticking());
        s.set_block(1, 2, 3, ticking_state());
        s.set_block(1, 2, 4, BlockKind::Lava.default_state());
        s.set_block(1, 2, 5, BlockKind::Stone.default_state());
        assert_eq!(s.ticking_count(), 2);
        assert!(s.is_randomly_ticking());
        s.set_block(1, 2, 3, ticking_state());
        assert_eq!(s.ticking_count(), 2);
        s.set_block(1, 2, 3, BlockKind::Stone.default_state());
        s.set_block(1, 2, 4, BlockStateId::AIR);
        assert_eq!(s.ticking_count(), 0);
        assert!(!s.is_randomly_ticking());
    }

    #[test]
    fn ticking_count_is_computed_on_construction_and_fill() {
        let mut s = ChunkSection::empty(BiomeId(0));
        s.fill(ticking_state());
        assert_eq!(s.ticking_count(), 4096);
        s.fill(BlockKind::Stone.default_state());
        assert_eq!(s.ticking_count(), 0);
        let mut blocks = PalettedContainer::single(BlockKind::Stone.default_state());
        blocks.set(5, ticking_state());
        blocks.set(9, ticking_state());
        let built = ChunkSection::from_parts(blocks, PalettedContainer::single(BiomeId(0)));
        assert_eq!(built.ticking_count(), 2);
        let uniform = ChunkSection::from_parts(
            PalettedContainer::single(ticking_state()),
            PalettedContainer::single(BiomeId(0)),
        );
        assert_eq!(uniform.ticking_count(), 4096);
    }

    #[test]
    fn recount_refreshes_the_ticking_count() {
        let mut s = ChunkSection::empty(BiomeId(0));
        s.blocks_mut().set(7, ticking_state());
        s.recount();
        assert_eq!(s.ticking_count(), 1);
    }
}
