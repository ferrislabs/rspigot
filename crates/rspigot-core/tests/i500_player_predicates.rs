mod common;

use std::collections::HashMap;
use std::sync::Arc;

use common::*;
use rand::SeedableRng;
use rand::rngs::StdRng;
use rspigot_core::events::{Inbound, InputState, PlayerInput};
use rspigot_core::loot::{
    LevelRef, LightningFacts, LiveEntity, LootContext, LootEntity, LootLevel, PlayerFacts,
    condition_holds,
};
use rspigot_core::pack_data::condition;
use rspigot_core::stats::{PlayerStats, StatKind};
use rspigot_data::loot::{Condition, LootOverlay};
use rspigot_domain::{BlockPos, BlockStateId, EntityId, Vec3};
use rspigot_entities::EntityKind;
use rspigot_nbt::Compound;
use serde_json::{Value, json};

const ME: EntityId = EntityId(1);
const BOLT: EntityId = EntityId(2);
const COW: EntityId = EntityId(3);
const ORIGIN: Vec3 = Vec3::new(0.5, 64.0, 0.5);

#[derive(Default)]
struct Fake {
    live: HashMap<EntityId, LiveEntity>,
    facts: HashMap<EntityId, LootEntity>,
}

impl LootLevel for Fake {
    fn dimension(&self) -> &str {
        "minecraft:overworld"
    }

    fn is_loaded(&self, _: BlockPos) -> bool {
        true
    }

    fn block(&self, _: BlockPos) -> Option<BlockStateId> {
        None
    }

    fn block_entity(&self, _: BlockPos) -> Option<Compound> {
        None
    }

    fn biome(&self, _: BlockPos) -> Option<&'static str> {
        None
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

