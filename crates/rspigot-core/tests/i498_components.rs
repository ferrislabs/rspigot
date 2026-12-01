mod common;
#[path = "common/screen.rs"]
mod screen;
#[path = "common/seeded.rs"]
mod seeded;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{Hand, Inbound, PlayerInput};
use rspigot_core::plugins::{Answer, InventoryOrder, ItemSpec, Order, Question};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::item::ItemStack;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, ChunkPos, EntityId, Rotation, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_nbt::{Compound, Tag};
use screen::*;
use seeded::{Seed, contents, world};

const AIM: Rotation = Rotation::new(0.0, 0.0);
const STAND: BlockPos = BlockPos::new(3, 64, 3);
const HOTBAR_ZERO: i16 = 32;
const HEAD: i32 = 39;
const OFFHAND: i32 = 40;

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
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(8.5, 64.0, 8.5)
    }
}

fn meadow(day_time: i64) -> Scene {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        ..GameConfig::default()
    };
    let data = LevelData {
        spawn_mobs: false,
        day_time,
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
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(9, 64, 20));
    s
}

fn with_components(key: &str, components: Compound) -> ItemSpec {
    let mut spec = ItemSpec::of(key, 1);
    rspigot_nbt::write_network(&mut spec.components, &Tag::Compound(components));
    spec
}

fn put(s: &mut Scene, slot: i32, spec: ItemSpec) {
    let player = s.players[0].id;
    s.act(Order::Inventory {
        player,
        order: InventoryOrder::Set {
            slot,
            item: Some(spec),
        },
    });
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn health(s: &mut Scene, id: EntityId) -> f32 {
    match s.ask(Question::Entity(id)) {
        Answer::Entity(details) => details.health.unwrap_or(0.0),
        _ => 0.0,
    }
}

fn target_of(s: &mut Scene, id: EntityId) -> Option<EntityId> {
    match s.ask(Question::Entity(id)) {
        Answer::Entity(details) => details.living.and_then(|living| living.target),
        _ => None,
    }
}

fn husk(s: &mut Scene, z: f64) -> EntityId {
    console(
        s,
        &format!("summon minecraft:husk 8.5 64 {z} {{NoAI:1b,PersistenceRequired:1b}}"),
    );
    s.server.entities_of(Kind::Husk).last().unwrap().id
}

fn charge(s: &mut Scene) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: AIM,
        },
    );
}

fn kinetic(delay: i32, multiplier: f32) -> Compound {
    Compound::new().with(
        "minecraft:kinetic_weapon",
        Compound::new()
            .with("delay_ticks", delay)
            .with("damage_multiplier", multiplier)
            .with(
                "damage_conditions",
                Compound::new().with("max_duration_ticks", 100),
            ),
    )
}

fn hit_after_charging(item: &str, components: Compound, ticks: u32) -> bool {
    let mut s = meadow(6_000);
    put(&mut s, 0, with_components(item, components));
    let target = husk(&mut s, 11.5);
    s.tick(30);
    charge(&mut s);
    s.tick(ticks);
    health(&mut s, target) < 20.0
}

#[test]
fn an_iron_spear_with_a_kinetic_override_starts_charging_at_its_own_delay() {
    assert!(hit_after_charging(
        "minecraft:iron_spear",
        kinetic(2, 3.0),
        6
    ));
    assert!(!hit_after_charging(
        "minecraft:iron_spear",
        kinetic(50, 3.0),
        6
    ));
}

#[test]
fn a_stick_with_a_kinetic_weapon_starts_the_kinetic_use_on_right_click() {
    assert!(hit_after_charging("minecraft:stick", kinetic(2, 1.0), 6));
}

#[test]
fn a_stick_without_a_kinetic_weapon_does_nothing_on_right_click() {
    assert!(!hit_after_charging("minecraft:stick", Compound::new(), 6));
}

#[test]
fn a_vanilla_iron_spear_still_waits_twelve_ticks() {
    assert!(!hit_after_charging(
        "minecraft:iron_spear",
        Compound::new(),
        6
    ));
}

fn zombie_targets_steve(
    mob: &str,
    kind: Kind,
    distance: f64,
    worn: Option<(i32, ItemSpec)>,
) -> bool {
    let mut s = meadow(18_000);
    if let Some((slot, spec)) = worn {
        put(&mut s, slot, spec);
    }
    console(
        &mut s,
        &format!(
            "summon minecraft:{mob} 8.5 64 {} {{PersistenceRequired:1b}}",
            8.5 - distance
        ),
    );
    let id = s.server.entities_of(kind).last().unwrap().id;
    for _ in 0..40 {
        s.tick(5);
        if target_of(&mut s, id).is_some() {
            return true;
        }
    }
    false
}

