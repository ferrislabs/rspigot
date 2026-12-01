mod common;

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use common::*;
use rand::SeedableRng;
use rand::rngs::StdRng;
use rspigot_blocks::BlockKind;
use rspigot_core::events::Inbound;
use rspigot_core::loot::{
    LevelRef, LiveEntity, LootContext, LootEntity, LootLevel, condition_holds,
};
use rspigot_core::pack_data::{DataError, condition};
use rspigot_data::loot::{Condition, LootOverlay};
use rspigot_domain::{BlockPos, BlockStateId, EntityId, Vec3};
use rspigot_nbt::Compound;
use serde_json::{Value, json};

const MATCHING: Vec3 = Vec3::new(10.5, 70.5, 10.5);
const OTHER: Vec3 = Vec3::new(20.5, 80.5, 20.5);
const UNLOADED: Vec3 = Vec3::new(5000.5, 70.5, 10.5);

fn here() -> BlockPos {
    BlockPos::new(10, 70, 10)
}

struct Fake {
    blocks: HashMap<BlockPos, BlockStateId>,
    block_entities: HashMap<BlockPos, Compound>,
    calls: Cell<u32>,
}

impl Fake {
    fn new() -> Self {
        Self {
            blocks: HashMap::new(),
            block_entities: HashMap::new(),
            calls: Cell::new(0),
        }
    }

    fn touch(&self) {
        self.calls.set(self.calls.get() + 1);
    }

    fn near(pos: BlockPos) -> bool {
        pos == here()
    }
}

impl LootLevel for Fake {
    fn dimension(&self) -> &str {
        self.touch();
        "minecraft:overworld"
    }

    fn is_loaded(&self, pos: BlockPos) -> bool {
        self.touch();
        pos.x < 1000
    }

    fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
        self.touch();
        self.blocks.get(&pos).copied()
    }

    fn block_entity(&self, pos: BlockPos) -> Option<Compound> {
        self.touch();
        self.block_entities.get(&pos).cloned()
    }

    fn biome(&self, pos: BlockPos) -> Option<&'static str> {
        self.touch();
        Some(if Self::near(pos) {
            "minecraft:plains"
        } else {
            "minecraft:desert"
        })
    }

    fn structures(&self, pos: BlockPos) -> Vec<String> {
        self.touch();
        if Self::near(pos) {
            vec!["minecraft:village_plains".to_owned()]
        } else {
            Vec::new()
        }
    }

    fn smokey(&self, pos: BlockPos) -> bool {
        self.touch();
        Self::near(pos)
    }

    fn light(&self, pos: BlockPos) -> i32 {
        self.touch();
        if Self::near(pos) { 14 } else { 2 }
    }

    fn can_see_sky(&self, pos: BlockPos) -> bool {
        self.touch();
        Self::near(pos)
    }

    fn live(&self, _: EntityId) -> Option<LiveEntity> {
        self.touch();
        None
    }

    fn nbt(&self, _: EntityId) -> Option<Compound> {
        self.touch();
        None
    }

    fn loot_facts(&self, _: EntityId) -> Option<LootEntity> {
        self.touch();
        None
    }
}

fn location_check(predicate: Value) -> Value {
    json!({"condition": "minecraft:location_check", "predicate": predicate})
}

fn parsed(predicate: Value) -> Condition {
    condition(&location_check(predicate)).expect("the predicate parses")
}

fn evaluate(condition: &Condition, level: Option<&Fake>, origin: Option<Vec3>) -> bool {
    let context = LootContext {
        level: level.map(|level| LevelRef(level)),
        origin,
        ..LootContext::default()
    };
    condition_holds(condition, &context, &mut StdRng::seed_from_u64(1))
}

fn fake_with_everything() -> Fake {
    let mut fake = Fake::new();
    fake.blocks.insert(
        here(),
        BlockKind::Wheat.state_with(&[("age", "3")]).unwrap(),
    );
    fake.block_entities.insert(
        here(),
        Compound::new().with("marker", 1_i32).with("other", 2_i32),
    );
    fake
}

