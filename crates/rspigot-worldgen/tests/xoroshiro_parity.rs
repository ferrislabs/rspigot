use rspigot_domain::random_sequence::{Xoroshiro as Domain, seed_for_key, upgrade_unmixed};

#[allow(dead_code, clippy::items_after_test_module)]
mod reference {
    include!("../src/climate/random.rs");

    pub fn from_parts_of(lo: u64, hi: u64) -> Xoroshiro {
        Xoroshiro::from_parts(lo, hi)
    }

    pub fn hash_parts(name: &str) -> (u64, u64) {
        let positional = Positional { lo: 0, hi: 0 };
        let mut rng = positional.named(name);
        let (lo, hi) = (rng.lo, rng.hi);
        let _ = rng.next_long();
        (lo, hi)
    }

    pub fn mixed(value: u64) -> u64 {
        mix_stafford13(value)
    }
}

#[test]
fn sequence_without_id_matches_worldgen_seed_upgrade() {
    let mut domain = Domain::for_sequence(42, None);
    let mut reference = reference::Xoroshiro::from_seed(42);
    for _ in 0..10 {
        assert_eq!(domain.next_long(), reference.next_long());
        assert_eq!(domain.next_int(100), reference.next_int(100));
    }
}

#[test]
fn sequence_with_id_matches_worldgen_unmixed_xor_hash_then_mixed() {
    let (unmixed_lo, unmixed_hi) = upgrade_unmixed(42);
    let (hash_lo, hash_hi) = reference::hash_parts("minecraft:test");
    let mut reference = reference::from_parts_of(
        reference::mixed(unmixed_lo ^ hash_lo),
        reference::mixed(unmixed_hi ^ hash_hi),
    );
    let mut domain = Domain::for_sequence(42, Some("minecraft:test"));
    for _ in 0..10 {
        assert_eq!(domain.next_int(100), reference.next_int(100));
    }
}

#[test]
fn seed_for_key_matches_worldgen_md5_big_endian() {
    assert_eq!(
        seed_for_key("minecraft:test"),
        reference::hash_parts("minecraft:test")
    );
}