#[test]
fn a_zombie_head_hides_steve_from_a_zombie_at_seventy_percent_of_its_follow_range() {
    let distance = 35.0 * 0.7;
    assert!(zombie_targets_steve("zombie", Kind::Zombie, distance, None));
    assert!(!zombie_targets_steve(
        "zombie",
        Kind::Zombie,
        distance,
        Some((HEAD, ItemSpec::of("minecraft:zombie_head", 1)))
    ));
}

#[test]
fn a_skeleton_still_targets_steve_wearing_a_zombie_head() {
    let distance = 16.0 * 0.7;
    assert!(zombie_targets_steve(
        "skeleton",
        Kind::Skeleton,
        distance,
        Some((HEAD, ItemSpec::of("minecraft:zombie_head", 1)))
    ));
}

#[test]
fn a_zombie_head_held_in_the_hand_does_not_hide_steve() {
    let distance = 35.0 * 0.7;
    assert!(zombie_targets_steve(
        "zombie",
        Kind::Zombie,
        distance,
        Some((0, ItemSpec::of("minecraft:zombie_head", 1)))
    ));
    assert!(zombie_targets_steve(
        "zombie",
        Kind::Zombie,
        distance,
        Some((OFFHAND, ItemSpec::of("minecraft:zombie_head", 1)))
    ));
}

#[test]
fn a_zombie_head_without_its_component_does_not_hide_steve() {
    let distance = 35.0 * 0.7;
    let mut s = meadow(18_000);
    put(
        &mut s,
        HEAD,
        with_components(
            "minecraft:zombie_head",
            Compound::new().with("!minecraft:mob_visibility", Compound::new()),
        ),
    );
    console(
        &mut s,
        &format!(
            "summon minecraft:zombie 8.5 64 {} {{PersistenceRequired:1b}}",
            8.5 - distance
        ),
    );
    let id = s.server.entities_of(Kind::Zombie).last().unwrap().id;
    let mut targeted = false;
    for _ in 0..40 {
        s.tick(5);
        if target_of(&mut s, id).is_some() {
            targeted = true;
            break;
        }
    }
    assert!(targeted);
}

fn skeleton_helmet() -> ItemSpec {
    with_components(
        "minecraft:iron_helmet",
        Compound::new().with(
            "minecraft:mob_visibility",
            Compound::new()
                .with("targeting_entity_types", "minecraft:skeleton")
                .with("visibility", 0.25f32),
        ),
    )
}

#[test]
fn an_iron_helmet_with_a_skeleton_visibility_shrinks_the_skeleton_range_by_four() {
    let distance = 16.0 * 0.5;
    assert!(zombie_targets_steve(
        "skeleton",
        Kind::Skeleton,
        distance,
        None
    ));
    assert!(!zombie_targets_steve(
        "skeleton",
        Kind::Skeleton,
        distance,
        Some((HEAD, skeleton_helmet()))
    ));
    assert!(zombie_targets_steve(
        "zombie",
        Kind::Zombie,
        16.0 * 0.5,
        Some((HEAD, skeleton_helmet()))
    ));
}

fn move_stack(s: &mut Scene, alice: &Player, view: &mut View, from: i16, to: i16, item: ItemStack) {
    let slot = Some(item);
    let take = predict(
        view,
        press(from, 0, rspigot_core::events::ClickInput::Pickup),
        &[(from, None)],
        slot.clone(),
    );
    send_click(s, alice, view, take);
    let put = predict(
        view,
        press(to, 0, rspigot_core::events::ClickInput::Pickup),
        &[(to, slot)],
        None,
    );
    send_click(s, alice, view, put);
}

fn datum(view: &View, id: i16) -> i16 {
    view.data
        .iter()
        .rev()
        .find(|(known, _)| *known == id)
        .map_or(0, |(_, value)| *value)
}

fn fuel_components(uses: i32, speed: f32) -> Compound {
    Compound::new().with(
        "minecraft:brewing_fuel",
        Compound::new()
            .with("uses", uses)
            .with("speed_multiplier", speed),
    )
}

