//! Drives on a track and in a car made up here, so these tests need nothing of the game. They check what must hold whatever the
//! numbers are; that the numbers are the game's is checked in `tmds-oracle`, `tests/sim_vs_game.rs`.

use std::sync::Arc;

use tmds_core::cars::{CarNumbers, CarParams, Gear, SurfaceNumbers};
use tmds_core::ghosts::CarSample;
use tmds_core::pieces::Environment;
use tmds_core::tracks::TriggerKind;
use tmds_sim::math::{add, sub};
use tmds_sim::trace::VelocityCause;
use tmds_sim::{
    Buttons, CarModel, Detail, Frame, Mesh, NearPieces, PieceParts, SetupError, Stage, State, Stop,
    Trace, TrackMap, TrackParts, Trigger, World, step,
};

const U: i32 = 0x1000;
/// The side of a cell of the grid, and the height of the made-up road.
const CELL: i32 = 32 * U;
const ROAD: i32 = U;

fn car() -> CarModel {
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
        car: Environment::Stadium,
        numbers,
        front_wheel: [U, 0, 3 * U / 2],
        rear_wheel: [U, 0, -3 * U / 2],
        chassis_right_front: [-U, U / 2, 2 * U],
        chassis_right_rear: [-U, U / 2, -2 * U],
        use_spring_steering: false,
        reverse: gear(-10, 1),
        gears: vec![gear(12, 1), gear(25, 1), gear(50, 3)],
    };
    let on_every_surface = SurfaceNumbers {
        side_friction: numbers.side_friction,
        steer_when_fast: numbers.steer_when_fast,
        steer_when_slow: numbers.steer_when_slow,
        angular_friction_y_ground: numbers.angular_friction_y_ground,
        normal_driving_friction: numbers.normal_driving_friction,
    };
    CarModel::from_params(&params, [on_every_surface; 13], U).unwrap()
}

/// A flat square as large as a cell, with its middle at the origin.
fn plate() -> Mesh {
    let h = CELL / 2;
    Mesh::new(
        vec![[-h, 0, -h], [-h, 0, h], [h, 0, h], [h, 0, -h]],
        vec![[0, 1, 2], [0, 2, 3]],
        vec![0; 2],
    )
    .unwrap()
}

/// A wall across the road that faces a car coming along +z.
fn wall() -> Mesh {
    let h = CELL / 2;
    Mesh::new(
        vec![[-h, -h, 0], [-h, h, 0], [h, h, 0], [h, -h, 0]],
        vec![[0, 1, 2], [0, 2, 3]],
        vec![4; 2],
    )
    .unwrap()
}

fn at(cell: [i32; 3], height: i32) -> Frame {
    let [x, y, z] = cell;
    Frame {
        position: [x * CELL, y * 8 * U + height, z * CELL],
        ..Frame::LEVEL
    }
}

fn road(cell: [i32; 3]) -> PieceParts {
    PieceParts {
        id: 1,
        cell,
        cells: vec![cell],
        bodies: vec![("plate".into(), 0, at(cell, ROAD))],
        ..PieceParts::default()
    }
}

/// Along +z from cell 2: start, road, checkpoint, road, finish, two of road, and a wall behind them.
fn parts() -> TrackParts {
    let mut pieces: Vec<PieceParts> = (2..=9).map(|z| road([5, 0, z])).collect();
    for i in [0, 2] {
        pieces[i].respawn = Some(at(pieces[i].cell, ROAD + U));
    }
    pieces[7]
        .bodies
        .push(("wall".into(), 1, at([5, 0, 9], ROAD)));
    let gate = |piece: usize| Frame {
        left: [CELL, 0, 0],
        up: [0, 16 * U, 0],
        ..at(pieces[piece].cell, ROAD)
    };
    let triggers = vec![
        Trigger::new(TriggerKind::Finish, 4, &gate(4)),
        Trigger::new(TriggerKind::Checkpoint { number: 0 }, 2, &gate(2)),
    ];
    TrackParts {
        environment: Environment::Stadium,
        laps: 1,
        multilap: false,
        checkpoint_count: 1,
        pieces,
        meshes: vec![plate(), wall()],
        triggers,
        start: 0,
    }
}

fn world() -> World {
    World::new(
        Arc::new(TrackMap::from_parts(parts()).unwrap()),
        Arc::new(car()),
    )
}

/// Some buttons for each update, the same every time.
fn buttons(i: u32) -> Buttons {
    let way = [Buttons::NONE, Buttons::LEFT, Buttons::NONE, Buttons::RIGHT][(i / 9 % 4) as usize];
    if i % 70 < 60 {
        Buttons::ACCELERATE | way
    } else {
        Buttons::BRAKE | way
    }
}

fn drive(world: &World, state: &mut State, updates: std::ops::Range<u32>, trace: &mut impl Trace) {
    for i in updates {
        step(world, state, buttons(i), trace).unwrap();
    }
}

