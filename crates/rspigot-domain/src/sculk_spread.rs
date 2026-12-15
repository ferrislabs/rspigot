use std::collections::HashMap;

use rspigot_blocks::{BlockKind, Face, StateFlags, Support};
use rspigot_nbt::{Compound, Tag};

use crate::entity::physics::has_tag;
use crate::entity::step_sound;
use crate::{BlockPos, BlockStateId};

pub const CATALYST_RANGE: i32 = 8;
pub const GROWTH_SPAWN_COST: i32 = 10;
pub const NO_GROWTH_RADIUS: i32 = 4;
pub const CHARGE_DECAY_RATE: i32 = 10;
pub const ADDITIONAL_DECAY_RATE: i32 = 5;
pub const MAX_GROWTH_RATE_RADIUS: i32 = 24;
pub const MAX_CURSORS: usize = 32;
pub const MAX_CURSOR_CHARGE: i32 = 1000;
pub const MAX_CURSOR_DISTANCE: i32 = 1024;
pub const SHRIEKER_PLACEMENT_RATE: i32 = 11;
pub const BLOOM_TICKS: u64 = 8;
pub const CHARGE_LEVEL_EVENT: i32 = 3006;
pub const REPLACEABLE_TAG: &str = "minecraft:sculk_replaceable";
pub const BLOOM_SOUND: &str = "minecraft:block.sculk_catalyst.bloom";
pub const SPREAD_SOUND: &str = "minecraft:block.sculk.spread";
pub const CURSORS_KEY: &str = "cursors";
const GROWTH_INHIBITORS_TAG: &str = "minecraft:sculk_growth_inhibitors";
const FIRE_TAG: &str = "minecraft:fire";
const INHIBITOR_REACH_HORIZONTAL: i32 = 4;
const INHIBITOR_REACH_UP: i32 = 2;
const INHIBITORS_ALLOWED: usize = 2;
const MAX_DECAY_FACTOR: f32 = 0.5;
const CHARGE_EVENT_DIVISOR: f64 = 2.299_999_952_316_284;
const CHARGE_EVENT_SHIFT: u32 = 6;
const INITIAL_DECAY_DELAY: i32 = 1;
const SPREAD_DELAY: i32 = 1;
const PACKED_POS_LEN: usize = 3;
const NON_CORNER_NEIGHBOURS: usize = 18;

const FACE_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FaceSet(pub u8);

impl FaceSet {
    pub const fn contains(self, face: Face) -> bool {
        self.0 & (1 << face as u8) != 0
    }

