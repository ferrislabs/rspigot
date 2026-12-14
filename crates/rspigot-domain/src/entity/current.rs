use rspigot_blocks::{BlockKind, Face, StateFlags, Support};
use rspigot_entities::EntityKind;

use super::base::EntityBase;
use super::physics::{BlockView, has_tag, mth_floor};
use crate::{BlockPos, BlockStateId, Vec3};

pub const WATER_PUSH: f64 = 0.014;
pub const LAVA_PUSH: f64 = 0.002_333_333_333_333_333_5;
pub const FAST_LAVA_PUSH: f64 = 0.007;
const INTERACTION_INSET: f64 = 0.001;
const FULL_PUSH_DEPTH: f64 = 0.4;
const MIN_PUSH_SPEED: f64 = 0.003;
const MIN_PUSH: f64 = 0.004_500_000_000_000_000_5;
const MIN_CURRENT_SQR: f64 = 9.999_999_747_378_752e-6;
const FALLING_PULL: f64 = -6.0;
const BELOW_EDGE_HEIGHT: f32 = 0.888_888_9;
const FULL_AMOUNT: i32 = 8;
const AMOUNT_DIVISOR: f32 = 9.0;
const BLOCKS_FLUID_FLOW: &str = "minecraft:blocks_fluid_flow";
const HORIZONTAL: [Face; 4] = [Face::North, Face::East, Face::South, Face::West];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liquid {
    Water,
    Lava,
}

impl Liquid {
    const ALL: [Self; 2] = [Self::Water, Self::Lava];

    fn flags(self) -> StateFlags {
        match self {
            Self::Water => StateFlags::WATER,
            Self::Lava => StateFlags::LAVA,
        }
    }

