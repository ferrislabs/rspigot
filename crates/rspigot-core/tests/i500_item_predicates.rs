use std::num::NonZeroU8;

use rand::SeedableRng;
use rand::rngs::StdRng;
use rspigot_core::loot::{LootContext, condition_holds};
use rspigot_core::pack_data::{DataError, condition};
use rspigot_domain::item::ItemStack;
use rspigot_items::ItemKind;
use rspigot_nbt::{Compound, Tag};
use serde_json::{Value, json};

fn stack(kind: ItemKind, count: u8) -> ItemStack {
    ItemStack::new(kind.id(), NonZeroU8::new(count).unwrap())
}

fn with(mut stack: ItemStack, key: &str, value: impl Into<Tag>) -> ItemStack {
    stack.components.insert(key, value);
    stack
}

fn tool_condition(predicate: Value) -> Result<rspigot_data::loot::Condition, DataError> {
    condition(&json!({"condition": "minecraft:match_tool", "predicate": predicate}))
}

fn holds(predicate: Value, stack: &ItemStack) -> bool {
    let parsed = tool_condition(predicate).unwrap();
    let context = LootContext {
        tool: Some(stack),
        ..LootContext::default()
    };
    condition_holds(&parsed, &context, &mut StdRng::seed_from_u64(1))
}

fn sub(key: &str, body: Value) -> Value {
    json!({"predicates": {key: body}})
}

fn list(items: Vec<Tag>) -> Tag {
    Tag::List(items)
}

fn item_entry(kind: ItemKind, count: i32) -> Compound {
    Compound::new().with(
        "item",
        Compound::new().with("id", kind.name()).with("count", count),
    )
}

#[test]
fn a_count_range_rejects_one_apple_and_accepts_three() {
    let predicate = json!({"items": "minecraft:apple", "count": {"min": 2}});
    assert!(!holds(predicate.clone(), &stack(ItemKind::Apple, 1)));
    assert!(holds(predicate.clone(), &stack(ItemKind::Apple, 3)));
    assert!(!holds(predicate, &stack(ItemKind::Stick, 3)));
}

#[test]
fn an_exact_count_must_match_exactly() {
    let predicate = json!({"count": 2});
    assert!(holds(predicate.clone(), &stack(ItemKind::Apple, 2)));
    assert!(!holds(predicate, &stack(ItemKind::Apple, 3)));
}

#[test]
fn an_exact_damage_component_matches_the_worn_pickaxe_only() {
    let predicate = json!({"components": {"minecraft:damage": 3}});
    let worn = with(stack(ItemKind::IronPickaxe, 1), "minecraft:damage", 3);
    let fresh = with(stack(ItemKind::IronPickaxe, 1), "minecraft:damage", 2);
    assert!(holds(predicate.clone(), &worn));
    assert!(!holds(predicate.clone(), &fresh));
    assert!(!holds(predicate, &stack(ItemKind::IronPickaxe, 1)));
}

#[test]
fn an_exact_component_falls_back_to_the_item_default() {
    let predicate = json!({"components": {"minecraft:max_damage": 250}});
    assert!(holds(predicate.clone(), &stack(ItemKind::IronPickaxe, 1)));
    assert!(!holds(predicate, &stack(ItemKind::Stick, 1)));
}

#[test]
fn an_exact_component_compares_structurally() {
    let predicate = json!({"components": {"minecraft:custom_name": {"text": "x"}}});
    let named = with(stack(ItemKind::Stick, 1), "minecraft:custom_name", "x");
    assert!(holds(predicate.clone(), &named));
    assert!(!holds(predicate, &stack(ItemKind::Stick, 1)));
}

type Body = fn() -> Value;