fn matches_here_and_not_there(predicate: Value) {
    let fake = fake_with_everything();
    let parsed = parsed(predicate);
    assert!(evaluate(&parsed, Some(&fake), Some(MATCHING)));
    assert!(!evaluate(&parsed, Some(&fake), Some(OTHER)));
}

#[test]
fn a_location_check_with_every_vanilla_key_parses() {
    let full = json!({
        "position": {"x": {"min": 0, "max": 100}, "y": {"min": 0}, "z": {"max": 100}},
        "dimension": "minecraft:overworld",
        "structures": ["#minecraft:village", "minecraft:mineshaft"],
        "light": {"light": {"min": 10, "max": 15}},
        "fluid": {"fluids": "#minecraft:water", "state": {"level": {"min": "1", "max": "8"}}},
        "smokey": true,
        "can_see_sky": false,
        "biomes": "#minecraft:is_forest",
        "block": {
            "blocks": "minecraft:wheat",
            "state": {"age": {"min": "1", "max": "5"}},
            "nbt": "{marker:1}"
        }
    });
    assert!(condition(&location_check(full)).is_ok());
}

#[test]
fn an_unknown_location_key_is_unsupported() {
    let result = condition(&location_check(json!({"minecraft:nope": 1})));
    assert!(matches!(result, Err(DataError::Unsupported(_))));
}

#[test]
fn a_biome_list_mixing_names_and_tags_parses() {
    assert!(
        condition(&location_check(
            json!({"biomes": ["minecraft:plains", "minecraft:desert"]})
        ))
        .is_ok()
    );
}

#[test]
fn the_position_key_matches_the_coordinates() {
    matches_here_and_not_there(json!({"position": {"x": {"min": 5, "max": 12}}}));
    matches_here_and_not_there(json!({"position": {"y": {"min": 70}, "z": {"max": 12}}}));
}

#[test]
fn the_dimension_key_compares_the_level_dimension() {
    let fake = Fake::new();
    let overworld = parsed(json!({"dimension": "minecraft:overworld"}));
    assert!(evaluate(&overworld, Some(&fake), Some(MATCHING)));
    let nether = parsed(json!({"dimension": "minecraft:the_nether"}));
    assert!(!evaluate(&nether, Some(&fake), Some(MATCHING)));
}

#[test]
fn the_biomes_key_accepts_names_and_tags() {
    matches_here_and_not_there(json!({"biomes": "minecraft:plains"}));
    matches_here_and_not_there(json!({"biomes": ["minecraft:plains", "minecraft:river"]}));
    let fake = Fake::new();
    let overworld = parsed(json!({"biomes": "#minecraft:is_overworld"}));
    assert!(evaluate(&overworld, Some(&fake), Some(MATCHING)));
    assert!(evaluate(&overworld, Some(&fake), Some(OTHER)));
    let plains_tag = parsed(json!({"biomes": "#minecraft:is_forest"}));
    assert!(!evaluate(&plains_tag, Some(&fake), Some(OTHER)));
    let forest = parsed(json!({"biomes": "#minecraft:is_forest"}));
    assert!(!evaluate(&forest, Some(&fake), Some(MATCHING)));
}

#[test]
fn the_structures_key_accepts_names_and_tags() {
    matches_here_and_not_there(json!({"structures": "minecraft:village_plains"}));
    matches_here_and_not_there(json!({"structures": "#minecraft:village"}));
    let fake = Fake::new();
    let mineshaft = parsed(json!({"structures": ["minecraft:mineshaft"]}));
    assert!(!evaluate(&mineshaft, Some(&fake), Some(MATCHING)));
}

#[test]
fn the_smokey_key_follows_the_level() {
    matches_here_and_not_there(json!({"smokey": true}));
    let fake = Fake::new();
    let calm = parsed(json!({"smokey": false}));
    assert!(evaluate(&calm, Some(&fake), Some(OTHER)));
    assert!(!evaluate(&calm, Some(&fake), Some(MATCHING)));
}