    pub const fn with(self, face: Face) -> Self {
        Self(self.0 | (1 << face as u8))
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Face> {
        Face::ALL
            .into_iter()
            .filter(move |face| self.contains(*face))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub pos: BlockPos,
    pub charge: i32,
    pub decay_delay: i32,
    pub update_delay: i32,
    pub facings: Option<FaceSet>,
}

impl Cursor {
    pub const fn new(pos: BlockPos, charge: i32) -> Self {
        Self {
            pos,
            charge,
            decay_delay: INITIAL_DECAY_DELAY,
            update_delay: 0,
            facings: None,
        }
    }

    fn merge_with(&mut self, other: &mut Self) {
        self.charge += other.charge;
        other.charge = 0;
        self.update_delay = self.update_delay.min(other.update_delay);
    }
}

pub trait SculkLevel {
    fn state(&self, pos: BlockPos) -> Option<BlockStateId>;
    fn place_spread(&mut self, source: BlockPos, pos: BlockPos, state: BlockStateId) -> bool;
    fn set(&mut self, pos: BlockPos, state: BlockStateId);
    fn play(&mut self, pos: BlockPos, sound: &'static str);
    fn roll(&mut self, bound: i32) -> i32;
}

fn state_or_air<L: SculkLevel>(level: &L, pos: BlockPos) -> BlockStateId {
    level.state(pos).unwrap_or(BlockStateId::AIR)
}

fn step(pos: BlockPos, face: Face) -> BlockPos {
    let (dx, dy, dz) = face.offset();
    pos.offset(dx, dy, dz)
}

fn distance_squared(a: BlockPos, b: BlockPos) -> i64 {
    let (dx, dy, dz) = (
        i64::from(a.x - b.x),
        i64::from(a.y - b.y),
        i64::from(a.z - b.z),
    );
    dx * dx + dy * dy + dz * dz
}

fn manhattan(a: BlockPos, b: BlockPos) -> i32 {
    (a.x - b.x).abs() + (a.y - b.y).abs() + (a.z - b.z).abs()
}

fn shuffle<T, L: SculkLevel>(items: &mut [T], level: &mut L) {
    for bound in (2..=items.len()).rev() {
        let pick = level.roll(bound as i32) as usize;
        items.swap(bound - 1, pick);
    }
}

fn is_vein(state: BlockStateId) -> bool {
    state.kind() == Some(BlockKind::SculkVein)
}

fn is_sculk_behaviour(state: BlockStateId) -> bool {
    matches!(state.kind(), Some(BlockKind::Sculk | BlockKind::SculkVein))
}

pub fn has_face(state: BlockStateId, face: Face) -> bool {
    is_vein(state) && state.property(FACE_NAMES[face as usize]) == Some("true")
}

pub fn available_faces(state: BlockStateId) -> FaceSet {
    if !is_vein(state) {
        return FaceSet::default();
    }
    Face::ALL
        .into_iter()
        .filter(|face| has_face(state, *face))
        .fold(FaceSet::default(), FaceSet::with)
}

fn with_face(state: BlockStateId, face: Face, value: bool) -> BlockStateId {
    state
        .with_property(
            FACE_NAMES[face as usize],
            if value { "true" } else { "false" },
        )
        .unwrap_or(state)
}

fn waterlogged(state: BlockStateId) -> BlockStateId {
    state.with_property("waterlogged", "true").unwrap_or(state)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fluid {
    None,
    Source,
    Flowing,
    Lava,
}

fn fluid_of(state: BlockStateId) -> Fluid {
    match state.kind() {
        Some(BlockKind::Water) => {
            if state.property("level") == Some("0") {
                Fluid::Source
            } else {
                Fluid::Flowing
            }
        }
        Some(BlockKind::Lava) => Fluid::Lava,
        Some(
            BlockKind::Kelp
            | BlockKind::KelpPlant
            | BlockKind::Seagrass
            | BlockKind::TallSeagrass
            | BlockKind::BubbleColumn,
        ) => Fluid::Source,
        _ if state.property("waterlogged") == Some("true") => Fluid::Source,
        _ => Fluid::None,
    }
}

fn can_attach_to_state(face: Face, behind: BlockStateId) -> bool {
    behind.is_face_sturdy(face.opposite(), Support::Full)
}

fn can_attach_to<L: SculkLevel>(level: &L, pos: BlockPos, face: Face) -> bool {
    can_attach_to_state(face, state_or_air(level, step(pos, face)))
}

fn is_valid_state_for_placement<L: SculkLevel>(
    level: &L,
    existing: BlockStateId,
    pos: BlockPos,
    face: Face,
) -> bool {
    if is_vein(existing) && has_face(existing, face) {
        return false;
    }
    can_attach_to(level, pos, face)
}

fn state_for_placement<L: SculkLevel>(
    level: &L,
    existing: BlockStateId,
    pos: BlockPos,
    face: Face,
) -> Option<BlockStateId> {
    if !is_valid_state_for_placement(level, existing, pos, face) {
        return None;
    }
    let base = if is_vein(existing) {
        existing
    } else if fluid_of(existing) == Fluid::Source {
        waterlogged(BlockKind::SculkVein.default_state())
    } else {
        BlockKind::SculkVein.default_state()
    };
    Some(with_face(base, face, true))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SpreadPos {
    pos: BlockPos,
    face: Face,
    source: BlockPos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpreadType {
    SamePosition,
    SamePlane,
    WrapAround,
}

const DEFAULT_SPREAD_ORDER: [SpreadType; 3] = [
    SpreadType::SamePosition,
    SpreadType::SamePlane,
    SpreadType::WrapAround,
];
const SAME_SPACE_ORDER: [SpreadType; 1] = [SpreadType::SamePosition];

fn spread_pos(kind: SpreadType, pos: BlockPos, spread: Face, starting: Face) -> SpreadPos {
    match kind {
        SpreadType::SamePosition => SpreadPos {
            pos,
            face: spread,
            source: pos,
        },
        SpreadType::SamePlane => SpreadPos {
            pos: step(pos, spread),
            face: starting,
            source: pos,
        },
        SpreadType::WrapAround => SpreadPos {
            pos: step(step(pos, spread), starting),
            face: spread.opposite(),
            source: pos,
        },
    }
}

fn axis(face: Face) -> u8 {
    match face {
        Face::Down | Face::Up => 0,
        Face::North | Face::South => 1,
        Face::West | Face::East => 2,
    }
}

fn state_can_be_replaced<L: SculkLevel>(
    level: &L,
    source: BlockPos,
    target: BlockPos,
    face: Face,
    existing: BlockStateId,
) -> bool {
    let behind = state_or_air(level, step(target, face));
    if matches!(
        behind.kind(),
        Some(BlockKind::Sculk | BlockKind::SculkCatalyst | BlockKind::MovingPiston)
    ) {
        return false;
    }
    if manhattan(source, target) == 2 {
        let support_pos = step(source, face.opposite());
        if state_or_air(level, support_pos).is_face_sturdy(face, Support::Full) {
            return false;
        }
    }
    let fluid = fluid_of(existing);
    if fluid != Fluid::None && fluid != Fluid::Source {
        return false;
    }
    if has_tag(existing, FIRE_TAG) {
        return false;
    }
    existing.flags().contains(StateFlags::REPLACEABLE)
        || existing.is_air()
        || is_vein(existing)
        || (existing.kind() == Some(BlockKind::Water) && fluid == Fluid::Source)
}

fn can_spread_into<L: SculkLevel>(level: &L, source: BlockPos, spread: SpreadPos) -> bool {
    let Some(existing) = level.state(spread.pos) else {
        return false;
    };
    state_can_be_replaced(level, source, spread.pos, spread.face, existing)
        && is_valid_state_for_placement(level, existing, spread.pos, spread.face)
}

fn can_spread_from(state: BlockStateId, face: Face) -> bool {
    !is_vein(state) || has_face(state, face)
}

fn spread_toward<L: SculkLevel>(
    level: &mut L,
    state: BlockStateId,
    pos: BlockPos,
    starting: Face,
    spread: Face,
    order: &[SpreadType],
) -> bool {
    if axis(spread) == axis(starting) {
        return false;
    }
    let valid_source = !is_vein(state);
    if !(valid_source || (has_face(state, starting) && !has_face(state, spread))) {
        return false;
    }
    for kind in order {
        let candidate = spread_pos(*kind, pos, spread, starting);
        if can_spread_into(level, pos, candidate) {
            let existing = state_or_air(level, candidate.pos);
            return match state_for_placement(level, existing, candidate.pos, candidate.face) {
                Some(placed) => level.place_spread(candidate.source, candidate.pos, placed),
                None => false,
            };
        }
    }
    false
}

fn spread_all<L: SculkLevel>(
    level: &mut L,
    state: BlockStateId,
    pos: BlockPos,
    order: &[SpreadType],
) -> i64 {
    let mut placed = 0;
    for starting in Face::ALL {
        if !can_spread_from(state, starting) {
            continue;
        }
        for spread in Face::ALL {
            if spread_toward(level, state, pos, starting, spread, order) {
                placed += 1;
            }
        }
    }
    placed
}

fn regrow<L: SculkLevel>(
    level: &mut L,
    pos: BlockPos,
    state: BlockStateId,
    facings: FaceSet,
) -> bool {
    let mut grown = BlockKind::SculkVein.default_state();
    let mut changed = false;
    for face in facings.iter() {
        if can_attach_to(level, pos, face) {
            grown = with_face(grown, face, true);
            changed = true;
        }
    }
    if !changed {
        return false;
    }
    if fluid_of(state) != Fluid::None {
        grown = waterlogged(grown);
    }
    level.set(pos, grown);
    true
}

fn has_substrate_access<L: SculkLevel>(level: &L, state: BlockStateId, pos: BlockPos) -> bool {
    is_vein(state)
        && Face::ALL.into_iter().any(|face| {
            has_face(state, face) && has_tag(state_or_air(level, step(pos, face)), REPLACEABLE_TAG)
        })
}

fn discharge_vein<L: SculkLevel>(level: &mut L, state: BlockStateId, pos: BlockPos) {
    if !is_vein(state) {
        return;
    }
    let mut kept = state;
    for face in Face::ALL {
        if has_face(kept, face)
            && state_or_air(level, step(pos, face)).kind() == Some(BlockKind::Sculk)
        {
            kept = with_face(kept, face, false);
        }
    }
    if available_faces(kept).is_empty() {
        let fluid = fluid_of(state_or_air(level, pos));
        kept = if fluid == Fluid::None {
            BlockStateId::AIR
        } else {
            BlockKind::Water.default_state()
        };
    }
    level.set(pos, kept);
}

fn attempt_place_sculk<L: SculkLevel>(level: &mut L, catalyst: BlockPos, pos: BlockPos) -> bool {
    let state = state_or_air(level, pos);
    let mut order = Face::ALL;
    shuffle(&mut order, level);
    for face in order {
        if !has_face(state, face) {
            continue;
        }
        let target = step(pos, face);
        if !has_tag(state_or_air(level, target), REPLACEABLE_TAG) {
            continue;
        }
        let sculk = BlockKind::Sculk.default_state();
        if !level.place_spread(catalyst, target, sculk) {
            return false;
        }
        level.play(target, SPREAD_SOUND);
        spread_all(level, sculk, target, &DEFAULT_SPREAD_ORDER);
        let back = face.opposite();
        for other in Face::ALL {
            if other == back {
                continue;
            }
            let around = step(target, other);
            let around_state = state_or_air(level, around);
            if is_vein(around_state) {
                discharge_vein(level, around_state, around);
            }
        }
        return true;
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Behaviour {
    Fallback,
    Sculk,
    Vein,
}

impl Behaviour {
    fn of(state: BlockStateId) -> Self {
        match state.kind() {
            Some(BlockKind::Sculk) => Self::Sculk,
            Some(BlockKind::SculkVein) => Self::Vein,
            _ => Self::Fallback,
        }
    }

    const fn changes_state_on_spread(self) -> bool {
        !matches!(self, Self::Sculk)
    }

    fn update_decay_delay(self, delay: i32) -> i32 {
        match self {
            Self::Fallback => (delay - 1).max(0),
            Self::Sculk | Self::Vein => INITIAL_DECAY_DELAY,
        }
    }

    fn attempt_spread_vein<L: SculkLevel>(
        self,
        level: &mut L,
        pos: BlockPos,
        state: BlockStateId,
        facings: Option<FaceSet>,
    ) -> bool {
        if self == Self::Fallback {
            match facings {
                None => {
                    let here = state_or_air(level, pos);
                    return spread_all(level, here, pos, &SAME_SPACE_ORDER) > 0;
                }
                Some(faces) if !faces.is_empty() => {
                    let free = state.is_air() || fluid_of(state) == Fluid::Source;
                    return free && regrow(level, pos, state, faces);
                }
                Some(_) => {}
            }
        }
        spread_all(level, state, pos, &DEFAULT_SPREAD_ORDER) > 0
    }

    fn attempt_use_charge<L: SculkLevel>(
        self,
        cursor: &Cursor,
        level: &mut L,
        catalyst: BlockPos,
        spread_veins: bool,
    ) -> i32 {
        match self {
            Self::Fallback => {
                if cursor.decay_delay > 0 {
                    cursor.charge
                } else {
                    0
                }
            }
            Self::Sculk => sculk_charge(cursor, level, catalyst),
            Self::Vein => {
                if spread_veins && attempt_place_sculk(level, catalyst, cursor.pos) {
                    cursor.charge - 1
                } else if level.roll(CHARGE_DECAY_RATE) == 0 {
                    (cursor.charge as f32 * MAX_DECAY_FACTOR).floor() as i32
                } else {
                    cursor.charge
                }
            }
        }
    }

    fn on_discharged<L: SculkLevel>(self, level: &mut L, state: BlockStateId, pos: BlockPos) {
        if self == Self::Vein {
            discharge_vein(level, state, pos);
        }
    }
}

pub fn decay_penalty(distance_squared: f64, charge: i32) -> i32 {
    let radius = NO_GROWTH_RADIUS as f32;
    let near = (distance_squared.sqrt() as f32 - radius).powi(2);
    let far = ((MAX_GROWTH_RATE_RADIUS - NO_GROWTH_RADIUS)
        * (MAX_GROWTH_RATE_RADIUS - NO_GROWTH_RADIUS)) as f32;
    let ratio = (near / far).min(1.0);
    1.max((charge as f32 * ratio * MAX_DECAY_FACTOR) as i32)
}

pub fn halved(charge: i32) -> i32 {
    (charge as f32 * MAX_DECAY_FACTOR).floor() as i32
}

fn can_place_growth<L: SculkLevel>(level: &L, pos: BlockPos) -> bool {
    let above = state_or_air(level, step(pos, Face::Up));
    let open = above.is_air()
        || (above.kind() == Some(BlockKind::Water) && fluid_of(above) == Fluid::Source);
    if !open {
        return false;
    }
    let mut found = 0;
    for dx in -INHIBITOR_REACH_HORIZONTAL..=INHIBITOR_REACH_HORIZONTAL {
        for dy in 0..=INHIBITOR_REACH_UP {
            for dz in -INHIBITOR_REACH_HORIZONTAL..=INHIBITOR_REACH_HORIZONTAL {
                if has_tag(
                    state_or_air(level, pos.offset(dx, dy, dz)),
                    GROWTH_INHIBITORS_TAG,
                ) {
                    found += 1;
                    if found > INHIBITORS_ALLOWED {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn random_growth_state<L: SculkLevel>(level: &mut L, pos: BlockPos) -> BlockStateId {
    let grown = if level.roll(SHRIEKER_PLACEMENT_RATE) == 0 {
        BlockKind::SculkShrieker.default_state()
    } else {
        BlockKind::SculkSensor.default_state()
    };
    if fluid_of(state_or_air(level, pos)) != Fluid::None {
        waterlogged(grown)
    } else {
        grown
    }
}

fn sculk_charge<L: SculkLevel>(cursor: &Cursor, level: &mut L, catalyst: BlockPos) -> i32 {
    let charge = cursor.charge;
    if charge == 0 || level.roll(CHARGE_DECAY_RATE) != 0 {
        return charge;
    }
    let pos = cursor.pos;
    let squared = distance_squared(pos, catalyst);
    let near = (squared as f64) < f64::from(NO_GROWTH_RADIUS * NO_GROWTH_RADIUS);
    if !near && can_place_growth(level, pos) {
        let cost = GROWTH_SPAWN_COST;
        if level.roll(cost) < charge {
            let above = step(pos, Face::Up);
            let grown = random_growth_state(level, above);
            if level.place_spread(catalyst, above, grown)
                && let Some(sound_type) = step_sound::sound_type_of(grown)
            {
                level.play(pos, sound_type.place_sound);
            }
        }
        return 0.max(charge - cost);
    }
    if level.roll(ADDITIONAL_DECAY_RATE) != 0 {
        charge
    } else if near {
        charge - 1
    } else {
        charge - decay_penalty(squared as f64, charge)
    }
}

fn non_corner_neighbours() -> [(i32, i32, i32); NON_CORNER_NEIGHBOURS] {
    let mut offsets = [(0, 0, 0); NON_CORNER_NEIGHBOURS];
    let mut count = 0;
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                if (x == 0 || y == 0 || z == 0) && (x, y, z) != (0, 0, 0) {
                    offsets[count] = (x, y, z);
                    count += 1;
                }
            }
        }
    }
    offsets
}

fn is_unobstructed<L: SculkLevel>(level: &L, pos: BlockPos, face: Face) -> bool {
    let next = step(pos, face);
    !state_or_air(level, next).is_face_sturdy(face.opposite(), Support::Full)
}

fn signed_face(delta: i32, negative: Face, positive: Face) -> Face {
    if delta < 0 { negative } else { positive }
}

fn is_movement_unobstructed<L: SculkLevel>(level: &L, from: BlockPos, to: BlockPos) -> bool {
    if manhattan(from, to) == 1 {
        return true;
    }
    let (dx, dy, dz) = (to.x - from.x, to.y - from.y, to.z - from.z);
    let along_x = signed_face(dx, Face::West, Face::East);
    let along_y = signed_face(dy, Face::Down, Face::Up);
    let along_z = signed_face(dz, Face::North, Face::South);
    if dx == 0 {
        is_unobstructed(level, from, along_y) || is_unobstructed(level, from, along_z)
    } else if dy == 0 {
        is_unobstructed(level, from, along_x) || is_unobstructed(level, from, along_z)
    } else {
        is_unobstructed(level, from, along_x) || is_unobstructed(level, from, along_y)
    }
}

fn valid_movement_pos<L: SculkLevel>(level: &mut L, pos: BlockPos) -> Option<BlockPos> {
    let mut offsets = non_corner_neighbours();
    shuffle(&mut offsets, level);
    let mut chosen = pos;
    for (dx, dy, dz) in offsets {
        let candidate = pos.offset(dx, dy, dz);
        let state = state_or_air(level, candidate);
        if is_sculk_behaviour(state) && is_movement_unobstructed(level, pos, candidate) {
            chosen = candidate;
            if has_substrate_access(level, state, candidate) {
                break;
            }
        }
    }
    (chosen != pos).then_some(chosen)
}

impl Cursor {
    pub fn update<L: SculkLevel>(&mut self, level: &mut L, catalyst: BlockPos, spread_veins: bool) {
        if self.charge <= 0 || level.state(self.pos).is_none() {
            return;
        }
        if self.update_delay > 0 {
            self.update_delay -= 1;
            return;
        }
        let mut state = state_or_air(level, self.pos);
        let mut behaviour = Behaviour::of(state);
        if spread_veins && behaviour.attempt_spread_vein(level, self.pos, state, self.facings) {
            if behaviour.changes_state_on_spread() {
                state = state_or_air(level, self.pos);
                behaviour = Behaviour::of(state);
            }
            level.play(self.pos, SPREAD_SOUND);
        }
        self.charge = behaviour.attempt_use_charge(self, level, catalyst, spread_veins);
        if self.charge <= 0 {
            behaviour.on_discharged(level, state, self.pos);
            return;
        }
        if let Some(target) = valid_movement_pos(level, self.pos) {
            behaviour.on_discharged(level, state, self.pos);
            self.pos = target;
            state = state_or_air(level, target);
        }
        if is_sculk_behaviour(state) {
            self.facings = Some(available_faces(state));
        }
        self.decay_delay = behaviour.update_decay_delay(self.decay_delay);
        self.update_delay = SPREAD_DELAY;
    }

    fn is_pos_unreasonable(&self, catalyst: BlockPos) -> bool {
        let far = (self.pos.x - catalyst.x)
            .abs()
            .max((self.pos.y - catalyst.y).abs())
            .max((self.pos.z - catalyst.z).abs());
        far > MAX_CURSOR_DISTANCE
    }
}

pub fn split_charge(charge: i32) -> Vec<i32> {
    let mut left = charge;
    let mut parts = Vec::new();
    while left > 0 {
        let take = left.min(MAX_CURSOR_CHARGE);
        parts.push(take);
        left -= take;
    }
    parts
}

pub fn add_cursors(cursors: &mut Vec<Cursor>, pos: BlockPos, charge: i32) {
    for part in split_charge(charge) {
        if cursors.len() < MAX_CURSORS {
            cursors.push(Cursor::new(pos, part));
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Update {
    pub cursors: Vec<Cursor>,
    pub events: Vec<(BlockPos, i32)>,
}

pub fn update_cursors<L: SculkLevel>(
    cursors: Vec<Cursor>,
    level: &mut L,
    catalyst: BlockPos,
) -> Update {
    let mut next: Vec<Cursor> = Vec::new();
    let mut by_pos: HashMap<BlockPos, usize> = HashMap::new();
    let mut sums: Vec<(BlockPos, i32)> = Vec::new();
    let mut events = Vec::new();
    for mut cursor in cursors {
        if cursor.is_pos_unreasonable(catalyst) {
            continue;
        }
        cursor.update(level, catalyst, true);
        if cursor.charge <= 0 {
            events.push((cursor.pos, 0));
            continue;
        }
        let pos = cursor.pos;
        match sums.iter_mut().find(|(at, _)| *at == pos) {
            Some((_, sum)) => *sum += cursor.charge,
            None => sums.push((pos, cursor.charge)),
        }
        match by_pos.get(&pos).copied() {
            None => {
                by_pos.insert(pos, next.len());
                next.push(cursor);
            }
            Some(index) if cursor.charge + next[index].charge <= MAX_CURSOR_CHARGE => {
                next[index].merge_with(&mut cursor);
            }
            Some(index) => {
                let smaller = cursor.charge < next[index].charge;
                if smaller {
                    by_pos.insert(pos, next.len());
                }
                next.push(cursor);
            }
        }
    }
    for (pos, sum) in sums {
        let facings = by_pos.get(&pos).and_then(|index| next[*index].facings);
        if sum > 0
            && let Some(faces) = facings
        {
            let level_of_charge = ((f64::from(sum)).ln_1p() / CHARGE_EVENT_DIVISOR) as i32 + 1;
            events.push((
                pos,
                (level_of_charge << CHARGE_EVENT_SHIFT) + i32::from(faces.0),
            ));
        }
    }
    Update {
        cursors: next,
        events,
    }
}

fn face_from_name(name: &str) -> Option<Face> {
    FACE_NAMES
        .iter()
        .position(|candidate| *candidate == name)
        .map(|index| Face::ALL[index])
}

fn save_cursor(cursor: &Cursor) -> Compound {
    let mut entry = Compound::new();
    entry.insert(
        "pos",
        Tag::IntArray(vec![cursor.pos.x, cursor.pos.y, cursor.pos.z]),
    );
    entry.insert("charge", Tag::Int(cursor.charge));
    entry.insert("decay_delay", Tag::Int(cursor.decay_delay));
    entry.insert("update_delay", Tag::Int(cursor.update_delay));
    if let Some(faces) = cursor.facings {
        entry.insert(
            "facings",
            Tag::List(
                faces
                    .iter()
                    .map(|face| Tag::String(FACE_NAMES[face as usize].to_owned()))
                    .collect(),
            ),
        );
    }
    entry
}

pub fn save(cursors: &[Cursor]) -> Tag {
    Tag::List(
        cursors
            .iter()
            .map(|cursor| Tag::Compound(save_cursor(cursor)))
            .collect(),
    )
}

fn load_cursor(entry: &Compound) -> Option<Cursor> {
    let pos = entry.get_int_array("pos")?;
    if pos.len() != PACKED_POS_LEN {
        return None;
    }
    let charge = entry.get_i32("charge").unwrap_or(0);
    let decay_delay = entry.get_i32("decay_delay").unwrap_or(INITIAL_DECAY_DELAY);
    let update_delay = entry.get_i32("update_delay").unwrap_or(0);
    if !(0..=MAX_CURSOR_CHARGE).contains(&charge)
        || !(0..=INITIAL_DECAY_DELAY).contains(&decay_delay)
        || update_delay < 0
    {
        return None;
    }
    let facings = entry.get_list("facings").and_then(|names| {
        names
            .iter()
            .map(|tag| match tag {
                Tag::String(name) => face_from_name(name),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(|faces| faces.into_iter().fold(FaceSet::default(), FaceSet::with))
    });
    Some(Cursor {
        pos: BlockPos::new(pos[0], pos[1], pos[2]),
        charge,
        decay_delay,
        update_delay,
        facings,
    })
}

pub fn load(tag: Option<&Tag>) -> Vec<Cursor> {
    let Some(Tag::List(entries)) = tag else {
        return Vec::new();
    };
    if entries.len() > MAX_CURSORS {
        return Vec::new();
    }
    entries
        .iter()
        .map(|entry| match entry {
            Tag::Compound(compound) => load_cursor(compound),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Grid {
        blocks: HashMap<BlockPos, BlockStateId>,
        rolls: Vec<i32>,
        drawn: Vec<(i32, i32)>,
        sounds: Vec<(BlockPos, &'static str)>,
        spread_sources: Vec<BlockPos>,
    }

    impl Grid {
        fn new(rolls: Vec<i32>) -> Self {
            Self {
                blocks: HashMap::new(),
                rolls,
                drawn: Vec::new(),
                sounds: Vec::new(),
                spread_sources: Vec::new(),
            }
        }

        fn put(&mut self, pos: BlockPos, kind: BlockKind) {
            self.blocks.insert(pos, kind.default_state());
        }

        fn kind_at(&self, pos: BlockPos) -> Option<BlockKind> {
            self.blocks
                .get(&pos)
                .copied()
                .unwrap_or(BlockStateId::AIR)
                .kind()
        }

        fn state_at(&self, pos: BlockPos) -> BlockStateId {
            self.blocks.get(&pos).copied().unwrap_or(BlockStateId::AIR)
        }
    }

    impl SculkLevel for Grid {
        fn state(&self, pos: BlockPos) -> Option<BlockStateId> {
            Some(self.state_at(pos))
        }

        fn place_spread(&mut self, source: BlockPos, pos: BlockPos, state: BlockStateId) -> bool {
            self.spread_sources.push(source);
            self.blocks.insert(pos, state);
            true
        }

        fn set(&mut self, pos: BlockPos, state: BlockStateId) {
            self.blocks.insert(pos, state);
        }

        fn play(&mut self, pos: BlockPos, sound: &'static str) {
            self.sounds.push((pos, sound));
        }

        fn roll(&mut self, bound: i32) -> i32 {
            let value = if self.rolls.is_empty() {
                bound - 1
            } else {
                self.rolls.remove(0)
            };
            self.drawn.push((bound, value));
            value
        }
    }

    const CATALYST: BlockPos = BlockPos::new(0, 1, 5);
    const FLOOR: BlockPos = BlockPos::new(0, 0, 0);
    const AIR_ABOVE: BlockPos = BlockPos::new(0, 1, 0);

    fn floor_scene() -> Grid {
        let mut grid = Grid::new(Vec::new());
        grid.put(FLOOR, BlockKind::Stone);
        grid
    }

    #[test]
    fn big_charges_split_into_cursors_of_at_most_a_thousand() {
        assert_eq!(split_charge(2500), vec![1000, 1000, 500]);
        assert_eq!(split_charge(0), Vec::<i32>::new());
        assert_eq!(split_charge(7), vec![7]);
    }

    #[test]
    fn the_decay_penalty_grows_with_distance_and_never_drops_below_one() {
        assert_eq!(decay_penalty(0.0, 1), 1);
        assert!(decay_penalty(400.0, 100) > decay_penalty(36.0, 100));
        assert_eq!(decay_penalty(10_000.0, 100), 50);
    }

    #[test]
    fn a_new_cursor_waits_no_update_and_has_one_decay_delay() {
        let cursor = Cursor::new(AIR_ABOVE, 20);
        assert_eq!(cursor.decay_delay, 1);
        assert_eq!(cursor.update_delay, 0);
        assert_eq!(cursor.facings, None);
    }

    #[test]
    fn at_most_thirty_two_cursors_are_kept() {
        let mut cursors = Vec::new();
        add_cursors(&mut cursors, AIR_ABOVE, 40_000);
        assert_eq!(cursors.len(), MAX_CURSORS);
        assert!(cursors.iter().all(|cursor| cursor.charge == 1000));
    }

    #[test]
    fn the_non_corner_neighbours_are_the_eighteen_faces_and_edges_in_vanilla_order() {
        let offsets = non_corner_neighbours();
        assert_eq!(offsets.len(), 18);
        assert_eq!(offsets[0], (0, -1, -1));
        assert_eq!(offsets[1], (-1, 0, -1));
        assert_eq!(offsets[17], (0, 1, 1));
        assert!(offsets.iter().all(|&(x, y, z)| x == 0 || y == 0 || z == 0));
    }

    #[test]
    fn the_shuffle_follows_the_vanilla_swap_order() {
        let mut grid = Grid::new(vec![0, 0, 0, 0, 0]);
        let mut order = Face::ALL;
        shuffle(&mut order, &mut grid);
        assert_eq!(grid.drawn, vec![(6, 0), (5, 0), (4, 0), (3, 0), (2, 0)]);
        assert_eq!(
            order,
            [
                Face::Up,
                Face::North,
                Face::South,
                Face::West,
                Face::East,
                Face::Down
            ]
        );
    }

    #[test]
    fn a_cursor_in_the_air_over_stone_places_a_vein_then_turns_the_stone_to_sculk() {
        let mut grid = floor_scene();
        let mut cursor = Cursor::new(AIR_ABOVE, 10);
        grid.rolls = vec![0; 22];
        cursor.update(&mut grid, CATALYST, true);
        assert_eq!(grid.kind_at(FLOOR), Some(BlockKind::Sculk));
        assert_eq!(grid.kind_at(AIR_ABOVE), Some(BlockKind::Air));
        assert_eq!(cursor.pos, FLOOR);
        assert_eq!(cursor.charge, 9);
        assert_eq!(cursor.facings, Some(FaceSet::default()));
        assert_eq!((cursor.decay_delay, cursor.update_delay), (1, 1));
        assert_eq!(
            grid.sounds,
            vec![(AIR_ABOVE, SPREAD_SOUND), (FLOOR, SPREAD_SOUND)]
        );
        assert_eq!(grid.spread_sources, vec![AIR_ABOVE, CATALYST]);
        let first_five: Vec<i32> = grid.drawn.iter().take(5).map(|(bound, _)| *bound).collect();
        assert_eq!(first_five, vec![6, 5, 4, 3, 2]);
        let moves: Vec<i32> = grid.drawn.iter().skip(5).map(|(bound, _)| *bound).collect();
        assert_eq!(moves, (2..=18).rev().collect::<Vec<_>>());
    }

    #[test]
    fn the_vein_is_placed_on_the_face_that_touches_the_floor() {
        let mut grid = floor_scene();
        let state = grid.state_at(AIR_ABOVE);
        let behaviour = Behaviour::of(state);
        assert!(behaviour.attempt_spread_vein(&mut grid, AIR_ABOVE, state, None));
        let vein = grid.state_at(AIR_ABOVE);
        assert_eq!(vein.kind(), Some(BlockKind::SculkVein));
        assert_eq!(available_faces(vein), FaceSet::default().with(Face::Down));
        assert_eq!(vein.property("waterlogged"), Some("false"));
    }

    #[test]
    fn a_vein_takes_every_face_that_touches_a_solid_block() {
        let mut grid = floor_scene();
        grid.put(BlockPos::new(1, 1, 0), BlockKind::Stone);
        grid.put(BlockPos::new(0, 2, 0), BlockKind::Stone);
        let state = grid.state_at(AIR_ABOVE);
        assert!(Behaviour::Fallback.attempt_spread_vein(&mut grid, AIR_ABOVE, state, None));
        let faces = available_faces(grid.state_at(AIR_ABOVE));
        let expected = FaceSet::default()
            .with(Face::Down)
            .with(Face::Up)
            .with(Face::East);
        assert_eq!(faces, expected);
    }

    #[test]
    fn a_vein_spreads_onto_the_wall_next_to_the_new_sculk() {
        let mut grid = floor_scene();
        grid.put(BlockPos::new(1, 0, 0), BlockKind::Stone);
        grid.put(BlockPos::new(1, 1, 0), BlockKind::Stone);
        let sculk = BlockKind::Sculk.default_state();
        grid.blocks.insert(FLOOR, sculk);
        assert!(spread_all(&mut grid, sculk, FLOOR, &DEFAULT_SPREAD_ORDER) > 0);
        let vein = grid.state_at(AIR_ABOVE);
        assert_eq!(vein.kind(), Some(BlockKind::SculkVein));
        assert_eq!(available_faces(vein), FaceSet::default().with(Face::East));
    }

    #[test]
    fn a_vein_over_water_is_waterlogged() {
        let mut grid = floor_scene();
        grid.put(AIR_ABOVE, BlockKind::Water);
        let behaviour = Behaviour::Fallback;
        let state = grid.state_at(AIR_ABOVE);
        assert!(behaviour.attempt_spread_vein(&mut grid, AIR_ABOVE, state, None));
        let vein = grid.state_at(AIR_ABOVE);
        assert_eq!(vein.kind(), Some(BlockKind::SculkVein));
        assert_eq!(vein.property("waterlogged"), Some("true"));
    }

    #[test]
    fn a_vein_is_regrown_where_the_air_stays_next_to_a_solid_face() {
        let mut grid = floor_scene();
        let faces = FaceSet::default().with(Face::Down).with(Face::Up);
        let state = grid.state_at(AIR_ABOVE);
        assert!(Behaviour::Fallback.attempt_spread_vein(&mut grid, AIR_ABOVE, state, Some(faces)));
        let vein = grid.state_at(AIR_ABOVE);
        assert_eq!(available_faces(vein), FaceSet::default().with(Face::Down));
    }

    #[test]
    fn nothing_regrows_where_no_remembered_face_can_attach() {
        let mut grid = Grid::new(Vec::new());
        let faces = FaceSet::default().with(Face::Up);
        let state = grid.state_at(AIR_ABOVE);
        assert!(!Behaviour::Fallback.attempt_spread_vein(&mut grid, AIR_ABOVE, state, Some(faces)));
        assert_eq!(grid.kind_at(AIR_ABOVE), Some(BlockKind::Air));
    }

    #[test]
    fn a_cursor_on_sculk_far_from_the_catalyst_grows_a_sensor_with_the_vanilla_draws() {
        let mut grid = floor_scene();
        grid.put(FLOOR, BlockKind::Sculk);
        let far = BlockPos::new(0, 1, 10);
        let mut cursor = Cursor {
            facings: Some(FaceSet::default()),
            ..Cursor::new(FLOOR, 50)
        };
        let mut rolls = vec![0, 3, 5];
        rolls.extend([0; 17]);
        grid.rolls = rolls;
        cursor.update(&mut grid, far, true);
        assert_eq!(grid.kind_at(AIR_ABOVE), Some(BlockKind::SculkSensor));
        assert_eq!(cursor.charge, 40);
        assert_eq!(cursor.pos, FLOOR);
        assert_eq!(&grid.drawn[..3], &[(10, 0), (10, 3), (11, 5)]);
        assert_eq!(
            grid.sounds,
            vec![(FLOOR, "minecraft:block.sculk_sensor.place")]
        );
    }

    #[test]
    fn a_shrieker_is_chosen_one_time_in_eleven_and_cannot_summon() {
        let mut grid = floor_scene();
        grid.put(FLOOR, BlockKind::Sculk);
        let far = BlockPos::new(0, 1, 10);
        let mut cursor = Cursor {
            facings: Some(FaceSet::default()),
            ..Cursor::new(FLOOR, 50)
        };
        grid.rolls = vec![0, 3, 0];
        cursor.update(&mut grid, far, true);
        let shrieker = grid.state_at(AIR_ABOVE);
        assert_eq!(shrieker.kind(), Some(BlockKind::SculkShrieker));
        assert_eq!(shrieker.property("can_summon"), Some("false"));
    }

    #[test]
    fn a_sensor_grows_waterlogged_in_source_water() {
        let mut grid = floor_scene();
        grid.put(FLOOR, BlockKind::Sculk);
        grid.put(AIR_ABOVE, BlockKind::Water);
        let far = BlockPos::new(0, 1, 10);
        let mut cursor = Cursor {
            facings: Some(FaceSet::default()),
            ..Cursor::new(FLOOR, 50)
        };
        grid.rolls = vec![0, 3, 5];
        cursor.update(&mut grid, far, true);
        let sensor = grid.state_at(AIR_ABOVE);
        assert_eq!(sensor.kind(), Some(BlockKind::SculkSensor));
        assert_eq!(sensor.property("waterlogged"), Some("true"));
    }

    #[test]
    fn nothing_grows_next_to_three_sensors_and_the_cursor_decays_instead() {
        let mut grid = floor_scene();
        grid.put(FLOOR, BlockKind::Sculk);
        for x in 1..=3 {
            grid.put(BlockPos::new(x, 1, 0), BlockKind::SculkSensor);
        }
        let far = BlockPos::new(0, 1, 10);
        let mut cursor = Cursor {
            facings: Some(FaceSet::default()),
            ..Cursor::new(FLOOR, 50)
        };
        grid.rolls = vec![0, 0];
        cursor.update(&mut grid, far, true);
        assert_eq!(grid.kind_at(AIR_ABOVE), Some(BlockKind::Air));
        assert_eq!(cursor.charge, 50 - decay_penalty(101.0, 50));
        assert_eq!(&grid.drawn[..2], &[(10, 0), (5, 0)]);
    }

    #[test]
    fn two_sensors_nearby_still_allow_a_growth() {
        let mut grid = floor_scene();
        grid.put(FLOOR, BlockKind::Sculk);
        for x in 1..=2 {
            grid.put(BlockPos::new(x, 1, 0), BlockKind::SculkSensor);
        }
        let far = BlockPos::new(0, 1, 10);
        let cursor = Cursor::new(FLOOR, 50);
        assert!(can_place_growth(&grid, cursor.pos));
        grid.put(BlockPos::new(3, 1, 0), BlockKind::SculkShrieker);
        assert!(!can_place_growth(&grid, cursor.pos));
        assert_eq!(far.y, 1);
    }

    #[test]
    fn growth_near_the_catalyst_only_loses_one_charge() {
        let mut grid = floor_scene();
        grid.put(FLOOR, BlockKind::Sculk);
        let near = BlockPos::new(0, 1, 2);
        let mut cursor = Cursor {
            facings: Some(FaceSet::default()),
            ..Cursor::new(FLOOR, 50)
        };
        grid.rolls = vec![0, 0];
        cursor.update(&mut grid, near, true);
        assert_eq!(cursor.charge, 49);
        assert_eq!(grid.kind_at(AIR_ABOVE), Some(BlockKind::Air));
    }

    #[test]
    fn a_cursor_in_the_air_with_no_decay_delay_left_discharges() {
        let mut grid = Grid::new(Vec::new());
        let mut cursor = Cursor {
            decay_delay: 0,
            ..Cursor::new(AIR_ABOVE, 12)
        };
        cursor.update(&mut grid, CATALYST, true);
        assert_eq!(cursor.charge, 0);
    }

    #[test]
    fn a_cursor_waits_out_its_update_delay() {
        let mut grid = floor_scene();
        let mut cursor = Cursor {
            update_delay: 2,
            ..Cursor::new(AIR_ABOVE, 10)
        };
        cursor.update(&mut grid, CATALYST, true);
        assert_eq!(cursor.update_delay, 1);
        assert_eq!(grid.kind_at(FLOOR), Some(BlockKind::Stone));
    }

    #[test]
    fn a_cursor_far_from_the_catalyst_is_dropped() {
        let mut grid = floor_scene();
        let cursor = Cursor::new(BlockPos::new(2000, 1, 0), 10);
        let outcome = update_cursors(vec![cursor], &mut grid, CATALYST);
        assert!(outcome.cursors.is_empty());
        assert!(outcome.events.is_empty());
    }

    #[test]
    fn two_cursors_on_one_block_merge_when_the_sum_fits() {
        let mut grid = Grid::new(Vec::new());
        grid.put(FLOOR, BlockKind::Sculk);
        let mut one = Cursor::new(FLOOR, 30);
        one.update_delay = 3;
        let mut two = Cursor::new(FLOOR, 40);
        two.update_delay = 2;
        let outcome = update_cursors(vec![one, two], &mut grid, CATALYST);
        assert_eq!(outcome.cursors.len(), 1);
        assert_eq!(outcome.cursors[0].charge, 70);
        assert_eq!(outcome.cursors[0].update_delay, 1);
    }

    #[test]
    fn merging_adds_the_charges_and_keeps_the_smaller_delay() {
        let mut a = Cursor {
            update_delay: 4,
            ..Cursor::new(FLOOR, 30)
        };
        let mut b = Cursor {
            update_delay: 1,
            ..Cursor::new(FLOOR, 12)
        };
        a.merge_with(&mut b);
        assert_eq!((a.charge, a.update_delay, b.charge), (42, 1, 0));
    }

    #[test]
    fn an_emptied_cursor_sends_the_discharge_event_and_a_live_one_its_charge_level() {
        let mut grid = floor_scene();
        grid.put(FLOOR, BlockKind::Sculk);
        let dead = Cursor {
            decay_delay: 0,
            ..Cursor::new(AIR_ABOVE, 5)
        };
        let live = Cursor {
            update_delay: 1,
            facings: Some(FaceSet::default().with(Face::Down)),
            ..Cursor::new(FLOOR, 40)
        };
        let outcome = update_cursors(vec![dead, live], &mut grid, CATALYST);
        assert_eq!(outcome.events[0], (AIR_ABOVE, 0));
        let expected = (2 << 6) + 1;
        assert_eq!(outcome.events[1], (FLOOR, expected));
    }

    #[test]
    fn the_cursors_are_saved_under_the_vanilla_keys() {
        let cursors = vec![Cursor {
            pos: BlockPos::new(-3, 64, 9),
            charge: 12,
            decay_delay: 0,
            update_delay: 1,
            facings: Some(FaceSet::default().with(Face::Down).with(Face::East)),
        }];
        let Tag::List(entries) = save(&cursors) else {
            panic!("list");
        };
        let Tag::Compound(entry) = &entries[0] else {
            panic!("compound");
        };
        assert_eq!(entry.get_int_array("pos"), Some(&[-3, 64, 9][..]));
        assert_eq!(entry.get_i32("charge"), Some(12));
        assert_eq!(entry.get_i32("decay_delay"), Some(0));
        assert_eq!(entry.get_i32("update_delay"), Some(1));
        let names: Vec<&str> = entry
            .get_list("facings")
            .unwrap_or_default()
            .iter()
            .filter_map(|tag| match tag {
                Tag::String(name) => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(names, vec!["down", "east"]);
        assert_eq!(load(Some(&save(&cursors))), cursors);
    }

    #[test]
    fn a_cursor_without_facings_saves_none() {
        let cursors = vec![Cursor::new(AIR_ABOVE, 7)];
        let Tag::List(entries) = save(&cursors) else {
            panic!("list");
        };
        let Tag::Compound(entry) = &entries[0] else {
            panic!("compound");
        };
        assert!(!entry.contains_key("facings"));
        assert_eq!(load(Some(&save(&cursors))), cursors);
    }

    #[test]
    fn loading_defaults_the_missing_numbers_and_rejects_out_of_range_ones() {
        let mut bare = Compound::new();
        bare.insert("pos", Tag::IntArray(vec![1, 2, 3]));
        let loaded = load(Some(&Tag::List(vec![Tag::Compound(bare)])));
        assert_eq!(
            loaded,
            vec![Cursor {
                pos: BlockPos::new(1, 2, 3),
                charge: 0,
                decay_delay: 1,
                update_delay: 0,
                facings: None
            }]
        );
        let mut huge = Compound::new();
        huge.insert("pos", Tag::IntArray(vec![0, 0, 0]));
        huge.insert("charge", Tag::Int(1001));
        assert!(load(Some(&Tag::List(vec![Tag::Compound(huge)]))).is_empty());
        let too_many = Tag::List(vec![Tag::Compound(Compound::new()); 33]);
        assert!(load(Some(&too_many)).is_empty());
        assert!(load(None).is_empty());
    }
}
