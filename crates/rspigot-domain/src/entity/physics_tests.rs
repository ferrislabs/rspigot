use rspigot_blocks::BlockKind;
use rspigot_entities::EntityKind;
use rustc_hash::FxHashMap;
use uuid::Uuid;

use super::living::{self, LivingState};
use super::physics::{
    BlockView, CollisionContext, MoveTraits, block_colliders, block_colliders_in, move_entity,
};
use super::{EntityBase, item};
use crate::item::ItemStack;
use crate::{BlockPos, BlockStateId, EntityId, ItemId, Vec3};

#[derive(Default)]
struct World {
    blocks: FxHashMap<BlockPos, BlockStateId>,
}

impl World {
    fn floor(kind: BlockKind) -> Self {
        let mut world = Self::default();
        for x in -4..8 {
            for z in -4..8 {
                world
                    .blocks
                    .insert(BlockPos::new(x, 63, z), kind.default_state());
            }
        }
        world
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: BlockStateId) {
        self.blocks.insert(BlockPos::new(x, y, z), state);
    }
}

impl BlockView for World {
    fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
        Some(self.blocks.get(&pos).copied().unwrap_or(BlockStateId::AIR))
    }
}

fn cow_at(position: Vec3) -> (EntityBase, LivingState) {
    let mut base = EntityBase::new(EntityId(1), Uuid::from_u128(1), EntityKind::Cow);
    base.position = position;
    let living = LivingState::new(&mut base, 0.0);
    (base, living)
}

fn walker_traits(living: &mut LivingState, base: &EntityBase) -> MoveTraits {
    living.move_traits(base)
}

#[test]
fn summoned_cow_falls_two_blocks_and_settles_on_the_floor() {
    let world = World::floor(BlockKind::Stone);
    let (mut base, mut living) = cow_at(Vec3::new(0.5, 66.0, 0.5));
    let mut heights = Vec::new();
    for _ in 0..12 {
        living::ai_step(&mut base, &mut living, &world);
        heights.push(base.position.y);
    }
    assert_eq!(heights[0], 66.0);
    let drag = f64::from(0.98f32);
    assert_eq!(heights[1], 66.0 - 0.08 * drag);
    assert_eq!(heights[2], heights[1] - (0.08 * drag + 0.08) * drag);
    let landed = heights.iter().position(|y| *y == 64.0);
    assert_eq!(landed, Some(7));
    assert!(base.on_ground);
    assert_eq!(base.velocity, Vec3::new(0.0, -0.08 * drag, 0.0));
    assert_eq!(base.fall_distance, 0.0);
}

#[test]
fn walking_into_a_bottom_slab_steps_up_half_a_block() {
    let mut world = World::floor(BlockKind::Stone);
    world.set(1, 64, 0, BlockKind::StoneSlab.default_state());
    let (mut base, mut living) = cow_at(Vec3::new(0.5, 64.0, 0.5));
    base.on_ground = true;
    let traits = walker_traits(&mut living, &base);
    move_entity(&mut base, &world, Vec3::new(0.3, -0.0784, 0.0), &traits);
    assert!((base.position.y - 64.5).abs() < 1e-9);
    assert!((base.position.x - 0.8).abs() < 1e-9);
    assert!(!base.horizontal_collision);
}

#[test]
fn stairs_are_climbed_one_half_step_at_a_time() {
    let mut world = World::floor(BlockKind::Stone);
    let stairs = BlockKind::OakStairs
        .state_with(&[("facing", "east"), ("half", "bottom")])
        .unwrap_or_default();
    world.set(1, 64, 0, stairs);
    let (mut base, mut living) = cow_at(Vec3::new(0.5, 64.0, 0.5));
    base.on_ground = true;
    let traits = walker_traits(&mut living, &base);
    move_entity(&mut base, &world, Vec3::new(0.2, -0.0784, 0.0), &traits);
    assert!((base.position.y - 64.5).abs() < 1e-9);
    move_entity(&mut base, &world, Vec3::new(0.6, -0.0784, 0.0), &traits);
    assert!((base.position.y - 65.0).abs() < 1e-9);
}

