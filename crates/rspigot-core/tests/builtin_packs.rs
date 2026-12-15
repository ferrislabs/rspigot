mod common;

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use common::*;
use rspigot_core::events::{Inbound, PlayerInput};
use rspigot_core::functions::{DataPackLists, enabled_features};
use rspigot_core::ports::{DatapackError, DatapackSource, PackContents};

static SERIAL: Mutex<()> = Mutex::new(());

const TRADES_CHEST: &str = "minecraft:chests/ancient_city";

struct NoPacks;

impl DatapackSource for NoPacks {
    fn read_packs(&self) -> Result<Vec<PackContents>, DatapackError> {
        Ok(Vec::new())
    }
}

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn scene_with(enabled: &[&str]) -> Scene {
    let mut server = configured(|config| {
        config.initial_data_packs = DataPackLists {
            enabled: enabled.iter().map(|id| (*id).to_owned()).collect(),
            disabled: Vec::new(),
        };
    })
    .with_datapacks(Arc::new(NoPacks));
    server.start(Duration::from_secs(10));
    scene_on(server, &["Alice"], Vec::new())
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn as_player(s: &mut Scene, line: &str) -> Vec<String> {
    console(s, "op Alice");
    let alice = s.players[0].clone();
    alice.link.take();
    send_input(&mut s.server, &alice, PlayerInput::Command(line.to_owned()));
    s.tick(1);
    system_texts(&alice)
}

fn rebalanced() -> bool {
    rspigot_data::loot::table(TRADES_CHEST) != rspigot_data::loot::static_table(TRADES_CHEST)
}

#[test]
fn by_default_only_the_vanilla_feature_is_enabled_and_the_data_is_vanilla() {
    let _guard = serial();
    let _s = scene_with(&["vanilla"]);
    assert_eq!(enabled_features(), ["minecraft:vanilla"]);
    assert!(!rebalanced());
}

#[test]
fn trade_rebalance_in_the_initial_packs_enables_its_flag_and_loads_its_data() {
    let _guard = serial();
    let mut s = scene_with(&["vanilla", "trade_rebalance"]);
    assert_eq!(
        enabled_features(),
        ["minecraft:vanilla", "minecraft:trade_rebalance"]
    );
    assert!(rebalanced());
    let listed = as_player(&mut s, "datapack list enabled").join("\n");
    assert!(listed.contains("trade_rebalance"), "{listed}");
}

#[test]
fn trade_rebalance_adds_its_villager_trades() {
    let _guard = serial();
    let _plain = scene_with(&["vanilla"]);
    let before = rspigot_data::trading::trade_count();
    let _rebalanced = scene_with(&["vanilla", "trade_rebalance"]);
    assert!(rspigot_data::trading::trade_count() > before);
}

#[test]
fn unsupported_feature_packs_in_the_initial_packs_are_refused() {
    let _guard = serial();
    let _s = scene_with(&["vanilla", "minecart_improvements", "redstone_experiments"]);
    assert_eq!(enabled_features(), ["minecraft:vanilla"]);
}

#[test]
fn datapack_enable_refuses_a_feature_pack_the_world_lacks_the_flag_for() {
    let _guard = serial();
    let mut s = scene_with(&["vanilla"]);
    let said = as_player(&mut s, "datapack enable trade_rebalance").join("\n");
    assert!(said.contains("minecraft:trade_rebalance"), "{said}");
    assert_eq!(enabled_features(), ["minecraft:vanilla"]);
    assert!(!rebalanced());
}

#[test]
fn datapack_disable_refuses_a_feature_pack_whose_flag_is_enabled() {
    let _guard = serial();
    let mut s = scene_with(&["vanilla", "trade_rebalance"]);
    let said = as_player(&mut s, "datapack disable trade_rebalance").join("\n");
    assert!(said.contains("trade_rebalance"), "{said}");
    assert!(rebalanced());
}

#[test]
fn feature_packs_are_not_listed_as_available_without_their_flag() {
    let _guard = serial();
    let mut s = scene_with(&["vanilla"]);
    let said = as_player(&mut s, "datapack list available").join("\n");
    assert!(!said.contains("trade_rebalance"), "{said}");
}
