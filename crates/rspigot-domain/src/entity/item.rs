use rspigot_blocks::StateFlags;
use uuid::Uuid;

use super::aabb::Axis;
use super::base::EntityBase;
use super::current;
use super::data::SyncedValue;
use super::fluid;
use super::physics::{
    BlockView, Landing, MoveTraits, apply_inside_blocks, block_colliders, friction, move_entity,
    movement_affecting_pos,
};
use crate::item::ItemStack;
use crate::{BlockPos, Vec3};

pub const DATA_ITEM: u8 = 8;
pub const ITEM_GRAVITY: f64 = 0.04;
pub const INFINITE_PICKUP_DELAY: i32 = 32767;
pub const INFINITE_LIFETIME: i32 = -32768;
pub const DEFAULT_HEALTH: i32 = 5;
pub const THROWN_PICKUP_DELAY: i32 = 40;
pub const THROWN_DROP_BELOW_EYES: f32 = 0.3;
const DEGREES_TO_RADIANS: f32 = 0.017_453_292;
const THROW_SPEED: f32 = 0.3;
const THROW_LIFT: f32 = 0.1;
const THROW_SPREAD: f32 = 0.02;
const FULL_TURN: f32 = 6.283_185_5;
const SIN_SCALE: f64 = 10_430.378_350_470_453;
const SIN_QUARTER: f64 = 16_384.0;
const AIR_DRAG: f32 = 0.98;
const BOUNCE: f64 = -0.5;
const SYNC_DELTA: f64 = 0.01;
const RESTING_SPEED: f64 = 9.999_999_747_378_752e-6;
const NO_PHYSICS_DEFLATE: f64 = 1.0e-7;
const FLUID_MOVEMENT_DEPTH: f64 = 0.100_000_001_490_116_12;
const WATER_DRAG: f64 = 0.990_000_009_536_743_2;
const LAVA_DRAG: f64 = 0.949_999_988_079_071;
const FLUID_LIFT_LIMIT: f64 = 0.059_999_998_658_895_49;
const FLUID_LIFT: f64 = 5.000_000_237_487_257e-4;

#[derive(Debug, Clone, PartialEq)]
pub struct ItemState {
    pub age: i32,
    pub pickup_delay: i32,
    pub health: i32,
    pub thrower: Option<Uuid>,
    pub owner: Option<Uuid>,
}

impl ItemState {
    pub fn new(base: &mut EntityBase, stack: ItemStack, pickup_delay: i32) -> Self {
        base.data.define(DATA_ITEM, SyncedValue::Item(None));
        base.data.set(DATA_ITEM, SyncedValue::Item(Some(stack)));
        Self {
            age: 0,
            pickup_delay,
            health: DEFAULT_HEALTH,
            thrower: None,
            owner: None,
        }
    }
}

fn sin_table(index: i64) -> f32 {
    let index = (index & 65_535) as f64;
    (index * std::f64::consts::PI * 2.0 / 65_536.0).sin() as f32
}

pub fn mth_sin(value: f64) -> f32 {
    sin_table((value * SIN_SCALE) as i64)
}

pub fn mth_cos(value: f64) -> f32 {
    sin_table((value * SIN_SCALE + SIN_QUARTER) as i64)
}

pub fn wrap_degrees(value: f32) -> f32 {
    let mut wrapped = value % 360.0;
    if wrapped >= 180.0 {
        wrapped -= 360.0;
    }
    if wrapped < -180.0 {
        wrapped += 360.0;
    }
    wrapped
}

pub fn thrown_velocity(yaw: f32, pitch: f32, rolls: [f32; 4]) -> Vec3 {
    let yaw = wrap_degrees(yaw);
    let sin_pitch = mth_sin(f64::from(pitch * DEGREES_TO_RADIANS));
    let cos_pitch = mth_cos(f64::from(pitch * DEGREES_TO_RADIANS));
    let sin_yaw = mth_sin(f64::from(yaw * DEGREES_TO_RADIANS));
    let cos_yaw = mth_cos(f64::from(yaw * DEGREES_TO_RADIANS));
    let angle = f64::from(rolls[0] * FULL_TURN);
    let spread = f64::from(THROW_SPREAD * rolls[1]);
    Vec3::new(
        f64::from(-sin_yaw * cos_pitch * THROW_SPEED) + angle.cos() * spread,
        f64::from(-sin_pitch * THROW_SPEED + THROW_LIFT + (rolls[2] - rolls[3]) * THROW_LIFT),
        f64::from(cos_yaw * cos_pitch * THROW_SPEED) + angle.sin() * spread,
    )
}