#[test]
fn a_full_block_wall_stops_the_entity_flush_against_its_face() {
    let mut world = World::floor(BlockKind::Stone);
    world.set(2, 64, 0, BlockKind::Stone.default_state());
    world.set(2, 65, 0, BlockKind::Stone.default_state());
    let (mut base, mut living) = cow_at(Vec3::new(0.5, 64.0, 0.5));
    base.on_ground = true;
    base.velocity = Vec3::new(2.0, 0.0, 0.0);
    let traits = walker_traits(&mut living, &base);
    move_entity(&mut base, &world, Vec3::new(2.0, 0.0, 0.0), &traits);
    let half = f64::from(0.9f32 / 2.0);
    assert!((base.position.x + half - 2.0).abs() < 1e-9);
    assert!(base.horizontal_collision);
    assert_eq!(base.velocity.x, 0.0);
    assert_eq!(base.position.y, 64.0);
}

#[test]
fn diagonal_movement_slides_along_the_wall_of_a_corner() {
    let mut world = World::floor(BlockKind::Stone);
    for z in -2..4 {
        world.set(2, 64, z, BlockKind::Stone.default_state());
        world.set(2, 65, z, BlockKind::Stone.default_state());
    }
    let (mut base, mut living) = cow_at(Vec3::new(0.5, 64.0, 0.5));
    base.on_ground = true;
    let traits = walker_traits(&mut living, &base);
    move_entity(&mut base, &world, Vec3::new(1.5, 0.0, 0.4), &traits);
    let half = f64::from(0.9f32 / 2.0);
    assert!((base.position.x + half - 2.0).abs() < 1e-9);
    assert!((base.position.z - 0.9).abs() < 1e-9);
    assert!(base.horizontal_collision);
}

#[test]
fn ice_keeps_horizontal_speed_longer_than_stone() {
    let slide = |kind: BlockKind| {
        let world = World::floor(kind);
        let (mut base, mut living) = cow_at(Vec3::new(0.5, 64.0, 0.5));
        base.on_ground = true;
        base.velocity = Vec3::new(0.5, 0.0, 0.0);
        living::ai_step(&mut base, &mut living, &world);
        base.velocity.x
    };
    let stone = slide(BlockKind::Stone);
    let ice = slide(BlockKind::Ice);
    assert!((stone - 0.5 * f64::from(0.6f32 * 0.91f32)).abs() < 1e-9);
    assert!((ice - 0.5 * f64::from(0.98f32 * 0.91f32)).abs() < 1e-9);
}

#[test]
fn cobweb_slows_the_next_move_and_resets_the_fall() {
    let mut world = World::floor(BlockKind::Stone);
    world.set(0, 65, 0, BlockKind::Cobweb.default_state());
    let (mut base, mut living) = cow_at(Vec3::new(0.5, 65.5, 0.5));
    base.fall_distance = 3.0;
    base.velocity = Vec3::new(0.0, -0.5, 0.0);
    living::ai_step(&mut base, &mut living, &world);
    assert_eq!(base.fall_distance, 0.0);
    assert_eq!(
        base.stuck_speed_multiplier,
        Vec3::new(0.25, f64::from(0.05f32), 0.25)
    );
    let before = base.position.y;
    base.velocity = Vec3::new(0.0, -0.4, 0.0);
    living::ai_step(&mut base, &mut living, &world);
    assert!((before - base.position.y - 0.4 * f64::from(0.05f32)).abs() < 1e-9);
}

#[test]
fn a_wither_ignores_cobwebs_and_keeps_its_fall_distance() {
    let mut world = World::floor(BlockKind::Stone);
    world.set(0, 65, 0, BlockKind::Cobweb.default_state());
    let (mut base, mut living) = cow_at(Vec3::new(0.5, 65.5, 0.5));
    base.kind = EntityKind::Wither;
    base.fall_distance = 3.0;
    base.velocity = Vec3::new(0.0, -0.5, 0.0);
    living::ai_step(&mut base, &mut living, &world);
    assert_eq!(base.stuck_speed_multiplier, Vec3::ZERO);
    assert!(base.fall_distance >= 3.0);
}

#[test]
fn items_bounce_and_rest_on_the_ground() {
    let world = World::floor(BlockKind::Stone);
    let mut base = EntityBase::new(EntityId(3), Uuid::from_u128(3), EntityKind::Item);
    base.position = Vec3::new(0.5, 65.0, 0.5);
    let mut state = item::ItemState::new(
        &mut base,
        ItemStack::new(ItemId(1), std::num::NonZeroU8::MIN),
        10,
    );
    let mut next = || 0.5f32;
    for _ in 0..40 {
        base.tick_count += 1;
        item::tick_item(&mut base, &mut state, &world, &mut next);
    }
    assert_eq!(base.position.y, 64.0);
    assert!(base.on_ground);
    assert_eq!(state.pickup_delay, -30);
}

