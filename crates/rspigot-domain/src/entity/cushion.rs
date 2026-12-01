use rspigot_blocks::{BlockKind, ShapeId, StateFlags};
use rspigot_entities::EntityKind;
use rspigot_nbt::{Compound, Tag};

use super::aabb::Aabb;
use super::base::EntityBase;
use super::data::{StateKind, SyncedValue};
use super::physics::BlockView;
use crate::{BlockPos, BlockStateId, Vec3};

pub const DATA_COLOR: u8 = 8;
pub const KEYS: &[&str] = &["block_pos", "color"];
pub const ANCHOR_DEPTH: f64 = 0.015625;
pub const ANCHOR_SCAN: f64 = -0.125;
pub const BLOCK_POS_RANGE: f64 = 16.0;
pub const LIGHTNING_DROP_INVULNERABLE_TICKS: i32 = 20;
pub const PLACE_RAYCAST_EPSILON: f64 = 0.001;

const DEFLATE: f64 = 1.0e-7;
const ITEM_SUFFIX: &str = "_cushion";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DyeColor {
    White,
    Orange,
    Magenta,
    LightBlue,
    Yellow,
    Lime,
    Pink,
    Gray,
    LightGray,
    Cyan,
    Purple,
    Blue,
    Brown,
    Green,
    Red,
    Black,
}

const COLORS: [DyeColor; 16] = [
    DyeColor::White,
    DyeColor::Orange,
    DyeColor::Magenta,
    DyeColor::LightBlue,
    DyeColor::Yellow,
    DyeColor::Lime,
    DyeColor::Pink,
    DyeColor::Gray,
    DyeColor::LightGray,
    DyeColor::Cyan,
    DyeColor::Purple,
    DyeColor::Blue,
    DyeColor::Brown,
    DyeColor::Green,
    DyeColor::Red,
    DyeColor::Black,
];

impl DyeColor {
    pub const fn id(self) -> u8 {
        self as u8
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Orange => "orange",
            Self::Magenta => "magenta",
            Self::LightBlue => "light_blue",
            Self::Yellow => "yellow",
            Self::Lime => "lime",
            Self::Pink => "pink",
            Self::Gray => "gray",
            Self::LightGray => "light_gray",
            Self::Cyan => "cyan",
            Self::Purple => "purple",
            Self::Blue => "blue",
            Self::Brown => "brown",
            Self::Green => "green",
            Self::Red => "red",
            Self::Black => "black",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        COLORS.iter().copied().find(|color| color.name() == name)
    }