const COVERED: [(&str, Body); 15] = [
    ("minecraft:attribute_modifiers", || json!({})),
    ("minecraft:bundle_contents", || json!({})),
    ("minecraft:container", || json!({})),
    ("minecraft:custom_data", || json!("{}")),
    ("minecraft:damage", || json!({})),
    ("minecraft:enchantments", || json!([])),
    ("minecraft:firework_explosion", || json!({})),
    ("minecraft:fireworks", || json!({})),
    (
        "minecraft:jukebox_playable",
        || json!({"song": "minecraft:13"}),
    ),
    ("minecraft:potion_contents", || json!({})),
    ("minecraft:stored_enchantments", || json!([])),
    ("minecraft:trim", || json!({})),
    ("minecraft:villager/variant", || json!("minecraft:plains")),
    ("minecraft:writable_book_content", || json!({})),
    ("minecraft:written_book_content", || json!({})),
];

#[test]
fn every_data_component_predicate_type_of_the_registry_parses() {
    let registry =
        rspigot_data::registries::static_entries("minecraft:data_component_predicate_type")
            .unwrap();
    let mut covered: Vec<&str> = COVERED.iter().map(|(key, _)| *key).collect();
    covered.sort_unstable();
    let mut wanted: Vec<&str> = registry.to_vec();
    wanted.sort_unstable();
    assert_eq!(covered, wanted);
    for (key, body) in COVERED {
        let parsed = tool_condition(sub(key, body()));
        assert!(parsed.is_ok(), "{key}: {parsed:?}");
        let bare = key.trim_start_matches("minecraft:");
        let parsed = tool_condition(sub(bare, body()));
        assert!(parsed.is_ok(), "{bare}: {parsed:?}");
    }
}

#[test]
fn an_unknown_data_component_predicate_stays_unsupported() {
    let parsed = tool_condition(sub("minecraft:nope", json!({})));
    assert!(
        matches!(parsed, Err(DataError::Unsupported(_))),
        "{parsed:?}"
    );
    let parsed = tool_condition(json!({"nope": 1}));
    assert!(
        matches!(parsed, Err(DataError::Unsupported(_))),
        "{parsed:?}"
    );
}

#[test]
fn a_damage_predicate_reads_damage_and_remaining_durability() {
    let worn = with(stack(ItemKind::IronPickaxe, 1), "minecraft:damage", 3);
    let key = "minecraft:damage";
    assert!(holds(sub(key, json!({"damage": {"min": 3}})), &worn));
    assert!(!holds(sub(key, json!({"damage": {"min": 4}})), &worn));
    assert!(holds(sub(key, json!({"durability": 247})), &worn));
    assert!(!holds(sub(key, json!({"durability": 250})), &worn));
    assert!(!holds(sub(key, json!({})), &stack(ItemKind::Stick, 1)));
}

#[test]
fn a_custom_data_predicate_matches_partially() {
    let data = Compound::new().with("owner", "steve").with("level", 4);
    let tagged = with(stack(ItemKind::Stick, 1), "minecraft:custom_data", data);
    let key = "minecraft:custom_data";
    assert!(holds(sub(key, json!("{owner:\"steve\"}")), &tagged));
    assert!(!holds(sub(key, json!("{owner:\"alex\"}")), &tagged));
    assert!(!holds(
        sub(key, json!("{owner:\"steve\"}")),
        &stack(ItemKind::Stick, 1)
    ));
}

#[test]
fn a_potion_contents_predicate_checks_the_potion_and_the_effects() {
    let contents = Compound::new().with("potion", "minecraft:poison").with(
        "custom_effects",
        list(vec![Tag::Compound(
            Compound::new()
                .with("id", "minecraft:speed")
                .with("amplifier", 1)
                .with("duration", 100),
        )]),
    );
    let bottle = with(
        stack(ItemKind::Potion, 1),
        "minecraft:potion_contents",
        contents,
    );
    let key = "minecraft:potion_contents";
    assert!(holds(
        sub(key, json!({"potions": "minecraft:poison"})),
        &bottle
    ));
    assert!(!holds(
        sub(key, json!({"potions": "minecraft:water"})),
        &bottle
    ));
    assert!(holds(
        sub(
            key,
            json!({"effects": {"contains": [{"minecraft:speed": {"amplifier": 1}}]}})
        ),
        &bottle
    ));
    assert!(!holds(
        sub(
            key,
            json!({"effects": {"contains": [{"minecraft:speed": {"amplifier": 2}}]}})
        ),
        &bottle
    ));
    assert!(!holds(
        sub(key, json!({"potions": "minecraft:poison"})),
        &stack(ItemKind::Potion, 1)
    ));
}