#[test]
fn spider_pushing_into_a_wall_climbs_it() {
    let mut world = World::floor(BlockKind::Stone);
    for y in 64..68 {
        world.set(2, y, 0, BlockKind::Stone.default_state());
    }
    let mut base = EntityBase::new(EntityId(1), Uuid::from_u128(1), EntityKind::Spider);
    base.position = Vec3::new(1.2, 64.0, 0.5);
    base.on_ground = true;
    let mut living = LivingState::new(&mut base, 0.0);
    base.set_yaw(-90.0);
    let mut highest = base.position.y;
    for _ in 0..30 {
        living.speed = 0.3;
        living.zza = 0.3;
        living::ai_step(&mut base, &mut living, &world);
        let climbing = base.horizontal_collision;
        living::set_climbing(&mut base, climbing);
        highest = highest.max(base.position.y);
    }
    assert!(highest > 66.0, "spider stayed at {highest}");
    let (mut cow, mut cow_state) = cow_at(Vec3::new(1.2, 64.0, 0.5));
    cow.on_ground = true;
    cow.set_yaw(-90.0);
    for _ in 0..30 {
        cow_state.speed = 0.3;
        cow_state.zza = 0.3;
        living::ai_step(&mut cow, &mut cow_state, &world);
    }
    assert!(cow.position.y < 64.7, "cow climbed to {}", cow.position.y);
}

fn sulfur_cube_at(position: Vec3, block: Option<&str>) -> (EntityBase, LivingState) {
    use super::species::{cube, sulfur_cube};
    let mut base = EntityBase::new(EntityId(1), Uuid::from_u128(1), EntityKind::SulfurCube);
    base.position = position;
    let mut living = LivingState::new(&mut base, 0.0);
    living.mob = Some(super::living::MobState {
        species: super::species::Species::Cube(cube::define(&mut base)),
        ..Default::default()
    });
    cube::set_size(&mut base, &mut living, 2, true);
    if let Some(name) = block {
        let kind = rspigot_items::ItemKind::from_name(name).unwrap();
        living.equipment[sulfur_cube::slot_index_of_body()] =
            Some(ItemStack::new(kind.id(), std::num::NonZeroU8::MIN));
        sulfur_cube::sync_equipment(&base, &mut living);
    }
    (base, living)
}

fn water_world() -> World {
    let mut world = World::floor(BlockKind::Stone);
    for x in -4..8 {
        for z in -4..8 {
            for y in 64..70 {
                world.set(x, y, z, BlockKind::Water.default_state());
            }
        }
    }
    world
}

#[test]
fn a_buoyant_block_makes_a_sulfur_cube_float_up_while_a_sticky_one_stays_down() {
    let world = water_world();
    let top_after = |block: Option<&str>| {
        let (mut base, mut living) = sulfur_cube_at(Vec3::new(0.5, 64.0, 0.5), block);
        for tick in 0..120 {
            base.tick_count = tick;
            super::fluid::update(&mut base, &world);
            living::ai_step(&mut base, &mut living, &world);
        }
        base.position.y
    };
    let floating = top_after(Some("minecraft:oak_planks"));
    let sinking = top_after(Some("minecraft:honeycomb_block"));
    let bare = top_after(None);
    assert!(floating > 66.0, "{floating}");
    assert!(sinking < 65.0, "{sinking}");
    assert!(bare < 65.0, "{bare}");
}

#[test]
fn a_sulfur_cube_with_a_block_cannot_step_up_but_an_empty_one_can() {
    let mut world = World::floor(BlockKind::Stone);
    world.set(1, 64, 0, BlockKind::StoneSlab.default_state());
    let stepped = |block: Option<&str>| {
        let (mut base, mut living) = sulfur_cube_at(Vec3::new(0.5, 64.0, 0.5), block);
        base.on_ground = true;
        let traits = walker_traits(&mut living, &base);
        move_entity(&mut base, &world, Vec3::new(0.6, -0.0784, 0.0), &traits);
        base.position.y
    };
    assert!((stepped(None) - 64.5).abs() < 1e-9);
    assert!((stepped(Some("minecraft:stone")) - 64.0).abs() < 1e-9);
}

