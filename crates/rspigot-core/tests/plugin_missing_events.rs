mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{DigAction, Direction, Hand, Inbound, PlayerInput};
use rspigot_core::plugins::events::{Action, CreatureSpawnReason, EntityTransformReason, Face};
use rspigot_core::plugins::{
    Answer, EventKind, EventPayload, HandlerSpec, InventoryOrder, ItemSpec, Order, Question,
};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, EntityId, Rotation, Vec3};
use rspigot_entities::EntityKind as Kind;

const FEET: i32 = 36;
const DECISION_TICKS: u64 = 1_000;
const SEED: u64 = 7;
const ORIGIN: BlockPos = BlockPos::new(0, 63, 0);
const AIM: Rotation = Rotation::new(0.0, 0.0);
const TARGET: BlockPos = BlockPos::new(0, 65, 6);
const BEDS: [i32; 3] = [14, 6, 3];

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn world(handlers: Vec<HandlerSpec>, speed: i32, day_time: i64) -> Scene {
    let server = configured_level(
        |config| {
            config.rules.random_tick_speed = speed;
            config.plugins.decision_ticks = DECISION_TICKS;
        },
        |level| {
            level.day_time = day_time;
            level.daylight_cycle = false;
        },
    );
    let mut s = scene_on(server.with_rng_seed(SEED), &["Alice"], handlers);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s
}

fn block_kind(s: &mut Scene, pos: BlockPos) -> String {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state.kind,
        other => panic!("expected a block, got {other:?}"),
    }
}

fn property(s: &mut Scene, pos: BlockPos, name: &str) -> String {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state
            .properties
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_default(),
        other => panic!("expected a block, got {other:?}"),
    }
}

fn walk(s: &mut Scene, position: Vec3, on_ground: bool) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Move {
            position: Some(position),
            rotation: None,
            on_ground,
        },
    );
}

fn land_on(s: &mut Scene, top: f64) {
    for rise in [65.0, 66.0, 67.0, 68.0] {
        walk(s, Vec3::new(0.5, rise, 0.5), false);
    }
    s.tick(1);
    let mut y = 68.0;
    while y - 1.0 > top {
        y -= 1.0;
        walk(s, Vec3::new(0.5, y, 0.5), false);
    }
    walk(s, Vec3::new(0.5, top, 0.5), true);
    s.tick(2);
}

fn summon(s: &mut Scene, kind: Kind, at: &str, nbt: &str) -> EntityId {
    let known: Vec<EntityId> = s
        .server
        .entities_of(kind)
        .into_iter()
        .map(|entity| entity.id)
        .collect();
    console(s, &format!("summon {} {at} {nbt}", kind.name()));
    s.server
        .entities_of(kind)
        .into_iter()
        .map(|entity| entity.id)
        .find(|id| !known.contains(id))
        .expect("a new entity")
}

fn interact(s: &mut Scene, target: EntityId) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Interact {
            target,
            hand: Hand::Main,
            sneaking: false,
            location: Vec3::new(0.0, 0.5, 0.0),
        },
    );
}

fn count_of(s: &mut Scene, key: &str) -> i32 {
    let alice = s.players[0].clone();
    let Answer::Inventory(state) = s.ask(Question::Inventory(alice.id)) else {
        panic!("an inventory");
    };
    state
        .slots
        .into_iter()
        .flatten()
        .filter(|item| item.key == key)
        .map(|item| item.count)
        .sum()
}

fn give_worn(s: &mut Scene, item: &str, enchantments: &[(&str, i32)]) {
    let player = s.players[0].id;
    let mut spec = ItemSpec::of(item, 1);
    spec.enchantments = enchantments
        .iter()
        .map(|(name, level)| ((*name).to_owned(), *level))
        .collect();
    s.act(Order::Inventory {
        player,
        order: InventoryOrder::Set {
            slot: FEET,
            item: Some(spec),
        },
    });
}

fn walk_to(s: &mut Scene, position: Vec3) {
    walk(s, position, true);
    s.tick(1);
}