    fn kind(self) -> BlockKind {
        match self {
            Self::Water => BlockKind::Water,
            Self::Lava => BlockKind::Lava,
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::Water => 0,
            Self::Lava => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sample {
    liquid: Liquid,
    amount: i32,
    source: bool,
    falling: bool,
}

impl Sample {
    fn own_height(self) -> f32 {
        self.amount as f32 / AMOUNT_DIVISOR
    }

    fn tracker(self) -> usize {
        self.liquid.index() * 2 + usize::from(self.source)
    }
}

fn sample(state: BlockStateId, liquid: Liquid) -> Option<Sample> {
    if !state.flags().contains(liquid.flags()) {
        return None;
    }
    if state.kind() != Some(liquid.kind()) {
        return Some(Sample {
            liquid,
            amount: FULL_AMOUNT,
            source: true,
            falling: false,
        });
    }
    let level = state
        .property("level")
        .and_then(|level| level.parse::<i32>().ok())
        .unwrap_or(0);
    Some(Sample {
        liquid,
        amount: if level >= FULL_AMOUNT {
            FULL_AMOUNT
        } else {
            FULL_AMOUNT - level
        },
        source: level == 0,
        falling: level >= FULL_AMOUNT,
    })
}

fn sample_any(state: BlockStateId) -> Option<Sample> {
    Liquid::ALL
        .into_iter()
        .find_map(|liquid| sample(state, liquid))
}

fn affects_flow(state: BlockStateId, sampled: Option<Sample>) -> bool {
    sampled.is_some() || !state.flags().has_fluid()
}

fn is_ice(state: BlockStateId) -> bool {
    matches!(state.kind(), Some(BlockKind::Ice | BlockKind::FrostedIce))
}

fn is_solid_face(view: &impl BlockView, pos: BlockPos, face: Face, liquid: Liquid) -> bool {
    let state = view.block_or_air(pos);
    if sample(state, liquid).is_some() {
        return false;
    }
    if is_ice(state) {
        return false;
    }
    state.is_face_sturdy(face, Support::Full)
}

fn flow_of(view: &impl BlockView, pos: BlockPos, here: Sample) -> Vec3 {
    let liquid = here.liquid;
    let own = here.own_height();
    let mut x = 0.0f64;
    let mut z = 0.0f64;
    for face in HORIZONTAL {
        let (dx, _, dz) = face.offset();
        let neighbour = pos.offset(dx, 0, dz);
        let state = view.block_or_air(neighbour);
        let sampled = sample(state, liquid);
        if !affects_flow(state, sampled) {
            continue;
        }
        let mut other = sampled.map_or(0.0, Sample::own_height);
        let mut delta = 0.0f32;
        if other == 0.0 {
            if !has_tag(state, BLOCKS_FLUID_FLOW) {
                let below_state = view.block_or_air(neighbour.offset(0, -1, 0));
                let below = sample(below_state, liquid);
                if affects_flow(below_state, below) {
                    other = below.map_or(0.0, Sample::own_height);
                    if other > 0.0 {
                        delta = own - (other - BELOW_EDGE_HEIGHT);
                    }
                }
            }
        } else if other > 0.0 {
            delta = own - other;
        }
        if delta != 0.0 {
            x += f64::from(dx as f32 * delta);
            z += f64::from(dz as f32 * delta);
        }
    }
    let mut vector = Vec3::new(x, 0.0, z);
    if here.falling {
        for face in HORIZONTAL {
            let (dx, _, dz) = face.offset();
            let neighbour = pos.offset(dx, 0, dz);
            if is_solid_face(view, neighbour, face, liquid)
                || is_solid_face(view, neighbour.offset(0, 1, 0), face, liquid)
            {
                vector = vector.normalize() + Vec3::new(0.0, FALLING_PULL, 0.0);
                break;
            }
        }
    }
    vector.normalize()
}

pub fn flow(view: &impl BlockView, pos: BlockPos, liquid: Liquid) -> Option<Vec3> {
    let here = sample(view.block_or_air(pos), liquid)?;
    Some(flow_of(view, pos, here))
}

pub fn is_pushed_by_fluid(base: &EntityBase) -> bool {
    let kind = base.kind;
    if kind.extends("WaterAnimal")
        || kind.extends("AgeableWaterCreature")
        || kind.extends("AbstractNautilus")
        || matches!(
            kind,
            EntityKind::Frog | EntityKind::Axolotl | EntityKind::Turtle
        )
    {
        return false;
    }
    if kind == EntityKind::Drowned {
        return !base.shared_flag(super::species::drowned::SWIMMING_FLAG);
    }
    if kind.extends("AbstractArrow") {
        return !super::arrow::in_ground(base);
    }
    true
}

#[derive(Default, Clone, Copy)]
struct Accumulator {
    height: f64,
    sum: Vec3,
    count: u32,
}

impl Accumulator {
    fn resulting_push(&self, base: &EntityBase, factor: f64) -> Option<Vec3> {
        if self.count == 0 || self.sum.length_sqr() < MIN_CURRENT_SQR {
            return None;
        }
        let direction = self.sum.normalize();
        let mut push = direction.scale(factor);
        let velocity = base.velocity;
        if velocity.x.abs() < MIN_PUSH_SPEED
            && velocity.z.abs() < MIN_PUSH_SPEED
            && push.length() < MIN_PUSH
        {
            push = push.normalize().scale(MIN_PUSH);
        }
        Some(push)
    }
}

fn range(min: f64, max: f64) -> std::ops::RangeInclusive<i32> {
    mth_floor(min)..=(max.ceil() as i32 - 1)
}

fn height_of(view: &impl BlockView, pos: BlockPos, here: Sample) -> f64 {
    let above = view.block_or_air(pos.offset(0, 1, 0));
    if above.flags().contains(here.liquid.flags()) {
        1.0
    } else {
        f64::from(here.own_height())
    }
}

fn accumulate(base: &EntityBase, view: &impl BlockView) -> [Accumulator; 2] {
    let bounds = base.bounding_box();
    let area = bounds.deflate(INTERACTION_INSET);
    let mut trackers = [0.0f64; 4];
    let mut accumulators = [Accumulator::default(); 2];
    for x in range(area.min_x, area.max_x) {
        for y in range(area.min_y, area.max_y) {
            for z in range(area.min_z, area.max_z) {
                let pos = BlockPos::new(x, y, z);
                let Some(here) = sample_any(view.block_or_air(pos)) else {
                    continue;
                };
                let top = f64::from(y) + height_of(view, pos, here);
                if top < area.min_y {
                    continue;
                }
                let tracker = &mut trackers[here.tracker()];
                *tracker = tracker.max(top - bounds.min_y);
                let accumulator = &mut accumulators[here.liquid.index()];
                accumulator.height = tracker.max(accumulator.height);
                let mut current = flow_of(view, pos, here);
                if accumulator.height < FULL_PUSH_DEPTH {
                    current = current.scale(accumulator.height);
                }
                accumulator.sum = accumulator.sum + current;
                accumulator.count += 1;
            }
        }
    }
    accumulators
}

pub fn apply(base: &mut EntityBase, view: &impl BlockView, fast_lava: bool) {
    if !base.fluid.in_liquid() || !is_pushed_by_fluid(base) {
        return;
    }
    let accumulators = accumulate(base, view);
    if base.fluid.in_water
        && let Some(push) = accumulators[Liquid::Water.index()].resulting_push(base, WATER_PUSH)
    {
        base.velocity = base.velocity + push;
    }
    if base.fluid.in_lava() {
        let factor = if fast_lava { FAST_LAVA_PUSH } else { LAVA_PUSH };
        if let Some(push) = accumulators[Liquid::Lava.index()].resulting_push(base, factor) {
            base.velocity = base.velocity + push;
        }
    }
}

#[cfg(test)]
mod tests {
    use rspigot_blocks::BlockKind;
    use rspigot_entities::EntityKind;
    use rustc_hash::FxHashMap;
    use uuid::Uuid;

    use super::*;
    use crate::{BlockStateId, EntityId};

    const FLOOR_Y: i32 = 63;
    const SURFACE_Y: i32 = 64;

    #[derive(Default)]
    struct Grid {
        blocks: FxHashMap<BlockPos, BlockStateId>,
    }

    impl Grid {
        fn floored() -> Self {
            let mut grid = Self::default();
            for x in -6..12 {
                for z in -6..12 {
                    grid.set(x, FLOOR_Y, z, BlockKind::Stone.default_state());
                }
            }
            grid
        }

        fn set(&mut self, x: i32, y: i32, z: i32, state: BlockStateId) {
            self.blocks.insert(BlockPos::new(x, y, z), state);
        }

        fn water(&mut self, x: i32, y: i32, z: i32, level: u8) {
            let level = level.to_string();
            let state = BlockKind::Water
                .state_with(&[("level", level.as_str())])
                .unwrap_or_default();
            self.set(x, y, z, state);
        }

        fn lava(&mut self, x: i32, y: i32, z: i32, level: u8) {
            let level = level.to_string();
            let state = BlockKind::Lava
                .state_with(&[("level", level.as_str())])
                .unwrap_or_default();
            self.set(x, y, z, state);
        }

        fn stone(&mut self, x: i32, y: i32, z: i32) {
            self.set(x, y, z, BlockKind::Stone.default_state());
        }
    }

    impl BlockView for Grid {
        fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
            Some(self.blocks.get(&pos).copied().unwrap_or(BlockStateId::AIR))
        }
    }

    fn assert_vec(actual: Vec3, expected: Vec3) {
        assert!(
            (actual.x - expected.x).abs() < 1.0e-6
                && (actual.y - expected.y).abs() < 1.0e-6
                && (actual.z - expected.z).abs() < 1.0e-6,
            "{actual:?} != {expected:?}"
        );
    }

    fn flow_at(grid: &Grid, x: i32, z: i32) -> Vec3 {
        flow(grid, BlockPos::new(x, SURFACE_Y, z), Liquid::Water).unwrap_or(Vec3::ZERO)
    }

    #[test]
    fn a_block_without_that_fluid_has_no_flow() {
        let mut grid = Grid::floored();
        grid.lava(0, SURFACE_Y, 0, 0);
        assert_eq!(
            flow(&grid, BlockPos::new(0, SURFACE_Y, 0), Liquid::Water),
            None
        );
        assert_eq!(
            flow(&grid, BlockPos::new(3, SURFACE_Y, 3), Liquid::Water),
            None
        );
        assert!(flow(&grid, BlockPos::new(0, SURFACE_Y, 0), Liquid::Lava).is_some());
    }

    #[test]
    fn flow_follows_a_slope_towards_the_lower_neighbour() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 2);
        grid.water(1, SURFACE_Y, 0, 4);
        grid.water(-1, SURFACE_Y, 0, 0);
        assert_vec(flow_at(&grid, 0, 0), Vec3::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn flow_adds_the_drops_of_two_sides_into_a_diagonal() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 2);
        grid.water(1, SURFACE_Y, 0, 4);
        grid.water(0, SURFACE_Y, 1, 4);
        let half = std::f64::consts::FRAC_1_SQRT_2;
        assert_vec(flow_at(&grid, 0, 0), Vec3::new(half, 0.0, half));
    }

