use crate::generated::block_sound_types::{BLOCK_SOUND_TYPES, CRACKED_SOUND_TYPES, SOUND_TYPES};

const NAMESPACE_PREFIX: &str = "minecraft:";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundType {
    pub name: &'static str,
    pub volume: f32,
    pub pitch: f32,
    pub break_sound: &'static str,
    pub step_sound: &'static str,
    pub place_sound: &'static str,
    pub hit_sound: &'static str,
    pub fall_sound: &'static str,
}

fn lookup(table: &[(&str, u8)], block: &str) -> Option<&'static SoundType> {
    let path = block.strip_prefix(NAMESPACE_PREFIX).unwrap_or(block);
    table
        .binary_search_by_key(&path, |&(name, _)| name)
        .ok()
        .and_then(|index| SOUND_TYPES.get(usize::from(table[index].1)))
}

pub fn sound_type(block: &str) -> Option<&'static SoundType> {
    lookup(&BLOCK_SOUND_TYPES, block)
}

pub fn cracked_sound_type(block: &str) -> Option<&'static SoundType> {
    lookup(&CRACKED_SOUND_TYPES, block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stone_has_the_default_sound_type() {
        let stone = sound_type("minecraft:stone").unwrap();
        assert_eq!(stone.name, "STONE");
        assert_eq!(stone.volume, 1.0);
        assert_eq!(stone.pitch, 1.0);
        assert_eq!(stone.step_sound, "minecraft:block.stone.step");
    }

    #[test]
    fn wool_and_its_colours_share_one_sound_type() {
        for name in ["white_wool", "black_wool", "red_wool_slab", "lime_carpet"] {
            assert_eq!(sound_type(name).unwrap().name, "WOOL", "{name}");
        }
        assert_eq!(
            sound_type("white_wool").unwrap().step_sound,
            "minecraft:block.wool.step"
        );
    }

    #[test]
    fn a_block_specific_type_carries_its_own_sounds() {
        let honey = sound_type("honey_block").unwrap();
        assert_eq!(honey.name, "HONEY_BLOCK");
        assert_eq!(honey.step_sound, "minecraft:block.honey_block.step");
        assert_eq!(honey.volume, 1.0);
        assert_eq!(sound_type("dirt").unwrap().name, "GRAVEL");
    }

    #[test]
    fn some_types_are_not_at_full_volume_and_pitch() {
        let scaffolding = sound_type("scaffolding").unwrap();
        assert_eq!(scaffolding.name, "SCAFFOLDING");
        let bone = sound_type("bone_block").unwrap();
        assert_eq!(bone.name, "BONE_BLOCK");
        let nylium = sound_type("crimson_nylium").unwrap();
        assert_eq!(nylium.name, "NYLIUM");
        assert!(SOUND_TYPES.iter().any(|kind| kind.pitch != 1.0));
    }

    #[test]
    fn the_decorated_pot_changes_sound_when_cracked() {
        assert_eq!(sound_type("decorated_pot").unwrap().name, "DECORATED_POT");
        assert_eq!(
            cracked_sound_type("decorated_pot").unwrap().name,
            "DECORATED_POT_CRACKED"
        );
        assert!(cracked_sound_type("stone").is_none());
    }

    #[test]
    fn the_block_table_is_sorted() {
        assert!(
            BLOCK_SOUND_TYPES
                .windows(2)
                .all(|pair| pair[0].0 < pair[1].0)
        );
    }

    #[test]
    fn unknown_blocks_have_no_sound_type() {
        assert!(sound_type("minecraft:not_a_block").is_none());
    }
}
