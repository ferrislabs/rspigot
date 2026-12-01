mod common;

use std::collections::HashMap;
use std::num::NonZeroU8;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use rand::SeedableRng;
use rand::rngs::StdRng;
use rspigot_blocks::BlockKind;
use rspigot_core::events::{ClientEvent, DigAction, Direction, Inbound, InputState, PlayerInput};
use rspigot_core::loot::{
    LevelRef, LiveEffect, LiveEntity, LootContext, LootEntity, LootLevel, condition_holds,
};
use rspigot_core::pack_data::{DataError, condition};
use rspigot_core::ports::{DatapackError, DatapackSource, PackContents, PackFile};
use rspigot_data::loot::{Condition, EquipmentSlotName, LootOverlay};
use rspigot_domain::item::ItemStack;
use rspigot_domain::{BlockPos, BlockStateId, EntityId, Identifier, Vec3};
use rspigot_entities::EntityKind;
use rspigot_items::ItemKind;
use rspigot_nbt::Compound;
use serde_json::{Value, json};

const MATCHING: Vec3 = Vec3::new(10.5, 70.5, 10.5);
const OTHER: Vec3 = Vec3::new(20.5, 80.5, 20.5);
const ME: EntityId = EntityId(1);

fn here() -> BlockPos {
    BlockPos::new(10, 70, 10)
}

struct Fake {
    blocks: HashMap<BlockPos, BlockStateId>,
    live: HashMap<EntityId, LiveEntity>,
    facts: HashMap<EntityId, LootEntity>,
    nbt: HashMap<EntityId, Compound>,
}

impl Fake {
    fn new() -> Self {
        let mut blocks = HashMap::new();
        blocks.insert(here(), BlockKind::Wheat.default_state());
        Self {
            blocks,
            live: HashMap::new(),
            facts: HashMap::new(),
            nbt: HashMap::new(),
        }
    }

    fn near(pos: BlockPos) -> bool {
        pos == here()
    }
}

impl LootLevel for Fake {
    fn dimension(&self) -> &str {
        "minecraft:overworld"
    }

    fn is_loaded(&self, pos: BlockPos) -> bool {
        pos.x < 1000
    }

    fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
        self.blocks.get(&pos).copied()
    }

    fn block_entity(&self, _: BlockPos) -> Option<Compound> {
        None
    }

    fn biome(&self, pos: BlockPos) -> Option<&'static str> {
        Some(if Self::near(pos) {
            "minecraft:plains"
        } else {
            "minecraft:desert"
        })
    }

    fn structures(&self, _: BlockPos) -> Vec<String> {
        Vec::new()
    }

    fn smokey(&self, _: BlockPos) -> bool {
        false
    }

    fn light(&self, _: BlockPos) -> i32 {
        0
    }

    fn can_see_sky(&self, _: BlockPos) -> bool {
        false
    }

    fn live(&self, id: EntityId) -> Option<LiveEntity> {
        self.live.get(&id).cloned()
    }

    fn nbt(&self, id: EntityId) -> Option<Compound> {
        self.nbt.get(&id).cloned()
    }

    fn loot_facts(&self, id: EntityId) -> Option<LootEntity> {
        self.facts.get(&id).cloned()
    }
}

fn entity_condition(predicate: Value) -> Condition {
    condition(&json!({
        "condition": "minecraft:entity_properties",
        "entity": "this",
        "predicate": predicate
    }))
    .expect("the predicate parses")
}

fn holds(predicate: Value, fake: &Fake, facts: &LootEntity, origin: Option<Vec3>) -> bool {
    let parsed = entity_condition(predicate);
    let context = LootContext {
        this: Some(facts),
        level: Some(LevelRef(fake)),
        origin,
        ..LootContext::default()
    };
    condition_holds(&parsed, &context, &mut StdRng::seed_from_u64(1))
}