pub fn stack(base: &EntityBase) -> Option<&ItemStack> {
    match base.data.get(DATA_ITEM) {
        Some(SyncedValue::Item(stack)) => stack.as_ref(),
        _ => None,
    }
}

pub fn set_stack(base: &mut EntityBase, stack: Option<ItemStack>) {
    base.data.set(DATA_ITEM, SyncedValue::Item(stack));
}

pub fn move_towards_closest_space<V: BlockView>(
    base: &mut EntityBase,
    view: &V,
    target: Vec3,
    next_float: &mut impl FnMut() -> f32,
) {
    let pos = target.block();
    let delta = Vec3::new(
        target.x - f64::from(pos.x),
        target.y - f64::from(pos.y),
        target.z - f64::from(pos.z),
    );
    let directions: [(Axis, i32, (i32, i32, i32)); 5] = [
        (Axis::Z, -1, (0, 0, -1)),
        (Axis::Z, 1, (0, 0, 1)),
        (Axis::X, -1, (-1, 0, 0)),
        (Axis::X, 1, (1, 0, 0)),
        (Axis::Y, 1, (0, 1, 0)),
    ];
    let mut best = (Axis::Y, 1);
    let mut closest = f64::MAX;
    for (axis, step, (dx, dy, dz)) in directions {
        let neighbour = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        let full = view
            .block_or_air(neighbour)
            .flags()
            .contains(StateFlags::FULL_COLLISION_CUBE);
        if !full {
            let coord = axis.of(delta);
            let distance = if step > 0 { 1.0 - coord } else { coord };
            if distance < closest {
                closest = distance;
                best = (axis, step);
            }
        }
    }
    let speed = next_float() * 0.2 + 0.1;
    let push = f64::from(best.1 as f32 * speed);
    let scaled = base.velocity.scale(0.75);
    base.velocity = best.0.with(scaled, push);
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ItemTick {
    pub landing: Option<Landing>,
    pub moved: bool,
}

pub fn tick_item<V: BlockView>(
    base: &mut EntityBase,
    item: &mut ItemState,
    view: &V,
    next_float: &mut impl FnMut() -> f32,
) -> ItemTick {
    tick_item_in(base, item, view, false, next_float)
}

pub fn tick_item_in<V: BlockView>(
    base: &mut EntityBase,
    item: &mut ItemState,
    view: &V,
    fast_lava: bool,
    next_float: &mut impl FnMut() -> f32,
) -> ItemTick {
    if item.pickup_delay != INFINITE_PICKUP_DELAY {
        item.pickup_delay -= 1;
    }
    if item.age != INFINITE_LIFETIME {
        item.age += 1;
    }
    fluid::update(base, view);
    current::apply(base, view, fast_lava);
    let before = base.velocity;
    let gravity = if base.is_no_gravity() {
        0.0
    } else {
        ITEM_GRAVITY
    };
    if base.fluid.in_water && base.fluid.water_height > FLUID_MOVEMENT_DEPTH {
        slow_in_fluid(base, WATER_DRAG);
    } else if base.fluid.in_lava() && base.fluid.lava_height > FLUID_MOVEMENT_DEPTH {
        slow_in_fluid(base, LAVA_DRAG);
    } else if gravity != 0.0 {
        base.velocity = base.velocity + Vec3::new(0.0, -gravity, 0.0);
    }
    let inside = block_colliders(view, &base.bounding_box().deflate(NO_PHYSICS_DEFLATE));
    base.no_physics = !inside.is_empty();
    if base.no_physics {
        let bb = base.bounding_box();
        let target = Vec3::new(
            base.position.x,
            (bb.min_y + bb.max_y) / 2.0,
            base.position.z,
        );
        move_towards_closest_space(base, view, target, next_float);
    }
    let mut outcome = ItemTick::default();
    if !base.on_ground
        || base.velocity.horizontal_distance_sqr() > RESTING_SPEED
        || (base.tick_count + base.id.0) % 4 == 0
    {
        let traits = MoveTraits::plain(gravity);
        outcome.landing = move_entity(base, view, base.velocity, &traits);
        outcome.moved = true;
        apply_inside_blocks(base, view, false);
        let mut horizontal = AIR_DRAG;
        if base.on_ground {
            horizontal = AIR_DRAG * friction(view.block_or_air(movement_affecting_pos(base, view)));
        }
        base.velocity = base.velocity.multiply(
            f64::from(horizontal),
            f64::from(AIR_DRAG),
            f64::from(horizontal),
        );
        if base.on_ground && base.velocity.y < 0.0 {
            base.velocity = base.velocity.multiply(1.0, BOUNCE, 1.0);
        }
    }
    fluid::update(base, view);
    current::apply(base, view, fast_lava);
    if base.fluid.in_liquid() || (base.velocity - before).length_sqr() > SYNC_DELTA {
        base.needs_sync = true;
    }
    outcome
}

fn slow_in_fluid(base: &mut EntityBase, drag: f64) {
    let v = base.velocity;
    let lift = if v.y < FLUID_LIFT_LIMIT {
        FLUID_LIFT
    } else {
        0.0
    };
    base.velocity = Vec3::new(v.x * drag, v.y + lift, v.z * drag);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_table_matches_vanilla_mth_for_both_signs() {
        assert_eq!(mth_sin(0.0), 0.0);
        assert_eq!(mth_sin(std::f64::consts::FRAC_PI_2), 1.0);
        assert_eq!(mth_sin(-std::f64::consts::FRAC_PI_2), -1.0);
        assert_eq!(mth_cos(0.0), 1.0);
        assert_eq!(wrap_degrees(270.0), -90.0);
        assert_eq!(wrap_degrees(-190.0), 170.0);
    }

    #[test]
    fn thrown_velocity_follows_the_look_direction() {
        let ahead = thrown_velocity(0.0, 0.0, [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(ahead, Vec3::new(0.0, f64::from(0.1f32), f64::from(0.3f32)));
        let east = thrown_velocity(270.0, 0.0, [0.0, 0.0, 0.5, 0.5]);
        assert!(
            (east.x - 0.3).abs() < 1e-6 && east.z.abs() < 1e-6,
            "{east:?}"
        );
        let up = thrown_velocity(0.0, -90.0, [0.0, 0.0, 1.0, 0.0]);
        assert!((up.y - 0.5).abs() < 1e-6 && up.z.abs() < 1e-6, "{up:?}");
        let spread = thrown_velocity(0.0, 0.0, [0.25, 1.0, 0.5, 0.5]);
        assert!(spread.x.abs() < 1e-6, "{spread:?}");
        assert!((spread.z - 0.32).abs() < 1e-6, "{spread:?}");
    }
}

#[cfg(test)]
mod fluid_tests {
    use rspigot_blocks::BlockKind;
    use rspigot_entities::EntityKind;
    use rustc_hash::FxHashMap;

    use super::*;
    use crate::item::ItemStack;
    use crate::{BlockStateId, EntityId, ItemId};

    const FLOOR_Y: i32 = 59;
    const SURFACE_Y: i32 = 64;

    #[derive(Default)]
    struct Pool {
        blocks: FxHashMap<BlockPos, BlockStateId>,
    }

    impl Pool {
        fn floored(floor_y: i32) -> Self {
            let mut pool = Self::default();
            for x in -6..12 {
                for z in -6..12 {
                    pool.set(x, floor_y, z, BlockKind::Stone.default_state());
                }
            }
            pool
        }

        fn set(&mut self, x: i32, y: i32, z: i32, state: BlockStateId) {
            self.blocks.insert(BlockPos::new(x, y, z), state);
        }

        fn fluid(&mut self, kind: BlockKind, x: i32, y: i32, z: i32, level: u8) {
            let level = level.to_string();
            let state = kind
                .state_with(&[("level", level.as_str())])
                .unwrap_or_default();
            self.set(x, y, z, state);
        }

        fn column(kind: BlockKind) -> Self {
            let mut pool = Self::floored(FLOOR_Y);
            for x in -2..4 {
                for z in -2..4 {
                    for y in (FLOOR_Y + 1)..=SURFACE_Y {
                        pool.fluid(kind, x, y, z, 0);
                    }
                }
            }
            pool
        }
    }

    impl BlockView for Pool {
        fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
            Some(self.blocks.get(&pos).copied().unwrap_or(BlockStateId::AIR))
        }
    }

    fn item_at(position: Vec3) -> (EntityBase, ItemState) {
        let mut base = EntityBase::new(EntityId(2), Uuid::from_u128(2), EntityKind::Item);
        base.position = position;
        let state = ItemState::new(
            &mut base,
            ItemStack::new(ItemId(1), std::num::NonZeroU8::MIN),
            10,
        );
        (base, state)
    }

    fn tick(base: &mut EntityBase, state: &mut ItemState, view: &Pool) {
        base.tick_count += 1;
        let mut next = || 0.5f32;
        tick_item(base, state, view, &mut next);
    }

    fn stream() -> Pool {
        let mut pool = Pool::floored(SURFACE_Y - 1);
        for x in 0..6 {
            pool.fluid(BlockKind::Water, x, SURFACE_Y, 0, x as u8);
        }
        pool
    }

    #[test]
    fn an_item_in_flowing_water_is_pushed_twice_per_tick_and_slowed_by_the_water() {
        let pool = stream();
        let (mut base, mut state) = item_at(Vec3::new(2.5, f64::from(SURFACE_Y), 0.5));
        let mut velocity = 0.0f64;
        let mut x = 2.5f64;
        for _ in 0..3 {
            tick(&mut base, &mut state, &pool);
            velocity = (velocity + 0.014) * 0.990_000_009_536_743_2;
            x += velocity;
            velocity = velocity * f64::from(AIR_DRAG) + 0.014;
            assert!(
                (base.position.x - x).abs() < 1.0e-12,
                "{} {x}",
                base.position.x
            );
            assert!((base.velocity.x - velocity).abs() < 1.0e-12);
            assert_eq!(base.position.z, 0.5);
        }
    }

    #[test]
    fn an_item_in_still_water_does_not_drift_sideways() {
        let mut pool = Pool::floored(SURFACE_Y - 1);
        pool.fluid(BlockKind::Water, 2, SURFACE_Y, 0, 0);
        let (mut base, mut state) = item_at(Vec3::new(2.5, f64::from(SURFACE_Y), 0.5));
        for _ in 0..10 {
            tick(&mut base, &mut state, &pool);
        }
        assert_eq!(base.position.x, 2.5);
        assert_eq!(base.position.z, 0.5);
    }

    #[test]
    fn an_item_at_the_bottom_of_still_water_rises_and_floats_at_the_surface() {
        let pool = Pool::column(BlockKind::Water);
        let (mut base, mut state) = item_at(Vec3::new(0.5, f64::from(FLOOR_Y + 1), 0.5));
        let start = base.position.y;
        let mut rose = false;
        let mut highest = start;
        for tick_number in 0..600 {
            tick(&mut base, &mut state, &pool);
            highest = highest.max(base.position.y);
            if tick_number == 100 {
                rose = base.position.y > start + 0.5;
            }
        }
        let surface = f64::from(SURFACE_Y) + f64::from(8.0f32 / 9.0);
        assert!(rose, "{}", base.position.y);
        assert!(highest < surface + 0.2, "{highest}");
        assert!(
            base.position.y > surface - 0.5 && base.position.y < surface + 0.2,
            "{}",
            base.position.y
        );
    }

    #[test]
    fn an_item_in_water_does_not_fall_with_gravity() {
        let pool = Pool::column(BlockKind::Water);
        let (mut base, mut state) = item_at(Vec3::new(0.5, f64::from(SURFACE_Y - 2), 0.5));
        tick(&mut base, &mut state, &pool);
        assert!(base.velocity.y > 0.0, "{}", base.velocity.y);
        let expected = 5.000_000_237_487_257e-4 * f64::from(AIR_DRAG);
        assert!((base.velocity.y - expected).abs() < 1.0e-9);
    }

    #[test]
    fn an_item_in_lava_loses_five_percent_of_its_horizontal_speed_and_creeps_up() {
        let pool = Pool::column(BlockKind::Lava);
        let (mut base, mut state) = item_at(Vec3::new(0.5, f64::from(SURFACE_Y - 2), 0.5));
        base.velocity = Vec3::new(0.1, 0.0, 0.0);
        tick(&mut base, &mut state, &pool);
        let expected = 0.1 * 0.949_999_988_079_071 * f64::from(AIR_DRAG);
        assert!(
            (base.velocity.x - expected).abs() < 1.0e-9,
            "{}",
            base.velocity.x
        );
        assert!((base.velocity.y - 5.000_000_237_487_257e-4 * f64::from(AIR_DRAG)).abs() < 1.0e-12);
    }

    #[test]
    fn an_item_with_fast_upward_speed_in_water_gets_no_extra_lift() {
        let pool = Pool::column(BlockKind::Water);
        let (mut base, mut state) = item_at(Vec3::new(0.5, f64::from(SURFACE_Y - 3), 0.5));
        base.velocity = Vec3::new(0.0, 0.2, 0.0);
        tick(&mut base, &mut state, &pool);
        assert!((base.velocity.y - 0.2 * f64::from(AIR_DRAG)).abs() < 1.0e-9);
    }

    #[test]
    fn an_item_barely_touching_the_surface_falls_like_in_air() {
        let mut pool = Pool::floored(SURFACE_Y - 3);
        pool.fluid(BlockKind::Water, 0, SURFACE_Y - 2, 0, 7);
        let (mut base, mut state) = item_at(Vec3::new(0.5, f64::from(SURFACE_Y - 2) + 0.05, 0.5));
        tick(&mut base, &mut state, &pool);
        assert!(base.fluid.in_water);
        assert!(base.velocity.y < 0.0, "{}", base.velocity.y);
    }
}
