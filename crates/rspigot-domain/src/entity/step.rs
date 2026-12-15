use rspigot_entities::EntityKind;

use super::step_sound::CrystalChime;
use crate::Vec3;

pub const MOVEMENT_FACTOR: f64 = 0.6;
pub const FIRST_STEP: f32 = 1.0;
const TURTLE_STEP: f32 = 0.15;
const STRIDER_STEP: f32 = 0.6;
const WARDEN_STEP: f32 = 0.55;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emission {
    None,
    Sounds,
    Events,
    All,
}

impl Emission {
    pub const fn emits_sounds(self) -> bool {
        matches!(self, Self::Sounds | Self::All)
    }

    pub const fn emits_events(self) -> bool {
        matches!(self, Self::Events | Self::All)
    }

    pub const fn emits_anything(self) -> bool {
        !matches!(self, Self::None)
    }
}

pub fn emission_of(kind: EntityKind) -> Emission {
    match kind {
        EntityKind::Shulker => Emission::None,
        EntityKind::Bat
        | EntityKind::Squid
        | EntityKind::GlowSquid
        | EntityKind::Guardian
        | EntityKind::ElderGuardian
        | EntityKind::Endermite
        | EntityKind::Silverfish
        | EntityKind::Breeze => Emission::Events,
        _ => Emission::All,
    }
}

pub fn next_step_after(kind: EntityKind, move_dist: f32) -> f32 {
    match kind {
        EntityKind::Turtle => move_dist + TURTLE_STEP,
        EntityKind::Strider => move_dist + STRIDER_STEP,
        EntityKind::Warden => move_dist + WARDEN_STEP,
        _ => (move_dist as i32 + 1) as f32,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepClock {
    pub move_dist: f32,
    pub fly_dist: f32,
    pub next_step: f32,
    pub chime: CrystalChime,
}

impl Default for StepClock {
    fn default() -> Self {
        Self::new()
    }
}

impl StepClock {
    pub const fn new() -> Self {
        Self {
            move_dist: 0.0,
            fly_dist: 0.0,
            next_step: FIRST_STEP,
            chime: CrystalChime::new(),
        }
    }

    pub fn advance(&mut self, movement: Vec3, climbing: bool) -> bool {
        let length = (movement.length() * MOVEMENT_FACTOR) as f32;
        let horizontal = (movement.horizontal_distance_sqr().sqrt() * MOVEMENT_FACTOR) as f32;
        self.move_dist += if climbing { length } else { horizontal };
        self.fly_dist += length;
        self.move_dist > self.next_step
    }

    pub fn schedule(&mut self, kind: EntityKind) {
        self.next_step = next_step_after(kind, self.move_dist);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_due_once_the_scaled_distance_passes_the_threshold() {
        let mut clock = StepClock::new();
        assert!(!clock.advance(Vec3::new(1.0, 0.0, 0.0), false));
        assert!(clock.advance(Vec3::new(1.0, 0.0, 0.0), false));
        clock.schedule(EntityKind::Cow);
        assert_eq!(clock.next_step, 2.0);
    }

    #[test]
    fn climbing_counts_the_vertical_part_and_walking_does_not() {
        let mut walking = StepClock::new();
        let mut climbing = StepClock::new();
        walking.advance(Vec3::new(0.0, 2.0, 0.0), false);
        climbing.advance(Vec3::new(0.0, 2.0, 0.0), true);
        assert_eq!(walking.move_dist, 0.0);
        assert!(climbing.move_dist > 1.0);
        assert!(walking.fly_dist > 1.0);
    }

    #[test]
    fn some_species_space_their_steps_differently() {
        assert_eq!(next_step_after(EntityKind::Cow, 2.4), 3.0);
        assert_eq!(next_step_after(EntityKind::Turtle, 2.0), 2.15);
        assert_eq!(next_step_after(EntityKind::Strider, 2.0), 2.6);
        assert_eq!(next_step_after(EntityKind::Warden, 2.0), 2.55);
    }

    #[test]
    fn the_emission_follows_the_vanilla_overrides() {
        assert_eq!(emission_of(EntityKind::Cow), Emission::All);
        assert_eq!(emission_of(EntityKind::Shulker), Emission::None);
        assert_eq!(emission_of(EntityKind::Bat), Emission::Events);
        assert!(!emission_of(EntityKind::Silverfish).emits_sounds());
        assert!(emission_of(EntityKind::Silverfish).emits_events());
    }
}