fn facts() -> LootEntity {
    LootEntity {
        id: Some(ME),
        ..LootEntity::of(EntityKind::Cow)
    }
}

fn verdict(predicate: Value, live: LiveEntity) -> bool {
    let mut fake = Fake::new();
    fake.live.insert(ME, live);
    holds(predicate, &fake, &facts(), Some(MATCHING))
}

fn splits(predicate: Value, good: LiveEntity, bad: LiveEntity) {
    assert!(verdict(predicate.clone(), good), "{predicate} should hold");
    assert!(
        !verdict(predicate.clone(), bad),
        "{predicate} should not hold"
    );
}

fn stack(kind: ItemKind) -> ItemStack {
    ItemStack::new(kind.id(), NonZeroU8::new(1).unwrap())
}

fn standing() -> LiveEntity {
    LiveEntity::default()
}

fn effect(name: &'static str, amplifier: i32, duration: i32) -> LiveEffect {
    LiveEffect {
        effect: name,
        amplifier,
        duration,
        ambient: false,
        visible: true,
    }
}

const SUB_PREDICATES: [&str; 25] = [
    "components",
    "distance",
    "effects",
    "entity_tags",
    "entity_type",
    "equipment",
    "flags",
    "location",
    "movement",
    "movement_affected_by",
    "nbt",
    "passenger",
    "periodic_tick",
    "predicates",
    "slots",
    "stepping_on",
    "targeted_entity",
    "team",
    "type_specific/cube_mob",
    "type_specific/fishing_hook",
    "type_specific/lightning",
    "type_specific/player",
    "type_specific/raider",
    "type_specific/sheep",
    "vehicle",
];

fn minimal_body(key: &str) -> Value {
    match key {
        "entity_type" => json!("minecraft:cow"),
        "nbt" => json!("{}"),
        "periodic_tick" => json!(2),
        "team" => json!("red"),
        _ => json!({}),
    }
}

#[test]
fn every_entity_sub_predicate_type_parses_and_an_unknown_one_is_unsupported() {
    assert_eq!(SUB_PREDICATES.len(), 25);
    for key in SUB_PREDICATES {
        for spelled in [key.to_owned(), format!("minecraft:{key}")] {
            let parsed = condition(&json!({
                "condition": "minecraft:entity_properties",
                "entity": "this",
                "predicate": {spelled.clone(): minimal_body(key)}
            }));
            assert!(parsed.is_ok(), "{spelled}: {parsed:?}");
        }
    }
    let unknown = condition(&json!({
        "condition": "minecraft:entity_properties",
        "entity": "this",
        "predicate": {"minecraft:nope": {}}
    }));
    assert!(matches!(unknown, Err(DataError::Unsupported(_))));
}

#[test]
fn the_player_and_lightning_bodies_are_parsed_in_full() {
    let player = json!({"minecraft:type_specific/player": {
        "gamemode": ["creative", "survival"],
        "level": {"min": 5},
        "food": {"level": {"min": 1}, "saturation": {"max": 5.0}},
        "stats": [{"type": "minecraft:custom", "stat": "minecraft:jump", "value": {"min": 1}}],
        "recipes": {"minecraft:stick": true},
        "advancements": {"minecraft:story/root": true, "minecraft:story/mine_stone": {"auto": true}},
        "looking_at": {"minecraft:entity_type": "minecraft:cow"},
        "input": {"forward": true, "sneak": false}
    }});
    assert!(
        condition(&json!({
            "condition": "minecraft:entity_properties", "entity": "this", "predicate": player
        }))
        .is_ok()
    );
    let lightning = json!({"minecraft:type_specific/lightning": {
        "blocks_set_on_fire": {"min": 1},
        "entity_struck": {"minecraft:entity_type": "minecraft:cow"}
    }});
    assert!(
        condition(&json!({
            "condition": "minecraft:entity_properties", "entity": "this", "predicate": lightning
        }))
        .is_ok()
    );
}