    pub fn from_id(id: u8) -> Option<Self> {
        COLORS.get(usize::from(id)).copied()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CushionState {
    pub pos: BlockPos,
    pub ticks_since_check: i32,
}

pub fn define(base: &mut EntityBase) -> CushionState {
    base.data
        .define(DATA_COLOR, SyncedValue::State(StateKind::DyeColor, 0));
    CushionState {
        pos: BlockPos::new(0, 0, 0),
        ticks_since_check: 0,
    }
}

pub fn color(base: &EntityBase) -> DyeColor {
    u8::try_from(base.data.state(DATA_COLOR))
        .ok()
        .and_then(DyeColor::from_id)
        .unwrap_or(DyeColor::White)
}

pub fn set_color(base: &mut EntityBase, color: DyeColor) {
    base.data.set(
        DATA_COLOR,
        SyncedValue::State(StateKind::DyeColor, i32::from(color.id())),
    );
}

pub fn place(base: &mut EntityBase, state: &mut CushionState, position: Vec3) {
    base.position = position;
    base.old_position = position;
    base.needs_sync = true;
    state.pos = position.block();
}

pub fn read(nbt: &Compound, base: &mut EntityBase, state: &mut CushionState) {
    let here = base.position.block();
    state.pos = nbt
        .get_int_array("block_pos")
        .filter(|parts| parts.len() == 3)
        .map(|parts| BlockPos::new(parts[0], parts[1], parts[2]))
        .filter(|pos| distance_sqr(*pos, here) < BLOCK_POS_RANGE * BLOCK_POS_RANGE)
        .unwrap_or(here);
    let color = nbt
        .get_str("color")
        .and_then(DyeColor::from_name)
        .unwrap_or(DyeColor::White);
    set_color(base, color);
}

pub fn write(base: &EntityBase, state: &CushionState, out: &mut Compound) {
    out.insert(
        "block_pos",
        Tag::IntArray(vec![state.pos.x, state.pos.y, state.pos.z]),
    );
    out.insert("color", color(base).name());
}

fn distance_sqr(a: BlockPos, b: BlockPos) -> f64 {
    let (dx, dy, dz) = (
        f64::from(a.x) - f64::from(b.x),
        f64::from(a.y) - f64::from(b.y),
        f64::from(a.z) - f64::from(b.z),
    );
    dx * dx + dy * dy + dz * dz
}

pub fn cushion_item_name(color: DyeColor) -> String {
    format!("minecraft:{}{ITEM_SUFFIX}", color.name())
}

pub fn color_of_item(name: &str) -> Option<DyeColor> {
    name.strip_prefix("minecraft:")?
        .strip_suffix(ITEM_SUFFIX)
        .and_then(DyeColor::from_name)
}

pub fn wool_name(color: DyeColor) -> String {
    format!("minecraft:{}_wool", color.name())
}

pub fn spawn_box(point: Vec3) -> Aabb {
    let dimensions = EntityKind::Cushion.dimensions();
    Aabb::of_size(point, dimensions.width, dimensions.height)
}

pub fn can_be_placed_at(view: &impl BlockView, area: &Aabb) -> bool {
    would_survive_at(view, area) && !is_anchor_buried(view, area)
}

pub fn would_survive_at(view: &impl BlockView, area: &Aabb) -> bool {
    has_anchor_below(view, area) && !is_covered_by_suffocating_blocks(view, area)
}

fn cells(area: &Aabb) -> impl Iterator<Item = BlockPos> {
    let low = |v: f64| v.floor() as i32;
    let (x0, x1) = (low(area.min_x), low(area.max_x));
    let (y0, y1) = (low(area.min_y), low(area.max_y));
    let (z0, z1) = (low(area.min_z), low(area.max_z));
    (y0..=y1).flat_map(move |y| {
        (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| BlockPos::new(x, y, z)))
    })
}

fn anchor_shape(state: BlockStateId) -> &'static [rspigot_blocks::Aabb] {
    let passed = matches!(
        state.kind(),
        Some(BlockKind::Light | BlockKind::Water | BlockKind::Lava | BlockKind::BubbleColumn)
    );
    if state.is_air() || passed {
        return &[];
    }
    match state.collision_shape() {
        [] => ShapeId::FULL.boxes(),
        shape => shape,
    }
}

fn suffocating(state: BlockStateId) -> bool {
    let flags = state.flags();
    flags.contains(StateFlags::BLOCKS_MOTION) && flags.contains(StateFlags::FULL_COLLISION_CUBE)
}

fn shape_bounds(shape: &[rspigot_blocks::Aabb], pos: BlockPos) -> Option<Aabb> {
    let first = shape.first()?;
    let origin = Vec3::new(f64::from(pos.x), f64::from(pos.y), f64::from(pos.z));
    let bounds = shape.iter().fold(
        Aabb::new(
            first.min_x,
            first.min_y,
            first.min_z,
            first.max_x,
            first.max_y,
            first.max_z,
        ),
        |acc, b| {
            Aabb::new(
                acc.min_x.min(b.min_x),
                acc.min_y.min(b.min_y),
                acc.min_z.min(b.min_z),
                acc.max_x.max(b.max_x),
                acc.max_y.max(b.max_y),
                acc.max_z.max(b.max_z),
            )
        },
    );
    Some(bounds.move_by(origin))
}

fn has_anchor_below(view: &impl BlockView, area: &Aabb) -> bool {
    let anchor = Aabb::new(
        area.min_x,
        area.min_y - ANCHOR_DEPTH,
        area.min_z,
        area.max_x.next_down(),
        area.min_y,
        area.max_z.next_down(),
    );
    let scan = anchor.expand_towards(Vec3::new(0.0, ANCHOR_SCAN, 0.0));
    cells(&scan).any(|pos| {
        shape_bounds(anchor_shape(view.block_or_air(pos)), pos)
            .is_some_and(|bounds| bounds.intersects(&anchor))
    })
}

fn is_covered_by_suffocating_blocks(view: &impl BlockView, area: &Aabb) -> bool {
    cells(&area.deflate(DEFLATE)).all(|pos| suffocating(view.block_or_air(pos)))
}

