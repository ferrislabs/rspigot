mod common;

use std::num::NonZeroU8;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{Inbound, PlayerInput};
use rspigot_core::plugins::{Answer, Question};
use rspigot_core::ports::{
    ChunkGenerator, DatapackError, DatapackSource, PackContents, PackExtras, PackFile, PackMeta,
    PackRegistryFile, PackTag,
};
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::item::ItemStack;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, Identifier, ItemId, Vec3};

struct Ground;

impl ChunkGenerator for Ground {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let biome = rspigot_data::registries::biome_id("minecraft:plains").unwrap();
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(biome));
        for x in 0..16 {
            for z in 0..16 {
                let (bx, bz) = (pos.min_block_x() + x, pos.min_block_z() + z);
                for y in 60..=61 {
                    chunk.set_block(BlockPos::new(bx, y, bz), BlockKind::Stone.default_state());
                }
                let surface = match bx {
                    ..=9 => BlockKind::Water,
                    10..=11 => BlockKind::Stone,
                    _ => BlockKind::SoulSand,
                };
                chunk.set_block(BlockPos::new(bx, 62, bz), surface.default_state());
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(8.5, 63.0, 8.5)
    }
}

#[derive(Default)]
struct Packs(Mutex<(Vec<PackContents>, Vec<PackExtras>)>);

impl DatapackSource for Packs {
    fn read_packs(&self) -> Result<Vec<PackContents>, DatapackError> {
        Ok(self.0.lock().expect("packs").0.clone())
    }

    fn read_extras(&self) -> Result<Vec<PackExtras>, DatapackError> {
        Ok(self.0.lock().expect("packs").1.clone())
    }
}

fn file(id: &str, text: &str) -> PackFile {
    PackFile {
        id: Identifier::parse(id).expect("id"),
        text: text.to_owned(),
    }
}

fn datapack(
    enchantments: &[(&str, String)],
    functions: &[(&str, &str)],
) -> (Vec<PackContents>, Vec<PackExtras>) {
    (
        vec![PackContents {
            name: "main".to_owned(),
            meta: PackMeta::default(),
            functions: functions.iter().map(|(id, text)| file(id, text)).collect(),
            ..PackContents::default()
        }],
        vec![PackExtras {
            name: "main".to_owned(),
            registries: enchantments
                .iter()
                .map(|(id, text)| PackRegistryFile {
                    registry: "enchantment".to_owned(),
                    file: file(id, text),
                })
                .collect(),
            ..PackExtras::default()
        }],
    )
}

fn enchantment(slots: &str, effects: &str) -> String {
    format!(
        r##"{{
  "description": "probe",
  "supported_items": "#minecraft:enchantable/foot_armor",
  "weight": 1,
  "max_level": 3,
  "min_cost": {{"base": 1, "per_level_above_first": 1}},
  "max_cost": {{"base": 5, "per_level_above_first": 1}},
  "anvil_cost": 1,
  "slots": {slots},
  "effects": {effects}
}}"##
    )
}

fn world(packs: (Vec<PackContents>, Vec<PackExtras>)) -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        thunder_chance: 0,
        ..GameConfig::default()
    };
    let data = LevelData {
        spawn_mobs: false,
        day_time: 6_000,
        daylight_cycle: false,
        ..LevelData::default()
    };
    let mut server = Server::new(
        config,
        data,
        Arc::new(NoStore),
        Arc::new(Ground),
        StatusBoard::new(20),
    )
    .with_rng_seed(11)
    .with_datapacks(Arc::new(Packs(Mutex::new(packs))));
    server.handle(Inbound::Console(
        "scoreboard objectives add hits dummy".to_owned(),
    ));
    server.start(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    s.tick(30);
    s
}

fn give_boots(s: &mut Scene, enchantment: &str) {
    let line = format!(
        "item replace entity Alice armor.feet with minecraft:diamond_boots[enchantments={{\"{enchantment}\":1}}]"
    );
    s.server.handle(Inbound::Console(line));
    s.server.deliver();
    s.tick(2);
}

fn walk_to(s: &mut Scene, position: Vec3) {
    let alice = s.players[0].clone();
    let start = s.server.player_location(alice.id).unwrap_or(position);
    let legs = ((position - start).length() / 6.0).ceil().max(1.0) as u32;
    for leg in 1..=legs {
        let along = start + (position - start).scale(f64::from(leg) / f64::from(legs));
        send_input(
            &mut s.server,
            &alice,
            PlayerInput::Move {
                position: Some(along),
                rotation: None,
                on_ground: true,
            },
        );
        s.tick(1);
    }
}

fn block_at(s: &mut Scene, pos: BlockPos) -> rspigot_core::plugins::BlockState {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state,
        other => panic!("expected a block, got {other:?}"),
    }
}