#[test]
fn a_bad_flag_or_distance_body_is_rejected() {
    for predicate in [
        json!({"flags": {"is_nope": true}}),
        json!({"distance": {"nope": {"min": 1}}}),
        json!({"nbt": "{broken"}),
        json!({"slots": {"nope.0": {}}}),
        json!({"effects": {"minecraft:nope": {}}}),
    ] {
        let parsed = condition(&json!({
            "condition": "minecraft:entity_properties",
            "entity": "this",
            "predicate": predicate
        }));
        assert!(parsed.is_err(), "{predicate}");
    }
}

#[test]
fn flags_cover_sprinting_on_ground_and_in_water() {
    splits(
        json!({"flags": {"is_sprinting": true}}),
        LiveEntity {
            sprinting: true,
            ..standing()
        },
        standing(),
    );
    splits(
        json!({"flags": {"is_on_ground": true}}),
        LiveEntity {
            on_ground: true,
            ..standing()
        },
        standing(),
    );
    splits(
        json!({"flags": {"is_in_water": true}}),
        LiveEntity {
            in_water: true,
            ..standing()
        },
        standing(),
    );
    splits(
        json!({"flags": {"is_sneaking": true, "is_swimming": false}}),
        LiveEntity {
            crouching: true,
            ..standing()
        },
        LiveEntity {
            crouching: true,
            swimming: true,
            ..standing()
        },
    );
    splits(
        json!({"flags": {"is_fall_flying": true, "is_flying": false}}),
        LiveEntity {
            fall_flying: true,
            ..standing()
        },
        LiveEntity {
            fall_flying: true,
            flying: true,
            ..standing()
        },
    );
}

#[test]
fn team_names_must_be_equal() {
    let on = |name: Option<&str>| LiveEntity {
        team: name.map(str::to_owned),
        ..standing()
    };
    splits(json!({"team": "red"}), on(Some("red")), on(Some("blue")));
    assert!(!verdict(json!({"team": "red"}), on(None)));
}

#[test]
fn effects_match_amplifier_duration_and_presence() {
    let with = |amplifier, duration| LiveEntity {
        effects: vec![effect("minecraft:speed", amplifier, duration)],
        ..standing()
    };
    let wanted = json!({"effects": {"minecraft:speed": {
        "amplifier": 1, "duration": {"min": 50}, "visible": true
    }}});
    splits(wanted.clone(), with(1, 100), with(0, 100));
    assert!(!verdict(wanted.clone(), with(1, 10)));
    assert!(!verdict(wanted, standing()));
}

#[test]
fn equipment_slots_other_than_the_main_hand_are_read_from_the_entity() {
    for (name, slot) in [
        ("head", EquipmentSlotName::Head),
        ("feet", EquipmentSlotName::Feet),
        ("offhand", EquipmentSlotName::Offhand),
        ("body", EquipmentSlotName::Body),
    ] {
        splits(
            json!({"equipment": {name: {"items": "minecraft:apple"}}}),
            LiveEntity {
                equipment: vec![(slot, stack(ItemKind::Apple))],
                ..standing()
            },
            LiveEntity {
                equipment: vec![(slot, stack(ItemKind::Stick))],
                ..standing()
            },
        );
    }
}

#[test]
fn nbt_is_compared_partially_with_the_entity_data() {
    let mut fake = Fake::new();
    fake.live.insert(ME, standing());
    fake.nbt
        .insert(ME, Compound::new().with("Foo", 1_i32).with("Bar", 2_i32));
    assert!(holds(json!({"nbt": "{Foo:1}"}), &fake, &facts(), None));
    assert!(!holds(json!({"nbt": "{Foo:2}"}), &fake, &facts(), None));
    assert!(!holds(json!({"nbt": "{Baz:1}"}), &fake, &facts(), None));
}

