use rspigot_core::events::{InputState, MovementAction, PlayerInput};
use rspigot_domain::{Rotation, Vec3};

pub const SPRINT_SPEED: f64 = 0.2806;
pub const JUMP_VELOCITY: f64 = 0.42;
pub const GRAVITY: f64 = 0.08;
pub const DRAG: f64 = 0.98;
pub const CHUNKS_PER_TICK: f32 = 9.0;

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, low: u32, high: u32) -> u32 {
        low + (self.next_u64() % u64::from(high - low + 1)) as u32
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Area {
    pub min_x: f64,
    pub max_x: f64,
    pub min_z: f64,
    pub max_z: f64,
    pub ground: f64,
}

pub enum Walk {
    Circle {
        center_x: f64,
        center_z: f64,
        radius: f64,
        angle: f64,
    },
    Wander {
        heading: f64,
        turn_in: u32,
    },
}

pub struct Bot {
    pub position: Vec3,
    vy: f64,
    on_ground: bool,
    yaw: f32,
    pitch: f32,
    walk: Walk,
    area: Area,
    rng: Rng,
    jump_in: u32,
    last_input: Option<InputState>,
    ticks: u64,
}

impl Bot {
    pub fn new(index: usize, seed: u64, area: Area) -> Self {
        let mut rng =
            Rng::new(seed.wrapping_add((index as u64).wrapping_mul(0xD1B5_4A32_D192_ED03)));
        let center_x = (area.min_x + area.max_x) / 2.0;
        let center_z = (area.min_z + area.max_z) / 2.0;
        let (walk, x, z) = if index.is_multiple_of(2) {
            let limit =
                ((area.max_x - area.min_x).min(area.max_z - area.min_z) / 2.0 - 0.5).max(1.0);
            let radius = (3.0 + (index % 6) as f64).min(limit);
            let angle = rng.next_f64() * std::f64::consts::TAU;
            (
                Walk::Circle {
                    center_x,
                    center_z,
                    radius,
                    angle,
                },
                center_x + radius * angle.cos(),
                center_z + radius * angle.sin(),
            )
        } else {
            let heading = rng.next_f64() * std::f64::consts::TAU;
            let turn_in = rng.range(20, 60);
            (Walk::Wander { heading, turn_in }, center_x, center_z)
        };
        let jump_in = rng.range(30, 90);
        Self {
            position: Vec3::new(x, area.ground, z),
            vy: 0.0,
            on_ground: true,
            yaw: 0.0,
            pitch: 0.0,
            walk,
            area,
            rng,
            jump_in,
            last_input: None,
            ticks: 0,
        }
    }

    fn horizontal_step(&mut self) -> (f64, f64) {
        match &mut self.walk {
            Walk::Circle { radius, angle, .. } => {
                let delta = 2.0 * (SPRINT_SPEED / (2.0 * *radius)).asin();
                let next = *angle + delta;
                let dx = *radius * (next.cos() - angle.cos());
                let dz = *radius * (next.sin() - angle.sin());
                *angle = next;
                (dx, dz)
            }
            Walk::Wander { heading, turn_in } => {
                if *turn_in == 0 {
                    *heading = self.rng.next_f64() * std::f64::consts::TAU;
                    *turn_in = self.rng.range(20, 60);
                }
                *turn_in -= 1;
                let mut vx = -heading.sin();
                let mut vz = heading.cos();
                let area = &self.area;
                let x = self.position.x + vx * SPRINT_SPEED;
                let z = self.position.z + vz * SPRINT_SPEED;
                if x < area.min_x || x > area.max_x {
                    vx = -vx;
                }
                if z < area.min_z || z > area.max_z {
                    vz = -vz;
                }
                *heading = (-vx).atan2(vz);
                (vx * SPRINT_SPEED, vz * SPRINT_SPEED)
            }
        }
    }

    fn will_jump(&self) -> bool {
        self.on_ground && self.jump_in == 0
    }

    pub fn step(&mut self) {
        let (dx, dz) = self.horizontal_step();
        self.position.x += dx;
        self.position.z += dz;
        self.yaw = (-dx).atan2(dz).to_degrees() as f32;
        self.ticks += 1;
        self.pitch = (20.0 * (self.ticks as f64 * 0.05).sin()) as f32;
        if self.will_jump() {
            self.vy = JUMP_VELOCITY;
            self.on_ground = false;
            self.jump_in = self.rng.range(30, 90);
        } else if self.on_ground {
            self.jump_in = self.jump_in.saturating_sub(1);
        }
        if !self.on_ground {
            self.position.y += self.vy;
            self.vy = (self.vy - GRAVITY) * DRAG;
            if self.position.y <= self.area.ground {
                self.position.y = self.area.ground;
                self.vy = 0.0;
                self.on_ground = true;
            }
        }
    }

    fn recenter(&mut self, target: Vec3) {
        let area = self.area;
        let x = target.x.clamp(area.min_x, area.max_x);
        let z = target.z.clamp(area.min_z, area.max_z);
        let y = target.y.max(area.ground);
        if let Walk::Circle {
            center_x,
            center_z,
            radius,
            angle,
        } = &mut self.walk
        {
            let dx = x - *center_x;
            let dz = z - *center_z;
            *angle = dz.atan2(dx);
            *radius = dx.hypot(dz).max(1.0);
        }
        self.position = Vec3::new(x, y, z);
        self.vy = 0.0;
        self.on_ground = y <= area.ground;
    }

    pub fn inputs(&mut self, teleport: Option<(i32, Vec3)>, batches: u32) -> Vec<PlayerInput> {
        let mut out = Vec::with_capacity(batches as usize + 4);
        if let Some((id, target)) = teleport {
            out.push(PlayerInput::TeleportConfirm(id));
            self.recenter(target);
        }
        for _ in 0..batches {
            out.push(PlayerInput::ChunkBatchReceived {
                chunks_per_tick: CHUNKS_PER_TICK,
            });
        }
        let state = InputState {
            forward: true,
            sprint: true,
            jump: self.will_jump(),
            ..InputState::default()
        };
        if self.last_input != Some(state) {
            self.last_input = Some(state);
            out.push(PlayerInput::Input(state));
        }
        self.step();
        out.push(PlayerInput::Move {
            position: Some(self.position),
            rotation: Some(Rotation::new(self.yaw, self.pitch)),
            on_ground: self.on_ground,
        });
        out.push(PlayerInput::ClientTickEnd);
        out
    }
}

pub fn join_inputs() -> Vec<PlayerInput> {
    vec![
        PlayerInput::Loaded,
        PlayerInput::Movement(MovementAction::StartSprinting),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Area {
        Area {
            min_x: 0.0,
            max_x: 16.0,
            min_z: 0.0,
            max_z: 16.0,
            ground: 64.0,
        }
    }

    fn horizontal(a: Vec3, b: Vec3) -> f64 {
        ((b.x - a.x).powi(2) + (b.z - a.z).powi(2)).sqrt()
    }

    fn moves(inputs: &[PlayerInput]) -> Vec<(Vec3, Rotation, bool)> {
        inputs
            .iter()
            .filter_map(|input| match input {
                PlayerInput::Move {
                    position: Some(position),
                    rotation: Some(rotation),
                    on_ground,
                } => Some((*position, *rotation, *on_ground)),
                _ => None,
            })
            .collect()
    }

    fn trajectory(index: usize, seed: u64, ticks: usize) -> Vec<Vec3> {
        let mut bot = Bot::new(index, seed, area());
        (0..ticks)
            .flat_map(|_| moves(&bot.inputs(None, 0)))
            .map(|(position, _, _)| position)
            .collect()
    }

    #[test]
    fn rng_next_f64_is_in_unit_interval_and_seed_deterministic() {
        let mut a = Rng::new(5);
        let mut b = Rng::new(5);
        for _ in 0..1000 {
            let x = a.next_f64();
            assert!((0.0..1.0).contains(&x));
            assert_eq!(x, b.next_f64());
        }
        assert_ne!(Rng::new(5).next_u64(), Rng::new(6).next_u64());
    }

    #[test]
    fn i488_1_circle_steps_are_sprint_speed_and_stay_on_radius() {
        for index in [0usize, 2, 4] {
            let mut bot = Bot::new(index, 3, area());
            bot.jump_in = u32::MAX;
            let Walk::Circle {
                center_x,
                center_z,
                radius,
                ..
            } = bot.walk
            else {
                panic!("even index must be a circle");
            };
            let mut previous = bot.position;
            for _ in 0..200 {
                let sent = moves(&bot.inputs(None, 0));
                let position = sent[0].0;
                assert!((horizontal(previous, position) - SPRINT_SPEED).abs() < 1e-9);
                let distance =
                    ((position.x - center_x).powi(2) + (position.z - center_z).powi(2)).sqrt();
                assert!((distance - radius).abs() < 1e-6);
                previous = position;
            }
        }
    }

    #[test]
    fn i488_2_wander_stays_in_rectangle_and_steps_are_sprint_speed() {
        for seed in 1..=20u64 {
            let mut bot = Bot::new(1, seed, area());
            bot.jump_in = u32::MAX;
            let mut previous = bot.position;
            for _ in 0..10_000 {
                let sent = moves(&bot.inputs(None, 0));
                let position = sent[0].0;
                assert!(position.x >= 0.0 && position.x <= 16.0, "seed {seed}");
                assert!(position.z >= 0.0 && position.z <= 16.0, "seed {seed}");
                assert!((horizontal(previous, position) - SPRINT_SPEED).abs() < 1e-9);
                previous = position;
            }
        }
    }

    #[test]
    fn i488_3_same_seed_same_trajectory_other_seed_differs() {
        for index in [0usize, 1] {
            assert_eq!(trajectory(index, 9, 500), trajectory(index, 9, 500));
            assert_ne!(trajectory(index, 9, 500), trajectory(index, 10, 500));
        }
    }

    #[test]
    fn i488_4_jump_follows_vanilla_arc_and_lands_on_ground() {
        let mut bot = Bot::new(1, 4, area());
        bot.jump_in = 0;
        let ground = bot.position.y;
        let first = moves(&bot.inputs(None, 0))[0];
        assert!((first.0.y - ground - 0.42).abs() < 1e-12);
        assert!(!first.2);
        let mut apex = first.0.y - ground;
        let mut previous_vy = 0.42;
        let mut airborne_ticks = 1;
        loop {
            let (position, _, on_ground) = moves(&bot.inputs(None, 0))[0];
            if on_ground {
                assert_eq!(position.y, ground);
                break;
            }
            let expected_vy = (previous_vy - 0.08) * 0.98;
            assert!((bot.vy - (expected_vy - 0.08) * 0.98).abs() < 1e-12);
            previous_vy = expected_vy;
            apex = apex.max(position.y - ground);
            airborne_ticks += 1;
            assert!(airborne_ticks < 40);
        }
        assert!(apex > 1.24 && apex < 1.26, "apex {apex}");
        assert!(bot.on_ground);
    }

    #[test]
    fn i488_5_yaw_matches_walking_direction() {
        for index in [0usize, 1] {
            let mut bot = Bot::new(index, 8, area());
            let mut previous = bot.position;
            for _ in 0..2000 {
                let (position, rotation, _) = moves(&bot.inputs(None, 0))[0];
                let dx = position.x - previous.x;
                let dz = position.z - previous.z;
                let length = (dx * dx + dz * dz).sqrt();
                let yaw = f64::from(rotation.yaw).to_radians();
                let dot = (-yaw.sin() * dx + yaw.cos() * dz) / length;
                assert!(dot > 0.999, "dot {dot}");
                previous = position;
            }
        }
    }

    #[test]
    fn i488_6_teleport_is_confirmed_first_then_move_starts_from_target() {
        let mut bot = Bot::new(1, 2, area());
        let target = Vec3::new(5.5, 70.0, 6.5);
        let sent = bot.inputs(Some((7, target)), 0);
        assert_eq!(sent[0], PlayerInput::TeleportConfirm(7));
        let (position, _, _) = moves(&sent)[0];
        assert!(horizontal(target, position) <= SPRINT_SPEED + 1e-9);
        let again = bot.inputs(None, 0);
        assert!(
            !again
                .iter()
                .any(|input| matches!(input, PlayerInput::TeleportConfirm(_)))
        );
    }

    #[test]
    fn i488_9_circle_radius_fits_the_area_for_every_index() {
        let narrow = Area {
            min_x: 0.0,
            max_x: 13.0,
            min_z: 0.0,
            max_z: 13.0,
            ground: 64.0,
        };
        for index in (0..16usize).step_by(2) {
            let mut bot = Bot::new(index, 5, narrow);
            bot.jump_in = u32::MAX;
            for _ in 0..500 {
                let (position, _, _) = moves(&bot.inputs(None, 0))[0];
                assert!(position.x >= 0.5 && position.x <= 12.5, "index {index}");
                assert!(position.z >= 0.5 && position.z <= 12.5, "index {index}");
            }
        }
    }

    #[test]
    fn i488_10_teleport_recenters_circle_and_clamps_wander() {
        let mut circle = Bot::new(0, 2, area());
        circle.jump_in = u32::MAX;
        circle.inputs(Some((1, Vec3::new(8.0, 64.0, 13.0))), 0);
        let Walk::Circle {
            center_x,
            center_z,
            radius,
            ..
        } = circle.walk
        else {
            panic!("circle");
        };
        for _ in 0..100 {
            let (p, _, _) = moves(&circle.inputs(None, 0))[0];
            let d = ((p.x - center_x).powi(2) + (p.z - center_z).powi(2)).sqrt();
            assert!((d - radius).abs() < 1e-6);
        }
        assert!((radius - 5.0).abs() < 0.3);
        let mut wander = Bot::new(1, 2, area());
        wander.inputs(Some((2, Vec3::new(40.0, 64.0, -3.0))), 0);
        assert!(wander.position.x <= 16.0 && wander.position.z >= 0.0);
    }

    #[test]
    fn i488_7_one_chunk_batch_received_per_finished_batch() {
        let mut bot = Bot::new(0, 1, area());
        let count = |sent: &[PlayerInput]| {
            sent.iter()
                .filter(|input| matches!(input, PlayerInput::ChunkBatchReceived { .. }))
                .count()
        };
        assert_eq!(count(&bot.inputs(None, 3)), 3);
        assert_eq!(count(&bot.inputs(None, 0)), 0);
    }

    #[test]
    fn i488_8_tick_has_move_then_tick_end_and_input_only_on_change() {
        let mut bot = Bot::new(1, 6, area());
        bot.jump_in = u32::MAX;
        let first = bot.inputs(None, 0);
        assert!(matches!(first[0], PlayerInput::Input(_)));
        assert!(matches!(
            first[1],
            PlayerInput::Move {
                position: Some(_),
                rotation: Some(_),
                ..
            }
        ));
        assert_eq!(first[2], PlayerInput::ClientTickEnd);
        assert_eq!(first.len(), 3);
        for _ in 0..10 {
            let sent = bot.inputs(None, 0);
            assert_eq!(sent.len(), 2);
            assert!(matches!(sent[0], PlayerInput::Move { .. }));
            assert_eq!(sent[1], PlayerInput::ClientTickEnd);
        }
        bot.jump_in = 0;
        let jumping = bot.inputs(None, 0);
        assert!(matches!(
            jumping[0],
            PlayerInput::Input(InputState { jump: true, .. })
        ));
        let released = bot.inputs(None, 0);
        assert!(matches!(
            released[0],
            PlayerInput::Input(InputState { jump: false, .. })
        ));
    }

    #[test]
    fn join_inputs_load_then_start_sprinting() {
        assert_eq!(
            join_inputs(),
            vec![
                PlayerInput::Loaded,
                PlayerInput::Movement(MovementAction::StartSprinting)
            ]
        );
    }
}