/// The events of a race, by update.
#[derive(Default)]
struct Events {
    update: u32,
    list: Vec<(u32, String)>,
    records: u32,
    stages: Vec<Stage>,
    wall: bool,
}

impl Trace for Events {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        let what = match d {
            Detail::Started => "start".into(),
            Detail::Checkpoint { piece, .. } => format!("checkpoint {piece}"),
            Detail::Finished { .. } => "finish".into(),
            Detail::PutBack { to_start } => format!("put back, to the start: {to_start}"),
            Detail::Velocity {
                cause: VelocityCause::WallStop,
                ..
            } => {
                self.wall = true;
                return;
            }
            _ => return,
        };
        self.list.push((self.update, what));
    }
    fn stage(&mut self, stage: Stage, _: &State) {
        self.stages.push(stage);
    }
    fn record(&mut self, _: &CarSample) {
        self.records += 1;
    }
}

#[test]
fn a_car_waits_on_its_wheels_until_the_countdown_ends() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    assert!(s.car.wheels.iter().all(|w| w.touches && w.surface == 0));
    let place = s.car.body.position;
    let mut e = Events::default();
    while !s.race.started {
        assert!(e.update < 500);
        step(&w, &mut s, Buttons::ACCELERATE, &mut e).unwrap();
        e.update += 1;
        let moved = sub(s.car.body.position, place);
        assert!(moved[0] == 0 && moved[2].abs() < 16, "{moved:?}");
    }
    // 3.0 s in steps of 0x44.
    assert_eq!(e.list, [(3 * U as u32 / 0x44, "start".to_string())]);
    assert_eq!(e.records, 0);
    assert_eq!(s.race.clock, 0);
}

#[test]
fn a_race_from_start_to_finish_and_the_run_out() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    let mut e = Events::default();
    let stop = loop {
        match step(&w, &mut s, Buttons::ACCELERATE, &mut e) {
            Ok(()) => e.update += 1,
            Err(stop) => break stop,
        }
        assert!(e.update < 2000, "never finished: {:?}", e.list);
    };
    let what: Vec<&str> = e.list.iter().map(|(_, w)| &w[..]).collect();
    assert_eq!(what, ["start", "checkpoint 2", "finish"]);
    // The update that finishes, and 99 more.
    assert_eq!(e.update, e.list[2].0 + 100);
    assert_eq!((stop, s.race.over), (Stop::RaceOver, true));
    let before = s;
    assert_eq!(
        step(&w, &mut s, Buttons::NONE, &mut ()),
        Err(Stop::RaceOver)
    );
    assert_eq!(s.race, before.race);
    assert!(s.race.finish_time > 0 && s.race.finish_time & 0x1F == 0);
    assert_eq!(e.records, e.update - e.list[0].0 - 1);
}

#[test]
fn a_wall_stops_the_car() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    let mut e = Events::default();
    // Without its checkpoint the race does not end at the finish.
    for t in s.race.triggers_mut(&w.track) {
        t.armed = false;
    }
    for _ in 0..1500 {
        step(&w, &mut s, Buttons::ACCELERATE, &mut e).unwrap();
        assert!(s.car.body.position[2] < 9 * CELL, "through the wall");
    }
    assert!(e.wall, "never reached the wall");
}

#[test]
fn a_copy_goes_on_like_the_original() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    drive(&w, &mut s, 0..400, &mut ());
    let saved = s;
    drive(&w, &mut s, 400..700, &mut ());
    let mut again = saved;
    drive(&w, &mut again, 400..700, &mut ());
    assert_eq!((again, again.hash64()), (s, s.hash64()));
    assert_ne!(saved.hash64(), s.hash64());
    let mut other = s;
    other.car.lean += 1;
    assert_ne!(other.hash64(), s.hash64());
    // From the start on another thread.
    let whole = std::thread::spawn({
        let w = w.clone();
        move || {
            let mut s = w.start(Buttons::NONE);
            drive(&w, &mut s, 0..700, &mut ());
            s
        }
    });
    assert_eq!(whole.join().unwrap(), s);
}

/// Adds up the changes a trace reports.
#[derive(Default)]
struct Sums {
    velocity: [i32; 3],
    spin: [i32; 3],
}

impl Trace for Sums {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        match d {
            Detail::Velocity { change, .. } => self.velocity = add(self.velocity, *change),
            Detail::Spin { change, .. } => self.spin = add(self.spin, *change),
            _ => {}
        }
    }
}

#[test]
fn a_trace_explains_every_change_and_changes_nothing() {
    let w = world();
    let (mut watched, mut s) = (w.start(Buttons::NONE), w.start(Buttons::NONE));
    for i in 0..700 {
        let before = watched.car;
        let mut t = (Sums::default(), Events::default());
        step(&w, &mut watched, buttons(i), &mut t).unwrap();
        step(&w, &mut s, buttons(i), &mut ()).unwrap();
        assert_eq!(watched, s, "update {i}");
        assert_eq!(t.0.velocity, sub(s.car.velocity, before.velocity));
        assert_eq!(t.0.spin, sub(s.car.spin, before.spin));
        // The race's own stages; the car's come through `car_stage`.
        let race = Stage::ALL
            .iter()
            .filter(|s| **s <= Stage::StepRecording || **s >= Stage::PlayerUpdate);
        assert!(t.1.stages.iter().eq(race), "{:?}", t.1.stages);
    }
}

