use rspigot_domain::BlockPos;

use crate::bot::{Area, Rng};

pub const SHEEP: usize = 40;
const MARGIN: f64 = 1.5;
const LIFT: i32 = 24;
const CLEARANCE: i32 = 4;
const TNT_EVERY: u64 = 100;
const REFILL_EVERY: u64 = 400;
const WOOL_EVERY: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    Walk,
    SheepWars,
}

#[derive(Debug, Clone, Copy)]
struct Platform {
    min_x: i32,
    min_z: i32,
    size: i32,
}

impl Platform {
    fn centered(x: i32, z: i32, size: i32) -> Self {
        Self {
            min_x: x - size / 2,
            min_z: z - size / 2,
            size,
        }
    }

    fn build(&self, level: i32) -> Vec<String> {
        let max_x = self.min_x + self.size - 1;
        let max_z = self.min_z + self.size - 1;
        vec![
            format!(
                "fill {} {level} {} {max_x} {level} {max_z} minecraft:stone",
                self.min_x, self.min_z
            ),
            format!(
                "fill {} {} {} {max_x} {} {max_z} minecraft:air",
                self.min_x,
                level + 1,
                self.min_z,
                level + CLEARANCE
            ),
        ]
    }

    fn area(&self, ground: f64) -> Area {
        Area {
            min_x: f64::from(self.min_x) + MARGIN,
            max_x: f64::from(self.min_x + self.size) - MARGIN,
            min_z: f64::from(self.min_z) + MARGIN,
            max_z: f64::from(self.min_z + self.size) - MARGIN,
            ground,
        }
    }

    fn ring(&self, index: usize) -> (i32, i32) {
        let side = (self.size - 1) as usize;
        let k = index % (4 * side);
        let (edge, offset) = (k / side, (k % side) as i32);
        let far = self.size - 1;
        let (dx, dz) = match edge {
            0 => (offset, 0),
            1 => (far, offset),
            2 => (far - offset, far),
            _ => (0, far - offset),
        };
        (self.min_x + dx, self.min_z + dz)
    }
}

impl Scenario {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "walk" => Some(Self::Walk),
            "sheepwars" => Some(Self::SheepWars),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Walk => "walk",
            Self::SheepWars => "sheepwars",
        }
    }

    fn level(spawn: BlockPos) -> i32 {
        spawn.y + LIFT
    }

    fn ground(spawn: BlockPos) -> f64 {
        f64::from(Self::level(spawn) + 1)
    }

    fn walk_platform(spawn: BlockPos) -> Platform {
        Platform::centered(spawn.x, spawn.z, 48)
    }

    fn team_platforms(spawn: BlockPos) -> [Platform; 2] {
        [
            Platform::centered(spawn.x - 24, spawn.z, 16),
            Platform::centered(spawn.x + 24, spawn.z, 16),
        ]
    }

    fn central(spawn: BlockPos) -> Platform {
        Platform::centered(spawn.x, spawn.z, 12)
    }

    fn central_point(spawn: BlockPos, rng: &mut Rng) -> (f64, f64) {
        let area = Self::central(spawn).area(0.0);
        (
            area.min_x + rng.next_f64() * (area.max_x - area.min_x),
            area.min_z + rng.next_f64() * (area.max_z - area.min_z),
        )
    }

    pub fn setup(&self, spawn: BlockPos, seed: u64) -> Vec<String> {
        let level = Self::level(spawn);
        match self {
            Self::Walk => Self::walk_platform(spawn).build(level),
            Self::SheepWars => {
                let mut commands = Vec::new();
                for platform in Self::team_platforms(spawn) {
                    commands.extend(platform.build(level));
                }
                commands.extend(Self::central(spawn).build(level));
                let mut rng = Rng::new(seed ^ 0x5EED_5EED);
                let y = Self::ground(spawn);
                for _ in 0..SHEEP {
                    let (x, z) = Self::central_point(spawn, &mut rng);
                    commands.push(format!("summon minecraft:sheep {x:.2} {y} {z:.2}"));
                }
                commands
            }
        }
    }

    pub fn areas(&self, spawn: BlockPos) -> Vec<Area> {
        let ground = Self::ground(spawn);
        match self {
            Self::Walk => vec![Self::walk_platform(spawn).area(ground)],
            Self::SheepWars => Self::team_platforms(spawn)
                .iter()
                .map(|platform| platform.area(ground))
                .collect(),
        }
    }

    pub fn team(&self, index: usize) -> usize {
        match self {
            Self::Walk => 0,
            Self::SheepWars => index % 2,
        }
    }

    pub fn periodic(&self, spawn: BlockPos, tick: u64, rng: &mut Rng) -> Vec<String> {
        if *self == Self::Walk || tick == 0 {
            return Vec::new();
        }
        let mut commands = Vec::new();
        let level = Self::level(spawn);
        if tick.is_multiple_of(TNT_EVERY) {
            let (x, z) = Self::central_point(spawn, rng);
            commands.push(format!(
                "summon minecraft:tnt {x:.2} {} {z:.2}",
                Self::ground(spawn)
            ));
        }
        if tick.is_multiple_of(REFILL_EVERY) {
            commands.extend(Self::central(spawn).build(level));
        }
        if tick.is_multiple_of(WOOL_EVERY) {
            let step = (tick / WOOL_EVERY) as usize;
            let team = step % 2;
            let (x, z) = Self::team_platforms(spawn)[team].ring(step / 2);
            let wool = if team == 0 { "red_wool" } else { "blue_wool" };
            commands.push(format!("setblock {x} {} {z} minecraft:{wool}", level + 1));
        }
        commands
    }
}

