//! A track and a car made up here, without anything of the game, so that tests and first steps work without it: 470 m with six turns, one
//! checkpoint and a finish (`docs/studio/training.md` 7).

use std::sync::Arc;

use tmds_core::cars::{CarNumbers, CarParams, Gear, SurfaceNumbers};
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::Environment;
use tmds_core::tracks::TriggerKind;
use tmds_sim::{
    CarModel, Frame, Mesh, PieceParts, SetupError, TrackId, TrackMap, TrackParts, Trigger, World,
};

const U: i32 = 0x1000;
/// The side of a cell of the grid.
const CELL: i32 = 32 * U;
/// The road's height above the grass.
const ROAD: i32 = U / 8;
const GRASS: usize = 1;

/// The cells of the road, x and z. The car starts in the first one, towards +z.
const ROAD_CELLS: [[i32; 2]; 19] = [
    [5, 3],
    [5, 4],
    [5, 5],
    [5, 6],
    [6, 6],
    [7, 6],
    [8, 6],
    [8, 7],
    [8, 8],
    [8, 9],
    [7, 9],
    [6, 9],
    [6, 10],
    [6, 11],
    [7, 11],
    [8, 11],
    [8, 12],
    [8, 13],
    [8, 14],
];
const CHECKPOINT: usize = 8;
const FINISH: usize = 17;

fn car() -> Result<CarModel, SetupError> {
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
        side_friction: 40 * U,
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
        car: Environment::Stadium,
        numbers,
        front_wheel: [U, 0, 3 * U / 2],
        rear_wheel: [U, 0, -3 * U / 2],
        chassis_right_front: [-U, U / 2, 2 * U],
        chassis_right_rear: [-U, U / 2, -2 * U],
        use_spring_steering: false,
        reverse: gear(-10, 1),
        gears: vec![gear(12, 1), gear(25, 2), gear(45, 6)],
    };
    let mut on_surface = [SurfaceNumbers {
        side_friction: numbers.side_friction,
        steer_when_fast: numbers.steer_when_fast,
        steer_when_slow: numbers.steer_when_slow,
        angular_friction_y_ground: numbers.angular_friction_y_ground,
        normal_driving_friction: numbers.normal_driving_friction,
    }; 13];
    // By surface number + 1. Grass is slippery and slow.
    on_surface[GRASS + 1].side_friction = 15 * U;
    on_surface[GRASS + 1].normal_driving_friction = U / 3;
    CarModel::from_params(&params, on_surface, U)
}

fn at(cell: [i32; 2], height: i32) -> Frame {
    Frame {
        position: [cell[0] * CELL, height, cell[1] * CELL],
        ..Frame::LEVEL
    }
}

pub fn world() -> Result<World, SetupError> {
    let h = CELL / 2;
    let plate = Mesh::new(
        vec![[-h, 0, -h], [-h, 0, h], [h, 0, h], [h, 0, -h]],
        vec![[0, 1, 2], [0, 2, 3]],
        vec![0; 2],
    )?;
    let mut pieces: Vec<PieceParts> = ROAD_CELLS
        .iter()
        .map(|&[x, z]| PieceParts {
            id: 1,
            cell: [x, 0, z],
            cells: vec![[x, 0, z]],
            bodies: vec![("plate".into(), 0, at([x, z], ROAD))],
            ..PieceParts::default()
        })
        .collect();
    for i in [0, CHECKPOINT] {
        pieces[i].respawn = Some(at(ROAD_CELLS[i], ROAD + U / 2));
    }
    pieces[CHECKPOINT].checkpoint_number = Some(0);
    // Across the road, which goes towards +z in both places.
    let gate = |kind, i: usize| {
        let place = Frame {
            left: [CELL, 0, 0],
            up: [0, 16 * U, 0],
            ..at(ROAD_CELLS[i], ROAD)
        };
        Trigger::new(kind, i as u8, &place)
    };
    let mut layout = b"tmds-layout-1\0".to_vec();
    layout.extend([Environment::Stadium.index() as u8, 1, pieces.len() as u8, 0]);
    for p in &pieces {
        layout.extend([p.id, p.cell[0] as u8, 0, p.cell[2] as u8, 0]);
    }
    let map = TrackMap::from_parts(TrackParts {
        id: TrackLayout::parse(&layout).map(|layout| TrackId {
            layout,
            name: None,
            is_platform: false,
            balloon: 0,
        }),
        environment: Environment::Stadium,
        laps: 1,
        multilap: false,
        checkpoint_count: 1,
        pieces,
        meshes: vec![plate],
        triggers: vec![
            gate(TriggerKind::Finish, FINISH),
            gate(TriggerKind::Checkpoint { number: 0 }, CHECKPOINT),
        ],
        start: 0,
    })?;
    Ok(World::new(Arc::new(map), Arc::new(car()?)))
}

/// The middle of the road, with quarter circles in the turns.
pub fn path() -> Vec<[i32; 3]> {
    const PARTS: i32 = 16;
    let mut out = Vec::new();
    let middle = |i: usize| ROAD_CELLS[i].map(|c| f64::from(c * CELL));
    for i in 0..ROAD_CELLS.len() {
        let here = middle(i);
        let before = if i == 0 { here } else { middle(i - 1) };
        let after = middle((i + 1).min(ROAD_CELLS.len() - 1));
        // From the edge towards the last cell to the edge towards the next one, bent by the cell's middle.
        let (a, b) = (
            [0, 1].map(|k| (before[k] + here[k]) / 2.0),
            [0, 1].map(|k| (here[k] + after[k]) / 2.0),
        );
        let turn = (a[0] - b[0]) != 0.0 && (a[1] - b[1]) != 0.0;
        for n in 0..=PARTS {
            let t = f64::from(n) / f64::from(PARTS);
            let p = [0, 1].map(|k| {
                if turn {
                    // A parabola: 1.4 m beside the quarter circle at most.
                    (1.0 - t) * (1.0 - t) * a[k] + 2.0 * t * (1.0 - t) * here[k] + t * t * b[k]
                } else {
                    a[k] + (b[k] - a[k]) * t
                }
            });
            out.push([p[0] as i32, ROAD, p[1] as i32]);
        }
    }
    out
}
