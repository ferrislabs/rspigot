pub const DROWNING_AIR: i32 = -20;
pub const AIR_REFILL: i32 = 4;
pub const DROWN_DAMAGE: f32 = 2.0;
pub const DROWN_ENTITY_EVENT: i8 = 67;

pub fn decrease(air: i32, oxygen_bonus: f64, roll: f64) -> i32 {
    if oxygen_bonus > 0.0 && roll >= 1.0 / (oxygen_bonus + 1.0) {
        air
    } else {
        air - 1
    }
}

pub fn increase(air: i32, max: i32) -> i32 {
    (air + AIR_REFILL).min(max)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Respiration {
    #[default]
    Standard,
    InstantRefill,
    NoDecrease,
}

impl Respiration {
    fn lose(self, air: i32, oxygen_bonus: f64, roll: f64) -> i32 {
        match self {
            Self::NoDecrease => air,
            _ => decrease(air, oxygen_bonus, roll),
        }
    }

    fn refill(self, air: i32, max: i32) -> i32 {
        match self {
            Self::InstantRefill => max,
            _ => increase(air, max),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Breath {
    pub eye_in_water: bool,
    pub eye_in_bubble_column: bool,
    pub breathes_underwater: bool,
    pub water_breathing: bool,
    pub refill_effects: bool,
    pub invulnerable: bool,
    pub oxygen_bonus: f64,
    pub respiration: Respiration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AirTick {
    pub air: i32,
    pub drown: bool,
}

pub fn breathe(air: i32, max: i32, breath: &Breath, roll: f64) -> AirTick {
    let submerged = breath.eye_in_water && !breath.eye_in_bubble_column;
    if submerged {
        if !breath.breathes_underwater && !breath.water_breathing && !breath.invulnerable {
            let air = breath.respiration.lose(air, breath.oxygen_bonus, roll);
            if air <= DROWNING_AIR {
                return AirTick {
                    air: 0,
                    drown: true,
                };
            }
            return AirTick { air, drown: false };
        }
        if air < max && breath.refill_effects {
            return AirTick {
                air: breath.respiration.refill(air, max),
                drown: false,
            };
        }
        return AirTick { air, drown: false };
    }
    if air < max {
        return AirTick {
            air: breath.respiration.refill(air, max),
            drown: false,
        };
    }
    AirTick { air, drown: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wet() -> Breath {
        Breath {
            eye_in_water: true,
            eye_in_bubble_column: false,
            breathes_underwater: false,
            water_breathing: false,
            refill_effects: true,
            invulnerable: false,
            oxygen_bonus: 0.0,
            respiration: Respiration::Standard,
        }
    }

    #[test]
    fn decrease_without_oxygen_bonus_loses_one_for_any_roll() {
        for roll in [0.0, 0.3, 0.999] {
            assert_eq!(decrease(300, 0.0, roll), 299);
        }
    }

    #[test]
    fn decrease_with_respiration_three_skips_on_high_roll() {
        assert_eq!(decrease(100, 3.0, 0.24), 99);
        assert_eq!(decrease(100, 3.0, 0.25), 100);
        assert_eq!(decrease(100, 3.0, 0.9), 100);
    }

    #[test]
    fn increase_adds_four_and_caps_at_max() {
        assert_eq!(increase(298, 300), 300);
        assert_eq!(increase(100, 300), 104);
    }

    #[test]
    fn breathe_drowns_when_air_reaches_minus_twenty() {
        let tick = breathe(-19, 300, &wet(), 0.0);
        assert_eq!(
            tick,
            AirTick {
                air: 0,
                drown: true
            }
        );
        let tick = breathe(-18, 300, &wet(), 0.0);
        assert_eq!(
            tick,
            AirTick {
                air: -19,
                drown: false
            }
        );
    }

    #[test]
    fn breathe_refills_with_water_breathing_but_not_nautilus_alone() {
        let breathing = Breath {
            water_breathing: true,
            ..wet()
        };
        assert_eq!(
            breathe(100, 300, &breathing, 0.0),
            AirTick {
                air: 104,
                drown: false
            }
        );
        let nautilus = Breath {
            water_breathing: true,
            refill_effects: false,
            ..wet()
        };
        assert_eq!(
            breathe(100, 300, &nautilus, 0.0),
            AirTick {
                air: 100,
                drown: false
            }
        );
    }

    #[test]
    fn breathe_refills_when_invulnerable_or_in_bubble_column() {
        let creative = Breath {
            invulnerable: true,
            ..wet()
        };
        assert_eq!(
            breathe(100, 300, &creative, 0.0),
            AirTick {
                air: 104,
                drown: false
            }
        );
        let bubbles = Breath {
            eye_in_bubble_column: true,
            ..wet()
        };
        assert_eq!(
            breathe(100, 300, &bubbles, 0.0),
            AirTick {
                air: 104,
                drown: false
            }
        );
    }

    #[test]
    fn instant_refill_restores_the_whole_supply_out_of_the_water_and_when_breathing() {
        let dolphin = Breath {
            respiration: Respiration::InstantRefill,
            ..wet()
        };
        let dry = Breath {
            eye_in_water: false,
            ..dolphin
        };
        assert_eq!(
            breathe(10, 4800, &dry, 0.0),
            AirTick {
                air: 4800,
                drown: false
            }
        );
        let breathing = Breath {
            water_breathing: true,
            ..dolphin
        };
        assert_eq!(
            breathe(10, 4800, &breathing, 0.0),
            AirTick {
                air: 4800,
                drown: false
            }
        );
        assert_eq!(
            breathe(10, 4800, &dolphin, 0.0),
            AirTick {
                air: 9,
                drown: false
            }
        );
    }

    #[test]
    fn no_decrease_keeps_the_air_while_submerged_without_refilling_it() {
        let golem = Breath {
            respiration: Respiration::NoDecrease,
            ..wet()
        };
        assert_eq!(
            breathe(100, 300, &golem, 0.0),
            AirTick {
                air: 100,
                drown: false
            }
        );
    }
}