#[test]
fn a_player_landing_on_farmland_fires_a_physical_interact() {
    let mut s = world(vec![observe(1, EventKind::PlayerInteract)], 0, 6_000);
    console(&mut s, "setblock 0 63 0 minecraft:farmland[moisture=7]");
    land_on(&mut s, 64.0);
    let heard = settled_for(&s.plugin, EventKind::PlayerInteract);
    let EventPayload::PlayerInteract(event) = &heard.first().expect("an interact").payload else {
        panic!("an interact event");
    };
    assert_eq!(event.action, Action::Physical);
    assert_eq!(event.clicked_block, Some(ORIGIN));
    assert_eq!(event.block_face, Face::Itself);
    assert!(!event.has_item);
    assert_eq!(block_kind(&mut s, ORIGIN), "minecraft:dirt");
}

#[test]
fn a_denied_physical_interact_keeps_the_farmland() {
    let mut s = world(vec![deciding(1, EventKind::PlayerInteract)], 0, 6_000);
    console(&mut s, "setblock 0 63 0 minecraft:farmland[moisture=7]");
    land_on(&mut s, 64.0);
    let asked = last_asked(&s.plugin, EventKind::PlayerInteract);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    assert_eq!(block_kind(&mut s, ORIGIN), "minecraft:farmland");
}

#[test]
fn a_player_trampling_farmland_asks_an_entity_change_block_for_dirt() {
    let mut s = world(vec![observe(1, EventKind::EntityChangeBlock)], 0, 6_000);
    console(&mut s, "setblock 0 63 0 minecraft:farmland[moisture=7]");
    land_on(&mut s, 64.0);
    let heard = settled_for(&s.plugin, EventKind::EntityChangeBlock);
    let EventPayload::EntityChangeBlock(event) = &heard.first().expect("a change").payload else {
        panic!("an entity change block");
    };
    assert_eq!(event.block, ORIGIN);
    assert_eq!(event.entity_type, "minecraft:player");
    assert_eq!(event.to, "minecraft:dirt");
}

const ORE: BlockPos = BlockPos::new(1, 63, 0);

fn step_onto_ore(handlers: Vec<HandlerSpec>) -> Scene {
    let mut s = world(handlers, 0, 6_000);
    console(&mut s, "setblock 1 63 0 minecraft:redstone_ore[lit=false]");
    walk_to(&mut s, Vec3::new(1.5, 64.0, 0.5));
    s.tick(2);
    s
}

#[test]
fn a_player_stepping_on_redstone_ore_fires_a_physical_interact_then_lights_it() {
    let mut s = step_onto_ore(vec![
        observe(1, EventKind::PlayerInteract),
        observe(2, EventKind::EntityChangeBlock),
    ]);
    let heard = settled_for(&s.plugin, EventKind::PlayerInteract);
    let EventPayload::PlayerInteract(event) = &heard.first().expect("an interact").payload else {
        panic!("an interact event");
    };
    assert_eq!(event.action, Action::Physical);
    assert_eq!(event.clicked_block, Some(ORE));
    let changes = settled_for(&s.plugin, EventKind::EntityChangeBlock);
    let EventPayload::EntityChangeBlock(change) = &changes.first().expect("a change").payload
    else {
        panic!("an entity change block");
    };
    assert_eq!(change.block, ORE);
    assert_eq!(change.entity_type, "minecraft:player");
    assert_eq!(change.to, "minecraft:redstone_ore");
    assert_eq!(property(&mut s, ORE, "lit"), "true");
}

#[test]
fn a_denied_physical_interact_keeps_the_redstone_ore_dark() {
    let mut s = step_onto_ore(vec![deciding(1, EventKind::PlayerInteract)]);
    let asked = last_asked(&s.plugin, EventKind::PlayerInteract);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    assert_eq!(property(&mut s, ORE, "lit"), "false");
}

#[test]
fn a_cancelled_entity_change_block_keeps_the_redstone_ore_dark() {
    let mut s = step_onto_ore(vec![deciding(1, EventKind::EntityChangeBlock)]);
    let asked = last_asked(&s.plugin, EventKind::EntityChangeBlock);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    assert_eq!(property(&mut s, ORE, "lit"), "false");
}

const EGG_TOP: f64 = 63.4375;

fn land_until(s: &mut Scene, mut done: impl FnMut(&Scene) -> bool) {
    for _ in 0..80 {
        land_on(s, EGG_TOP);
        if done(s) {
            return;
        }
    }
    panic!("the egg event never came");
}