#[test]
fn a_stored_enchantments_predicate_reads_the_book() {
    let stored = Compound::new().with("minecraft:sharpness", 4);
    let book = with(
        stack(ItemKind::EnchantedBook, 1),
        "minecraft:stored_enchantments",
        stored,
    );
    let key = "minecraft:stored_enchantments";
    let wanted = |level| json!([{"enchantments": "minecraft:sharpness", "levels": {"min": level}}]);
    assert!(holds(sub(key, wanted(3)), &book));
    assert!(!holds(sub(key, wanted(5)), &book));
    assert!(!holds(
        sub(key, wanted(1)),
        &stack(ItemKind::EnchantedBook, 1)
    ));
}

#[test]
fn a_container_predicate_looks_inside_the_items() {
    let held = list(vec![
        Tag::Compound(item_entry(ItemKind::Apple, 3).with("slot", 0)),
        Tag::Compound(item_entry(ItemKind::Stick, 1).with("slot", 1)),
    ]);
    let chest = with(stack(ItemKind::Barrel, 1), "minecraft:container", held);
    let key = "minecraft:container";
    let contains = |item: &str| json!({"items": {"contains": [{"items": item}]}});
    assert!(holds(sub(key, contains("minecraft:apple")), &chest));
    assert!(!holds(sub(key, contains("minecraft:diamond")), &chest));
    assert!(holds(sub(key, json!({"items": {"size": 2}})), &chest));
    assert!(!holds(sub(key, json!({"items": {"size": 3}})), &chest));
    let counted = json!({"items": {"count": [{"test": {"items": "minecraft:apple", "count": {"min": 3}}, "count": 1}]}});
    assert!(holds(sub(key, counted), &chest));
    assert!(!holds(
        sub(key, contains("minecraft:apple")),
        &stack(ItemKind::Barrel, 1)
    ));
}

#[test]
fn a_trim_predicate_reads_material_and_pattern() {
    let trim = Compound::new()
        .with("material", "minecraft:copper")
        .with("pattern", "minecraft:coast");
    let helmet = with(stack(ItemKind::IronHelmet, 1), "minecraft:trim", trim);
    let key = "minecraft:trim";
    assert!(holds(
        sub(key, json!({"material": "minecraft:copper"})),
        &helmet
    ));
    assert!(holds(
        sub(
            key,
            json!({"material": ["minecraft:gold", "minecraft:copper"], "pattern": "minecraft:coast"})
        ),
        &helmet
    ));
    assert!(!holds(
        sub(key, json!({"material": "minecraft:gold"})),
        &helmet
    ));
    assert!(!holds(
        sub(key, json!({"pattern": "minecraft:dune"})),
        &helmet
    ));
    assert!(!holds(
        sub(key, json!({"material": "minecraft:copper"})),
        &stack(ItemKind::IronHelmet, 1)
    ));
}

#[test]
fn a_written_book_predicate_reads_author_generation_and_pages() {
    let content = Compound::new()
        .with("author", "Steve")
        .with("title", Compound::new().with("raw", "Tale"))
        .with("generation", 1)
        .with(
            "pages",
            list(vec![
                Tag::Compound(Compound::new().with("raw", "hello")),
                Tag::String("world".to_owned()),
            ]),
        );
    let book = with(
        stack(ItemKind::WrittenBook, 1),
        "minecraft:written_book_content",
        content,
    );
    let key = "minecraft:written_book_content";
    assert!(holds(
        sub(key, json!({"author": "Steve", "title": "Tale"})),
        &book
    ));
    assert!(!holds(sub(key, json!({"author": "Alex"})), &book));
    assert!(holds(sub(key, json!({"generation": 1})), &book));
    assert!(!holds(sub(key, json!({"generation": 0})), &book));
    assert!(holds(
        sub(key, json!({"pages": {"contains": ["hello"], "size": 2}})),
        &book
    ));
    assert!(!holds(
        sub(key, json!({"pages": {"contains": ["nope"]}})),
        &book
    ));
    assert!(!holds(
        sub(key, json!({"author": "Steve"})),
        &stack(ItemKind::WrittenBook, 1)
    ));
}