#[test]
fn entity_tags_follow_all_of_any_of_and_none_of() {
    let tagged = LiveEntity {
        tags: vec!["a".to_owned(), "b".to_owned()],
        ..standing()
    };
    for (wanted, expected) in [
        (json!({"all_of": ["a", "b"]}), true),
        (json!({"all_of": ["a", "z"]}), false),
        (json!({"any_of": ["z", "b"]}), true),
        (json!({"any_of": ["z"]}), false),
        (json!({"none_of": ["z"]}), true),
        (json!({"none_of": ["a"]}), false),
    ] {
        assert_eq!(
            verdict(json!({"entity_tags": wanted.clone()}), tagged.clone()),
            expected,
            "{wanted}"
        );
    }
}

#[test]
fn a_periodic_tick_fires_on_multiples_of_the_period() {
    let at = |tick_count| LiveEntity {
        tick_count,
        ..standing()
    };
    splits(json!({"periodic_tick": 5}), at(10), at(11));
}

#[test]
fn movement_reads_the_known_velocity_in_blocks_per_second() {
    let moving = LiveEntity {
        velocity: Vec3::new(0.0, 0.0, 0.5),
        fall_distance: 3.0,
        ..standing()
    };
    assert!(verdict(
        json!({"movement": {"horizontal_speed": {"min": 9.5, "max": 10.5}, "z": {"min": 9.5}}}),
        moving.clone()
    ));
    assert!(verdict(
        json!({"movement": {"speed": {"min": 9.5}, "fall_distance": {"min": 2}}}),
        moving.clone()
    ));
    assert!(!verdict(
        json!({"movement": {"horizontal_speed": {"min": 11}}}),
        moving.clone()
    ));
    assert!(!verdict(
        json!({"movement": {"vertical_speed": {"min": 1}}}),
        moving
    ));
    assert!(verdict(
        json!({"movement": {"y": {"max": -5}, "vertical_speed": {"min": 5}}}),
        LiveEntity {
            velocity: Vec3::new(0.0, -0.3, 0.0),
            ..standing()
        }
    ));
}

#[test]
fn slots_match_when_one_slot_of_the_range_does() {
    let holding = |slot, kind| LiveEntity {
        inventory: vec![(slot, stack(kind))],
        ..standing()
    };
    splits(
        json!({"slots": {"container.*": {"items": "minecraft:apple"}}}),
        holding(3, ItemKind::Apple),
        holding(3, ItemKind::Stick),
    );
    assert!(!verdict(
        json!({"slots": {"container.*": {"items": "minecraft:apple"}}}),
        holding(60, ItemKind::Apple)
    ));
    splits(
        json!({"slots": {"container.0": {"items": "minecraft:apple"}}}),
        holding(0, ItemKind::Apple),
        holding(1, ItemKind::Apple),
    );
}

#[test]
fn distance_needs_an_origin_and_compares_with_the_vanilla_axes() {
    let mut fake = Fake::new();
    fake.live.insert(
        ME,
        LiveEntity {
            position: Vec3::new(3.0, 0.0, 4.0),
            ..standing()
        },
    );
    let near = json!({"distance": {"horizontal": {"max": 5}}});
    let far = json!({"distance": {"horizontal": {"max": 4.9}}});
    let origin = Some(Vec3::new(0.0, 0.0, 0.0));
    assert!(holds(near.clone(), &fake, &facts(), origin));
    assert!(!holds(far, &fake, &facts(), origin));
    assert!(!holds(near, &fake, &facts(), None));
    assert!(holds(
        json!({"distance": {"x": {"min": 3}, "z": {"min": 4}}}),
        &fake,
        &facts(),
        origin
    ));
}

#[test]
fn location_is_checked_at_the_entity_position() {
    let at = |position| LiveEntity {
        position,
        ..standing()
    };
    splits(
        json!({"location": {"biomes": "minecraft:plains"}}),
        at(MATCHING),
        at(OTHER),
    );
}