fn is_anchor_buried(view: &impl BlockView, area: &Aabb) -> bool {
    let slice = Aabb::new(
        area.min_x,
        area.min_y,
        area.min_z,
        area.max_x,
        area.min_y + ANCHOR_DEPTH,
        area.max_z,
    )
    .deflate(DEFLATE);
    let mut covering: Vec<Aabb> = Vec::new();
    for pos in cells(&slice) {
        let origin = Vec3::new(f64::from(pos.x), f64::from(pos.y), f64::from(pos.z));
        for b in view.block_or_air(pos).collision_shape() {
            let moved =
                Aabb::new(b.min_x, b.min_y, b.min_z, b.max_x, b.max_y, b.max_z).move_by(origin);
            if moved.min_y <= slice.min_y && moved.max_y >= slice.max_y {
                covering.push(moved);
            }
        }
    }
    let mut xs = vec![slice.min_x, slice.max_x];
    let mut zs = vec![slice.min_z, slice.max_z];
    for b in &covering {
        xs.extend(
            [b.min_x, b.max_x]
                .into_iter()
                .filter(|v| *v > slice.min_x && *v < slice.max_x),
        );
        zs.extend(
            [b.min_z, b.max_z]
                .into_iter()
                .filter(|v| *v > slice.min_z && *v < slice.max_z),
        );
    }
    xs.sort_by(f64::total_cmp);
    zs.sort_by(f64::total_cmp);
    xs.windows(2).all(|x| {
        zs.windows(2).all(|z| {
            let (cx, cz) = ((x[0] + x[1]) / 2.0, (z[0] + z[1]) / 2.0);
            covering
                .iter()
                .any(|b| b.min_x <= cx && cx <= b.max_x && b.min_z <= cz && cz <= b.max_z)
        })
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use rspigot_blocks::BlockKind;
    use rspigot_nbt::{Compound, Tag};
    use uuid::Uuid;

    use super::*;
    use crate::entity::physics::BlockView;
    use crate::entity::{Aabb, EntityBase};
    use crate::{BlockPos, BlockStateId, EntityId, Vec3};

    struct World(HashMap<BlockPos, BlockStateId>);

    impl BlockView for World {
        fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
            Some(self.0.get(&pos).copied().unwrap_or(BlockStateId::AIR))
        }
    }

    fn stone_at(positions: &[(i32, i32, i32)]) -> World {
        World(
            positions
                .iter()
                .map(|(x, y, z)| (BlockPos::new(*x, *y, *z), BlockKind::Stone.default_state()))
                .collect(),
        )
    }

    fn fresh() -> (EntityBase, CushionState) {
        let mut base = EntityBase::new(
            EntityId(1),
            Uuid::from_u128(1),
            rspigot_entities::EntityKind::Cushion,
        );
        let state = define(&mut base);
        (base, state)
    }

    #[test]
    fn dye_colors_round_trip_ids_and_names() {
        assert_eq!(DyeColor::White.id(), 0);
        assert_eq!(DyeColor::Lime.id(), 5);
        assert_eq!(DyeColor::Black.id(), 15);
        assert_eq!(DyeColor::LightBlue.name(), "light_blue");
        for id in 0..16 {
            let color = DyeColor::from_id(id).unwrap();
            assert_eq!(color.id(), id);
            assert_eq!(DyeColor::from_name(color.name()), Some(color));
        }
        assert_eq!(DyeColor::from_id(16), None);
        assert_eq!(DyeColor::from_name("bogus"), None);
    }

    #[test]
    fn a_red_cushion_round_trips_its_nbt() {
        let (mut base, mut state) = fresh();
        set_color(&mut base, DyeColor::Red);
        state.pos = BlockPos::new(1, 64, 2);
        let mut out = Compound::new();
        write(&base, &state, &mut out);
        assert_eq!(out.get_str("color"), Some("red"));
        assert_eq!(out.get_int_array("block_pos"), Some(&[1, 64, 2][..]));
        let (mut again, mut again_state) = fresh();
        again.position = Vec3::new(1.5, 64.0, 2.5);
        read(&out, &mut again, &mut again_state);
        assert_eq!(color(&again), DyeColor::Red);
        assert_eq!(again_state.pos, BlockPos::new(1, 64, 2));
        assert_eq!(again.data.state(DATA_COLOR), 14);
    }

    #[test]
    fn a_missing_or_unknown_color_reads_white() {
        for nbt in [
            Compound::new().with("block_pos", Tag::IntArray(vec![1, 64, 2])),
            Compound::new().with("color", "bogus"),
        ] {
            let (mut base, mut state) = fresh();
            set_color(&mut base, DyeColor::Red);
            read(&nbt, &mut base, &mut state);
            assert_eq!(color(&base), DyeColor::White);
        }
    }

    #[test]
    fn a_far_block_pos_falls_back_to_the_position() {
        let (mut base, mut state) = fresh();
        base.position = Vec3::new(100.5, 64.0, 100.5);
        let nbt = Compound::new().with("block_pos", Tag::IntArray(vec![0, 64, 0]));
        read(&nbt, &mut base, &mut state);
        assert_eq!(state.pos, BlockPos::new(100, 64, 100));
    }

    #[test]
    fn the_color_is_synced_at_index_eight() {
        let (base, _) = fresh();
        assert_eq!(
            base.data.get(DATA_COLOR),
            Some(&crate::entity::SyncedValue::State(
                crate::entity::StateKind::DyeColor,
                0
            ))
        );
    }

    #[test]
    fn item_and_wool_names_follow_the_color() {
        assert_eq!(
            cushion_item_name(DyeColor::LightGray),
            "minecraft:light_gray_cushion"
        );
        assert_eq!(wool_name(DyeColor::Pink), "minecraft:pink_wool");
        assert_eq!(
            color_of_item("minecraft:cyan_cushion"),
            Some(DyeColor::Cyan)
        );
        assert_eq!(color_of_item("minecraft:stone"), None);
    }

    #[test]
    fn the_spawn_box_is_one_by_a_quarter_on_the_point() {
        let area = spawn_box(Vec3::new(2.5, 64.0, 2.5));
        assert_eq!(area, Aabb::new(2.0, 64.0, 2.0, 3.0, 64.25, 3.0));
    }

    #[test]
    fn a_cushion_can_be_placed_on_a_stone_column() {
        let world = stone_at(&[(2, 63, 2), (2, 62, 2)]);
        let area = spawn_box(Vec3::new(2.5, 64.0, 2.5));
        assert!(can_be_placed_at(&world, &area));
        assert!(would_survive_at(&world, &area));
    }

    #[test]
    fn a_cushion_over_air_cannot_be_placed() {
        let world = stone_at(&[]);
        let area = spawn_box(Vec3::new(2.5, 64.0, 2.5));
        assert!(!can_be_placed_at(&world, &area));
        assert!(!would_survive_at(&world, &area));
    }

    #[test]
    fn a_cushion_buried_in_a_full_block_cannot_be_placed() {
        let world = stone_at(&[(2, 63, 2), (2, 64, 2)]);
        let area = spawn_box(Vec3::new(2.5, 64.0, 2.5));
        assert!(!can_be_placed_at(&world, &area));
    }

    #[test]
    fn a_cushion_covered_by_suffocating_blocks_does_not_survive() {
        let world = stone_at(&[(2, 63, 2), (2, 64, 2)]);
        let area = spawn_box(Vec3::new(2.5, 64.0, 2.5));
        assert!(!would_survive_at(&world, &area));
    }

    #[test]
    fn a_slab_below_still_anchors_a_cushion_resting_on_it() {
        let mut world = stone_at(&[]);
        world.0.insert(
            BlockPos::new(2, 63, 2),
            BlockKind::StoneSlab.default_state(),
        );
        let high = spawn_box(Vec3::new(2.5, 63.5, 2.5));
        assert!(can_be_placed_at(&world, &high));
        let low = spawn_box(Vec3::new(2.5, 64.0, 2.5));
        assert!(!can_be_placed_at(&world, &low));
    }

    #[test]
    fn a_partly_supported_cushion_survives_on_the_edge_of_a_block() {
        let world = stone_at(&[(2, 63, 2)]);
        let area = spawn_box(Vec3::new(3.25, 64.0, 2.5));
        assert!(would_survive_at(&world, &area));
    }

    #[test]
    fn water_is_not_an_anchor() {
        let mut world = stone_at(&[]);
        world
            .0
            .insert(BlockPos::new(2, 63, 2), BlockKind::Water.default_state());
        let area = spawn_box(Vec3::new(2.5, 64.0, 2.5));
        assert!(!would_survive_at(&world, &area));
    }
}
