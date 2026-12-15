use rspigot_data::sulfur_cube::Knockback;

use crate::{Vec3, mth};

pub const HORIZONTAL_HIT_ANGLE_SCALE: f32 = 1.6;
pub const VERTICAL_HIT_ANGLE_SCALE: f32 = 0.5;
pub const VERTICAL_POSITION_ANGLE_SCALE: f32 = 0.8;
pub const EXTRA_KNOCKBACK_DAMPENING: f32 = 0.25;
pub const HORIZONTAL_FACTOR: f32 = 0.4;
pub const VERTICAL_FACTOR: f64 = 1.2;
pub const LIMIT: f32 = 128.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kick {
    pub strength: f64,
    pub direction: (f64, f64),
    pub amount: f32,
    pub extra: bool,
    pub attacker_eye: Vec3,
    pub attacker_look: Vec3,
    pub attacker_position: Vec3,
    pub cube_position: Vec3,
    pub cube_center: Vec3,
    pub cube_height: f32,
    pub knockback_resistance: f64,
    pub modifiers: Knockback,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Pair {
    x: f32,
    y: f32,
}

impl Pair {
    fn rotate(self, angle: f64) -> Self {
        let cos = mth::cos(angle);
        let sin = mth::sin(angle);
        Self {
            x: self.x * cos - self.y * sin,
            y: self.y * cos + self.x * sin,
        }
    }

    fn scale(self, factor: f32) -> Self {
        Self {
            x: self.x * factor,
            y: self.y * factor,
        }
    }
}

fn clamped_map(value: f64, in_min: f64, in_max: f64, out_min: f64, out_max: f64) -> f64 {
    let delta = (value - in_min) / (in_max - in_min);
    if delta < 0.0 {
        out_min
    } else if delta > 1.0 {
        out_max
    } else {
        out_min + delta * (out_max - out_min)
    }
}

fn horizontal_hit_angle(scale: f32, direction: Pair, kick: &Kick) -> Pair {
    let to_cube = (kick.cube_center - kick.attacker_eye).normalize();
    let look = kick.attacker_look;
    let angle = (look.x * to_cube.z - look.z * to_cube.x)
        .atan2(look.x * to_cube.x + look.z * to_cube.z) as f32;
    direction.rotate(f64::from(angle * scale))
}

fn vertical_hit_angle(scale: f32, power: Pair, kick: &Kick) -> Pair {
    let half = 0.5 * kick.cube_height;
    let top = kick.cube_center + Vec3::new(0.0, f64::from(half), 0.0);
    let bottom = kick.cube_center + Vec3::new(0.0, f64::from(-half), 0.0);
    let to_top = (top - kick.attacker_eye).normalize();
    let to_bottom = (bottom - kick.attacker_eye).normalize();
    let mapped = clamped_map(kick.attacker_look.y, to_top.y, to_bottom.y, -1.0, 1.0) as f32;
    let mut shift = (mapped * scale).abs();
    if mapped < 0.0 {
        shift = -shift;
    }
    Pair {
        x: power.x * (1.0 - shift),
        y: power.y * (1.0 + shift),
    }
}

fn vertical_position_angle(scale: f32, power: Pair, original: Pair, kick: &Kick) -> Pair {
    let delta = kick.cube_position - kick.attacker_position;
    let horizontal = (delta.x * delta.x + delta.z * delta.z).sqrt();
    let angle = (-delta.y).atan2(horizontal) as f32;
    let mut rotated = power.rotate(f64::from(-angle * scale));
    let across = if original.x > 0.0 {
        rotated.x.abs() / original.x
    } else {
        0.0
    };
    let up = if original.y > 0.0 {
        rotated.y.abs() / original.y
    } else {
        0.0
    };
    let widest = across.max(up);
    if widest > 1.0 {
        rotated = rotated.scale(1.0 / widest);
    }
    rotated
}

pub fn kick_delta(kick: &Kick) -> Vec3 {
    let original = Pair {
        x: kick.modifiers.horizontal_power,
        y: kick.modifiers.vertical_power,
    };
    let aimed = horizontal_hit_angle(
        HORIZONTAL_HIT_ANGLE_SCALE,
        Pair {
            x: kick.direction.0 as f32,
            y: kick.direction.1 as f32,
        },
        kick,
    );
    let transferred = vertical_hit_angle(VERTICAL_HIT_ANGLE_SCALE, original, kick);
    let power = vertical_position_angle(VERTICAL_POSITION_ANGLE_SCALE, transferred, original, kick);
    let dampening = if kick.extra {
        kick.strength as f32 * EXTRA_KNOCKBACK_DAMPENING
    } else {
        1.0
    };
    let factor = kick.amount.sqrt() * dampening;
    let resistance = (1.0 - kick.knockback_resistance) as f32;
    let horizontal = (power.x * factor * resistance * HORIZONTAL_FACTOR).clamp(-LIMIT, LIMIT);
    let vertical = (power.y * factor * resistance).clamp(-LIMIT, LIMIT);
    let impulse = Vec3::new(f64::from(aimed.x), 0.0, f64::from(aimed.y))
        .normalize()
        .scale(f64::from(horizontal));
    Vec3::new(
        -impulse.x,
        f64::from(vertical) * VERTICAL_FACTOR,
        -impulse.z,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level_kick() -> Kick {
        Kick {
            strength: 0.4,
            direction: (0.0, -1.0),
            amount: 1.0,
            extra: false,
            attacker_eye: Vec3::new(0.0, 1.62, 0.0),
            attacker_look: Vec3::new(0.0, 0.0, 1.0),
            attacker_position: Vec3::new(0.0, 0.0, 0.0),
            cube_position: Vec3::new(0.0, 0.0, 2.0),
            cube_center: Vec3::new(0.0, 1.62, 2.0),
            cube_height: 2.0,
            knockback_resistance: 0.0,
            modifiers: Knockback {
                horizontal_power: 1.0,
                vertical_power: 0.5,
            },
        }
    }

    #[test]
    fn a_head_on_kick_sends_the_cube_straight_away_with_the_archetype_powers() {
        let delta = level_kick();
        let delta = kick_delta(&delta);
        assert!(delta.x.abs() < 1.0e-6, "{delta:?}");
        assert!((delta.z - 0.4).abs() < 1.0e-4, "{delta:?}");
        assert!(delta.y > 0.0, "{delta:?}");
    }

    #[test]
    fn the_archetype_horizontal_power_scales_the_kick_linearly() {
        let mut weak = level_kick();
        weak.modifiers.horizontal_power = 0.5;
        let strong = level_kick();
        let (weak, strong) = (kick_delta(&weak), kick_delta(&strong));
        assert!(
            (strong.z / weak.z - 2.0).abs() < 1.0e-4,
            "{weak:?} {strong:?}"
        );
    }

    #[test]
    fn knockback_resistance_scales_both_components_down() {
        let plain = kick_delta(&level_kick());
        let mut resisted = level_kick();
        resisted.knockback_resistance = 0.5;
        let resisted = kick_delta(&resisted);
        assert!((resisted.z / plain.z - 0.5).abs() < 1.0e-4);
        assert!((resisted.y / plain.y - 0.5).abs() < 1.0e-4);
    }

    #[test]
    fn a_negative_resistance_amplifies_the_kick() {
        let plain = kick_delta(&level_kick());
        let mut soft = level_kick();
        soft.knockback_resistance = -2.0;
        let soft = kick_delta(&soft);
        assert!((soft.z / plain.z - 3.0).abs() < 1.0e-4);
    }

    #[test]
    fn the_damage_amount_enters_as_its_square_root() {
        let one = kick_delta(&level_kick());
        let mut hard = level_kick();
        hard.amount = 9.0;
        let hard = kick_delta(&hard);
        assert!((hard.z / one.z - 3.0).abs() < 1.0e-4);
    }

    #[test]
    fn the_extra_flag_damps_the_kick_by_a_quarter_of_the_strength() {
        let plain = kick_delta(&level_kick());
        let mut damped = level_kick();
        damped.extra = true;
        damped.strength = 2.0;
        let damped = kick_delta(&damped);
        assert!((damped.z / plain.z - 0.5).abs() < 1.0e-4);
    }

    #[test]
    fn a_kick_aimed_at_the_lower_half_pushes_less_and_never_lifts_less() {
        let level = kick_delta(&level_kick());
        let mut low = level_kick();
        low.attacker_eye = Vec3::new(0.0, 0.1, 0.0);
        low.attacker_look = Vec3::new(0.0, 0.0, 1.0);
        let low = kick_delta(&low);
        assert!(low.z < level.z, "{level:?} {low:?}");
        assert!(low.y >= level.y - 1.0e-6, "{level:?} {low:?}");
    }

    #[test]
    fn a_kick_from_the_side_is_turned_toward_the_hit_angle() {
        let mut side = level_kick();
        side.attacker_look = Vec3::new(1.0, 0.0, 0.0).normalize();
        let turned = kick_delta(&side);
        assert!(turned.x.abs() > 1.0e-3, "{turned:?}");
    }

    #[test]
    fn the_components_stay_inside_the_vanilla_limits() {
        let mut huge = level_kick();
        huge.amount = 1.0e12;
        let huge = kick_delta(&huge);
        assert!(huge.z.abs() <= f64::from(LIMIT) + 1.0e-3);
        assert!(huge.y.abs() <= f64::from(LIMIT) * VERTICAL_FACTOR + 1.0e-3);
    }
}