#[test]
fn a_writable_book_predicate_reads_the_pages() {
    let content = Compound::new().with(
        "pages",
        list(vec![Tag::Compound(Compound::new().with("raw", "draft"))]),
    );
    let book = with(
        stack(ItemKind::WritableBook, 1),
        "minecraft:writable_book_content",
        content,
    );
    let key = "minecraft:writable_book_content";
    assert!(holds(
        sub(key, json!({"pages": {"contains": ["draft"]}})),
        &book
    ));
    assert!(!holds(
        sub(key, json!({"pages": {"contains": ["other"]}})),
        &book
    ));
}

#[test]
fn a_fireworks_predicate_reads_explosions_and_flight_duration() {
    let explosion = Compound::new()
        .with("shape", "star")
        .with("has_trail", true);
    let rocket = with(
        stack(ItemKind::FireworkRocket, 1),
        "minecraft:fireworks",
        Compound::new()
            .with("flight_duration", 2)
            .with("explosions", list(vec![Tag::Compound(explosion.clone())])),
    );
    let key = "minecraft:fireworks";
    assert!(holds(sub(key, json!({"flight_duration": 2})), &rocket));
    assert!(!holds(sub(key, json!({"flight_duration": 3})), &rocket));
    assert!(holds(
        sub(
            key,
            json!({"explosions": {"contains": [{"shape": "star", "has_trail": true}]}})
        ),
        &rocket
    ));
    assert!(!holds(
        sub(
            key,
            json!({"explosions": {"contains": [{"shape": "burst"}]}})
        ),
        &rocket
    ));
    let star = with(
        stack(ItemKind::FireworkStar, 1),
        "minecraft:firework_explosion",
        explosion,
    );
    assert!(holds(
        sub("minecraft:firework_explosion", json!({"shape": "star"})),
        &star
    ));
    assert!(!holds(
        sub("minecraft:firework_explosion", json!({"shape": "burst"})),
        &star
    ));
}

#[test]
fn an_attribute_modifiers_predicate_reads_the_modifier_list() {
    let modifier = Compound::new()
        .with("type", "minecraft:attack_damage")
        .with("id", "minecraft:base_attack_damage")
        .with("amount", 7.0)
        .with("operation", "add_value")
        .with("slot", "mainhand");
    let sword = with(
        stack(ItemKind::IronSword, 1),
        "minecraft:attribute_modifiers",
        list(vec![Tag::Compound(modifier)]),
    );
    let key = "minecraft:attribute_modifiers";
    let wanted = |amount: f64| {
        json!({"modifiers": {"contains": [{
            "attribute": "minecraft:attack_damage",
            "amount": {"min": amount},
            "operation": "add_value",
            "slot": "mainhand"
        }]}})
    };
    assert!(holds(sub(key, wanted(6.0)), &sword));
    assert!(!holds(sub(key, wanted(8.0)), &sword));
}

#[test]
fn a_jukebox_and_a_villager_variant_predicate_read_their_component() {
    let disc = with(
        stack(ItemKind::MusicDisc13, 1),
        "minecraft:jukebox_playable",
        "minecraft:13",
    );
    let key = "minecraft:jukebox_playable";
    assert!(holds(sub(key, json!({"song": "minecraft:13"})), &disc));
    assert!(!holds(sub(key, json!({"song": "minecraft:cat"})), &disc));
    let token = with(
        stack(ItemKind::Stick, 1),
        "minecraft:villager/variant",
        "minecraft:plains",
    );
    let key = "minecraft:villager/variant";
    assert!(holds(sub(key, json!("minecraft:plains")), &token));
    assert!(!holds(sub(key, json!("minecraft:desert")), &token));
}

#[test]
fn a_predicate_without_the_new_keys_still_matches_by_items() {
    assert!(holds(
        json!({"items": "minecraft:apple"}),
        &stack(ItemKind::Apple, 1)
    ));
}