pub fn is_sheep(command: &str) -> bool {
    command.starts_with("summon minecraft:sheep")
}

pub fn is_tnt(command: &str) -> bool {
    command.starts_with("summon minecraft:tnt")
}

pub fn is_wool(command: &str) -> bool {
    command.starts_with("setblock") && command.ends_with("_wool")
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF_WIDTH: f64 = 0.3;

    const SPAWN: BlockPos = BlockPos {
        x: 100,
        y: 70,
        z: -30,
    };

    fn fill_volume(command: &str) -> Option<i64> {
        let parts: Vec<&str> = command.split(' ').collect();
        if parts[0] != "fill" {
            return None;
        }
        let n: Vec<i64> = parts[1..7].iter().map(|p| p.parse().unwrap()).collect();
        Some((n[3] - n[0] + 1) * (n[4] - n[1] + 1) * (n[5] - n[2] + 1))
    }

    fn wool_cell(command: &str) -> (i32, i32, i32) {
        let parts: Vec<&str> = command.split(' ').collect();
        (
            parts[1].parse().unwrap(),
            parts[2].parse().unwrap(),
            parts[3].parse().unwrap(),
        )
    }

    #[test]
    fn parse_knows_both_scenarios_only() {
        assert_eq!(Scenario::parse("walk"), Some(Scenario::Walk));
        assert_eq!(Scenario::parse("sheepwars"), Some(Scenario::SheepWars));
        assert_eq!(Scenario::parse("other"), None);
    }

    #[test]
    fn sheepwars_setup_summons_forty_sheep_on_the_central_platform() {
        let commands = Scenario::SheepWars.setup(SPAWN, 1);
        let sheep: Vec<&String> = commands.iter().filter(|c| is_sheep(c)).collect();
        assert_eq!(sheep.len(), 40);
        let central = Scenario::central(SPAWN).area(0.0);
        for command in sheep {
            let parts: Vec<&str> = command.split(' ').collect();
            let x: f64 = parts[2].parse().unwrap();
            let z: f64 = parts[4].parse().unwrap();
            assert!(x >= central.min_x && x <= central.max_x);
            assert!(z >= central.min_z && z <= central.max_z);
        }
    }

    #[test]
    fn sheep_positions_follow_the_seed() {
        assert_eq!(
            Scenario::SheepWars.setup(SPAWN, 3),
            Scenario::SheepWars.setup(SPAWN, 3)
        );
        assert_ne!(
            Scenario::SheepWars.setup(SPAWN, 3),
            Scenario::SheepWars.setup(SPAWN, 4)
        );
    }

    #[test]
    fn fill_volumes_stay_under_the_command_limit() {
        for scenario in [Scenario::Walk, Scenario::SheepWars] {
            let mut commands = scenario.setup(SPAWN, 1);
            for tick in 0..2000 {
                commands.extend(scenario.periodic(SPAWN, tick, &mut Rng::new(tick)));
            }
            let volumes: Vec<i64> = commands.iter().filter_map(|c| fill_volume(c)).collect();
            assert!(!volumes.is_empty());
            assert!(volumes.iter().all(|v| *v > 0 && *v <= 32_768));
        }
    }

    #[test]
    fn walk_has_one_platform_and_no_periodic_commands() {
        assert_eq!(Scenario::Walk.areas(SPAWN).len(), 1);
        assert_eq!(Scenario::Walk.setup(SPAWN, 1).len(), 2);
        let mut rng = Rng::new(1);
        for tick in 0..1000 {
            assert!(Scenario::Walk.periodic(SPAWN, tick, &mut rng).is_empty());
        }
    }

    #[test]
    fn areas_sit_on_the_platform_with_room_for_the_wool_ring() {
        let areas = Scenario::SheepWars.areas(SPAWN);
        assert_eq!(areas.len(), 2);
        let ground = f64::from(SPAWN.y + 24 + 1);
        for (area, platform) in areas.iter().zip(Scenario::team_platforms(SPAWN)) {
            assert_eq!(area.ground, ground);
            assert_eq!(area.min_x, f64::from(platform.min_x) + 1.5);
            assert_eq!(area.max_x, f64::from(platform.min_x + 16) - 1.5);
        }
    }

    #[test]
    fn team_follows_parity_in_sheepwars() {
        assert_eq!(Scenario::SheepWars.team(0), 0);
        assert_eq!(Scenario::SheepWars.team(3), 1);
        assert_eq!(Scenario::Walk.team(3), 0);
    }

    #[test]
    fn periodic_summons_tnt_every_hundred_ticks_and_refills() {
        let mut rng = Rng::new(1);
        let mut tnt = 0;
        let mut refills = 0;
        for tick in 0..=800 {
            let commands = Scenario::SheepWars.periodic(SPAWN, tick, &mut rng);
            tnt += commands.iter().filter(|c| is_tnt(c)).count();
            refills += commands.iter().filter(|c| c.starts_with("fill")).count();
        }
        assert_eq!(tnt, 8);
        assert_eq!(refills, 4);
    }

    #[test]
    fn wool_columns_are_on_team_platforms_outside_the_walk_areas() {
        let areas = Scenario::SheepWars.areas(SPAWN);
        let platforms = Scenario::team_platforms(SPAWN);
        let mut rng = Rng::new(1);
        let mut placed = [0usize; 2];
        for tick in 0..6000 {
            for command in Scenario::SheepWars.periodic(SPAWN, tick, &mut rng) {
                if !is_wool(&command) {
                    continue;
                }
                let (x, y, z) = wool_cell(&command);
                assert_eq!(y, SPAWN.y + 25);
                let team = if command.contains("red") { 0 } else { 1 };
                placed[team] += 1;
                let platform = platforms[team];
                assert!(x >= platform.min_x && x < platform.min_x + 16);
                assert!(z >= platform.min_z && z < platform.min_z + 16);
                for area in &areas {
                    let outside = f64::from(x + 1) <= area.min_x - HALF_WIDTH
                        || f64::from(x) >= area.max_x + HALF_WIDTH
                        || f64::from(z + 1) <= area.min_z - HALF_WIDTH
                        || f64::from(z) >= area.max_z + HALF_WIDTH;
                    assert!(outside, "wool at {x} {z} inside an area");
                }
            }
        }
        assert!(placed[0] > 0 && placed[1] > 0);
    }
}
