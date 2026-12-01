use std::ops::Range;

use rspigot_blocks::{BlockKind, Face, SCAFFOLDING_MAX_DISTANCE, StateFlags, scaffolding_settle};

use super::support::step;
use crate::{BlockPos, BlockStateId};

const MAX_STEPS: u8 = SCAFFOLDING_MAX_DISTANCE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaffoldTarget {
    At(BlockPos),
    Refused,
    Normal,
}

fn sturdy(state: BlockStateId) -> bool {
    let flags = state.flags();
    flags.contains(StateFlags::SOLID_RENDER) || flags.contains(StateFlags::FULL_COLLISION_CUBE)
}

fn settled(view: &impl Fn(BlockPos) -> BlockStateId, pos: BlockPos) -> BlockStateId {
    let below = view(step(pos, Face::Down));
    let sides = Face::HORIZONTAL.map(|face| view(step(pos, face)));
    scaffolding_settle(
        BlockKind::Scaffolding.default_state(),
        below,
        sturdy(below),
        sides,
    )
}

pub fn distance(view: &impl Fn(BlockPos) -> BlockStateId, pos: BlockPos) -> u8 {
    settled(view, pos)
        .scaffolding_distance()
        .unwrap_or(SCAFFOLDING_MAX_DISTANCE)
}

pub fn placed_state(
    view: &impl Fn(BlockPos) -> BlockStateId,
    pos: BlockPos,
    in_water: bool,
) -> BlockStateId {
    let state = settled(view, pos);
    let value = if in_water { "true" } else { "false" };
    state.with_property("waterlogged", value).unwrap_or(state)
}