#[test]
fn a_player_landing_on_a_turtle_egg_fires_a_physical_interact() {
    let mut s = world(vec![observe(1, EventKind::PlayerInteract)], 0, 6_000);
    console(
        &mut s,
        "setblock 0 63 0 minecraft:turtle_egg[hatch=0,eggs=1]",
    );
    land_until(&mut s, |s| {
        !settled_for(&s.plugin, EventKind::PlayerInteract).is_empty()
    });
    let heard = settled_for(&s.plugin, EventKind::PlayerInteract);
    let EventPayload::PlayerInteract(event) = &heard[0].payload else {
        panic!("an interact event");
    };
    assert_eq!(event.action, Action::Physical);
    assert_eq!(event.clicked_block, Some(ORIGIN));
}

#[test]
fn a_denied_physical_interact_spares_the_turtle_egg() {
    let mut s = world(vec![deciding(1, EventKind::PlayerInteract)], 0, 6_000);
    console(
        &mut s,
        "setblock 0 63 0 minecraft:turtle_egg[hatch=0,eggs=1]",
    );
    land_until(&mut s, |s| {
        !asked_for(&s.plugin, EventKind::PlayerInteract).is_empty()
    });
    let asked = last_asked(&s.plugin, EventKind::PlayerInteract);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    assert_eq!(block_kind(&mut s, ORIGIN), "minecraft:turtle_egg");
}

const COOL: i32 = 4096;
const SPOT: BlockPos = BlockPos::new(8, 64, 10);

fn fade_world(kind: EventKind, decide: bool) -> Scene {
    let handler = if decide {
        deciding(1, kind)
    } else {
        observe(1, kind)
    };
    world(vec![handler], COOL, 18_000)
}

fn tick_until_asked(s: &mut Scene, kind: EventKind) {
    for _ in 0..400 {
        if !asked_for(&s.plugin, kind).is_empty() {
            return;
        }
        s.tick(1);
    }
    panic!("{kind:?} was never asked");
}

fn tick_until_settled(s: &mut Scene, kind: EventKind) {
    for _ in 0..400 {
        if !settled_for(&s.plugin, kind).is_empty() {
            return;
        }
        s.tick(1);
    }
    panic!("{kind:?} never settled");
}

#[test]
fn a_dying_coral_fires_a_block_fade_with_the_dead_coral() {
    let mut s = fade_world(EventKind::BlockFade, false);
    console(
        &mut s,
        "setblock 8 64 10 minecraft:tube_coral[waterlogged=false]",
    );
    tick_until_settled(&mut s, EventKind::BlockFade);
    let heard = settled_for(&s.plugin, EventKind::BlockFade);
    let EventPayload::BlockFade(event) = &heard[0].payload else {
        panic!("a fade");
    };
    assert_eq!(event.block, SPOT);
    assert_eq!(event.new_state.state.kind, "minecraft:dead_tube_coral");
    s.tick(2);
    assert_eq!(block_kind(&mut s, SPOT), "minecraft:dead_tube_coral");
}

#[test]
fn a_cancelled_block_fade_keeps_the_coral_alive() {
    let mut s = fade_world(EventKind::BlockFade, true);
    console(
        &mut s,
        "setblock 8 64 10 minecraft:tube_coral[waterlogged=false]",
    );
    tick_until_asked(&mut s, EventKind::BlockFade);
    let asked = last_asked(&s.plugin, EventKind::BlockFade);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    assert_eq!(block_kind(&mut s, SPOT), "minecraft:tube_coral");
}

#[test]
fn a_redstone_ore_going_dark_fires_a_block_fade() {
    let mut s = fade_world(EventKind::BlockFade, false);
    console(&mut s, "setblock 8 64 10 minecraft:redstone_ore[lit=true]");
    tick_until_settled(&mut s, EventKind::BlockFade);
    let heard = settled_for(&s.plugin, EventKind::BlockFade);
    let EventPayload::BlockFade(event) = &heard[0].payload else {
        panic!("a fade");
    };
    assert_eq!(event.block, SPOT);
    assert_eq!(event.new_state.state.kind, "minecraft:redstone_ore");
    assert!(
        event
            .new_state
            .state
            .properties
            .contains(&("lit".to_owned(), "false".to_owned()))
    );
    s.tick(2);
    assert_eq!(property(&mut s, SPOT, "lit"), "false");
}

