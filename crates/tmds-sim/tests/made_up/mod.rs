//! Cars and a course made up here, without anything of the game, and drives over them whose results are pinned. Used by the tests
//! and by `examples/made_up_drive.rs`, which runs them where there is no test harness: in WebAssembly.
#![allow(dead_code)]

use std::sync::Arc;

use tmds_core::cars::{CarNumbers, CarParams, Gear, SurfaceNumbers};
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::Environment;
use tmds_core::tracks::TriggerKind;
use tmds_sim::{
    Buttons, CarModel, Frame, Mesh, NearPieces, PieceParts, Shape, State, Trace, TrackId, TrackMap,
    TrackParts, Trigger, World, step,
};

pub const U: i32 = 0x1000;
/// The side of a cell of the grid, and the height of the made-up road.
pub const CELL: i32 = 32 * U;
pub const ROAD: i32 = U;

pub fn car(car: Environment) -> CarModel {
    let numbers = CarNumbers {
        front_radius: U / 3,
        rear_radius: U / 3,
        wheel_travel_phys: U,
        wheel_travel_visual_min: -U / 4,
        wheel_travel_visual_max: U / 4,
        suspension_force_linear_y: 40 * U,
        suspension_force_linear_xz: 40 * U,
        suspension_friction_linear: 3 * U,
        suspension_force_roll: 10 * U,
        suspension_force_pitch: 10 * U,
        collision_elasticity: U / 4,
        centre_of_gravity_in_z: U,
        body_roll_multiplier: U / 8,
        body_roll_max: U / 8,
        rpm_min: 1000 * U,
        rpm_max: 7000 * U,
        rpm_auto_upshift: 6000 * U,
        rpm_full_engine_braking: 8000 * U,
        gear_up_shift_delay: U / 10,
        torque_engine_braking: -U,
        falling_rpm_friction: 4 * U,
        brake_friction: 40 * U,
        side_friction: 60 * U,
        normal_driving_friction: U / 50,
        steer_rate: 5 * U,
        steer_when_slow: U / 2,
        steer_when_fast: U / 5,
        steer_effect_speed_fraction_1: U / 10,
        steer_effect_speed_fraction_2: U / 2,
        steer_speed_multiplier: U,
        steer_brake_friction: 2 * U,
        steer_brake_friction_low: 10 * U,
        steer_brake_friction_high: 40 * U,
        steer_brake_ramp: U / 10,
        angular_friction_y_ground: 10 * U,
        angular_friction_y_air: 2 * U,
        angular_friction_xz_ground: 8 * U,
        drift_forward_multiplier: U / 10,
        drift_energy_decay: U / 2,
        power_slide_increment: U / 50,
        power_slide_decrement: U / 50,
        speed_boost_torque: 3 * U,
        speed_trap_torque: U / 2,
        air_brake_factor: U / 10,
        air_drag_factor: U / 20,
        air_turn_factor: U / 10,
        air_turn_decay: U / 2,
        ..CarNumbers::default()
    };
    let gear = |speed: i32, seconds: i32| Gear {
        mph: speed * 2 * U,
        speed: speed * U,
        seconds: seconds * U,
    };
    let params = CarParams {
        car,
        numbers,
        front_wheel: [U, 0, 3 * U / 2],
        rear_wheel: [U, 0, -3 * U / 2],
        chassis_right_front: [-U, U / 2, 2 * U],
        chassis_right_rear: [-U, U / 2, -2 * U],
        use_spring_steering: false,
        reverse: gear(-10, 1),
        gears: vec![gear(12, 1), gear(25, 1), gear(50, 3)],
    };
    let own = SurfaceNumbers {
        side_friction: numbers.side_friction,
        steer_when_fast: numbers.steer_when_fast,
        steer_when_slow: numbers.steer_when_slow,
        angular_friction_y_ground: numbers.angular_friction_y_ground,
        normal_driving_friction: numbers.normal_driving_friction,
    };
    // Each surface a little different.
    let on_surface = std::array::from_fn(|i| SurfaceNumbers {
        side_friction: own.side_friction - i as i32 * U,
        ..own
    });
    CarModel::from_params(&params, on_surface, U).unwrap()
}

/// As if the pieces came from a file of an own track.
pub fn track_id(environment: Environment, laps: u8, pieces: &[PieceParts]) -> TrackId {
    let mut b = b"tmds-layout-1\0".to_vec();
    b.extend([environment.index() as u8, laps, pieces.len() as u8, 0]);
    for p in pieces {
        let [x, y, z] = p.cell.map(|c| c as u8);
        b.extend([p.id, x, y, z, 0]);
    }
    TrackId {
        layout: TrackLayout::parse(&b).unwrap(),
        name: None,
        is_platform: false,
        balloon: 0,
    }
}

