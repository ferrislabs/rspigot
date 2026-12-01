mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use common::*;
use rspigot_core::config::RuleValue;
use rspigot_core::plugins::{
    ActionErrorKind, Answer, FromPlugin, GameRule, Order, Question, ToPlugin, WorldOrder,
};

fn next_request() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(70_000);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn set(s: &mut Scene, rule: GameRule, value: RuleValue) -> Answer {
    let request = next_request();
    common::order(
        &mut s.server,
        1,
        FromPlugin::Action {
            request,
            order: Order::World(WorldOrder::SetGameRule(rule, value)),
        },
    );
    s.plugin
        .received()
        .into_iter()
        .find_map(|message| match message {
            ToPlugin::Answer {
                request: answered,
                answer,
            } if answered == request => Some(answer),
            _ => None,
        })
        .expect("the server answers the action")
}

fn rules(s: &mut Scene) -> Vec<(GameRule, RuleValue)> {
    let Answer::World(state) = s.ask(Question::World) else {
        panic!("expected the world");
    };
    state.rules
}

fn refused(answer: Answer) {
    match answer {
        Answer::Failed(error) => assert_eq!(error.kind, ActionErrorKind::InvalidArgument),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_plugin_sets_a_numeric_and_a_flag_rule_and_reads_all_59() {
    let mut s = scene(&["Alice"]);
    assert_eq!(
        set(&mut s, GameRule::RandomTickSpeed, RuleValue::Number(10)),
        Answer::Done
    );
    assert_eq!(
        set(&mut s, GameRule::SpawnPhantoms, RuleValue::Flag(false)),
        Answer::Done
    );
    let rules_now = s.server.game_rules();
    assert_eq!(rules_now.random_tick_speed, 10);
    assert!(!rules_now.spawn_phantoms);
    let listed = rules(&mut s);
    assert_eq!(listed.len(), 59);
    assert!(listed.contains(&(GameRule::RandomTickSpeed, RuleValue::Number(10))));
    assert!(listed.contains(&(GameRule::SpawnPhantoms, RuleValue::Flag(false))));
}

#[test]
fn every_rule_key_is_a_distinct_vanilla_key() {
    let mut keys: Vec<_> = GameRule::ALL.iter().map(|rule| rule.key()).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), 59);
    assert_eq!(GameRule::DaylightCycle.key(), "advance_time");
    assert_eq!(
        GameRule::NaturalRegeneration.key(),
        "natural_health_regeneration"
    );
}

#[test]
fn a_flag_rule_given_a_number_is_refused_and_unchanged() {
    let mut s = scene(&["Alice"]);
    let before = rules(&mut s);
    refused(set(&mut s, GameRule::SpawnPhantoms, RuleValue::Number(3)));
    assert_eq!(rules(&mut s), before);
}

#[test]
fn a_number_rule_given_a_flag_is_refused_and_unchanged() {
    let mut s = scene(&["Alice"]);
    let before = rules(&mut s);
    refused(set(
        &mut s,
        GameRule::RandomTickSpeed,
        RuleValue::Flag(true),
    ));
    assert_eq!(rules(&mut s), before);
}

#[test]
fn a_number_out_of_bounds_is_refused_and_unchanged() {
    let mut s = scene(&["Alice"]);
    let before = s.server.game_rules().max_minecart_speed;
    refused(set(
        &mut s,
        GameRule::MaxMinecartSpeed,
        RuleValue::Number(5000),
    ));
    assert_eq!(s.server.game_rules().max_minecart_speed, before);
}

#[test]
fn the_old_flag_rules_still_work_through_the_same_path() {
    let mut s = scene(&["Alice"]);
    assert_eq!(
        set(&mut s, GameRule::KeepInventory, RuleValue::Flag(true)),
        Answer::Done
    );
    assert!(s.server.game_rules().keep_inventory);
    assert_eq!(
        set(&mut s, GameRule::SpawnMobs, RuleValue::Flag(false)),
        Answer::Done
    );
    assert!(rules(&mut s).contains(&(GameRule::SpawnMobs, RuleValue::Flag(false))));
}
