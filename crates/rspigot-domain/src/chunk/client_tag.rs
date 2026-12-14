use rspigot_nbt::Compound;

use super::column::BlockEntity;

const NAMESPACE_PREFIX: &str = "minecraft:";

const SIGN: &[&str] = &["allow_op_features", "front_text", "back_text", "is_waxed"];
const SPAWNER: &[&str] = &[
    "Delay",
    "MinSpawnDelay",
    "MaxSpawnDelay",
    "SpawnCount",
    "MaxNearbyEntities",
    "RequiredPlayerRange",
    "SpawnRange",
    "SpawnData",
];
const CREAKING_HEART: &[&str] = &["creaking"];
const BEACON: &[&str] = &[
    "primary_effect",
    "secondary_effect",
    "Levels",
    "CustomName",
    "lock",
];
const SKULL: &[&str] = &["profile", "note_block_sound", "custom_name"];
const BANNER: &[&str] = &["patterns", "CustomName", "components", "PublicBukkitValues"];
const STRUCTURE: &[&str] = &[
    "name",
    "author",
    "metadata",
    "posX",
    "posY",
    "posZ",
    "sizeX",
    "sizeY",
    "sizeZ",
    "rotation",
    "mirror",
    "mode",
    "ignoreEntities",
    "strict",
    "powered",
    "showair",
    "showboundingbox",
    "integrity",
    "seed",
];
const END_GATEWAY: &[&str] = &["Age", "exit_portal", "ExactTeleport"];
const CONDUIT: &[&str] = &["Target"];
const JIGSAW: &[&str] = &[
    "name",
    "target",
    "pool",
    "final_state",
    "joint",
    "placement_priority",
    "selection_priority",
];
const CAMPFIRE: &[&str] = &["Items"];
const SHELF: &[&str] = &["Items", "align_items_to_bottom"];
const BRUSHABLE: &[&str] = &["hit_direction", "item"];
const DECORATED_POT: &[&str] = &["sherds", "item"];
const TRIAL_SPAWNER: &[&str] = &["next_mob_spawns_at", "spawn_data"];
const VAULT: &[&str] = &["shared_data"];
const TEST_BLOCK: &[&str] = &["mode", "message", "powered"];
const TEST_INSTANCE: &[&str] = &["data", "errors"];
const PISTON: &[&str] = &["blockState", "facing", "progress", "extending", "source"];

pub const CLIENT_TAG_KINDS: &[&str] = &[
    "sign",
    "hanging_sign",
    "mob_spawner",
    "creaking_heart",
    "beacon",
    "skull",
    "banner",
    "structure_block",
    "end_gateway",
    "conduit",
    "jigsaw",
    "campfire",
    "shelf",
    "brushable_block",
    "decorated_pot",
    "trial_spawner",
    "vault",
    "test_block",
    "test_instance_block",
    "piston",
];

pub fn client_tag_keys(kind: &str) -> &'static [&'static str] {
    match kind.strip_prefix(NAMESPACE_PREFIX).unwrap_or(kind) {
        "sign" | "hanging_sign" => SIGN,
        "mob_spawner" => SPAWNER,
        "creaking_heart" => CREAKING_HEART,
        "beacon" => BEACON,
        "skull" => SKULL,
        "banner" => BANNER,
        "structure_block" => STRUCTURE,
        "end_gateway" => END_GATEWAY,
        "conduit" => CONDUIT,
        "jigsaw" => JIGSAW,
        "campfire" => CAMPFIRE,
        "shelf" => SHELF,
        "brushable_block" => BRUSHABLE,
        "decorated_pot" => DECORATED_POT,
        "trial_spawner" => TRIAL_SPAWNER,
        "vault" => VAULT,
        "test_block" => TEST_BLOCK,
        "test_instance_block" => TEST_INSTANCE,
        "piston" => PISTON,
        _ => &[],
    }
}

pub fn client_tag(kind: &str, data: &Compound) -> Compound {
    let mut tag = Compound::new();
    for key in client_tag_keys(kind) {
        if let Some(value) = data.get(key) {
            tag.insert(*key, value.clone());
        }
    }
    tag
}

impl BlockEntity {
    pub fn client_tag(&self) -> Compound {
        client_tag(self.kind.as_str(), &self.data)
    }
}

#[cfg(test)]
mod tests {
    use rspigot_nbt::Tag;

    use super::*;
    use crate::{BlockPos, Identifier};