/// A square as large as a cell, with its middle at the origin, `rise` higher at its far end.
pub fn plate(surface: i32, rise: i32) -> Mesh {
    let h = CELL / 2;
    Mesh::new(
        vec![[-h, 0, -h], [-h, rise, h], [h, rise, h], [h, 0, -h]],
        vec![[0, 1, 2], [0, 2, 3]],
        vec![surface; 2],
    )
    .unwrap()
}

/// A wall across the road that faces a car coming along +z.
pub fn wall() -> Mesh {
    let h = CELL / 2;
    Mesh::new(
        vec![[-h, -h, 0], [-h, h, 0], [h, h, 0], [h, -h, 0]],
        vec![[0, 1, 2], [0, 2, 3]],
        vec![4; 2],
    )
    .unwrap()
}

pub fn at(cell: [i32; 3], height: i32) -> Frame {
    let [x, y, z] = cell;
    Frame {
        position: [x * CELL, y * 8 * U + height, z * CELL],
        ..Frame::LEVEL
    }
}

/// Along +z from cell 1, all 1 u high: start, boost, loop, half loop, grass, ramp, two cells of nothing, road, trap, checkpoint, finish,
/// road, and road with a wall across it. A steep slope stands by itself.
pub fn course(environment: Environment) -> World {
    let ramp = 5 * U;
    let meshes = vec![
        plate(0, 0),
        plate(7, 0),
        plate(9, 0),
        plate(10, 0),
        plate(1, 0),
        plate(0, ramp),
        plate(8, 0),
        wall(),
        plate(0, 20 * U),
    ];
    let kinds = [
        (1, 0),
        (2, 1),
        (3, 2),
        (4, 3),
        (5, 4),
        (6, 5),
        (9, 0),
        (10, 6),
        (11, 0),
        (12, 0),
        (13, 0),
        (14, 0),
    ];
    let mut pieces: Vec<PieceParts> = kinds
        .iter()
        .map(|&(z, mesh)| PieceParts {
            id: 1,
            cell: [5, 0, z],
            cells: vec![[5, 0, z]],
            // Behind the jump the road lies lower, where the car comes down.
            bodies: vec![(
                format!("mesh{mesh}"),
                mesh,
                at([5, 0, z], if z < 7 { ROAD } else { ROAD / 8 }),
            )],
            ..PieceParts::default()
        })
        .collect();
    pieces.push(PieceParts {
        id: 2,
        cell: [10, 0, 10],
        cells: (0..3).map(|y| [10, y, 10]).collect(),
        bodies: vec![("slope".into(), 8, at([10, 0, 10], ROAD))],
        ..PieceParts::default()
    });
    for i in [0, 8] {
        pieces[i].respawn = Some(at(pieces[i].cell, ROAD + U));
    }
    pieces[8].checkpoint_number = Some(0);
    pieces[11]
        .bodies
        .push(("wall".into(), 7, at([5, 0, 14], ROAD)));
    let gate = |piece: usize| Frame {
        left: [CELL, 0, 0],
        up: [0, 16 * U, 0],
        ..at(pieces[piece].cell, ROAD)
    };
    let triggers = vec![
        Trigger::new(TriggerKind::Finish, 9, &gate(9)),
        Trigger::new(TriggerKind::Checkpoint { number: 0 }, 8, &gate(8)),
    ];
    let id = Some(track_id(environment, 1, &pieces));
    let map = TrackMap::from_parts(TrackParts {
        id,
        environment,
        laps: 1,
        multilap: false,
        checkpoint_count: 1,
        pieces,
        meshes,
        triggers,
        start: 0,
    })
    .unwrap();
    World::new(Arc::new(map), Arc::new(car(environment)))
}

/// What a drive begins with: the start, or a moment made up by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    /// From the start over the whole course.
    Course,
    /// On its roof, falling onto the road and sliding.
    Roof,
    /// In the air, turning, into the wall.
    Crash,
    /// Over the edge of the world.
    Edge,
    /// Nose first onto the road, spinning.
    Nose,
    /// Onto the loop, faster than it allows.
    Loop,
    /// Down onto a steep slope, where the Desert car hops.
    Slope,
}

pub const SCENES: [Scene; 7] = [
    Scene::Course,
    Scene::Roof,
    Scene::Crash,
    Scene::Edge,
    Scene::Nose,
    Scene::Loop,
    Scene::Slope,
];