fn fueled_stand(fuel: ItemSpec) -> (Scene, Player, View) {
    let mut s = scene_with(&["Alice"], Vec::new());
    let alice = s.players[0].clone();
    set_block(&mut s, STAND, "minecraft:brewing_stand");
    put(&mut s, 1, ItemSpec::of("minecraft:nether_wart", 1));
    put(&mut s, 2, fuel.clone());
    let bottle = {
        let mut spec = ItemSpec::of("minecraft:potion", 1);
        rspigot_nbt::write_network(
            &mut spec.components,
            &Tag::Compound(Compound::new().with(
                "minecraft:potion_contents",
                Compound::new().with("potion", "minecraft:water"),
            )),
        );
        spec
    };
    put(&mut s, 0, bottle);
    alice.link.take();
    let mut view = open_block(&mut s, &alice, STAND);
    let wart = stack("minecraft:nether_wart", 1).unwrap();
    move_stack(&mut s, &alice, &mut view, HOTBAR_ZERO + 1, 3, wart);
    let mut fuel_stack = stack(&fuel.key, 1).unwrap();
    if let Ok(Some(components)) =
        rspigot_nbt::read_network_compound(&mut fuel.components.as_slice())
    {
        fuel_stack.components = components;
    }
    move_stack(&mut s, &alice, &mut view, HOTBAR_ZERO + 2, 4, fuel_stack);
    let water = rspigot_domain::potion::stack(rspigot_items::ItemKind::Potion, "minecraft:water");
    move_stack(&mut s, &alice, &mut view, HOTBAR_ZERO, 0, water);
    (s, alice, view)
}

#[test]
fn sugar_with_a_brewing_fuel_component_is_accepted_and_fuels_the_stand() {
    let (mut s, alice, mut view) =
        fueled_stand(with_components("minecraft:sugar", fuel_components(5, 2.0)));
    assert_eq!(view.at(4), Some(("minecraft:sugar", 1)));
    s.tick(2);
    refresh(&alice, &mut view);
    assert_eq!(datum(&view, 3), 5);
    assert_eq!(datum(&view, 1), 4);
    assert_eq!(datum(&view, 2), 200);
}

#[test]
fn plain_sugar_is_refused_in_the_fuel_slot() {
    let (_, _, view) = fueled_stand(ItemSpec::of("minecraft:sugar", 1));
    assert_eq!(view.at(4), None);
}

#[test]
fn blaze_powder_without_its_component_is_refused_in_the_fuel_slot() {
    let (_, _, view) = fueled_stand(with_components(
        "minecraft:blaze_powder",
        Compound::new().with("!minecraft:brewing_fuel", Compound::new()),
    ));
    assert_eq!(view.at(4), None);
}

#[test]
fn blaze_powder_gives_twenty_uses_and_four_hundred_ticks() {
    let (mut s, alice, mut view) = fueled_stand(ItemSpec::of("minecraft:blaze_powder", 1));
    s.tick(2);
    refresh(&alice, &mut view);
    assert_eq!(datum(&view, 3), 20);
    assert_eq!(datum(&view, 1), 19);
    assert_eq!(datum(&view, 2), 400);
}

fn hopper_beside_stand(item: &str) -> Vec<Option<(&'static str, u8)>> {
    let hopper = STAND.offset(1, 0, 0);
    let mut s = world(
        vec![
            Seed::block(STAND, BlockKind::BrewingStand),
            Seed::block(hopper, BlockKind::Hopper).with("facing", "west"),
        ],
        Vec::new(),
    );
    let alice = s.players[0].clone();
    console(
        &mut s,
        &format!(
            "data merge block {} {} {} {{Items:[{{Slot:0b,id:\"minecraft:{}\",count:2,components:{{{}}}}}]}}",
            hopper.x,
            hopper.y,
            hopper.z,
            item,
            if item == "sugar" {
                "\"minecraft:brewing_fuel\":{uses:5,speed_multiplier:2.0f}"
            } else {
                "\"!minecraft:brewing_fuel\":{}"
            }
        ),
    );
    s.tick(10);
    contents(&mut s, &alice, STAND, 5)
}

#[test]
fn a_hopper_feeds_the_fuel_slot_with_sugar_that_has_a_brewing_fuel_component() {
    assert_eq!(
        hopper_beside_stand("sugar"),
        [None, None, None, None, Some(("minecraft:sugar", 1))]
    );
}

#[test]
fn a_hopper_does_not_feed_blaze_powder_without_its_brewing_fuel_component() {
    assert_eq!(
        hopper_beside_stand("blaze_powder"),
        [None, None, None, None, None]
    );
}