#[test]
fn y_goes_back_to_the_start_and_x_to_the_last_checkpoint() {
    let w = world();
    let start = w.start(Buttons::NONE);
    let mut s = start;
    for _ in 0..2000 {
        if s.race.checkpoints_passed == 0 {
            step(&w, &mut s, Buttons::ACCELERATE, &mut ()).unwrap();
        }
    }
    assert_eq!(s.race.checkpoints_passed, 1);
    let clock = s.race.clock;
    let far = s;
    step(&w, &mut s, Buttons::RESPAWN, &mut ()).unwrap();
    let place = w.track.pieces[2].respawn.unwrap().position;
    let off = sub(s.car.body.position, place);
    assert!(
        off[0] == 0 && off[2].abs() < U && s.car.speed < 4 * U,
        "{off:?}"
    );
    assert_eq!(s.race.clock, clock + 0x44);
    assert_eq!((s.race.checkpoints_passed, s.race.respawn_count), (1, 1));
    // Holding the button does not do it again.
    let count = s.race.respawn_count;
    step(&w, &mut s, Buttons::RESPAWN, &mut ()).unwrap();
    assert_eq!(s.race.respawn_count, count);

    let mut s = far;
    let mut fresh = start;
    step(&w, &mut s, Buttons::RESTART, &mut ()).unwrap();
    step(&w, &mut fresh, Buttons::RESTART, &mut ()).unwrap();
    assert_eq!((s.car, s.race.clock), (fresh.car, fresh.race.clock));
    assert_eq!(s.race.checkpoints_passed, 0);
}

#[test]
fn a_sixth_near_piece_stops_the_drive_for_good() {
    let mut p = parts();
    // Two floors of two by two, all in one another's surroundings.
    p.pieces
        .extend((0..8).map(|i| road([10 + (i & 1), i >> 2, 10 + (i >> 1 & 1)])));
    let w = World::new(Arc::new(TrackMap::from_parts(p).unwrap()), Arc::new(car()));
    // A car that stands still looks 6 u towards +z.
    let look = |i: i32| {
        let [x, y, z] = [10 + (i & 1), i >> 2, 10 + (i >> 1 & 1)];
        [x * CELL, y * 8 * U, z * CELL - 6 * U]
    };
    let mut near = NearPieces::default();
    for i in 0..5 {
        near.update(&w.track, look(i), [0; 3]).unwrap();
    }
    assert_eq!((near.slots, near.shapes().len()), ([8, 9, 10, 11, 12], 5));
    let stop = Stop::SixthNearPiece { piece: 13 };
    let mut s = w.start(Buttons::NONE);
    s.near = near;
    s.car.body.position = add(look(5), [0, 2 * U, 0]);
    s.race.shown = s.car.body;
    s.car.velocity = [0, 0, 20 * U];
    assert_eq!(step(&w, &mut s, Buttons::NONE, &mut ()), Err(stop));
    let stopped = s;
    assert_eq!(step(&w, &mut s, Buttons::RESTART, &mut ()), Err(stop));
    assert_eq!(s, stopped);
}

#[test]
fn what_cannot_be_driven_is_refused() {
    let refused = |change: &dyn Fn(&mut TrackParts)| {
        let mut p = parts();
        change(&mut p);
        TrackMap::from_parts(p).unwrap_err()
    };
    assert_eq!(refused(&|p| p.start = 99), SetupError::NoStart);
    assert_eq!(refused(&|p| p.start = 1), SetupError::NoStart);
    for change in [
        &(|p: &mut TrackParts| p.pieces[1].cells.push([20, 0, 0])) as &dyn Fn(&mut TrackParts),
        &|p| p.pieces[1].cells.push([0, -1, 0]),
        &|p| p.pieces[1].bodies.clear(),
        &|p| p.pieces[1].bodies[0].1 = 7,
        &|p| p.pieces[2].respawn = None,
        &|p| p.triggers[0].piece = 77,
        &|p| p.triggers = vec![p.triggers[0]; 65],
        &|p| p.pieces = vec![road([0, 0, 0]); 255],
        &|p| (p.multilap, p.laps) = (true, 0),
    ] {
        let e = refused(change);
        assert!(matches!(e, SetupError::Track(_)), "{e:?}");
    }
    let corners = vec![[0; 3]; 3];
    for (triangles, surfaces) in [
        (vec![[0, 1, 3]], vec![0]),
        (vec![[0, 1, 2]], vec![]),
        (vec![[0, 1, 2]; 2049], vec![0; 2049]),
    ] {
        let e = Mesh::new(corners.clone(), triangles, surfaces).unwrap_err();
        assert!(matches!(e, SetupError::Mesh(_)), "{e:?}");
    }
}
