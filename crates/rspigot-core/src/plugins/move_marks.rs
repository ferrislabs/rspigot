use rspigot_domain::{Rotation, Vec3};

use crate::world_state::DimensionKey;

pub(crate) const MOVE_THRESHOLD_SQUARED: f64 = 0.003_906_25;
pub(crate) const TURN_THRESHOLD_DEGREES: f32 = 10.0;
const FULL_TURN_DEGREES: f32 = 360.0;
const HALF_TURN_DEGREES: f32 = 180.0;

pub(crate) fn yaw_difference(a: f32, b: f32) -> f32 {
    let wrapped = (a - b).rem_euclid(FULL_TURN_DEGREES);
    if wrapped > HALF_TURN_DEGREES {
        FULL_TURN_DEGREES - wrapped
    } else {
        wrapped
    }
}

pub(crate) fn turn_between(a: Rotation, b: Rotation) -> f32 {
    yaw_difference(a.yaw, b.yaw) + (a.pitch - b.pitch).abs()
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MoveMarks {
    teleports: i32,
    dimension: DimensionKey,
    pub(crate) moved: Vec3,
    pub(crate) turned: Rotation,
}

impl MoveMarks {
    pub(crate) fn at(
        teleports: i32,
        dimension: &DimensionKey,
        position: Vec3,
        rotation: Rotation,
    ) -> Self {
        Self {
            teleports,
            dimension: dimension.clone(),
            moved: position,
            turned: rotation,
        }
    }

    pub(crate) fn follows(&self, teleports: i32, dimension: &DimensionKey) -> bool {
        self.teleports == teleports && self.dimension == *dimension
    }

    pub(crate) fn moved_far(&self, to: Vec3) -> bool {
        self.moved.distance_squared(to) > MOVE_THRESHOLD_SQUARED
    }

    pub(crate) fn turned_far(&self, to: Rotation) -> bool {
        turn_between(self.turned, to) > TURN_THRESHOLD_DEGREES
    }
}

#[cfg(test)]
mod tests {
    use rspigot_domain::Identifier;

    use super::*;

    fn marks() -> MoveMarks {
        MoveMarks::at(
            3,
            &Identifier::minecraft("overworld"),
            Vec3::new(10.0, 64.0, 10.0),
            Rotation::new(90.0, 0.0),
        )
    }

    #[test]
    fn a_step_of_exactly_one_sixteenth_of_a_block_does_not_pass() {
        let marks = marks();
        assert!(!marks.moved_far(Vec3::new(10.0625, 64.0, 10.0)));
        assert!(marks.moved_far(Vec3::new(10.0626, 64.0, 10.0)));
    }

    #[test]
    fn the_distance_counts_the_three_axes() {
        let marks = marks();
        assert!(!marks.moved_far(Vec3::new(10.03, 64.03, 10.03)));
        assert!(marks.moved_far(Vec3::new(10.04, 64.04, 10.04)));
    }

    #[test]
    fn a_turn_sums_the_yaw_and_the_pitch_and_must_pass_ten_degrees() {
        let marks = marks();
        assert!(!marks.turned_far(Rotation::new(95.0, 5.0)));
        assert!(marks.turned_far(Rotation::new(95.0, 5.5)));
        assert!(!marks.turned_far(Rotation::new(100.0, 0.0)));
        assert!(marks.turned_far(Rotation::new(80.0, 0.5)));
    }

    #[test]
    fn the_yaw_difference_is_taken_on_the_circle() {
        assert_eq!(yaw_difference(359.0, 1.0), 2.0);
        assert_eq!(yaw_difference(1.0, 359.0), 2.0);
        assert_eq!(yaw_difference(-170.0, 170.0), 20.0);
        assert_eq!(yaw_difference(0.0, 180.0), 180.0);
        let across = MoveMarks::at(
            0,
            &Identifier::minecraft("overworld"),
            Vec3::ZERO,
            Rotation::new(358.0, 0.0),
        );
        assert!(!across.turned_far(Rotation::new(6.0, 0.0)));
        assert!(across.turned_far(Rotation::new(9.0, 0.0)));
    }

    #[test]
    fn marks_follow_the_same_teleport_count_and_world_only() {
        let marks = marks();
        let overworld = Identifier::minecraft("overworld");
        assert!(marks.follows(3, &overworld));
        assert!(!marks.follows(4, &overworld));
        assert!(!marks.follows(3, &Identifier::minecraft("the_nether")));
    }
}
