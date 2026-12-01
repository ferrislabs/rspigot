use std::collections::BTreeMap;

use md5::{Digest, Md5};
use rspigot_nbt::{Compound, Tag};

const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;
const SILVER: u64 = 0x6A09_E667_F3BC_C909;

const fn mix_stafford13(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

pub fn upgrade_unmixed(seed: i64) -> (u64, u64) {
    let lo = (seed as u64) ^ SILVER;
    (lo, lo.wrapping_add(GOLDEN))
}

pub fn seed_for_key(key: &str) -> (u64, u64) {
    let digest = Md5::digest(key.as_bytes());
    let lo = u64::from_be_bytes(digest[0..8].try_into().unwrap_or_default());
    let hi = u64::from_be_bytes(digest[8..16].try_into().unwrap_or_default());
    (lo, hi)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Xoroshiro {
    lo: u64,
    hi: u64,
}

impl Xoroshiro {
    pub fn from_parts(lo: u64, hi: u64) -> Self {
        if lo == 0 && hi == 0 {
            Self {
                lo: GOLDEN,
                hi: SILVER,
            }
        } else {
            Self { lo, hi }
        }
    }

    pub fn for_sequence(seed: i64, id: Option<&str>) -> Self {
        let (mut lo, mut hi) = upgrade_unmixed(seed);
        if let Some(id) = id {
            let (key_lo, key_hi) = seed_for_key(id);
            lo ^= key_lo;
            hi ^= key_hi;
        }
        Self::from_parts(mix_stafford13(lo), mix_stafford13(hi))
    }

    pub fn next_long(&mut self) -> u64 {
        let (lo, mut hi) = (self.lo, self.hi);
        let result = lo.wrapping_add(hi).rotate_left(17).wrapping_add(lo);
        hi ^= lo;
        self.lo = lo.rotate_left(49) ^ hi ^ (hi << 21);
        self.hi = hi.rotate_left(28);
        result
    }

    pub fn next_int(&mut self, bound: u32) -> u32 {
        let draw = |rng: &mut Self| u64::from(rng.next_long() as u32);
        let mut product = draw(self) * u64::from(bound);
        let mut low = product & 0xFFFF_FFFF;
        if low < u64::from(bound) {
            let threshold = u64::from(bound.wrapping_neg() % bound);
            while low < threshold {
                product = draw(self) * u64::from(bound);
                low = product & 0xFFFF_FFFF;
            }
        }
        (product >> 32) as u32
    }

    pub fn state(&self) -> (u64, u64) {
        (self.lo, self.hi)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RandomSequences {
    pub salt: i32,
    pub include_world_seed: bool,
    pub include_sequence_id: bool,
    sequences: BTreeMap<String, Xoroshiro>,
    dirty: bool,
}

impl Default for RandomSequences {
    fn default() -> Self {
        Self {
            salt: 0,
            include_world_seed: true,
            include_sequence_id: true,
            sequences: BTreeMap::new(),
            dirty: false,
        }
    }
}

fn create(
    id: &str,
    world_seed: i64,
    salt: i32,
    include_world_seed: bool,
    include_sequence_id: bool,
) -> Xoroshiro {
    let seed = (if include_world_seed { world_seed } else { 0 }) ^ i64::from(salt);
    Xoroshiro::for_sequence(seed, include_sequence_id.then_some(id))
}

impl RandomSequences {
    pub fn len(&self) -> usize {
        self.sequences.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sequences.is_empty()
    }

    pub fn next_int_between(&mut self, id: &str, world_seed: i64, min: i32, max: i32) -> i32 {
        let (salt, iws, isi) = (self.salt, self.include_world_seed, self.include_sequence_id);
        let sequence = self
            .sequences
            .entry(id.to_owned())
            .or_insert_with(|| create(id, world_seed, salt, iws, isi));
        self.dirty = true;
        let size = (i64::from(max) - i64::from(min) + 1) as u32;
        sequence.next_int(size) as i32 + min
    }

    pub fn reset(&mut self, id: &str, world_seed: i64) {
        let sequence = create(
            id,
            world_seed,
            self.salt,
            self.include_world_seed,
            self.include_sequence_id,
        );
        self.sequences.insert(id.to_owned(), sequence);
        self.dirty = true;
    }

    pub fn reset_with(
        &mut self,
        id: &str,
        world_seed: i64,
        salt: i32,
        include_world_seed: bool,
        include_sequence_id: bool,
    ) {
        let sequence = create(
            id,
            world_seed,
            salt,
            include_world_seed,
            include_sequence_id,
        );
        self.sequences.insert(id.to_owned(), sequence);
        self.dirty = true;
    }

    pub fn set_defaults(&mut self, salt: i32, include_world_seed: bool, include_sequence_id: bool) {
        self.salt = salt;
        self.include_world_seed = include_world_seed;
        self.include_sequence_id = include_sequence_id;
        self.dirty = true;
    }

    pub fn clear(&mut self) -> usize {
        let cleared = self.sequences.len();
        self.sequences.clear();
        self.dirty = true;
        cleared
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn to_nbt(&self) -> Compound {
        let mut sequences = Compound::new();
        for (id, sequence) in &self.sequences {
            let (lo, hi) = sequence.state();
            sequences.insert(
                id.as_str(),
                Compound::new().with("source", Tag::LongArray(vec![lo as i64, hi as i64])),
            );
        }
        Compound::new()
            .with("salt", self.salt)
            .with("include_world_seed", self.include_world_seed)
            .with("include_sequence_id", self.include_sequence_id)
            .with("sequences", sequences)
    }

    pub fn from_nbt(nbt: &Compound) -> Self {
        let mut loaded = Self {
            salt: nbt.get_i32("salt").unwrap_or(0),
            include_world_seed: nbt.get_bool("include_world_seed").unwrap_or(true),
            include_sequence_id: nbt.get_bool("include_sequence_id").unwrap_or(true),
            ..Self::default()
        };
        if let Some(sequences) = nbt.get_compound("sequences") {
            for (id, tag) in sequences.iter() {
                let state = tag
                    .as_compound()
                    .and_then(|entry| entry.get_long_array("source"));
                if let Some(&[lo, hi]) = state {
                    loaded
                        .sequences
                        .insert(id.to_owned(), Xoroshiro::from_parts(lo as u64, hi as u64));
                }
            }
        }
        loaded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_world_seed_and_id_give_the_same_draws() {
        let mut a = RandomSequences::default();
        let mut b = RandomSequences::default();
        for _ in 0..10 {
            assert_eq!(
                a.next_int_between("minecraft:test", 42, 1, 100),
                b.next_int_between("minecraft:test", 42, 1, 100)
            );
        }
    }

    #[test]
    fn reset_restarts_the_sequence() {
        let mut sequences = RandomSequences::default();
        let first = sequences.next_int_between("minecraft:test", 42, 1, 100);
        sequences.next_int_between("minecraft:test", 42, 1, 100);
        sequences.reset("minecraft:test", 42);
        assert_eq!(
            sequences.next_int_between("minecraft:test", 42, 1, 100),
            first
        );
    }

    #[test]
    fn unseeded_reset_ignores_world_seed_and_id() {
        let mut a = RandomSequences::default();
        let mut b = RandomSequences::default();
        a.reset_with("minecraft:a", 1, 7, false, false);
        b.reset_with("minecraft:b", 999, 7, false, false);
        for _ in 0..5 {
            assert_eq!(
                a.next_int_between("minecraft:a", 1, 0, 1000),
                b.next_int_between("minecraft:b", 999, 0, 1000)
            );
        }
    }

    #[test]
    fn clear_returns_the_number_of_sequences() {
        let mut sequences = RandomSequences::default();
        sequences.next_int_between("minecraft:a", 1, 0, 9);
        sequences.next_int_between("minecraft:b", 1, 0, 9);
        assert_eq!(sequences.clear(), 2);
        assert_eq!(sequences.clear(), 0);
    }

    #[test]
    fn seed_for_key_follows_md5_big_endian() {
        assert_eq!(
            seed_for_key(""),
            (0xd41d_8cd9_8f00_b204, 0xe980_0998_ecf8_427e)
        );
    }

    #[test]
    fn nbt_round_trip_continues_the_same_draws() {
        let mut first = RandomSequences::default();
        first.next_int_between("minecraft:a", 5, 0, 99);
        first.next_int_between("minecraft:b", 5, 0, 99);
        let nbt = first.to_nbt();
        assert_eq!(nbt.get_i32("salt"), Some(0));
        assert_eq!(nbt.get_bool("include_world_seed"), Some(true));
        assert_eq!(nbt.get_bool("include_sequence_id"), Some(true));
        let mut second = RandomSequences::from_nbt(&nbt);
        for id in ["minecraft:a", "minecraft:b"] {
            assert_eq!(
                first.next_int_between(id, 5, 0, 99),
                second.next_int_between(id, 5, 0, 99)
            );
        }
    }

    #[test]
    fn draws_mark_dirty() {
        let mut sequences = RandomSequences::default();
        assert!(!sequences.take_dirty());
        sequences.next_int_between("minecraft:a", 1, 0, 9);
        assert!(sequences.take_dirty());
        assert!(!sequences.take_dirty());
    }
}
