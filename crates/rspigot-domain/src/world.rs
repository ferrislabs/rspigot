use crate::ident::Identifier;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("world height min_y={min_y} height={height} is not a multiple of 16")]
pub struct InvalidWorldHeight {
    pub min_y: i32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorldHeight {
    pub min_y: i32,
    pub height: u32,
}

impl WorldHeight {
    pub fn new(min_y: i32, height: u32) -> Result<Self, InvalidWorldHeight> {
        if min_y % 16 != 0 || !height.is_multiple_of(16) || height == 0 {
            return Err(InvalidWorldHeight { min_y, height });
        }
        Ok(Self { min_y, height })
    }

    pub const OVERWORLD: Self = Self {
        min_y: -64,
        height: 384,
    };
    pub const NETHER: Self = Self {
        min_y: 0,
        height: 256,
    };
    pub const END: Self = Self {
        min_y: 0,
        height: 256,
    };

    pub const fn section_count(self) -> usize {
        (self.height / 16) as usize
    }

    pub const fn max_y(self) -> i32 {
        self.min_y + self.height as i32 - 1
    }

    pub const fn contains(self, y: i32) -> bool {
        y >= self.min_y && y <= self.max_y()
    }

    pub const fn min_section(self) -> i32 {
        self.min_y >> 4
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Difficulty {
    Peaceful,
    #[default]
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    pub const fn id(self) -> u8 {
        match self {
            Self::Peaceful => 0,
            Self::Easy => 1,
            Self::Normal => 2,
            Self::Hard => 3,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "peaceful" | "0" => Self::Peaceful,
            "easy" | "1" => Self::Easy,
            "normal" | "2" => Self::Normal,
            "hard" | "3" => Self::Hard,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CoordinateScale(f64);

impl CoordinateScale {
    pub const ONE: Self = Self(1.0);
    pub const NETHER: Self = Self(8.0);

    pub fn new(value: f64) -> Option<Self> {
        (value.is_finite() && value > 0.0).then_some(Self(value))
    }

    pub const fn get(self) -> f64 {
        self.0
    }
}

impl PartialEq for CoordinateScale {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for CoordinateScale {}

impl std::hash::Hash for CoordinateScale {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}

pub fn teleportation_scale(from: &Dimension, to: &Dimension) -> f64 {
    from.coordinate_scale.get() / to.coordinate_scale.get()
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Dimension {
    pub key: Identifier,
    pub dimension_type: Identifier,
    pub height: WorldHeight,
    pub has_skylight: bool,
    pub has_ceiling: bool,
    pub has_fixed_time: bool,
    pub sea_level: i32,
    pub piglins_zombify: bool,
    pub coordinate_scale: CoordinateScale,
}

impl Dimension {
    pub fn overworld() -> Self {
        Self {
            key: Identifier::minecraft("overworld"),
            dimension_type: Identifier::minecraft("overworld"),
            height: WorldHeight::OVERWORLD,
            has_skylight: true,
            has_ceiling: false,
            has_fixed_time: false,
            sea_level: 63,
            piglins_zombify: true,
            coordinate_scale: CoordinateScale::ONE,
        }
    }

    pub fn nether() -> Self {
        Self {
            key: Identifier::minecraft("the_nether"),
            dimension_type: Identifier::minecraft("the_nether"),
            height: WorldHeight::NETHER,
            has_skylight: false,
            has_ceiling: true,
            has_fixed_time: true,
            sea_level: 32,
            piglins_zombify: false,
            coordinate_scale: CoordinateScale::NETHER,
        }
    }

    pub fn end() -> Self {
        Self {
            key: Identifier::minecraft("the_end"),
            dimension_type: Identifier::minecraft("the_end"),
            height: WorldHeight::END,
            has_skylight: true,
            has_ceiling: false,
            has_fixed_time: true,
            sea_level: 0,
            piglins_zombify: true,
            coordinate_scale: CoordinateScale::ONE,
        }
    }

    pub fn has_dragon_fight(&self) -> bool {
        crate::dimension_type_info::of(self.dimension_type.as_str()).has_ender_dragon_fight
    }

    pub fn has_day_cycle(&self) -> bool {
        self.has_skylight && !self.has_fixed_time
    }

    pub fn can_have_weather(&self) -> bool {
        self.has_skylight && !self.has_ceiling && self.key != Identifier::minecraft("the_end")
    }
}

#[cfg(test)]
mod dimension_tests {
    use super::*;

    #[test]
    fn the_end_has_skylight_but_no_day_cycle_or_weather() {
        let end = Dimension::end();
        assert!(end.has_skylight);
        assert!(!end.has_day_cycle());
        assert!(!end.can_have_weather());
    }

    #[test]
    fn only_the_overworld_has_a_day_cycle() {
        assert!(Dimension::overworld().has_day_cycle());
        assert!(!Dimension::nether().has_day_cycle());
    }

    #[test]
    fn coordinate_scale_refuses_non_positive_and_non_finite_values() {
        assert!(CoordinateScale::new(0.0).is_none());
        assert!(CoordinateScale::new(-1.0).is_none());
        assert!(CoordinateScale::new(f64::NAN).is_none());
        assert!(CoordinateScale::new(f64::INFINITY).is_none());
        assert_eq!(
            CoordinateScale::new(3.5).map(CoordinateScale::get),
            Some(3.5)
        );
    }

    #[test]
    fn vanilla_dimensions_carry_their_coordinate_scale() {
        assert_eq!(Dimension::overworld().coordinate_scale.get(), 1.0);
        assert_eq!(Dimension::end().coordinate_scale.get(), 1.0);
        assert_eq!(Dimension::nether().coordinate_scale.get(), 8.0);
    }

    #[test]
    fn teleportation_scale_is_source_over_target() {
        let (overworld, nether) = (Dimension::overworld(), Dimension::nether());
        assert_eq!(teleportation_scale(&overworld, &nether), 0.125);
        assert_eq!(teleportation_scale(&nether, &overworld), 8.0);
    }

    #[test]
    fn dimensions_with_equal_scales_hash_equal() {
        use std::collections::HashSet;
        let mut set = HashSet::new();
        set.insert(Dimension::nether());
        assert!(set.contains(&Dimension::nether()));
        let mut other = Dimension::nether();
        other.coordinate_scale = CoordinateScale::new(4.0).expect("a scale");
        assert!(!set.contains(&other));
    }
}