#[test]
fn the_light_key_reads_the_raw_brightness() {
    matches_here_and_not_there(json!({"light": {"light": {"min": 14}}}));
    matches_here_and_not_there(json!({"light": {"light": 14}}));
}

#[test]
fn the_can_see_sky_key_follows_the_level() {
    matches_here_and_not_there(json!({"can_see_sky": true}));
}

#[test]
fn the_block_key_checks_blocks_state_ranges_and_nbt() {
    matches_here_and_not_there(json!({"block": {"blocks": "minecraft:wheat"}}));
    matches_here_and_not_there(json!({"block": {"state": {"age": "3"}}}));
    matches_here_and_not_there(json!({
        "block": {"state": {"age": {"min": "2", "max": "4"}}}
    }));
    matches_here_and_not_there(json!({"block": {"nbt": "{marker:1}"}}));
    let fake = fake_with_everything();
    for wrong in [
        json!({"block": {"blocks": "minecraft:stone"}}),
        json!({"block": {"state": {"age": {"min": "4"}}}}),
        json!({"block": {"state": {"age": {"max": "2"}}}}),
        json!({"block": {"nbt": "{marker:2}"}}),
    ] {
        assert!(!evaluate(&parsed(wrong), Some(&fake), Some(MATCHING)));
    }
}

#[test]
fn the_fluid_key_reads_the_fluid_of_the_block_state() {
    let mut fake = Fake::new();
    fake.blocks.insert(
        here(),
        BlockKind::Water.state_with(&[("level", "0")]).unwrap(),
    );
    let water = parsed(json!({"fluid": {"fluids": "minecraft:water"}}));
    let tagged = parsed(json!({"fluid": {"fluids": "#minecraft:water"}}));
    let lava = parsed(json!({"fluid": {"fluids": "minecraft:lava"}}));
    let full = parsed(json!({"fluid": {"state": {"level": {"min": "8"}}}}));
    let flowing = parsed(json!({"fluid": {"fluids": "minecraft:flowing_water"}}));
    assert!(evaluate(&water, Some(&fake), Some(MATCHING)));
    assert!(evaluate(&tagged, Some(&fake), Some(MATCHING)));
    assert!(evaluate(&full, Some(&fake), Some(MATCHING)));
    assert!(!evaluate(&lava, Some(&fake), Some(MATCHING)));
    assert!(!evaluate(&flowing, Some(&fake), Some(MATCHING)));
    assert!(!evaluate(&water, Some(&fake), Some(OTHER)));
}

#[test]
fn a_location_check_applies_its_offset_to_the_origin() {
    let fake = Fake::new();
    let above = condition(&json!({
        "condition": "minecraft:location_check",
        "offsetY": 1,
        "predicate": {"smokey": true}
    }))
    .unwrap();
    let origin = Vec3::new(10.5, 69.5, 10.5);
    assert!(evaluate(&above, Some(&fake), Some(origin)));
    assert!(!evaluate(&above, Some(&fake), Some(MATCHING)));
}

#[test]
fn a_missing_origin_or_an_unloaded_position_fails_every_key() {
    let fake = fake_with_everything();
    for predicate in [
        json!({"smokey": false}),
        json!({"can_see_sky": false}),
        json!({"biomes": "minecraft:desert"}),
        json!({"position": {}}),
    ] {
        let parsed = parsed(predicate);
        assert!(!evaluate(&parsed, Some(&fake), None));
        assert!(!evaluate(&parsed, Some(&fake), Some(UNLOADED)));
    }
}

#[test]
fn a_predicate_without_location_keys_never_asks_the_level() {
    let fake = Fake::new();
    let tool = condition(&json!({
        "condition": "minecraft:match_tool",
        "predicate": {"items": "minecraft:apple"}
    }))
    .unwrap();
    let entity = condition(&json!({
        "condition": "minecraft:entity_properties",
        "entity": "this",
        "predicate": {"flags": {"is_on_fire": false}}
    }))
    .unwrap();
    let context = LootContext {
        level: Some(LevelRef(&fake)),
        origin: Some(MATCHING),
        ..LootContext::default()
    };
    for condition in [&tool, &entity] {
        condition_holds(condition, &context, &mut StdRng::seed_from_u64(1));
    }
    assert_eq!(fake.calls.get(), 0);
}

