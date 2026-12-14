use rspigot_blocks::BlockKind;
use rspigot_core::ports::ChunkGenerator;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BlockPos, ChunkPos};

use crate::flat::{FlatGenerator, FlatSettings};

const RADIUS: i32 = 3;

fn settings(biome: &str, features: bool, lakes: bool, layers: &str) -> FlatSettings {
    FlatSettings::from_json(&format!(
        r#"{{"biome":"{biome}","features":{features},"lakes":{lakes},"layers":{layers},"structure_overrides":[]}}"#
    ))
    .unwrap()
}

const GRASS: &str = r#"[{"block":"minecraft:bedrock","height":1},{"block":"minecraft:dirt","height":2},{"block":"minecraft:grass_block","height":1}]"#;
const STONE: &str = r#"[{"block":"minecraft:bedrock","height":1},{"block":"minecraft:stone","height":60},{"block":"minecraft:grass_block","height":1}]"#;
const AIR: &str = r#"[{"block":"minecraft:air","height":1}]"#;

fn columns(settings: &FlatSettings, seed: i64) -> Vec<ChunkColumn> {
    let generator = FlatGenerator::new(settings, seed).unwrap();
    let dimension = Dimension::overworld();
    let mut out = Vec::new();
    for cx in -RADIUS..=RADIUS {
        for cz in -RADIUS..=RADIUS {
            out.push(generator.generate(&dimension, ChunkPos::new(cx, cz)));
        }
    }
    out
}

fn count(
    columns: &[ChunkColumn],
    min_y: i32,
    max_y: i32,
    test: impl Fn(Option<BlockKind>) -> bool,
) -> usize {
    let mut total = 0;
    for column in columns {
        let pos = column.pos();
        for y in min_y..max_y {
            for z in 0..16 {
                for x in 0..16 {
                    let at = BlockPos::new(pos.x * 16 + x, y, pos.z * 16 + z);
                    if test(column.block(at).and_then(|state| state.kind())) {
                        total += 1;
                    }
                }
            }
        }
    }
    total
}

fn above_ground(columns: &[ChunkColumn]) -> usize {
    count(columns, -60, 40, |kind| {
        kind.is_some_and(|kind| {
            !matches!(
                kind,
                BlockKind::Air
                    | BlockKind::Bedrock
                    | BlockKind::Dirt
                    | BlockKind::GrassBlock
                    | BlockKind::Stone
            )
        })
    })
}

#[test]
fn settings_read_features_and_lakes_and_default_them_to_false() {
    let json = r#"{"biome":"minecraft:plains","features":true,"lakes":true,"layers":[{"block":"minecraft:stone","height":1}]}"#;
    let read = FlatSettings::from_json(json).unwrap();
    assert!(read.features && read.lakes);
    let bare =
        FlatSettings::from_json(r#"{"layers":[{"block":"minecraft:stone","height":1}]}"#).unwrap();
    assert!(!bare.features && !bare.lakes);
    assert!(!FlatSettings::vanilla().features && !FlatSettings::vanilla().lakes);
}

#[test]
fn a_flat_world_with_features_decorates_its_biome() {
    let plain = columns(&settings("minecraft:plains", false, false, GRASS), 5);
    assert_eq!(above_ground(&plain), 0);
    let decorated = columns(&settings("minecraft:plains", true, false, GRASS), 5);
    assert!(
        above_ground(&decorated) > 50,
        "{}",
        above_ground(&decorated)
    );
}

#[test]
fn decorated_flat_chunks_do_not_depend_on_generation_order() {
    let settings = settings("minecraft:plains", true, false, GRASS);
    let first = FlatGenerator::new(&settings, 5).unwrap();
    let second = FlatGenerator::new(&settings, 5).unwrap();
    let dimension = Dimension::overworld();
    let target = ChunkPos::new(2, -1);
    for neighbour in [ChunkPos::new(3, -1), ChunkPos::new(2, 0)] {
        second.generate(&dimension, neighbour);
    }
    let a = first.generate(&dimension, target);
    let b = second.generate(&dimension, target);
    let blocks = |column: &ChunkColumn| {
        count(std::slice::from_ref(column), -64, 100, |kind| {
            kind.is_some()
        })
    };
    assert_eq!(blocks(&a), blocks(&b));
    assert_eq!(
        a.block(BlockPos::new(40, 5, -10)),
        b.block(BlockPos::new(40, 5, -10))
    );
}

#[test]
fn the_flat_feature_lists_follow_the_vanilla_rules() {
    use crate::overworld::features::Features;
    let biome = Features::compile_flat("minecraft:windswept_hills", true, false);
    let biome_only = |step| biome.step_names(step);
    assert_eq!(biome_only(1), 2);
    assert_eq!(biome_only(3), 0);
    assert_eq!(biome_only(4), 0);
    assert_eq!(biome_only(6), 30);
    let lakes = Features::compile_flat("minecraft:windswept_hills", true, true);
    assert_eq!(lakes.step_names(1), 2);
    assert_eq!(lakes.step_names(6), 30);
    let lakes_only = Features::compile_flat("minecraft:windswept_hills", false, true);
    assert_eq!(lakes_only.step_names(1), 2);
    assert_eq!(lakes_only.step_names(6), 0);
    let nothing = Features::compile_flat("minecraft:windswept_hills", false, false);
    assert!((0..11).all(|step| nothing.step_names(step) == 0));
}

#[test]
fn flat_lakes_put_lava_in_the_world_only_when_asked() {
    let dimension = Dimension::overworld();
    let find = |lakes: bool| {
        let generator =
            FlatGenerator::new(&settings("minecraft:plains", false, lakes, STONE), 11).unwrap();
        (-20..20).any(|cx| {
            (-20..20).any(|cz| {
                let column = generator.generate(&dimension, ChunkPos::new(cx, cz));
                count(&[column], -64, 40, |kind| kind == Some(BlockKind::Lava)) > 0
            })
        })
    };
    assert!(!find(false));
    assert!(find(true));
}

#[test]
fn an_all_air_flat_world_is_decorated_only_in_the_void_biome() {
    let plains = columns(&settings("minecraft:plains", true, false, AIR), 5);
    assert_eq!(above_ground(&plains), 0);
}

#[test]
fn features_off_leaves_the_vanilla_flat_output_untouched() {
    let off = columns(&settings("minecraft:plains", false, false, GRASS), 5);
    let vanilla = FlatGenerator::vanilla(5).without_structures();
    let dimension = Dimension::overworld();
    for column in &off {
        let reference = vanilla.generate(&dimension, column.pos());
        for y in -64..-55 {
            let at = BlockPos::new(column.pos().x * 16 + 3, y, column.pos().z * 16 + 4);
            assert_eq!(column.block(at), reference.block(at));
        }
    }
}