#[test]
fn a_cancelled_block_fade_keeps_the_redstone_ore_lit() {
    let mut s = fade_world(EventKind::BlockFade, true);
    console(&mut s, "setblock 8 64 10 minecraft:redstone_ore[lit=true]");
    tick_until_asked(&mut s, EventKind::BlockFade);
    let asked = last_asked(&s.plugin, EventKind::BlockFade);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    assert_eq!(property(&mut s, SPOT, "lit"), "true");
}

const NEST: BlockPos = BlockPos::new(4, 64, 4);

fn hatching(decide: bool) -> Scene {
    let handler = if decide {
        deciding(1, EventKind::BlockFade)
    } else {
        observe(1, EventKind::BlockFade)
    };
    let mut s = world(vec![handler], 20, 21_500);
    console(&mut s, "setblock 4 63 4 minecraft:sand");
    console(
        &mut s,
        "setblock 4 64 4 minecraft:turtle_egg[hatch=2,eggs=1]",
    );
    s
}

#[test]
fn a_hatching_turtle_egg_fires_a_block_fade_to_air() {
    let mut s = hatching(false);
    tick_until_settled(&mut s, EventKind::BlockFade);
    let heard = settled_for(&s.plugin, EventKind::BlockFade);
    let EventPayload::BlockFade(event) = &heard[0].payload else {
        panic!("a fade");
    };
    assert_eq!(event.block, NEST);
    assert_eq!(event.new_state.state.kind, "minecraft:air");
    s.tick(2);
    assert_eq!(block_kind(&mut s, NEST), "minecraft:air");
    assert_eq!(s.server.entities_of(Kind::Turtle).len(), 1);
}

#[test]
fn a_cancelled_block_fade_keeps_the_turtle_egg_and_hatches_nothing() {
    let mut s = hatching(true);
    tick_until_asked(&mut s, EventKind::BlockFade);
    let asked = last_asked(&s.plugin, EventKind::BlockFade);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    assert_eq!(block_kind(&mut s, NEST), "minecraft:turtle_egg");
    assert!(s.server.entities_of(Kind::Turtle).is_empty());
}

const LAVA: BlockPos = BlockPos::new(5, 64, 5);

fn lava_by_water(decide: bool) -> Scene {
    let handler = if decide {
        deciding(1, EventKind::BlockForm)
    } else {
        observe(1, EventKind::BlockForm)
    };
    let mut s = world(vec![handler], 0, 6_000);
    console(&mut s, "setblock 5 64 5 minecraft:lava");
    s.tick(40);
    console(&mut s, "setblock 5 65 5 minecraft:water");
    s
}

#[test]
fn lava_meeting_water_fires_a_block_form_with_obsidian() {
    let mut s = lava_by_water(false);
    tick_until_settled(&mut s, EventKind::BlockForm);
    let heard = settled_for(&s.plugin, EventKind::BlockForm);
    let EventPayload::BlockForm(event) = &heard[0].payload else {
        panic!("a form");
    };
    assert_eq!(event.block, LAVA);
    assert_eq!(event.new_state.state.kind, "minecraft:obsidian");
    s.tick(2);
    assert_eq!(block_kind(&mut s, LAVA), "minecraft:obsidian");
}

#[test]
fn a_cancelled_block_form_keeps_the_lava() {
    let mut s = lava_by_water(true);
    tick_until_asked(&mut s, EventKind::BlockForm);
    let asked = last_asked(&s.plugin, EventKind::BlockForm);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(4);
    assert_eq!(block_kind(&mut s, LAVA), "minecraft:lava");
}

fn frost_world(decide: bool) -> Scene {
    let handler = if decide {
        deciding(1, EventKind::EntityBlockForm)
    } else {
        observe(1, EventKind::EntityBlockForm)
    };
    let mut s = world(vec![handler], 0, 6_000);
    for x in -3..=4 {
        for z in -3..=4 {
            console(&mut s, &format!("setblock {x} 63 {z} minecraft:water"));
        }
    }
    give_worn(
        &mut s,
        "minecraft:diamond_boots",
        &[("minecraft:frost_walker", 1)],
    );
    s.tick(2);
    s
}

