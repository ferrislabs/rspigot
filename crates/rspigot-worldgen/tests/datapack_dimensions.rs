use std::fs;
use std::path::{Path, PathBuf};

use rspigot_blocks::BlockKind;
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::worlds::{GeneratorSpec, WorldKind, WorldSpec};
use rspigot_domain::{BlockPos, ChunkPos, Identifier};
use rspigot_worldgen::{WorldGenerator, install_datapacks};
use serde_json::{Value, json};

fn write(root: &Path, path: &str, content: &Value) {
    let target = root.join(path);
    fs::create_dir_all(target.parent().unwrap_or(root)).unwrap_or_else(|e| panic!("{e}"));
    fs::write(target, content.to_string()).unwrap_or_else(|e| panic!("{e}"));
}

fn pack() -> PathBuf {
    let base = std::env::temp_dir().join(format!("rspigot-dimensions-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let root = base.join("short");
    write(
        &root,
        "pack.mcmeta",
        &json!({"pack": {"pack_format": 99, "description": "dimensions"}}),
    );
    let embedded: Value = serde_json::from_str(include_str!("../data/worldgen.json"))
        .unwrap_or_else(|e| panic!("{e}"));
    let variant = &embedded["terrain"]["variants"]["normal"];
    let mut router = variant["router"].clone();
    router["final_density"] = json!({"type": "minecraft:constant", "argument": 1.0});
    write(
        &root,
        "data/demo/dimension_type/short.json",
        &json!({
            "has_skylight": true,
            "has_ceiling": false,
            "min_y": 0,
            "height": 128,
            "ambient_light": 0.0,
        }),
    );
    write(
        &root,
        "data/demo/dimension/short.json",
        &json!({
            "type": "demo:short",
            "generator": {
                "type": "minecraft:noise",
                "biome_source": {"type": "minecraft:multi_noise", "preset": "minecraft:overworld"},
                "settings": {
                    "noise_router": router,
                    "aquifers": variant["aquifers"],
                    "sea_level": 40,
                    "noise": {"min_y": 0, "height": 128},
                    "surface_rule": {"type": "minecraft:block", "result_state": {"Name": "minecraft:sand"}},
                },
            },
        }),
    );
    write(
        &root,
        "data/demo/dimension/flat.json",
        &json!({
            "type": "minecraft:overworld",
            "generator": {
                "type": "minecraft:flat",
                "settings": {
                    "biome": "minecraft:desert",
                    "layers": [
                        {"block": "minecraft:bedrock", "height": 1},
                        {"block": "minecraft:stone", "height": 3},
                    ],
                },
            },
        }),
    );
    write(
        &root,
        "data/demo/dimension/debug.json",
        &json!({"type": "minecraft:overworld", "generator": {"type": "minecraft:debug"}}),
    );
    write(
        &root,
        "data/demo/dimension/fixed.json",
        &json!({
            "type": "minecraft:overworld",
            "generator": {
                "type": "minecraft:noise",
                "settings": "minecraft:overworld",
                "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:plains"},
            },
        }),
    );
    write(
        &root,
        "data/demo/dimension/hell.json",
        &json!({
            "type": "minecraft:the_nether",
            "generator": {
                "type": "minecraft:noise",
                "settings": "minecraft:nether",
                "biome_source": {"type": "minecraft:multi_noise", "preset": "minecraft:nether"},
            },
        }),
    );
    write(
        &root,
        "data/demo/dimension/void_end.json",
        &json!({
            "type": "minecraft:the_end",
            "generator": {
                "type": "minecraft:noise",
                "settings": "minecraft:end",
                "biome_source": {"type": "minecraft:the_end"},
            },
        }),
    );
    write(
        &root,
        "data/demo/dimension/wrong_nether.json",
        &json!({
            "type": "minecraft:overworld",
            "generator": {
                "type": "minecraft:noise",
                "settings": "minecraft:nether",
                "biome_source": {"type": "minecraft:multi_noise", "preset": "minecraft:nether"},
            },
        }),
    );
    base
}

fn spec(id: &str, name: &str) -> WorldSpec {
    WorldSpec {
        name: name.to_owned(),
        kind: WorldKind::Overworld,
        seed: 9,
        generator: GeneratorSpec::Datapack(Identifier::parse(id).unwrap_or_else(|e| panic!("{e}"))),
        structures: false,
        persist: true,
    }
}

fn installed() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let issues = install_datapacks(&pack());
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].reason.contains("demo:wrong_nether"), "{issues:?}");
    });
}

fn count_block(column: &rspigot_domain::chunk::ChunkColumn, block: BlockKind) -> usize {
    let state = block.default_state();
    let mut count = 0;
    for y in 0..256 {
        for z in 0..16 {
            for x in 0..16 {
                count += usize::from(column.block(BlockPos::new(x, y, z)) == Some(state));
            }
        }
    }
    count
}