    fn full(keys: &[&str]) -> Compound {
        let mut data = Compound::new();
        for key in keys {
            data.insert(*key, Tag::Int(1));
        }
        data.insert("id", Tag::String("minecraft:x".to_owned()));
        data.insert("x", Tag::Int(1));
        data.insert("Items", Tag::List(Vec::new()));
        data.insert("LootTable", Tag::String("minecraft:chests/x".to_owned()));
        data.insert("lock", Tag::String("key".to_owned()));
        data.insert("components", Tag::Compound(Compound::new()));
        data
    }

    fn keys_of(tag: &Compound) -> Vec<String> {
        let mut keys: Vec<String> = tag.iter().map(|(key, _)| key.to_owned()).collect();
        keys.sort();
        keys
    }

    fn sorted(keys: &[&str]) -> Vec<String> {
        let mut keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
        keys.sort();
        keys
    }

    #[test]
    fn containers_send_an_empty_compound() {
        for kind in [
            "chest",
            "trapped_chest",
            "barrel",
            "hopper",
            "furnace",
            "blast_furnace",
            "smoker",
            "shulker_box",
            "dispenser",
            "dropper",
            "brewing_stand",
            "crafter",
            "chiseled_bookshelf",
            "lectern",
            "command_block",
            "copper_golem_statue",
        ] {
            let tag = client_tag(&format!("minecraft:{kind}"), &full(&["Anything"]));
            assert!(tag.is_empty(), "{kind}: {:?}", keys_of(&tag));
        }
    }

    #[test]
    fn a_type_missing_from_the_table_sends_an_empty_compound() {
        assert!(client_tag("minecraft:modded_thing", &full(&["a"])).is_empty());
    }

    #[test]
    fn the_namespace_is_optional() {
        let data = full(&["front_text"]);
        assert_eq!(
            client_tag("sign", &data),
            client_tag("minecraft:sign", &data)
        );
        assert!(!client_tag("sign", &data).is_empty());
    }

    #[test]
    fn each_listed_type_keeps_only_its_own_keys() {
        for kind in CLIENT_TAG_KINDS {
            let keys = client_tag_keys(kind);
            assert!(!keys.is_empty(), "{kind}");
            let tag = client_tag(kind, &full(keys));
            let expected: Vec<&str> = keys
                .iter()
                .copied()
                .filter(|key| *key != "Items" && *key != "lock" && *key != "components")
                .collect();
            for key in expected {
                assert!(tag.contains_key(key), "{kind} {key}");
            }
            for banned in ["id", "x", "LootTable"] {
                assert!(!tag.contains_key(banned), "{kind} {banned}");
            }
        }
    }

    #[test]
    fn a_sign_sends_its_texts_and_wax_flag() {
        assert_eq!(
            client_tag_keys("sign"),
            ["allow_op_features", "front_text", "back_text", "is_waxed"]
        );
        assert_eq!(client_tag_keys("hanging_sign"), client_tag_keys("sign"));
    }

    #[test]
    fn a_banner_a_head_a_pot_and_a_campfire_send_what_vanilla_sends() {
        assert_eq!(
            sorted(client_tag_keys("banner")),
            sorted(&["patterns", "CustomName", "components", "PublicBukkitValues"])
        );
        assert_eq!(
            sorted(client_tag_keys("skull")),
            sorted(&["profile", "note_block_sound", "custom_name"])
        );
        assert_eq!(client_tag_keys("decorated_pot"), ["sherds", "item"]);
        assert_eq!(client_tag_keys("campfire"), ["Items"]);
        assert_eq!(client_tag_keys("shelf"), ["Items", "align_items_to_bottom"]);
    }

    #[test]
    fn a_spawner_drops_its_spawn_potentials() {
        let keys = client_tag_keys("mob_spawner");
        assert!(keys.contains(&"SpawnData"));
        assert!(!keys.contains(&"SpawnPotentials"));
        let mut data = full(keys);
        data.insert("SpawnPotentials", Tag::List(Vec::new()));
        assert!(!client_tag("mob_spawner", &data).contains_key("SpawnPotentials"));
    }

    #[test]
    fn a_stored_block_entity_maps_to_its_client_tag() {
        let entity = BlockEntity {
            pos: BlockPos::new(1, 2, 3),
            kind: Identifier::minecraft("sign"),
            data: full(&["front_text", "is_waxed"]),
        };
        assert_eq!(
            keys_of(&entity.client_tag()),
            sorted(&["front_text", "is_waxed"])
        );
    }
}