#[test]
fn frost_walker_ice_asks_an_entity_block_form_for_the_wearer() {
    let mut s = frost_world(false);
    walk_to(&mut s, Vec3::new(1.5, 64.0, 0.5));
    let heard = settled_for(&s.plugin, EventKind::EntityBlockForm);
    let EventPayload::EntityBlockForm(event) = &heard.first().expect("a form").payload else {
        panic!("an entity block form");
    };
    assert_eq!(event.entity.kind, "minecraft:player");
    assert_eq!(event.new_state.state.kind, "minecraft:frosted_ice");
    let formed = event.block;
    assert_eq!(block_kind(&mut s, formed), "minecraft:frosted_ice");
}

#[test]
fn a_cancelled_entity_block_form_leaves_the_water_under_the_wearer() {
    let mut s = frost_world(true);
    walk_to(&mut s, Vec3::new(1.5, 64.0, 0.5));
    let asked = last_asked(&s.plugin, EventKind::EntityBlockForm);
    let EventPayload::EntityBlockForm(event) = &asked.payload else {
        panic!("an entity block form");
    };
    let refused = event.block;
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    assert_eq!(block_kind(&mut s, refused), "minecraft:water");
}

fn shoot_at(block: &str, handlers: Vec<HandlerSpec>) -> Scene {
    let mut s = world(handlers, 0, 6_000);
    console(&mut s, "gamerule projectiles_can_break_blocks true");
    console(&mut s, "setblock 0 64 6 minecraft:end_stone");
    console(&mut s, &format!("setblock 0 65 6 minecraft:{block}"));
    let alice = s.players[0].clone();
    console(&mut s, "give Alice minecraft:bow");
    console(&mut s, "give Alice minecraft:arrow 2");
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: AIM,
        },
    );
    s.tick(25);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Dig {
            action: DigAction::ReleaseUseItem,
            pos: BlockPos::new(0, 0, 0),
            face: Direction::Down,
            sequence: 0,
        },
    );
    s
}

#[test]
fn an_arrow_breaking_a_decorated_pot_asks_an_entity_change_block_to_air() {
    let mut s = shoot_at(
        "decorated_pot",
        vec![observe(1, EventKind::EntityChangeBlock)],
    );
    tick_until_settled(&mut s, EventKind::EntityChangeBlock);
    let heard = settled_for(&s.plugin, EventKind::EntityChangeBlock);
    let EventPayload::EntityChangeBlock(event) = &heard[0].payload else {
        panic!("an entity change block");
    };
    assert_eq!(event.block, TARGET);
    assert_eq!(event.entity_type, "minecraft:arrow");
    assert_eq!(event.to, "minecraft:air");
    s.tick(2);
    assert_ne!(block_kind(&mut s, TARGET), "minecraft:decorated_pot");
}

#[test]
fn a_cancelled_entity_change_block_spares_the_decorated_pot() {
    let mut s = shoot_at(
        "decorated_pot",
        vec![deciding(1, EventKind::EntityChangeBlock)],
    );
    tick_until_asked(&mut s, EventKind::EntityChangeBlock);
    let asked = last_asked(&s.plugin, EventKind::EntityChangeBlock);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(4);
    assert_eq!(block_kind(&mut s, TARGET), "minecraft:decorated_pot");
    assert_eq!(property(&mut s, TARGET, "cracked"), "false");
}

fn throw_trident(block: &str, handlers: Vec<HandlerSpec>) -> Scene {
    let mut s = world(handlers, 0, 6_000);
    console(&mut s, "gamerule projectiles_can_break_blocks true");
    console(&mut s, "setblock 0 64 6 minecraft:end_stone");
    console(
        &mut s,
        &format!("setblock 0 65 6 minecraft:{block}[vertical_direction=up,thickness=base]"),
    );
    let alice = s.players[0].clone();
    console(&mut s, "give Alice minecraft:trident");
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: AIM,
        },
    );
    s.tick(25);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Dig {
            action: DigAction::ReleaseUseItem,
            pos: BlockPos::new(0, 0, 0),
            face: Direction::Down,
            sequence: 0,
        },
    );
    s
}