fn begin(world: &World, scene: Scene) -> State {
    let mut s = world.start(Buttons::NONE);
    if scene == Scene::Course {
        return s;
    }
    s.race.started = true;
    s.race.waiting_for_start = false;
    s.race.counting_down = false;
    let car = &mut s.car;
    match scene {
        Scene::Roof => {
            car.body.left = [-U, 0, 0];
            car.body.up = [0, -U, 0];
            car.body.position[1] += 3 * U;
            car.velocity = [U, -4 * U, 9 * U];
            car.spin = [U / 7, U, U / 3];
        }
        Scene::Crash => {
            car.body.position = [5 * CELL + U, 4 * U, 13 * CELL + CELL / 2];
            car.velocity = [3 * U, 2 * U, 30 * U];
            car.spin = [U / 2, 2 * U, U];
            car.steps_in_air = 20;
            car.speed = 30 * U;
        }
        Scene::Edge => {
            car.body.position = [40 * U, -2 * U, -40 * U];
            car.velocity = [2 * U, 0, -40 * U];
            car.speed = 40 * U;
        }
        Scene::Nose => {
            car.body.up = [0, 3547, 2048];
            car.body.forward = [0, -2048, 3547];
            car.body.position = [5 * CELL, 5 * U, 13 * CELL];
            car.velocity = [0, -12 * U, 12 * U];
            car.spin = [9 * U, 9 * U, 12 * U];
            car.steps_in_air = 9;
        }
        Scene::Loop => {
            car.body.position = [5 * CELL, 2 * U, 2 * CELL];
            car.velocity = [U, 0, 75 * U];
            car.speed = 75 * U;
            car.gear = 3;
        }
        Scene::Slope => {
            car.body.position = [10 * CELL, 14 * U, 10 * CELL - 4 * U];
            car.velocity = [U, -10 * U, 6 * U];
            car.speed = 12 * U;
        }
        Scene::Course => {}
    }
    s.race.shown = s.car.body;
    s
}

/// The buttons of an update: mostly gas, with steering, braking and air control now and then.
fn buttons(scene: Scene, i: u32) -> Buttons {
    let gas = Buttons::ACCELERATE;
    match scene {
        Scene::Course => match i {
            0..=179 => Buttons::NONE,
            // On boost, loop and half loop: to and fro.
            320..=330 | 353..=363 => gas | Buttons::LEFT,
            331..=352 => gas | Buttons::RIGHT,
            // In the jump.
            540..=546 => gas | Buttons::DOWN,
            547..=549 => Buttons::LEFT,
            550..=552 => Buttons::BRAKE | Buttons::RIGHT,
            // A slide on the road behind it.
            640..=645 | 652..=657 => gas | Buttons::BRAKE | Buttons::LEFT,
            646..=651 | 658..=663 => gas | Buttons::BRAKE | Buttons::RIGHT,
            _ => gas,
        },
        Scene::Roof | Scene::Loop | Scene::Slope => gas,
        Scene::Crash => {
            [gas, Buttons::BRAKE, Buttons::BRAKE | Buttons::LEFT][(i / 40 % 3) as usize]
        }
        Scene::Edge | Scene::Nose => {
            if i < 60 {
                Buttons::RIGHT
            } else {
                Buttons::BRAKE
            }
        }
    }
}

pub const UPDATES: u32 = 1200;

/// Every state of a scene, and the buttons of the update after it.
pub fn moments(world: &World, scene: Scene, mut see: impl FnMut(&State, Buttons)) {
    let mut s = begin(world, scene);
    for i in 0..UPDATES {
        let held = buttons(scene, i);
        see(&s, held);
        if step(world, &mut s, held, &mut ()).is_err() {
            break;
        }
    }
}

/// Drives a scene and gives its check values, one after every 100 updates.
pub fn drive(world: &World, scene: Scene, trace: &mut impl Trace) -> Vec<u64> {
    let mut s = begin(world, scene);
    assert_eq!(world.check(&s), Ok(()));
    let mut out = Vec::new();
    for i in 0..UPDATES {
        if step(world, &mut s, buttons(scene, i), trace).is_err() {
            break;
        }
        if i % 100 == 99 {
            out.push(world.check_v1(&s));
        }
    }
    out.push(world.check_v1(&s));
    out
}

/// One number for all check values of a drive.
pub fn together(checks: &[u64]) -> u64 {
    checks.iter().fold(checks.len() as u64, |h, c| {
        (h.rotate_left(13) ^ c).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    })
}