    fn nbt(&self, _: EntityId) -> Option<Compound> {
        None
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

fn holds(predicate: Value, fake: &Fake, id: EntityId, kind: EntityKind) -> bool {
    let parsed = entity_condition(predicate);
    let facts = LootEntity {
        id: Some(id),
        ..LootEntity::of(kind)
    };
    let context = LootContext {
        this: Some(&facts),
        level: Some(LevelRef(fake)),
        origin: Some(ORIGIN),
        ..LootContext::default()
    };
    condition_holds(&parsed, &context, &mut StdRng::seed_from_u64(1))
}

fn player_with(facts: PlayerFacts) -> Fake {
    let mut fake = Fake::default();
    fake.live.insert(
        ME,
        LiveEntity {
            player: Some(facts),
            ..LiveEntity::default()
        },
    );
    fake
}

fn player_holds(predicate: Value, facts: PlayerFacts) -> bool {
    holds(
        json!({"type_specific/player": predicate}),
        &player_with(facts),
        ME,
        EntityKind::Player,
    )
}

fn splits(predicate: Value, good: PlayerFacts, bad: PlayerFacts) {
    assert!(
        player_holds(predicate.clone(), good),
        "{predicate} should hold"
    );
    assert!(
        !player_holds(predicate.clone(), bad),
        "{predicate} should not hold"
    );
}

fn base() -> PlayerFacts {
    PlayerFacts {
        gamemode: "survival",
        ..PlayerFacts::default()
    }
}

#[test]
fn the_player_gamemode_is_matched_against_the_listed_modes() {
    splits(
        json!({"gamemode": ["creative", "survival"]}),
        base(),
        PlayerFacts {
            gamemode: "adventure",
            ..base()
        },
    );
}

#[test]
fn the_player_experience_level_is_matched_against_the_range() {
    splits(
        json!({"level": {"min": 5, "max": 9}}),
        PlayerFacts { level: 7, ..base() },
        PlayerFacts {
            level: 10,
            ..base()
        },
    );
}

#[test]
fn the_player_food_level_and_saturation_are_matched() {
    splits(
        json!({"food": {"level": {"min": 15}, "saturation": {"max": 3.0}}}),
        PlayerFacts {
            food_level: 18,
            food_saturation: 2.5,
            ..base()
        },
        PlayerFacts {
            food_level: 18,
            food_saturation: 4.0,
            ..base()
        },
    );
    assert!(!player_holds(
        json!({"food": {"level": {"min": 15}}}),
        PlayerFacts {
            food_level: 10,
            ..base()
        }
    ));
}

#[test]
fn the_player_statistics_are_matched_and_a_missing_one_counts_as_zero() {
    let mut stats = PlayerStats::default();
    stats.add(StatKind::Custom, "minecraft:jump", 4);
    let wanted = json!({"stats": [
        {"type": "minecraft:custom", "stat": "minecraft:jump", "value": {"min": 3}}
    ]});
    splits(
        wanted,
        PlayerFacts {
            stats: stats.clone(),
            ..base()
        },
        base(),
    );
    assert!(player_holds(
        json!({"stats": [
            {"type": "minecraft:mined", "stat": "minecraft:stone", "value": {"max": 0}}
        ]}),
        PlayerFacts { stats, ..base() }
    ));
}

#[test]
fn the_player_recipes_must_be_known_or_unknown_as_requested() {
    let known = PlayerFacts {
        recipes: vec!["minecraft:stick"],
        ..base()
    };
    splits(
        json!({"recipes": {"minecraft:stick": true}}),
        known.clone(),
        base(),
    );
    splits(
        json!({"recipes": {"minecraft:stick": false}}),
        base(),
        known,
    );
}

#[test]
fn the_player_input_is_matched_key_by_key() {
    splits(
        json!({"input": {"forward": true, "sneak": false, "jump": false}}),
        PlayerFacts {
            input: InputState {
                forward: true,
                ..InputState::default()
            },
            ..base()
        },
        PlayerFacts {
            input: InputState {
                forward: true,
                shift: true,
                ..InputState::default()
            },
            ..base()
        },
    );
    splits(
        json!({"input": {"sprint": true, "left": true, "right": false, "backward": false}}),
        PlayerFacts {
            input: InputState {
                sprint: true,
                left: true,
                ..InputState::default()
            },
            ..base()
        },
        base(),
    );
}

#[test]
fn looking_at_needs_the_targeted_entity_to_match_the_nested_predicate() {
    let mut fake = player_with(PlayerFacts {
        looking_at: Some(COW),
        ..base()
    });
    fake.facts.insert(
        COW,
        LootEntity {
            id: Some(COW),
            ..LootEntity::of(EntityKind::Cow)
        },
    );
    let wanted =
        |kind: &str| json!({"type_specific/player": {"looking_at": {"entity_type": kind}}});
    assert!(holds(
        wanted("minecraft:cow"),
        &fake,
        ME,
        EntityKind::Player
    ));
    assert!(!holds(
        wanted("minecraft:pig"),
        &fake,
        ME,
        EntityKind::Player
    ));
    let nobody = player_with(base());
    assert!(!holds(
        wanted("minecraft:cow"),
        &nobody,
        ME,
        EntityKind::Player
    ));
}

#[test]
fn a_player_predicate_on_something_that_is_not_a_player_is_false() {
    let mut fake = Fake::default();
    fake.live.insert(COW, LiveEntity::default());
    assert!(!holds(
        json!({"type_specific/player": {"level": {"min": 0}}}),
        &fake,
        COW,
        EntityKind::Cow
    ));
}

fn bolt_with(facts: LightningFacts) -> Fake {
    let mut fake = Fake::default();
    fake.live.insert(
        BOLT,
        LiveEntity {
            lightning: Some(facts),
            ..LiveEntity::default()
        },
    );
    fake.facts.insert(
        COW,
        LootEntity {
            id: Some(COW),
            ..LootEntity::of(EntityKind::Cow)
        },
    );
    fake
}

fn bolt_holds(predicate: Value, fake: &Fake) -> bool {
    holds(
        json!({"type_specific/lightning": predicate}),
        fake,
        BOLT,
        EntityKind::LightningBolt,
    )
}

#[test]
fn a_lightning_bolt_is_matched_on_the_blocks_it_set_on_fire() {
    let fake = bolt_with(LightningFacts {
        blocks_set_on_fire: 2,
        struck: Vec::new(),
    });
    assert!(bolt_holds(json!({"blocks_set_on_fire": {"min": 2}}), &fake));
    assert!(!bolt_holds(
        json!({"blocks_set_on_fire": {"min": 3}}),
        &fake
    ));
}

#[test]
fn a_lightning_bolt_is_matched_on_the_entities_it_struck() {
    let struck = bolt_with(LightningFacts {
        blocks_set_on_fire: 0,
        struck: vec![COW],
    });
    let nothing = bolt_with(LightningFacts::default());
    let wanted = json!({"entity_struck": {"entity_type": "minecraft:cow"}});
    assert!(bolt_holds(wanted.clone(), &struck));
    assert!(!bolt_holds(wanted, &nothing));
    assert!(!bolt_holds(
        json!({"entity_struck": {"entity_type": "minecraft:pig"}}),
        &struck
    ));
    assert!(bolt_holds(json!({}), &nothing));
}

#[test]
fn a_lightning_predicate_on_something_that_is_not_lightning_is_false() {
    let mut fake = Fake::default();
    fake.live.insert(COW, LiveEntity::default());
    assert!(!holds(
        json!({"type_specific/lightning": {}}),
        &fake,
        COW,
        EntityKind::Cow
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

fn verdict(s: &Scene, id: &'static str, predicate: Value, entity: EntityId) -> Option<bool> {
    register(id, predicate);
    s.server.evaluate_predicate(id, Some(entity), ORIGIN)
}

#[test]
fn a_real_player_exposes_gamemode_level_recipes_advancements_and_input() {
    let mut s = scene(&["Alice"]);
    let alice = s.server.player_entity_id(s.players[0].id).expect("entity");
    console(&mut s, "gamemode creative Alice");
    console(&mut s, "xp set Alice 7 levels");
    console(&mut s, "recipe give Alice minecraft:stick");
    console(&mut s, "advancement grant Alice only minecraft:story/root");
    s.server.handle(Inbound::Input {
        player: s.players[0].id,
        input: PlayerInput::Input(InputState {
            forward: true,
            ..InputState::default()
        }),
    });
    s.server.deliver();
    for (id, body, expected) in [
        ("i500p:mode", json!({"gamemode": ["creative"]}), true),
        ("i500p:other_mode", json!({"gamemode": ["survival"]}), false),
        ("i500p:level", json!({"level": {"min": 7, "max": 7}}), true),
        ("i500p:high", json!({"level": {"min": 8}}), false),
        ("i500p:food", json!({"food": {"level": {"min": 20}}}), true),
        (
            "i500p:recipe",
            json!({"recipes": {"minecraft:stick": true}}),
            true,
        ),
        (
            "i500p:no_recipe",
            json!({"recipes": {"minecraft:stick": false}}),
            false,
        ),
        (
            "i500p:advancement",
            json!({"advancements": {"minecraft:story/root": true}}),
            true,
        ),
        (
            "i500p:missing_advancement",
            json!({"advancements": {"minecraft:story/mine_stone": true}}),
            false,
        ),
        ("i500p:forward", json!({"input": {"forward": true}}), true),
        ("i500p:back", json!({"input": {"backward": true}}), false),
        (
            "i500p:nobody",
            json!({"looking_at": {"entity_type": "minecraft:cow"}}),
            false,
        ),
    ] {
        assert_eq!(
            verdict(&s, id, json!({"type_specific/player": body}), alice),
            Some(expected),
            "{id}"
        );
    }
}

#[test]
fn a_real_player_looking_at_a_cow_matches_the_looking_at_predicate() {
    let mut s = scene(&["Alice"]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    let alice = s.server.player_entity_id(s.players[0].id).expect("entity");
    console(&mut s, "tp Alice 0.5 64 0.5 0 13");
    console(&mut s, "summon minecraft:cow 0.5 64 4.5 {NoAI:1b}");
    let body = json!({"type_specific/player": {
        "looking_at": {"entity_type": "minecraft:cow"}
    }});
    assert_eq!(verdict(&s, "i500p:sees_cow", body, alice), Some(true));
    console(&mut s, "tp Alice 0.5 64 0.5 180 13");
    let body = json!({"type_specific/player": {
        "looking_at": {"entity_type": "minecraft:cow"}
    }});
    assert_eq!(verdict(&s, "i500p:back_to_cow", body, alice), Some(false));
}

#[test]
fn a_real_lightning_bolt_has_set_no_block_on_fire_and_struck_nobody_yet() {
    let mut s = scene(&["Alice"]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    console(&mut s, "summon minecraft:lightning_bolt 40.5 64 40.5");
    let bolt = s.server.entities_of(EntityKind::LightningBolt)[0].id;
    for (id, body, expected) in [
        (
            "i500p:no_fire",
            json!({"blocks_set_on_fire": {"max": 0}}),
            true,
        ),
        (
            "i500p:fire",
            json!({"blocks_set_on_fire": {"min": 1}}),
            false,
        ),
        (
            "i500p:struck",
            json!({"entity_struck": {"entity_type": "minecraft:cow"}}),
            false,
        ),
    ] {
        assert_eq!(
            verdict(&s, id, json!({"type_specific/lightning": body}), bolt),
            Some(expected),
            "{id}"
        );
    }
}

#[test]
fn an_unknown_advancement_id_never_matches_whatever_the_wanted_state() {
    let s = scene(&["Alice"]);
    let alice = s.server.player_entity_id(s.players[0].id).expect("entity");
    for (id, wanted) in [("i500p:ghost_true", true), ("i500p:ghost_false", false)] {
        let body = json!({"advancements": {"pack:typo": wanted}});
        assert_eq!(
            verdict(&s, id, json!({"type_specific/player": body}), alice),
            Some(false),
            "{id}"
        );
    }
}

#[test]
fn a_cow_behind_a_wall_is_not_looked_at() {
    let mut s = scene(&["Alice"]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    let alice = s.server.player_entity_id(s.players[0].id).expect("entity");
    console(&mut s, "tp Alice 0.5 64 0.5 0 13");
    console(&mut s, "summon minecraft:cow 0.5 64 4.5 {NoAI:1b}");
    console(&mut s, "fill 0 62 2 1 70 2 minecraft:stone");
    let body = json!({"type_specific/player": {
        "looking_at": {"entity_type": "minecraft:cow"}
    }});
    assert_eq!(verdict(&s, "i500p:walled_cow", body, alice), Some(false));
}

#[test]
fn a_player_in_a_waterlogged_block_is_in_water() {
    let mut s = scene(&["Alice"]);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    let alice = s.server.player_entity_id(s.players[0].id).expect("entity");
    console(
        &mut s,
        "setblock 0 64 0 minecraft:oak_slab[waterlogged=true]",
    );
    console(&mut s, "tp Alice 0.5 64 0.5");
    let body = json!({"flags": {"is_in_water": true}});
    assert_eq!(verdict(&s, "i500p:wet", body, alice), Some(true));
}

#[test]
fn a_live_player_carries_its_player_facts_only_when_asked() {
    let s = scene(&["Alice"]);
    let alice = s.server.player_entity_id(s.players[0].id).expect("entity");
    let live = LootLevel::live(&s.server, alice).expect("live");
    assert!(live.player.is_none());
    assert!(LootLevel::player(&s.server, alice).is_some());
}