#[allow(clippy::too_many_arguments)]
pub fn target(
    view: &impl Fn(BlockPos) -> BlockStateId,
    clicked: BlockPos,
    clicked_state: BlockStateId,
    face: Face,
    sneaking: bool,
    eye_inside: bool,
    facing: Face,
    height: Range<i32>,
) -> ScaffoldTarget {
    if clicked_state.kind() != Some(BlockKind::Scaffolding) {
        return ScaffoldTarget::Normal;
    }
    let direction = if sneaking {
        if eye_inside { face.opposite() } else { face }
    } else if face == Face::Up {
        facing
    } else {
        Face::Up
    };
    let mut at = step(clicked, direction);
    let mut steps = 0;
    while steps < MAX_STEPS {
        if !height.contains(&at.y) {
            return ScaffoldTarget::Refused;
        }
        let state = view(at);
        if state.kind() != Some(BlockKind::Scaffolding) {
            return if state.flags().contains(StateFlags::REPLACEABLE) {
                ScaffoldTarget::At(at)
            } else {
                ScaffoldTarget::Refused
            };
        }
        at = step(at, direction);
        if direction.is_horizontal() {
            steps += 1;
        }
    }
    ScaffoldTarget::Refused
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::ops::Range;

    use rspigot_blocks::{BlockKind, Face};

    use super::*;
    use crate::{BlockPos, BlockStateId};

    const HEIGHT: Range<i32> = 0..256;

    struct Level(HashMap<BlockPos, BlockStateId>);

    impl Level {
        fn new() -> Self {
            Self(HashMap::new())
        }

        fn put(mut self, x: i32, y: i32, z: i32, kind: BlockKind) -> Self {
            self.0.insert(BlockPos::new(x, y, z), kind.default_state());
            self
        }

        fn with(mut self, x: i32, y: i32, z: i32, state: BlockStateId) -> Self {
            self.0.insert(BlockPos::new(x, y, z), state);
            self
        }

        fn at(&self) -> impl Fn(BlockPos) -> BlockStateId + '_ {
            |pos| self.0.get(&pos).copied().unwrap_or(BlockStateId::AIR)
        }
    }

    fn scaffold(distance: &str) -> BlockStateId {
        BlockKind::Scaffolding
            .state_with(&[("distance", distance)])
            .unwrap()
    }

    fn column(level: Level, height: i32) -> Level {
        (0..height).fold(level, |level, dy| {
            level.put(0, 65 + dy, 0, BlockKind::Scaffolding)
        })
    }

    fn pos(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos::new(x, y, z)
    }

    fn aim(
        level: &Level,
        clicked: BlockPos,
        face: Face,
        sneaking: bool,
        eye_inside: bool,
        facing: Face,
    ) -> ScaffoldTarget {
        let view = level.at();
        target(
            &view,
            clicked,
            view(clicked),
            face,
            sneaking,
            eye_inside,
            facing,
            HEIGHT,
        )
    }

    #[test]
    fn clicking_the_side_of_a_column_places_above_its_top() {
        let level = column(Level::new().put(0, 64, 0, BlockKind::Stone), 3);
        let aimed = aim(
            &level,
            pos(0, 65, 0),
            Face::North,
            false,
            false,
            Face::South,
        );
        assert_eq!(aimed, ScaffoldTarget::At(pos(0, 68, 0)));
    }

    #[test]
    fn clicking_the_top_extends_toward_the_look_direction() {
        let level =
            Level::new()
                .put(0, 64, 0, BlockKind::Stone)
                .put(0, 65, 0, BlockKind::Scaffolding);
        let aimed = aim(&level, pos(0, 65, 0), Face::Up, false, false, Face::East);
        assert_eq!(aimed, ScaffoldTarget::At(pos(1, 65, 0)));
    }

    #[test]
    fn seven_aligned_scaffoldings_refuse_the_placement() {
        let mut level = Level::new().put(0, 65, 0, BlockKind::Scaffolding);
        let free = aim(&level, pos(0, 65, 0), Face::Up, false, false, Face::East);
        assert_eq!(free, ScaffoldTarget::At(pos(1, 65, 0)));
        for x in 1..=7 {
            level = level.put(x, 65, 0, BlockKind::Scaffolding);
        }
        let full = aim(&level, pos(0, 65, 0), Face::Up, false, false, Face::East);
        assert_eq!(full, ScaffoldTarget::Refused);
        level = level.put(7, 65, 0, BlockKind::Stone);
        let blocked = aim(&level, pos(0, 65, 0), Face::Up, false, false, Face::East);
        assert_eq!(blocked, ScaffoldTarget::Refused);
    }

    #[test]
    fn sneaking_goes_toward_the_clicked_face_or_away_when_the_eye_is_inside() {
        let level = Level::new().put(0, 65, 0, BlockKind::Scaffolding);
        let outside = aim(&level, pos(0, 65, 0), Face::West, true, false, Face::South);
        assert_eq!(outside, ScaffoldTarget::At(pos(-1, 65, 0)));
        let inside = aim(&level, pos(0, 65, 0), Face::West, true, true, Face::South);
        assert_eq!(inside, ScaffoldTarget::At(pos(1, 65, 0)));
    }

    #[test]
    fn a_column_reaching_the_world_top_refuses() {
        let level = Level::new().put(0, 255, 0, BlockKind::Scaffolding);
        let aimed = aim(
            &level,
            pos(0, 255, 0),
            Face::North,
            false,
            false,
            Face::South,
        );
        assert_eq!(aimed, ScaffoldTarget::Refused);
    }

    #[test]
    fn a_non_scaffolding_click_uses_the_normal_path() {
        let level = Level::new().put(0, 65, 0, BlockKind::Stone);
        let aimed = aim(
            &level,
            pos(0, 65, 0),
            Face::North,
            false,
            false,
            Face::South,
        );
        assert_eq!(aimed, ScaffoldTarget::Normal);
    }

    #[test]
    fn hanging_beside_a_scaffolding_counts_one_more_and_is_bottom() {
        let level = Level::new().with(1, 70, 0, scaffold("2"));
        let view = level.at();
        assert_eq!(distance(&view, pos(0, 70, 0)), 3);
        let state = placed_state(&view, pos(0, 70, 0), false);
        assert_eq!(state.property("distance"), Some("3"));
        assert_eq!(state.property("bottom"), Some("true"));
    }

    #[test]
    fn standing_on_stone_is_distance_zero_and_not_bottom() {
        let level = Level::new().put(0, 64, 0, BlockKind::Stone);
        let view = level.at();
        let state = placed_state(&view, pos(0, 65, 0), false);
        assert_eq!(state.property("distance"), Some("0"));
        assert_eq!(state.property("bottom"), Some("false"));
    }

    #[test]
    fn unsupported_air_is_distance_seven() {
        let level = Level::new();
        assert_eq!(distance(&level.at(), pos(0, 70, 0)), 7);
    }

    #[test]
    fn placing_in_water_waterlogs() {
        let level = Level::new().put(0, 64, 0, BlockKind::Stone);
        let view = level.at();
        let state = placed_state(&view, pos(0, 65, 0), true);
        assert_eq!(state.property("waterlogged"), Some("true"));
        let dry = placed_state(&view, pos(0, 65, 0), false);
        assert_eq!(dry.property("waterlogged"), Some("false"));
    }
}