#[test]
fn stepping_on_needs_the_ground_and_looks_at_the_block_below() {
    let wheat = json!({"stepping_on": {"block": {"blocks": "minecraft:wheat"}}});
    let on = |on_ground, on_pos| LiveEntity {
        on_ground,
        on_pos,
        ..standing()
    };
    splits(
        wheat.clone(),
        on(true, here()),
        on(true, BlockPos::new(1, 1, 1)),
    );
    assert!(!verdict(wheat, on(false, here())));
}

#[test]
fn movement_affected_by_looks_at_the_block_that_changes_movement() {
    let wheat = json!({"movement_affected_by": {"block": {"blocks": "minecraft:wheat"}}});
    let over = |movement_pos| LiveEntity {
        movement_pos,
        on_ground: false,
        ..standing()
    };
    splits(wheat, over(here()), over(BlockPos::new(1, 1, 1)));
}

#[test]
fn passenger_vehicle_and_target_look_at_the_linked_entities() {
    let mut fake = Fake::new();
    let (rider, boat, goal) = (EntityId(2), EntityId(3), EntityId(4));
    fake.live.insert(
        ME,
        LiveEntity {
            passengers: vec![rider],
            vehicle: Some(boat),
            target: Some(goal),
            ..standing()
        },
    );
    fake.facts.insert(
        rider,
        LootEntity {
            id: Some(rider),
            ..LootEntity::of(EntityKind::Pig)
        },
    );
    fake.facts.insert(
        boat,
        LootEntity {
            id: Some(boat),
            ..LootEntity::of(EntityKind::OakBoat)
        },
    );
    fake.facts.insert(
        goal,
        LootEntity {
            id: Some(goal),
            ..LootEntity::of(EntityKind::Zombie)
        },
    );
    let yes = |predicate| holds(predicate, &fake, &facts(), None);
    assert!(yes(json!({"passenger": {"entity_type": "minecraft:pig"}})));
    assert!(!yes(json!({"passenger": {"entity_type": "minecraft:cow"}})));
    assert!(yes(
        json!({"vehicle": {"entity_type": "minecraft:oak_boat"}})
    ));
    assert!(!yes(json!({"vehicle": {"entity_type": "minecraft:pig"}})));
    assert!(yes(
        json!({"targeted_entity": {"entity_type": "minecraft:zombie"}})
    ));
    assert!(!yes(
        json!({"targeted_entity": {"entity_type": "minecraft:pig"}})
    ));
    fake.live.insert(ME, standing());
    let none = |predicate| holds(predicate, &fake, &facts(), None);
    assert!(!none(json!({"passenger": {}})));
    assert!(!none(json!({"vehicle": {}})));
    assert!(!none(json!({"targeted_entity": {}})));
}

#[test]
fn a_predicate_with_checks_is_false_without_a_level_or_an_entity_id() {
    let parsed = entity_condition(json!({"flags": {"is_sneaking": true}}));
    let mut rng = StdRng::seed_from_u64(1);
    let bare = LootEntity::of(EntityKind::Cow);
    let no_level = LootContext {
        this: Some(&bare),
        ..LootContext::default()
    };
    assert!(!condition_holds(&parsed, &no_level, &mut rng));
    let mut fake = Fake::new();
    fake.live.insert(
        ME,
        LiveEntity {
            crouching: true,
            ..standing()
        },
    );
    let no_id = LootContext {
        this: Some(&bare),
        level: Some(LevelRef(&fake)),
        ..LootContext::default()
    };
    assert!(!condition_holds(&parsed, &no_id, &mut rng));
}