#[test]
fn a_trident_breaking_a_dripstone_asks_an_entity_change_block_to_air() {
    let mut s = throw_trident(
        "pointed_dripstone",
        vec![observe(1, EventKind::EntityChangeBlock)],
    );
    tick_until_settled(&mut s, EventKind::EntityChangeBlock);
    let heard = settled_for(&s.plugin, EventKind::EntityChangeBlock);
    let EventPayload::EntityChangeBlock(event) = &heard[0].payload else {
        panic!("an entity change block");
    };
    assert_eq!(event.block, TARGET);
    assert_eq!(event.entity_type, "minecraft:trident");
    assert_eq!(event.to, "minecraft:air");
}

#[test]
fn a_cancelled_entity_change_block_spares_the_dripstone() {
    let mut s = throw_trident(
        "pointed_dripstone",
        vec![deciding(1, EventKind::EntityChangeBlock)],
    );
    tick_until_asked(&mut s, EventKind::EntityChangeBlock);
    let asked = last_asked(&s.plugin, EventKind::EntityChangeBlock);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(4);
    assert_eq!(block_kind(&mut s, TARGET), "minecraft:pointed_dripstone");
}

fn milking(kind: Kind, decide: bool) -> (Scene, EntityId) {
    let handler = if decide {
        deciding(1, EventKind::PlayerBucketFill)
    } else {
        observe(1, EventKind::PlayerBucketFill)
    };
    let mut s = world(vec![handler], 0, 6_000);
    let animal = summon(&mut s, kind, "1.5 64 0.5", "{NoAI:1b}");
    console(&mut s, "give Alice minecraft:bucket 1");
    (s, animal)
}

fn milk_is_asked_with_the_cow_block(kind: Kind) {
    let (mut s, animal) = milking(kind, false);
    interact(&mut s, animal);
    s.tick(2);
    let heard = settled_for(&s.plugin, EventKind::PlayerBucketFill);
    let EventPayload::PlayerBucketFill(event) = &heard.first().expect("a fill").payload else {
        panic!("a bucket fill");
    };
    assert_eq!(event.block, BlockPos::new(1, 64, 0));
    assert_eq!(event.block_clicked, event.block);
    assert_eq!(event.block_face, Face::Itself);
    assert_eq!(event.bucket, "minecraft:bucket");
    assert_eq!(
        event.item_stack.as_ref().map(|spec| spec.key.as_str()),
        Some("minecraft:milk_bucket")
    );
    assert_eq!(count_of(&mut s, "minecraft:milk_bucket"), 1);
}

fn cancelled_milking(kind: Kind) {
    let (mut s, animal) = milking(kind, true);
    interact(&mut s, animal);
    s.tick(2);
    let asked = last_asked(&s.plugin, EventKind::PlayerBucketFill);
    rule_on(&mut s.server, 1, asked.id, true, None);
    s.tick(2);
    assert_eq!(count_of(&mut s, "minecraft:milk_bucket"), 0);
    assert_eq!(count_of(&mut s, "minecraft:bucket"), 1);
}

#[test]
fn milking_a_cow_fires_a_bucket_fill() {
    milk_is_asked_with_the_cow_block(Kind::Cow);
}

#[test]
fn milking_a_goat_fires_a_bucket_fill() {
    milk_is_asked_with_the_cow_block(Kind::Goat);
}

#[test]
fn milking_a_mooshroom_fires_a_bucket_fill() {
    milk_is_asked_with_the_cow_block(Kind::Mooshroom);
}

#[test]
fn a_cancelled_bucket_fill_leaves_the_empty_bucket_on_a_cow() {
    cancelled_milking(Kind::Cow);
}

#[test]
fn a_cancelled_bucket_fill_leaves_the_empty_bucket_on_a_goat() {
    cancelled_milking(Kind::Goat);
}

#[test]
fn a_cancelled_bucket_fill_leaves_the_empty_bucket_on_a_mooshroom() {
    cancelled_milking(Kind::Mooshroom);
}

struct Village;