#[test]
fn a_datapack_dimension_with_its_own_type_and_inline_settings_generates() {
    installed();
    let spec = spec("demo:short", "short");
    let dimension = spec.dimension();
    assert_eq!(dimension.height.min_y, 0);
    assert_eq!(dimension.height.height, 128);
    assert_eq!(dimension.dimension_type.as_str(), "demo:short");
    let generator = WorldGenerator::for_world(&spec).unwrap_or_else(|e| panic!("{e}"));
    let column = generator.generate(&dimension, ChunkPos::new(0, 0));
    let solid = |y: i32| {
        column
            .block(BlockPos::new(8, y, 8))
            .is_some_and(|state| !state.is_air())
    };
    assert!(solid(0), "the world floor");
    assert!(solid(60), "the middle of the world");
    assert!(solid(127), "the world top");
    assert_eq!(
        column.block(BlockPos::new(8, 60, 8)),
        Some(rspigot_blocks::BlockKind::Sand.default_state())
    );
    assert!(column.block(BlockPos::new(8, 128, 8)).is_none());
    assert!(column.block(BlockPos::new(8, -1, 8)).is_none());
}

#[test]
fn a_flat_datapack_dimension_generates_its_layers_and_biome() {
    installed();
    let spec = spec("demo:flat", "flat");
    let dimension = spec.dimension();
    let generator = WorldGenerator::for_world(&spec).unwrap_or_else(|e| panic!("{e}"));
    let column = generator.generate(&dimension, ChunkPos::new(0, 0));
    let min_y = dimension.height.min_y;
    let block = |y: i32| column.block(BlockPos::new(3, y, 5));
    assert_eq!(block(min_y), Some(BlockKind::Bedrock.default_state()));
    for y in min_y + 1..=min_y + 3 {
        assert_eq!(block(y), Some(BlockKind::Stone.default_state()), "{y}");
    }
    for y in min_y + 4..min_y + 20 {
        assert!(block(y).is_some_and(|state| state.is_air()), "{y}");
    }
    let desert = rspigot_data::registries::biome_id("minecraft:desert");
    assert_eq!(desert, Some(column.sections()[0].biome(1, 1, 1).0),);
}

#[test]
fn a_debug_datapack_dimension_uses_the_debug_generator() {
    installed();
    let generator =
        WorldGenerator::for_world(&spec("demo:debug", "debug")).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(generator, WorldGenerator::Debug(_)));
}

#[test]
fn a_fixed_biome_datapack_dimension_has_one_biome_everywhere() {
    installed();
    let spec = spec("demo:fixed", "fixed");
    let dimension = spec.dimension();
    let generator = WorldGenerator::for_world(&spec).unwrap_or_else(|e| panic!("{e}"));
    let plains = rspigot_data::registries::biome_id("minecraft:plains");
    for chunk in [ChunkPos::new(0, 0), ChunkPos::new(40, -25)] {
        let column = generator.generate(&dimension, chunk);
        for section in column.sections() {
            for biome in section.biomes().values() {
                assert_eq!(Some(biome.0), plains);
            }
        }
    }
}

#[test]
fn a_nether_datapack_dimension_generates_netherrack() {
    installed();
    let spec = spec("demo:hell", "hell");
    let dimension = spec.dimension();
    assert_eq!(dimension.dimension_type.as_str(), "minecraft:the_nether");
    assert!(dimension.has_ceiling);
    let generator = WorldGenerator::for_world(&spec).unwrap_or_else(|e| panic!("{e}"));
    let column = generator.generate(&dimension, ChunkPos::new(0, 0));
    assert!(count_block(&column, BlockKind::Netherrack) > 1000);
    assert_eq!(count_block(&column, BlockKind::EndStone), 0);
}

#[test]
fn an_end_datapack_dimension_generates_end_stone() {
    installed();
    let spec = spec("demo:void_end", "void_end");
    let dimension = spec.dimension();
    assert_eq!(dimension.dimension_type.as_str(), "minecraft:the_end");
    let generator = WorldGenerator::for_world(&spec).unwrap_or_else(|e| panic!("{e}"));
    let column = generator.generate(&dimension, ChunkPos::new(0, 0));
    assert!(count_block(&column, BlockKind::EndStone) > 100);
    assert_eq!(count_block(&column, BlockKind::Netherrack), 0);
}

#[test]
fn nether_settings_with_an_overworld_type_give_no_generator() {
    installed();
    assert!(WorldGenerator::for_world(&spec("demo:wrong_nether", "wrong")).is_err());
}