    #[test]
    fn flow_heads_for_an_edge_where_water_is_below_the_neighbour_column() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 0);
        grid.water(1, SURFACE_Y - 1, 0, 0);
        grid.stone(-1, SURFACE_Y - 1, 0);
        assert_vec(flow_at(&grid, 0, 0), Vec3::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn flow_into_a_corner_drop_points_diagonally() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 0);
        grid.water(1, SURFACE_Y - 1, 0, 0);
        grid.water(0, SURFACE_Y - 1, 1, 0);
        let half = std::f64::consts::FRAC_1_SQRT_2;
        assert_vec(flow_at(&grid, 0, 0), Vec3::new(half, 0.0, half));
    }

    #[test]
    fn a_source_next_to_a_wall_flows_only_away_from_the_open_side() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 0);
        grid.stone(1, SURFACE_Y, 0);
        assert_vec(flow_at(&grid, 0, 0), Vec3::ZERO);
        grid.water(-1, SURFACE_Y, 0, 4);
        assert_vec(flow_at(&grid, 0, 0), Vec3::new(-1.0, 0.0, 0.0));
    }

    #[test]
    fn a_wall_does_not_let_the_neighbour_below_pull_the_flow() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 0);
        grid.stone(1, SURFACE_Y, 0);
        grid.water(1, SURFACE_Y - 1, 0, 0);
        assert_vec(flow_at(&grid, 0, 0), Vec3::ZERO);
    }

    #[test]
    fn falling_water_against_a_solid_face_is_pulled_straight_down() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 8);
        assert_vec(flow_at(&grid, 0, 0), Vec3::ZERO);
        grid.stone(0, SURFACE_Y, -1);
        assert_vec(flow_at(&grid, 0, 0), Vec3::new(0.0, -1.0, 0.0));
    }

    #[test]
    fn falling_water_beside_a_flowing_neighbour_keeps_a_horizontal_part() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 8);
        grid.water(1, SURFACE_Y, 0, 4);
        grid.stone(0, SURFACE_Y, -1);
        let expected = Vec3::new(1.0, -6.0, 0.0).normalize();
        assert_vec(flow_at(&grid, 0, 0), expected);
    }

    #[test]
    fn a_neighbour_of_the_same_liquid_is_not_a_solid_face() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 8);
        grid.water(0, SURFACE_Y, -1, 0);
        assert!(flow_at(&grid, 0, 0).y > -0.5);
    }

    #[test]
    fn ice_is_not_a_solid_face_for_falling_water() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 8);
        grid.set(0, SURFACE_Y, -1, BlockKind::Ice.default_state());
        assert_vec(flow_at(&grid, 0, 0), Vec3::ZERO);
    }

    #[test]
    fn lava_has_its_own_flow() {
        let mut grid = Grid::floored();
        grid.lava(0, SURFACE_Y, 0, 1);
        grid.lava(1, SURFACE_Y, 0, 3);
        let flow = flow(&grid, BlockPos::new(0, SURFACE_Y, 0), Liquid::Lava);
        assert_vec(flow.unwrap_or(Vec3::ZERO), Vec3::new(1.0, 0.0, 0.0));
    }

    fn entity(kind: EntityKind) -> EntityBase {
        EntityBase::new(EntityId(1), Uuid::from_u128(1), kind)
    }

    #[test]
    fn water_animals_and_amphibians_are_not_pushed_but_land_mobs_are() {
        for kind in [
            EntityKind::Cod,
            EntityKind::Salmon,
            EntityKind::TropicalFish,
            EntityKind::Pufferfish,
            EntityKind::Tadpole,
            EntityKind::Squid,
            EntityKind::GlowSquid,
            EntityKind::Dolphin,
            EntityKind::Frog,
            EntityKind::Axolotl,
            EntityKind::Turtle,
            EntityKind::Nautilus,
            EntityKind::ZombieNautilus,
        ] {
            assert!(!is_pushed_by_fluid(&entity(kind)), "{kind:?}");
        }
        for kind in [
            EntityKind::Cow,
            EntityKind::Zombie,
            EntityKind::Item,
            EntityKind::ExperienceOrb,
            EntityKind::Guardian,
            EntityKind::Creeper,
        ] {
            assert!(is_pushed_by_fluid(&entity(kind)), "{kind:?}");
        }
    }

    #[test]
    fn a_drowned_is_pushed_only_while_not_swimming() {
        let mut drowned = entity(EntityKind::Drowned);
        assert!(is_pushed_by_fluid(&drowned));
        drowned.set_shared_flag(super::super::species::drowned::SWIMMING_FLAG, true);
        assert!(!is_pushed_by_fluid(&drowned));
    }

    #[test]
    fn an_arrow_stuck_in_the_ground_is_not_pushed() {
        let mut arrow = entity(EntityKind::Arrow);
        let _state = super::super::arrow::ArrowState::new(&mut arrow, 1);
        assert!(is_pushed_by_fluid(&arrow));
        super::super::arrow::set_in_ground(&mut arrow, true);
        assert!(!is_pushed_by_fluid(&arrow));
    }

    fn stream() -> Grid {
        let mut grid = Grid::floored();
        for x in 0..6 {
            grid.water(x, SURFACE_Y, 0, x as u8);
        }
        grid
    }

    fn wade(kind: EntityKind, grid: &Grid) -> EntityBase {
        let mut base = entity(kind);
        base.position = Vec3::new(2.5, f64::from(SURFACE_Y), 0.5);
        super::super::fluid::update(&mut base, grid);
        base
    }

    #[test]
    fn a_mob_standing_in_flowing_water_is_pushed_along_the_flow() {
        let grid = stream();
        let mut cow = wade(EntityKind::Cow, &grid);
        assert!(cow.fluid.in_water);
        apply(&mut cow, &grid, false);
        assert_vec(cow.velocity, Vec3::new(WATER_PUSH, 0.0, 0.0));
    }

    #[test]
    fn a_fish_in_the_same_water_is_not_pushed() {
        let grid = stream();
        let mut cod = wade(EntityKind::Cod, &grid);
        assert!(cod.fluid.in_water);
        apply(&mut cod, &grid, false);
        assert_eq!(cod.velocity, Vec3::ZERO);
    }

    #[test]
    fn a_mob_in_still_water_gets_no_push() {
        let mut grid = Grid::floored();
        grid.water(2, SURFACE_Y, 0, 0);
        let mut cow = wade(EntityKind::Cow, &grid);
        assert!(cow.fluid.in_water);
        apply(&mut cow, &grid, false);
        assert_eq!(cow.velocity, Vec3::ZERO);
    }

    #[test]
    fn a_mob_out_of_the_water_gets_no_push() {
        let grid = stream();
        let mut cow = wade(EntityKind::Cow, &grid);
        cow.position = Vec3::new(2.5, 66.0, 0.5);
        super::super::fluid::update(&mut cow, &grid);
        apply(&mut cow, &grid, false);
        assert_eq!(cow.velocity, Vec3::ZERO);
    }

    #[test]
    fn the_flow_of_every_block_under_the_mob_is_summed_then_normalised() {
        let mut grid = Grid::floored();
        grid.water(0, SURFACE_Y, 0, 2);
        grid.water(1, SURFACE_Y, 0, 4);
        grid.water(0, SURFACE_Y, 1, 4);
        grid.water(0, SURFACE_Y, -1, 0);
        let mut cow = entity(EntityKind::Cow);
        cow.position = Vec3::new(0.99, f64::from(SURFACE_Y), 0.5);
        super::super::fluid::update(&mut cow, &grid);
        apply(&mut cow, &grid, false);
        assert!(cow.velocity.horizontal_distance_sqr() > 0.0);
        let speed = cow.velocity.length();
        assert!((speed - WATER_PUSH).abs() < 1.0e-9, "{speed}");
    }

    #[test]
    fn a_shallow_stream_still_pushes_a_mob_at_the_full_rate() {
        let mut grid = Grid::floored();
        grid.water(2, SURFACE_Y, 0, 7);
        grid.water(3, SURFACE_Y, 0, 7);
        grid.water(1, SURFACE_Y, 0, 0);
        let mut cow = wade(EntityKind::Cow, &grid);
        let depth = cow.fluid.water_height;
        assert!(depth < 0.4, "{depth}");
        apply(&mut cow, &grid, false);
        assert!(cow.velocity.x > 0.0);
        assert!((cow.velocity.length() - WATER_PUSH).abs() < 1.0e-9);
    }

    #[test]
    fn a_slow_mob_in_lava_gets_the_minimum_push_and_a_fast_one_does_not() {
        let mut grid = Grid::floored();
        for x in 0..4 {
            grid.lava(x, SURFACE_Y, 0, x as u8);
        }
        let mut slow = wade(EntityKind::Cow, &grid);
        assert!(slow.fluid.in_lava());
        apply(&mut slow, &grid, false);
        assert_vec(slow.velocity, Vec3::new(0.0045, 0.0, 0.0));
        let mut fast = wade(EntityKind::Cow, &grid);
        fast.velocity = Vec3::new(0.2, 0.0, 0.0);
        apply(&mut fast, &grid, false);
        assert_vec(fast.velocity, Vec3::new(0.2 + LAVA_PUSH, 0.0, 0.0));
    }

    #[test]
    fn fast_lava_pushes_harder_than_overworld_lava() {
        let mut grid = Grid::floored();
        for x in 0..4 {
            grid.lava(x, SURFACE_Y, 0, x as u8);
        }
        let mut cow = wade(EntityKind::Cow, &grid);
        apply(&mut cow, &grid, true);
        assert_vec(cow.velocity, Vec3::new(FAST_LAVA_PUSH, 0.0, 0.0));
    }

    #[test]
    fn a_trident_and_a_spectral_arrow_stuck_in_the_ground_are_not_pushed() {
        for kind in [EntityKind::Trident, EntityKind::SpectralArrow] {
            let mut stuck = entity(kind);
            let _state = super::super::arrow::ArrowState::new(&mut stuck, 1);
            assert!(is_pushed_by_fluid(&stuck), "{kind:?}");
            super::super::arrow::set_in_ground(&mut stuck, true);
            assert!(!is_pushed_by_fluid(&stuck), "{kind:?}");
        }
    }

    #[test]
    fn boats_minecarts_projectiles_and_primed_tnt_are_pushed() {
        for kind in [
            EntityKind::OakBoat,
            EntityKind::BambooRaft,
            EntityKind::Minecart,
            EntityKind::Snowball,
            EntityKind::Fireball,
            EntityKind::WindCharge,
            EntityKind::ShulkerBullet,
            EntityKind::FireworkRocket,
            EntityKind::Tnt,
        ] {
            assert!(is_pushed_by_fluid(&entity(kind)), "{kind:?}");
        }
    }
}