#[test]
fn without_a_level_block_and_biomes_behave_as_before_and_other_keys_fail() {
    let block_only = parsed(json!({"block": {"blocks": "minecraft:stone"}}));
    assert!(evaluate(&block_only, None, None));
    assert!(evaluate(&block_only, None, Some(MATCHING)));
    let biomes = parsed(json!({"biomes": "minecraft:plains"}));
    let plains = LootContext {
        biome: Some("minecraft:plains"),
        ..LootContext::default()
    };
    let desert = LootContext {
        biome: Some("minecraft:desert"),
        ..LootContext::default()
    };
    let mut rng = StdRng::seed_from_u64(1);
    assert!(condition_holds(&biomes, &plains, &mut rng));
    assert!(!condition_holds(&biomes, &desert, &mut rng));
    for predicate in [
        json!({"light": {"light": {"min": 0}}}),
        json!({"smokey": false}),
        json!({"can_see_sky": false}),
        json!({"structures": "minecraft:mineshaft"}),
        json!({"dimension": "minecraft:overworld"}),
    ] {
        assert!(!evaluate(&parsed(predicate), None, None));
    }
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn register(id: &'static str, predicate: Value) {
    let condition: &'static Condition = Box::leak(Box::new(
        condition(&location_check(predicate)).expect("the predicate parses"),
    ));
    let mut overlay = LootOverlay::default();
    overlay.insert_predicate(id, condition);
    rspigot_data::loot::activate(&Arc::new(overlay));
}

#[test]
fn a_real_server_reports_smoke_over_a_lit_campfire_and_light_around_a_torch() {
    let mut s = scene_on(calm_server(), &["Alice"], Vec::new());
    console(&mut s, "setblock 5 64 5 minecraft:campfire[lit=true]");
    console(&mut s, "setblock 9 64 9 minecraft:torch");
    s.tick(5);
    let above_fire = Vec3::new(5.5, 65.5, 5.5);
    let far = Vec3::new(30.5, 65.5, 30.5);
    let torch = Vec3::new(9.5, 64.5, 9.5);

    register("i500:smokey", json!({"smokey": true}));
    assert_eq!(
        s.server.evaluate_predicate("i500:smokey", None, above_fire),
        Some(true)
    );
    assert_eq!(
        s.server.evaluate_predicate("i500:smokey", None, far),
        Some(false)
    );

    register("i500:bright", json!({"light": {"light": {"min": 14}}}));
    assert_eq!(
        s.server.evaluate_predicate("i500:bright", None, torch),
        Some(true)
    );
    assert_eq!(
        s.server.evaluate_predicate("i500:bright", None, far),
        Some(false)
    );
}

#[test]
fn block_state_ranges_follow_the_property_value_order_not_the_alphabet() {
    let mut fake = Fake::new();
    fake.blocks.insert(
        here(),
        BlockKind::OakStairs
            .state_with(&[("half", "bottom"), ("waterlogged", "true")])
            .unwrap(),
    );
    let holds =
        |predicate: serde_json::Value| evaluate(&parsed(predicate), Some(&fake), Some(MATCHING));
    assert!(!holds(
        json!({"block": {"state": {"half": {"max": "top"}}}})
    ));
    assert!(holds(json!({"block": {"state": {"half": {"min": "top"}}}})));
    assert!(holds(
        json!({"block": {"state": {"half": {"min": "top", "max": "bottom"}}}})
    ));
    assert!(holds(
        json!({"block": {"state": {"waterlogged": {"min": "false"}}}})
    ));
    assert!(!holds(
        json!({"block": {"state": {"waterlogged": {"max": "false"}}}})
    ));
}