fn property(state: &rspigot_core::plugins::BlockState, name: &str) -> Option<String> {
    state
        .properties
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

fn stack(enchantment: &str, level: u8) -> ItemStack {
    let id = rspigot_data::registries::static_index("minecraft:item", "minecraft:diamond_pickaxe")
        .unwrap();
    let mut stack = ItemStack::new(ItemId(id as u16), NonZeroU8::MIN);
    stack.set_enchantments(&[(enchantment.to_owned(), level)]);
    stack
}

const SWAP: &str = r##"{
  "minecraft:location_changed": [{
    "effect": {
      "type": "minecraft:replace_block",
      "offset": [0, -1, 0],
      "predicate": {"type": "minecraft:matching_blocks", "blocks": "minecraft:soul_sand"},
      "block_state": {"type": "minecraft:simple_state_provider", "state": {"Name": "minecraft:gold_block"}}
    }
  }]
}"##;

#[test]
fn replace_block_swaps_the_block_below_only_where_its_predicate_holds() {
    let mut s = world(datapack(
        &[("t:swap", enchantment(r#"["feet"]"#, SWAP))],
        &[],
    ));
    assert!(rspigot_data::enchantments::by_name("t:swap").is_some());
    assert_eq!(
        rspigot_data::enchantments::effects("t:swap")
            .unwrap()
            .location_changed
            .len(),
        1
    );
    give_boots(&mut s, "t:swap");
    walk_to(&mut s, Vec3::new(10.5, 63.0, 8.5));
    assert_eq!(
        block_at(&mut s, BlockPos::new(10, 62, 8)).kind,
        "minecraft:stone"
    );
    walk_to(&mut s, Vec3::new(12.5, 63.0, 8.5));
    assert_eq!(
        block_at(&mut s, BlockPos::new(12, 62, 8)).kind,
        "minecraft:gold_block"
    );
}

const TURN: &str = r##"{
  "minecraft:location_changed": [{
    "effect": {
      "type": "minecraft:all_of",
      "effects": [
        {
          "type": "minecraft:replace_block",
          "offset": [0, -1, 0],
          "block_state": {"id": "minecraft:oak_stairs", "properties": {"half": "bottom"}}
        },
        {
          "type": "minecraft:set_block_properties",
          "offset": [0, -1, 0],
          "properties": {"half": "top", "no_such_property": "x"}
        }
      ]
    }
  }]
}"##;

#[test]
fn set_block_properties_changes_the_properties_of_the_block_in_place() {
    let mut s = world(datapack(
        &[("t:turn", enchantment(r#"["feet"]"#, TURN))],
        &[],
    ));
    give_boots(&mut s, "t:turn");
    walk_to(&mut s, Vec3::new(12.5, 63.0, 8.5));
    let state = block_at(&mut s, BlockPos::new(12, 62, 8));
    assert_eq!(state.kind, "minecraft:oak_stairs");
    assert_eq!(property(&state, "half").as_deref(), Some("top"));
}

const CALL: &str = r##"{
  "minecraft:location_changed": [{
    "effect": {"type": "minecraft:run_function", "function": "t:mark"}
  }]
}"##;

#[test]
fn run_function_runs_the_function_as_the_wearer() {
    let mut s = world(datapack(
        &[("t:call", enchantment(r#"["feet"]"#, CALL))],
        &[("t:mark", "scoreboard players add @s hits 1")],
    ));
    give_boots(&mut s, "t:call");
    walk_to(&mut s, Vec3::new(10.5, 63.0, 8.5));
    s.players[0].link.take();
    s.server.handle(Inbound::Console(
        "execute if score Alice hits matches 1.. run tellraw Alice {\"text\":\"scored\"}"
            .to_owned(),
    ));
    s.server.deliver();
    assert!(
        texts(&s.players[0])
            .iter()
            .any(|(text, _)| text == "scored")
    );
}

const CHAIN: &str = r##"{
  "minecraft:block_experience": [{
    "effect": {
      "type": "minecraft:all_of",
      "effects": [
        {"type": "minecraft:add", "value": 2.0},
        {
          "type": "minecraft:exponential",
          "base": 2.0,
          "exponent": {"type": "minecraft:levels_squared", "added": 0.0}
        }
      ]
    }
  }]
}"##;

#[test]
fn a_datapack_value_effect_chains_all_of_and_exponential() {
    let mut s = world(datapack(
        &[("t:chain", enchantment(r#"["mainhand"]"#, CHAIN))],
        &[],
    ));
    let tool = stack("t:chain", 2);
    assert_eq!(s.server.enchanted_block_experience(Some(&tool), 6), 128);
    let first = stack("t:chain", 1);
    assert_eq!(s.server.enchanted_block_experience(Some(&first), 6), 16);
}

#[test]
fn a_loot_condition_computes_exponent_and_levels_squared() {
    let condition = rspigot_core::pack_data::condition(&serde_json::json!({
        "condition": "minecraft:random_chance_with_enchanted_bonus",
        "enchantment": "minecraft:looting",
        "unenchanted_chance": 0.1,
        "enchanted_chance": {
            "type": "minecraft:exponent",
            "base": 2.0,
            "power": {"type": "minecraft:levels_squared", "added": 0.0}
        }
    }))
    .unwrap();
    let rspigot_data::loot::Condition::RandomChanceWithEnchantedBonus {
        enchanted_chance, ..
    } = condition
    else {
        panic!("enchanted bonus")
    };
    assert_eq!(enchanted_chance.calculate(1), 2.0);
    assert_eq!(enchanted_chance.calculate(3), 512.0);
}

fn guarded(dimension: &str) -> String {
    format!(
        r##"{{
  "minecraft:location_changed": [{{
    "effect": {{
      "type": "minecraft:replace_block",
      "offset": [0, -1, 0],
      "block_state": {{"id": "minecraft:gold_block"}}
    }},
    "requirements": {{
      "condition": "minecraft:location_check",
      "offsetY": -1,
      "predicate": {{
        "dimension": "{dimension}",
        "block": {{"blocks": "minecraft:soul_sand"}}
      }}
    }}
  }}]
}}"##
    )
}

#[test]
fn location_check_uses_the_whole_datapack_location_predicate() {
    let mut s = world(datapack(
        &[
            (
                "t:here",
                enchantment(r#"["feet"]"#, &guarded("minecraft:overworld")),
            ),
            (
                "t:nether",
                enchantment(r#"["feet"]"#, &guarded("minecraft:the_nether")),
            ),
        ],
        &[],
    ));
    give_boots(&mut s, "t:nether");
    walk_to(&mut s, Vec3::new(12.5, 63.0, 8.5));
    assert_eq!(
        block_at(&mut s, BlockPos::new(12, 62, 8)).kind,
        "minecraft:soul_sand"
    );
    give_boots(&mut s, "t:here");
    walk_to(&mut s, Vec3::new(10.5, 63.0, 8.5));
    assert_eq!(
        block_at(&mut s, BlockPos::new(10, 62, 8)).kind,
        "minecraft:stone"
    );
    walk_to(&mut s, Vec3::new(13.5, 63.0, 8.5));
    assert_eq!(
        block_at(&mut s, BlockPos::new(13, 62, 8)).kind,
        "minecraft:gold_block"
    );
}

const QUICK: &str = r##"{
  "minecraft:attributes": [{
    "id": "t:quick",
    "attribute": "minecraft:movement_speed",
    "amount": {"type": "minecraft:linear", "base": 0.02, "per_level_above_first": 0.01},
    "operation": "add_value"
  }]
}"##;

fn speed(s: &mut Scene) -> f64 {
    let entity = match s.ask(Question::Player(s.players[0].id)) {
        Answer::Player(state) => rspigot_domain::EntityId(state.player.entity_id),
        _ => panic!("expected the player"),
    };
    match s.ask(Question::AttributeValue {
        entity,
        attribute: "minecraft:movement_speed".to_owned(),
    }) {
        Answer::AttributeValue(value) => value,
        other => panic!("expected a value, got {other:?}"),
    }
}

#[test]
fn a_datapack_attribute_effect_applies_only_while_worn_in_its_slot() {
    let mut s = world(datapack(
        &[("t:quick", enchantment(r#"["feet"]"#, QUICK))],
        &[],
    ));
    s.tick(2);
    let bare = speed(&mut s);
    give_boots(&mut s, "t:quick");
    assert!((speed(&mut s) - (bare + 0.02)).abs() < 1e-6);
    s.server.handle(Inbound::Console(
        "item replace entity Alice armor.feet with minecraft:air".to_owned(),
    ));
    s.server.deliver();
    s.tick(2);
    assert!((speed(&mut s) - bare).abs() < 1e-6);
    s.server.handle(Inbound::Console(
        "item replace entity Alice weapon.mainhand with minecraft:diamond_boots[enchantments={\"t:quick\":1}]"
            .to_owned(),
    ));
    s.server.deliver();
    s.tick(2);
    assert!((speed(&mut s) - bare).abs() < 1e-6);
}

fn table_candidate(weight: u32) -> String {
    format!(
        r##"{{
  "description": "probe",
  "supported_items": "#minecraft:enchantable/foot_armor",
  "weight": {weight},
  "max_level": 1,
  "min_cost": {{"base": 1, "per_level_above_first": 0}},
  "max_cost": {{"base": 200, "per_level_above_first": 0}},
  "anvil_cost": 1,
  "slots": ["feet"]
}}"##
    )
}

fn table_world() -> Scene {
    let mut packs = datapack(
        &[
            ("t:in", table_candidate(100)),
            ("t:out", table_candidate(100)),
        ],
        &[],
    );
    packs.0[0].tags.push(PackTag {
        registry: "enchantment".to_owned(),
        file: file("minecraft:in_enchanting_table", r#"{"values": ["t:in"]}"#),
    });
    world(packs)
}

fn boots() -> ItemStack {
    let id = rspigot_data::registries::static_index("minecraft:item", "minecraft:diamond_boots")
        .unwrap();
    ItemStack::new(ItemId(id as u16), NonZeroU8::MIN)
}

#[test]
fn the_enchanting_table_draws_only_enchantments_of_the_in_enchanting_table_tag() {
    let _s = table_world();
    let boots = boots();
    let mut drawn = std::collections::BTreeSet::new();
    for seed in 0..80 {
        for slot in 0..3 {
            for (def, _) in rspigot_domain::enchanting::list(&boots, seed, slot, 30) {
                drawn.insert(def.name);
            }
        }
    }
    assert!(drawn.contains("t:in"), "{drawn:?}");
    assert!(!drawn.contains("t:out"), "{drawn:?}");
    assert!(drawn.contains("minecraft:feather_falling"), "{drawn:?}");
}

#[test]
fn a_table_offer_names_the_datapack_enchantment_by_its_registry_id() {
    let _s = table_world();
    let boots = boots();
    let vanilla = rspigot_data::registries::synced_entries("minecraft:enchantment")
        .unwrap()
        .len() as i32;
    let clue = (0..200)
        .flat_map(|seed| rspigot_domain::enchanting::offers(&boots, seed, 15).clues)
        .find(|clue| *clue >= vanilla)
        .expect("an offer of the datapack enchantment");
    assert_eq!(
        rspigot_data::enchantments::by_id(clue as u32).map(|def| def.name),
        Some("t:in")
    );
}

#[test]
fn the_anvil_and_the_enchant_command_accept_any_loaded_enchantment() {
    let mut s = table_world();
    let mut book = ItemStack::new(
        ItemId(
            rspigot_data::registries::static_index("minecraft:item", "minecraft:enchanted_book")
                .unwrap() as u16,
        ),
        NonZeroU8::MIN,
    );
    rspigot_domain::enchant::set_levels(&mut book, &[("t:out".to_owned(), 1)]);
    let outcome = rspigot_domain::anvil::compute(&Some(boots()), &Some(book), None, false);
    let result = outcome.result.expect("an anvil result");
    assert_eq!(
        rspigot_domain::enchant::levels(&result),
        vec![("t:out".to_owned(), 1)]
    );

    s.server.handle(Inbound::Console(
        "item replace entity Alice weapon.mainhand with minecraft:diamond_boots".to_owned(),
    ));
    s.server
        .handle(Inbound::Console("enchant Alice t:out 1".to_owned()));
    s.server.deliver();
    let player = s.players[0].id;
    let Answer::Inventory(state) = s.ask(Question::Inventory(player)) else {
        panic!("an inventory")
    };
    assert!(state.slots.iter().flatten().any(|item| {
        item.enchantments
            .iter()
            .any(|(name, level)| name == "t:out" && *level == 1)
    }));
}

fn vanilla_enchantments() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../re/server/data/minecraft/enchantment");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_stem()?.to_str()?.to_owned();
            Some((
                format!("minecraft:{name}"),
                std::fs::read_to_string(&path).ok()?,
            ))
        })
        .collect();
    files.sort();
    files
}

#[test]
fn the_vanilla_files_loaded_as_a_datapack_behave_like_the_generated_table() {
    let files = vanilla_enchantments();
    if files.is_empty() {
        return;
    }
    assert_eq!(files.len(), 43);
    let borrowed: Vec<(&str, String)> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.clone()))
        .collect();
    let mut s = world(datapack(&borrowed, &[]));
    for name in [
        "minecraft:sharpness",
        "minecraft:protection",
        "minecraft:frost_walker",
    ] {
        let loaded = rspigot_data::enchantments::by_name(name).unwrap();
        let generated = &rspigot_data::enchantments::all()[loaded.id() as usize];
        assert!(
            !std::ptr::eq(loaded, generated),
            "{name} still comes from the table"
        );
        assert_eq!(loaded, generated);
    }
    give_boots(&mut s, "minecraft:frost_walker");
    walk_to(&mut s, Vec3::new(9.5, 63.0, 8.5));
    assert_eq!(
        block_at(&mut s, BlockPos::new(9, 62, 8)).kind,
        "minecraft:frosted_ice"
    );
    assert_eq!(
        block_at(&mut s, BlockPos::new(9, 62, 12)).kind,
        "minecraft:water"
    );
}