impl ChunkGenerator for Village {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let biome = rspigot_data::registries::biome_id("minecraft:plains").unwrap();
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(biome));
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..=63 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z),
                        BlockStateId(1),
                    );
                }
            }
        }
        if pos == ChunkPos::new(0, 0) {
            let bed = BlockKind::RedBed.default_state();
            let head = bed.with_property("part", "head").unwrap();
            let foot = bed.with_property("part", "foot").unwrap();
            for z in BEDS {
                chunk.set_block(
                    BlockPos::new(12, 64, z),
                    head.with_property("facing", "east").unwrap(),
                );
                chunk.set_block(
                    BlockPos::new(11, 64, z),
                    foot.with_property("facing", "east").unwrap(),
                );
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(0.5, 64.0, 0.5)
    }
}

fn village(handlers: Vec<HandlerSpec>) -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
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
        Arc::new(Village),
        StatusBoard::new(20),
    )
    .with_rng_seed(8);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], handlers);
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    let nbt = "{FoodLevel:12b}";
    summon(&mut s, Kind::Villager, "8.5 64 12.5", nbt);
    summon(&mut s, Kind::Villager, "8.5 64 14.5", nbt);
    s
}

#[test]
fn villagers_breeding_fire_an_entity_breed_with_the_child_and_no_breeder() {
    let mut s = village(vec![observe(1, EventKind::EntityBreed)]);
    tick_until_settled_in(&mut s, EventKind::EntityBreed, 1500);
    let heard = settled_for(&s.plugin, EventKind::EntityBreed);
    let EventPayload::EntityBreed(event) = &heard[0].payload else {
        panic!("a breed");
    };
    assert_eq!(event.entity_type, "minecraft:villager");
    assert_eq!(event.mother.kind, "minecraft:villager");
    assert_eq!(event.father.kind, "minecraft:villager");
    assert_ne!(event.mother.id, event.father.id);
    assert!(event.breeder.is_none());
    assert!(event.bred_with.is_none());
    assert_eq!(event.experience, 0);
    s.tick(2);
    assert_eq!(s.server.entities_of(Kind::Villager).len(), 3);
}

fn tick_until_settled_in(s: &mut Scene, kind: EventKind, limit: u32) {
    for _ in 0..limit {
        if !settled_for(&s.plugin, kind).is_empty() {
            return;
        }
        s.tick(1);
    }
    panic!("{kind:?} never settled");
}

#[test]
fn a_cancelled_entity_breed_leaves_two_villagers_and_no_baby() {
    let mut s = village(vec![deciding(1, EventKind::EntityBreed)]);
    let mut asks = 0;
    for _ in 0..1500 {
        s.tick(1);
        let asked = asked_for(&s.plugin, EventKind::EntityBreed);
        if asked.len() > asks {
            asks = asked.len();
            let last = asked.last().expect("an ask").id;
            rule_on(&mut s.server, 1, last, true, None);
        }
    }
    assert!(asks > 0, "no breed was asked");
    assert_eq!(s.server.entities_of(Kind::Villager).len(), 2);
}

fn shearing_mooshroom(handlers: Vec<HandlerSpec>) -> (Scene, EntityId) {
    let mut s = world(handlers, 0, 6_000);
    let cow = summon(&mut s, Kind::Mooshroom, "1.5 64 0.5", "{NoAI:1b}");
    console(&mut s, "give Alice minecraft:shears 1");
    (s, cow)
}

#[test]
fn shearing_a_mooshroom_reports_sheared_as_the_transform_and_spawn_reason() {
    let (mut s, cow) = shearing_mooshroom(vec![
        observe(1, EventKind::EntityTransform),
        observe(2, EventKind::CreatureSpawn),
    ]);
    interact(&mut s, cow);
    s.tick(3);
    let transforms = settled_for(&s.plugin, EventKind::EntityTransform);
    let EventPayload::EntityTransform(event) = &transforms.first().expect("a transform").payload
    else {
        panic!("a transform");
    };
    assert_eq!(event.transform_reason, EntityTransformReason::Sheared);
    assert_eq!(event.transformed_entity.kind, "minecraft:cow");
    let spawns = settled_for(&s.plugin, EventKind::CreatureSpawn);
    let reasons: Vec<CreatureSpawnReason> = spawns
        .iter()
        .filter_map(|fired| match &fired.payload {
            EventPayload::CreatureSpawn(spawn) => Some(spawn.spawn_reason),
            _ => None,
        })
        .collect();
    assert!(
        reasons.contains(&CreatureSpawnReason::Sheared),
        "{reasons:?}"
    );
}