#[test]
fn a_check_free_predicate_never_asks_the_level_for_the_entity() {
    let mut fake = Fake::new();
    fake.live.insert(
        ME,
        LiveEntity {
            crouching: true,
            ..standing()
        },
    );
    assert!(holds(
        json!({"entity_type": "minecraft:cow", "flags": {"is_on_fire": false}}),
        &fake,
        &facts(),
        None
    ));
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn register(id: &'static str, predicate: Value) {
    let condition: &'static Condition = Box::leak(Box::new(entity_condition(predicate)));
    let mut overlay = LootOverlay::default();
    overlay.insert_predicate(id, condition);
    rspigot_data::loot::activate(&Arc::new(overlay));
}

fn sneak(s: &mut Scene, shift: bool) {
    let alice = s.players[0].id;
    s.server.handle(Inbound::Input {
        player: alice,
        input: PlayerInput::Input(InputState {
            shift,
            ..InputState::default()
        }),
    });
    s.server.deliver();
}

#[test]
fn a_real_player_is_sneaking_only_while_crouched() {
    let mut s = scene(&["Alice"]);
    let alice = s.server.player_entity_id(s.players[0].id).expect("entity");
    sneak(&mut s, true);
    register("i500:sneaking", json!({"flags": {"is_sneaking": true}}));
    assert_eq!(
        s.server
            .evaluate_predicate("i500:sneaking", Some(alice), MATCHING),
        Some(true)
    );
    sneak(&mut s, false);
    register("i500:sneaking", json!({"flags": {"is_sneaking": true}}));
    assert_eq!(
        s.server
            .evaluate_predicate("i500:sneaking", Some(alice), MATCHING),
        Some(false)
    );
}

#[test]
fn a_real_mob_exposes_its_team_tags_effects_and_position() {
    let mut s = scene(&["Alice"]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    console(
        &mut s,
        "summon minecraft:cow 8.5 64 8.5 {NoAI:1b,Tags:[\"herd\"]}",
    );
    console(&mut s, "team add reds");
    console(&mut s, "team join reds @e[type=cow]");
    console(&mut s, "effect give @e[type=cow] minecraft:speed 100 1");
    let cow = s.server.entities_of(EntityKind::Cow)[0].id;
    let origin = Vec3::new(8.5, 64.0, 12.5);
    for (id, predicate, expected) in [
        ("i500:team", json!({"team": "reds"}), true),
        ("i500:other_team", json!({"team": "blues"}), false),
        (
            "i500:tag",
            json!({"entity_tags": {"all_of": ["herd"]}}),
            true,
        ),
        (
            "i500:effect",
            json!({"effects": {"minecraft:speed": {"amplifier": 1}}}),
            true,
        ),
        (
            "i500:no_effect",
            json!({"effects": {"minecraft:slowness": {}}}),
            false,
        ),
        (
            "i500:near",
            json!({"distance": {"absolute": {"max": 5}}}),
            true,
        ),
        (
            "i500:far",
            json!({"distance": {"absolute": {"max": 2}}}),
            false,
        ),
    ] {
        register(id, predicate);
        assert_eq!(
            s.server.evaluate_predicate(id, Some(cow), origin),
            Some(expected),
            "{id}"
        );
    }
}

struct Packs(PackContents);

impl DatapackSource for Packs {
    fn read_packs(&self) -> Result<Vec<PackContents>, DatapackError> {
        Ok(vec![self.0.clone()])
    }
}

fn sneaking_table() -> Value {
    json!({"pools": [{
        "rolls": 1,
        "conditions": [{
            "condition": "minecraft:entity_properties",
            "entity": "this",
            "predicate": {"flags": {"is_sneaking": true}}
        }],
        "entries": [{"type": "minecraft:item", "name": "minecraft:apple"}]
    }]})
}

fn give_through_the_command(s: &mut Scene) -> Vec<String> {
    s.players[0].link.take();
    let alice = s.players[0].id;
    s.server.handle(Inbound::Input {
        player: alice,
        input: PlayerInput::Command("loot give @s loot i500:sneak_table".to_owned()),
    });
    s.server.deliver();
    texts(&s.players[0])
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

#[test]
fn a_datapack_table_gated_on_sneaking_gives_its_item_only_while_crouched() {
    let packs = Arc::new(Packs(PackContents {
        name: "t".to_owned(),
        loot_tables: vec![PackFile {
            id: Identifier::parse("i500:sneak_table").unwrap(),
            text: sneaking_table().to_string(),
        }],
        ..PackContents::default()
    }));
    let mut server = calm_server().with_datapacks(packs);
    server.start(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    s.server.handle(Inbound::Console("op Alice".to_owned()));
    s.server.deliver();
    sneak(&mut s, false);
    let calm = give_through_the_command(&mut s);
    assert!(
        !calm.iter().any(|line| line.contains("single_with_table")),
        "{calm:?}"
    );
    sneak(&mut s, true);
    let crouched = give_through_the_command(&mut s);
    assert!(
        crouched
            .iter()
            .any(|line| line.contains("single_with_table")),
        "{crouched:?}"
    );
}

fn grass_pack() -> Arc<Packs> {
    Arc::new(Packs(PackContents {
        name: "t".to_owned(),
        loot_tables: vec![PackFile {
            id: Identifier::parse("minecraft:blocks/short_grass").unwrap(),
            text: sneaking_table().to_string(),
        }],
        ..PackContents::default()
    }))
}

fn grass_scene() -> Scene {
    let mut server = calm_server().with_datapacks(grass_pack());
    server.start(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s.server.handle(Inbound::Console("op Alice".to_owned()));
    s.server
        .handle(Inbound::Console("gamemode survival Alice".to_owned()));
    s.server
        .handle(Inbound::Console("tp Alice 0.5 64 0.5".to_owned()));
    s.server.deliver();
    s
}

fn items_spawned(s: &Scene) -> usize {
    s.players[0]
        .link
        .take_raw()
        .iter()
        .filter(|event| {
            matches!(
                event,
                ClientEvent::SpawnEntity {
                    kind: rspigot_core::events::EntityKind::Item,
                    ..
                }
            )
        })
        .count()
}

#[test]
fn a_block_table_gated_on_sneaking_drops_only_when_the_breaker_crouches() {
    let mut s = grass_scene();
    for (shift, pos, expected) in [
        (false, BlockPos::new(0, 64, 2), 0),
        (true, BlockPos::new(0, 64, 3), 1),
    ] {
        s.server.handle(Inbound::Console(format!(
            "setblock {} {} {} minecraft:short_grass",
            pos.x, pos.y, pos.z
        )));
        s.server.deliver();
        sneak(&mut s, shift);
        s.players[0].link.take_raw();
        s.server.handle(Inbound::Input {
            player: s.players[0].id,
            input: PlayerInput::Dig {
                action: DigAction::Start,
                pos,
                face: Direction::Up,
                sequence: 1,
            },
        });
        s.server.deliver();
        s.tick(2);
        assert_eq!(items_spawned(&s), expected, "shift {shift}");
    }
}

#[test]
fn loot_mine_gives_a_sneak_gated_block_table_only_while_crouched() {
    let mut s = grass_scene();
    s.server.handle(Inbound::Console(
        "setblock 0 64 2 minecraft:short_grass".to_owned(),
    ));
    s.server.deliver();
    let mut said = Vec::new();
    for shift in [false, true] {
        sneak(&mut s, shift);
        s.players[0].link.take();
        s.server.handle(Inbound::Input {
            player: s.players[0].id,
            input: PlayerInput::Command("loot give @s mine 0 64 2".to_owned()),
        });
        s.server.deliver();
        said.push(texts(&s.players[0]));
    }
    let gave = |lines: &[(String, bool)]| {
        lines
            .iter()
            .any(|(line, _)| line.contains("single_with_table") || line.contains("single "))
    };
    assert!(!gave(&said[0]), "{said:?}");
    assert!(gave(&said[1]), "{said:?}");
}