/// xorshift64*.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 16) % n as u64) as usize
    }
    fn range(&mut self, low: i32, high: i32) -> i32 {
        low + self.below((high - low + 1) as usize) as i32
    }
    fn vector(&mut self, most: i32) -> [i32; 3] {
        std::array::from_fn(|_| self.range(-most, most))
    }
    /// One of these, or a little beside it.
    fn about(&mut self, v: &[i32], beside: i32) -> i32 {
        v[self.below(v.len())] + self.range(-beside, beside)
    }
}

/// Many cars in made-up moments, often exactly at a limit of the rules, each driven for two updates. One number for all of them.
pub fn single_steps(world: &World, seed: u64, count: usize) -> u64 {
    single_steps_seen(world, seed, count, |_, _| ())
}

/// [`single_steps`], with a look at every moment and the buttons of the update after it.
pub fn single_steps_seen(
    world: &World,
    seed: u64,
    count: usize,
    mut see: impl FnMut(&State, Buttons),
) -> u64 {
    use tmds_sim::math::{cross, length, scale, unit};
    let mut rng = Rng(seed);
    let track = &world.track;
    let start = world.start(Buttons::NONE);
    let mut h = 0u64;
    for _ in 0..count {
        let mut s = start;
        let p = rng.below(track.pieces.len());
        let bodies = track.pieces[p].bodies.clone();
        let mut slots = [tmds_sim::NO_PIECE; 5];
        slots[0] = p as u8;
        let shapes: Vec<Shape> = bodies
            .clone()
            .map(|body| Shape {
                body,
                placed_as: body,
            })
            .collect();
        s.near = NearPieces::from_parts(slots, p as u8, &shapes).unwrap();
        s.race.started = true;
        s.race.waiting_for_start = false;
        s.race.counting_down = false;
        let body = &track.bodies[usize::from(bodies.start) + rng.below(bodies.len())];
        let t = body.triangles[rng.below(body.triangles.len())];
        let (u, v, lift) = (
            rng.range(0, U),
            rng.range(0, U),
            rng.about(&[0, U / 2, U, U, 2 * U, 4 * U, -U], U / 8),
        );
        let c = &mut s.car;
        c.body.position = std::array::from_fn(|i| {
            let part = |a: i32, k: i32| ((i64::from(a) * i64::from(k)) >> 13) as i32;
            t.corner[i]
                + part(t.edges[0][i], u)
                + part(t.edges[1][i], v)
                + 2 * part(t.normal[i], lift)
        });
        match rng.below(16) {
            0 => c.body.position[1] = rng.about(&[-0xCCC, -0x7FF], 2),
            1 => c.body.position[0] = rng.about(&[-0x2_FFFF, 0x29_0000], 0x60),
            2 => c.body.position[2] = rng.about(&[-0x2_FFFF, 0x29_0000], 0x60),
            _ => {}
        }
        let mut up = match rng.below(4) {
            0 => rng.vector(U),
            1 => [0, U, 0],
            _ => t.normal,
        };
        if rng.below(6) == 0 {
            // Tilted just by the angle that lean and nose ask for.
            let y = rng.about(&[0x9C3, 0xF29], 1);
            up = [0, y, (i64::from(U * U - y * y) as u64).isqrt() as i32];
        } else {
            up = unit(up);
        }
        if rng.below(6) == 0 {
            up = up.map(|c| -c);
        }
        c.body.up = up;
        c.body.left = unit(cross(up, rng.vector(U)));
        c.body.forward = cross(c.body.left, up);
        c.velocity = match rng.below(6) {
            0 => rng.vector(40 * U),
            // Braking or rolling at 0.1 u/s.
            2 => scale(c.body.forward, rng.about(&[0x19A], 2)),
            1 => rng.vector(0x20),
            _ => scale(c.body.forward, rng.range(-8 * U, 70 * U)),
        };
        c.speed = if rng.below(2) == 0 {
            length(c.velocity)
        } else {
            rng.about(&[0x2000, 0x1_6000, U, 0x6000, 0x3000], 40)
        };
        c.spin = if rng.below(2) == 0 {
            rng.vector(12 * U)
        } else {
            rng.vector(U / 2)
        };
        c.push = if rng.below(3) == 0 {
            rng.vector(6 * U)
        } else {
            [0; 3]
        };
        c.row_to_repair = rng.below(4) as u8;
        c.on_ground = rng.below(4) != 0;
        let surface = rng.range(-1, 11);
        for w in &mut c.wheels {
            w.touches = c.on_ground && rng.below(5) != 0;
            w.ground = if rng.below(3) == 0 {
                unit(rng.vector(U))
            } else {
                t.normal
            };
            w.compression = rng.range(-U / 2, U / 2);
            w.surface = if rng.below(3) == 0 {
                rng.range(-1, 11)
            } else {
                surface
            };
        }
        c.ground_direction = t.normal;
        c.steps_on_ground = rng.about(&[1, 15, 16, 200], 1);
        c.steps_in_air = [0, 0, 4, 5, 8, 9, 40][rng.below(7)];
        c.upside_down = up[1] < 0 && rng.below(4) != 0;
        c.floor_under_roof = c.body.position[1] + rng.range(-U / 4, U / 2);
        c.resting_on_roof = rng.below(16) == 0;
        c.steps_on_half_loop = [0, 5, 6, 7][rng.below(4)];
        c.accelerator = [0, U][rng.below(2)];
        c.brake = [0, 0, U][rng.below(3)];
        c.wanted_steering = [0, U, -U][rng.below(3)];
        c.steering = if rng.below(3) == 0 {
            rng.about(&[U - 0xE66, 0xE66 - U], 2)
        } else {
            rng.range(-0xFFF, U)
        };
        c.slowed_steering = rng.range(-0xFFF, U);
        c.drive = [0, U, -U][rng.below(3)];
        c.lost_grip = rng.about(&[0x20, 0xF9A - 81, 0xF80], 1);
        c.slide_energy = [0, 0x100, 0x2000][rng.below(3)];
        c.pull_factor = [U, 0, 31, 70, U / 2][rng.below(5)];
        c.on_trap = rng.below(5) == 0;
        c.kept_drive = [0, U, -U, 0x500, U / 5][rng.below(5)];
        c.gear = [-1, 1, 2, 3][rng.below(4)];
        c.shift_pause = [0, 0, 0x20, 0x100][rng.below(4)];
        c.direction_hold_time = [0, 0x44, 0x89, 0xCC][rng.below(4)];
        c.lean = rng.range(-U / 8, U / 8);
        s.race.shown = c.body;
        assert_eq!(world.check(&s), Ok(()));
        for _ in 0..2 {
            let b = Buttons::from_pad(Buttons(rng.next() as u16 & 0xF3), Buttons::NONE);
            see(&s, b);
            if step(world, &mut s, b, &mut ()).is_err() {
                break;
            }
            for w in world.to_words(&s) {
                h = (h.rotate_left(5) ^ w as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            }
        }
    }
    h
}

pub const SINGLE_STEPS: usize = 40_000;

/// The pinned result of [`single_steps`] for each car.
pub const PINNED_STEPS: [u64; 3] = [
    0x6F53_BCAB_62F2_2D4D,
    0xD1F9_9649_3A65_15AF,
    0x64CE_4DF5_B2F4_53EB,
];

pub fn step_results() -> [u64; 3] {
    Environment::ALL.map(|e| single_steps(&course(e), 1, SINGLE_STEPS))
}

/// The pinned results: Stadium, Desert, Rally, each with [`SCENES`]. They belong to `SIM_VERSION` 1. When one changes, the
/// simulation gives other drives than before: that is a mistake, or a reason to raise `SIM_VERSION`.
pub const PINNED: [[u64; SCENES.len()]; 3] = [
    [
        0x02F3_6A55_EEA7_CBB9,
        0x21F8_F5B6_CBEA_4BDF,
        0x0502_7EE5_54AE_2B6C,
        0xBD31_EA4E_F8C8_DDAE,
        0x9E6F_14B3_9015_87D1,
        0x7534_1BDF_E319_ACEB,
        0xB028_2697_DEC6_997D,
    ],
    [
        0xF005_C3BE_4C63_AFB4,
        0x1382_36A8_61D3_EDF7,
        0x897F_3C9A_0701_C1C9,
        0x4E05_7052_AE95_199E,
        0x28D4_ABE8_2A03_8EA8,
        0x5EDC_56B1_48E9_B7B8,
        0xAE91_ADFE_20BA_597E,
    ],
    [
        0x94F8_88C5_761A_DB49,
        0x1C47_F6E8_E375_80E5,
        0x2949_2D23_EE72_0B01,
        0xD7AA_4A2C_6D26_EA73,
        0x77B0_8600_83F3_7A79,
        0xF86E_132D_613D_604E,
        0x8630_731F_4F51_48D8,
    ],
];

/// The results as they are.
pub fn results() -> [[u64; SCENES.len()]; 3] {
    Environment::ALL.map(|e| {
        let w = course(e);
        SCENES.map(|scene| together(&drive(&w, scene, &mut ())))
    })
}

/// The SHA-1 of the sine table, which is made with this computer's own arithmetic.
pub fn sine_table() -> String {
    tmds_core::rom::sha1_hex(&tmds_core::tracks::fx::sin_cos_table_bytes())
}
