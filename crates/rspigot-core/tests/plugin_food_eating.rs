mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData, PluginSettings};
use rspigot_core::events::{ClientEvent, Direction, Hand, PlayerInput};
use rspigot_core::plugins::events::FoodLevelChangePatch;
use rspigot_core::plugins::{
    Answer, EventKind, EventPatch, EventPayload, InventoryOrder, ItemSpec, Order, PlayerOrder,
    PlayerState, Question,
};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, Rotation, Vec3};

const CAKE: BlockPos = BlockPos::new(9, 64, 8);

struct Meadow;

impl ChunkGenerator for Meadow {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let biome = rspigot_data::registries::biome_id("minecraft:plains").unwrap();
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(biome));
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..=63 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z),
                        BlockKind::Stone.default_state(),
                    );
                }
            }
        }
        if CAKE.chunk() == pos {
            chunk.set_block(CAKE, BlockKind::Cake.default_state());
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(8.5, 64.0, 9.5)
    }
}

fn meadow() -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        plugins: PluginSettings {
            decision_ticks: 1_000,
            ..PluginSettings::default()
        },
        ..GameConfig::default()
    };
    let data = LevelData {
        spawn_mobs: false,
        day_time: 18_000,
        daylight_cycle: false,
        ..LevelData::default()
    };
    let mut server = Server::new(
        config,
        data,
        Arc::new(NoStore),
        Arc::new(Meadow),
        StatusBoard::new(20),
    )
    .with_rng_seed(7);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(
        server,
        &["Alice"],
        vec![deciding(1, EventKind::FoodLevelChange)],
    );
    s.tick(30);
    s.players[0].link.take();
    s
}

fn state(s: &mut Scene) -> PlayerState {
    let Answer::Player(state) = s.ask(Question::Player(s.players[0].id)) else {
        panic!("expected Alice");
    };
    state
}

fn hungry(s: &mut Scene) {
    let alice = s.players[0].clone();
    s.act(to(&alice, PlayerOrder::SetFoodLevel(10)));
    s.act(to(&alice, PlayerOrder::SetSaturation(0.0)));
}

fn hold_bread(s: &mut Scene) {
    let alice = s.players[0].clone();
    s.act(Order::Inventory {
        player: alice.id,
        order: InventoryOrder::Set {
            slot: 0,
            item: Some(ItemSpec::of("minecraft:bread", 1)),
        },
    });
}

fn start_eating(s: &mut Scene) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: Rotation::new(0.0, 0.0),
        },
    );
    s.tick(40);
}

fn eating_asks(s: &Scene) -> Vec<rspigot_core::plugins::events::FoodLevelChange> {
    asked_for(&s.plugin, EventKind::FoodLevelChange)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::FoodLevelChange(change) => Some(change),
            _ => None,
        })
        .filter(|change| change.item.is_some())
        .collect()
}

fn bread_meal() -> Scene {
    let mut s = meadow();
    hungry(&mut s);
    hold_bread(&mut s);
    start_eating(&mut s);
    s
}

fn health_events(s: &Scene) -> usize {
    s.players[0]
        .link
        .take()
        .iter()
        .filter(|event| matches!(event, ClientEvent::Health { .. }))
        .count()
}

#[test]
fn eating_bread_asks_the_raised_level_with_the_item_and_applies_it_with_saturation() {
    let mut s = bread_meal();
    let asks = eating_asks(&s);
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].food_level, 15);
    assert_eq!(asks[0].item.as_ref().unwrap().key, "minecraft:bread");
    assert_eq!(asks[0].item.as_ref().unwrap().count, 1);
    let asked = asked_for(&s.plugin, EventKind::FoodLevelChange)
        .into_iter()
        .find(
            |event| matches!(&event.payload, EventPayload::FoodLevelChange(c) if c.item.is_some()),
        )
        .unwrap();
    rule_on(&mut s.server, 1, asked.id, false, None);
    let after = state(&mut s);
    assert_eq!(after.food, 15);
    assert_eq!(after.saturation, 6.0);
}

#[test]
fn a_patched_food_level_is_what_eating_sets() {
    let mut s = bread_meal();
    let asked = asked_for(&s.plugin, EventKind::FoodLevelChange)
        .into_iter()
        .find(
            |event| matches!(&event.payload, EventPayload::FoodLevelChange(c) if c.item.is_some()),
        )
        .unwrap();
    rule_on(
        &mut s.server,
        1,
        asked.id,
        false,
        Some(EventPatch::FoodLevelChange(FoodLevelChangePatch {
            food_level: Some(12),
        })),
    );
    assert_eq!(state(&mut s).food, 12);
}

#[test]
fn a_cancelled_meal_keeps_the_food_level_and_resends_the_health() {
    let mut s = bread_meal();
    let asked = asked_for(&s.plugin, EventKind::FoodLevelChange)
        .into_iter()
        .find(
            |event| matches!(&event.payload, EventPayload::FoodLevelChange(c) if c.item.is_some()),
        )
        .unwrap();
    s.players[0].link.take();
    rule_on(&mut s.server, 1, asked.id, true, None);
    assert_eq!(state(&mut s).food, 10);
    assert!(health_events(&s) >= 1);
}

#[test]
fn a_cancelled_cake_slice_keeps_the_food_level_but_the_bite_is_eaten() {
    let mut s = meadow();
    hungry(&mut s);
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos: CAKE,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 1.0, 0.5),
            inside_block: false,
            sequence: 1,
        },
    );
    let asked = asked_for(&s.plugin, EventKind::FoodLevelChange)
        .into_iter()
        .find(|event| matches!(&event.payload, EventPayload::FoodLevelChange(c) if c.item.is_none() && c.food_level == 12))
        .expect("a cake food level change");
    s.players[0].link.take();
    rule_on(&mut s.server, 1, asked.id, true, None);
    assert_eq!(state(&mut s).food, 10);
    assert_eq!(
        s.server
            .block_state_at(CAKE)
            .and_then(|state| state.property("bites").map(str::to_owned))
            .as_deref(),
        Some("1")
    );
    assert!(health_events(&s) >= 1);
}