#[test]
fn a_bouncy_block_makes_a_falling_sulfur_cube_rebound_off_the_ground() {
    let world = World::floor(BlockKind::Stone);
    let peak_after_landing = |block: &str| {
        let (mut base, mut living) = sulfur_cube_at(Vec3::new(0.5, 70.0, 0.5), Some(block));
        let mut landed = false;
        let mut peak = 0.0f64;
        for _ in 0..80 {
            living::ai_step(&mut base, &mut living, &world);
            if base.on_ground {
                landed = true;
            }
            if landed {
                peak = peak.max(base.position.y);
            }
        }
        peak
    };
    let bouncy = peak_after_landing("minecraft:oak_planks");
    let sticky = peak_after_landing("minecraft:honeycomb_block");
    assert!(bouncy > 64.5, "{bouncy}");
    assert!(sticky < 64.1, "{sticky}");
}

fn scaffolding(distance: &str, bottom: &str) -> BlockStateId {
    BlockKind::Scaffolding
        .state_with(&[("distance", distance), ("bottom", bottom)])
        .unwrap()
}

fn scaffold_world(state: BlockStateId) -> World {
    let mut world = World::default();
    world.set(0, 64, 0, state);
    world
}

fn collider_tops(world: &World, context: CollisionContext) -> Vec<f64> {
    let query = super::Aabb::new(-0.5, 60.0, -0.5, 1.5, 70.0, 1.5);
    block_colliders_in(world, &query, context)
        .iter()
        .flat_map(|c| c.y_coords().collect::<Vec<_>>())
        .collect()
}

#[test]
fn scaffolding_is_stable_for_an_entity_above_it_and_for_the_empty_context() {
    let world = scaffold_world(scaffolding("0", "false"));
    let above = CollisionContext::Entity {
        bottom: 65.0,
        descending: false,
    };
    assert!(collider_tops(&world, above).contains(&65.0));
    assert!(!collider_tops(&world, CollisionContext::Empty).is_empty());
    assert_eq!(
        block_colliders(&world, &super::Aabb::new(0.2, 64.9, 0.2, 0.8, 66.0, 0.8)).len(),
        1
    );
}

#[test]
fn scaffolding_has_no_collider_for_an_entity_inside_it() {
    let world = scaffold_world(scaffolding("0", "false"));
    let inside = CollisionContext::Entity {
        bottom: 64.5,
        descending: false,
    };
    assert!(collider_tops(&world, inside).is_empty());
}

#[test]
fn a_descending_entity_above_scaffolding_falls_through_it() {
    let world = scaffold_world(scaffolding("0", "false"));
    let sneaking = CollisionContext::Entity {
        bottom: 65.0,
        descending: true,
    };
    assert!(collider_tops(&world, sneaking).is_empty());
}

#[test]
fn unstable_bottom_scaffolding_offers_a_thin_slab_at_its_base() {
    let world = scaffold_world(scaffolding("3", "true"));
    let at_base = CollisionContext::Entity {
        bottom: 64.0,
        descending: false,
    };
    let tops = collider_tops(&world, at_base);
    assert!(tops.contains(&64.125) && !tops.contains(&65.0), "{tops:?}");
    let inside = CollisionContext::Entity {
        bottom: 64.5,
        descending: false,
    };
    let inner = collider_tops(&scaffold_world(scaffolding("3", "true")), inside);
    assert!(!inner.contains(&65.0), "{inner:?}");
    let below = CollisionContext::Entity {
        bottom: 63.9,
        descending: false,
    };
    assert!(collider_tops(&scaffold_world(scaffolding("3", "true")), below).is_empty());
    let settled = scaffold_world(scaffolding("3", "false"));
    assert!(collider_tops(&settled, at_base).is_empty());
}

#[test]
fn an_item_dropped_inside_scaffolding_falls_to_the_stone_below() {
    let mut world = World::floor(BlockKind::Stone);
    world.set(0, 64, 0, scaffolding("0", "false"));
    let rest = |y: f64| {
        let mut base = EntityBase::new(EntityId(3), Uuid::from_u128(3), EntityKind::Item);
        base.position = Vec3::new(0.5, y, 0.5);
        let mut state = item::ItemState::new(
            &mut base,
            ItemStack::new(ItemId(1), std::num::NonZeroU8::MIN),
            10,
        );
        let mut next = || 0.5f32;
        for _ in 0..40 {
            base.tick_count += 1;
            item::tick_item(&mut base, &mut state, &world, &mut next);
        }
        base.position.y
    };
    assert_eq!(rest(64.3), 64.0);
    assert_eq!(rest(66.0), 65.0);
}
