//! One step of the car (`docs/formats/physics.md` 7), stage by stage. The numbers in the comments are that document's sections.

use tmds_core::cars::SurfaceNumbers;
use tmds_core::pieces::Environment;

use crate::buttons::Buttons;
use crate::car::{CarModel, fraction_between};
use crate::map::TrackMap;
use crate::math::{
    Frame, ONE, STEP_TIME, Vec3, add, cross, div, dot, inverse_wide, length, mul, mul_wide, neg,
    scale, sub, unit, without_part_along,
};
use crate::near::NearPieces;
use crate::rays::{Hit, Ray, RayKind, Rays};
use crate::state::CarState;
use crate::trace::{
    CornerReport, Detail, EngineReport, SpinCause, Stage, SuspensionReport, Trace, VelocityCause,
};

/// The surfaces that do more than change numbers (hzc.md 5).
const BOOST: i32 = 7;
const TRAP: i32 = 8;
const LOOP: i32 = 9;
const HALF_LOOP: i32 = 10;

/// 10 % of a pedal, and 0.1 u/s.
const TENTH: i32 = 0x19A;
/// A car without gas whose speed, squared, is below this does not move at all.
const STILL: i32 = 0x19A;
/// Braking in a turn takes away at most 97.5 % of the grip.
const MOST_LOST_GRIP: i32 = 0xF9A;
/// Below 2 u/s nothing slides sideways.
const SLIDES_FROM: i32 = 0x2000;
/// What is left of a wall's push after a step: 95 %.
const PUSH_KEPT: i32 = 0xF33;
/// On a loop, 75 % of gravity turns towards the track, from 2 u/s on, and all of that at 22 u/s.
const LOOP_GRAVITY: i32 = 0xC00;
const LOOP_GRAVITY_SPEEDS: (i32, i32) = (0x2000, 0x16000);
/// Wheels turned by more than 10 % collect the energy of a slide.
const NEARLY_STRAIGHT: i32 = 0xE66;
/// A car that touches the floor with its roof keeps 35 % of its speed, and 45 % of its spin and of a wall's push.
const ROOF_SPEED_KEPT: i32 = 0x59A;
const ROOF_SPIN_KEPT: i32 = 0x733;
/// A car more than 0.8 u under the ground is put 0.5 u under it.
const LIFTED_BELOW: i32 = -0xCCC;
const LIFTED_TO: i32 = -0x7FF;
/// The world ends at these x and z, 1.5 cells before the grid and 0.5 behind it. There a car loses 3 % of its speed in a step.
const WORLD_LOW: i32 = -0x2_FFFF;
const WORLD_HIGH: i32 = 0x29_0000;
const EDGE_SPEED_KEPT: i32 = 0xF85;
/// A wheel's ray begins 1.5 u above the wheel's lowest point and ends 1.2 u below it.
const RAY_ABOVE: i32 = 0x1800;
const RAY_BELOW: i32 = 0x1332;
/// The ray out of the roof is 2 u long.
const ROOF_RAY: i32 = 0x2000;
/// On a loop the car is held to the track from 1 u/s on, with full strength (2.0) at 6 u/s.
const LOOP_HOLD_SPEEDS: (i32, i32) = (ONE, 0x6000);
const LOOP_HOLD: i32 = 0x2000;
/// A crash reckons with a mass of 10 and a moment of inertia of 2, a hair less in the game.
const CRASH_MASS: i32 = 10 * ONE;
const CRASH_INERTIA: i32 = 0x1FFE;
/// The spin of a corner that hits in the air: 20 % of the lever's height counts, more the closer the hit is than 3 u, and 10 %
/// of the wall's steepness for tipping.
const CORNER_LEVER_HEIGHT: i32 = 0x333;
const CORNER_DEPTH: i32 = 0x3000;
const CORNER_TIPPING: i32 = 0x19A;
/// A wall pushes away along its direction less 75 % of the lever, 4.25 times as strong as the corner is far from the roof.
const PUSH_LEVER: i32 = 0xC00;
const PUSH_STRENGTH: i32 = 0x4400;
/// The Desert car hops with 15 u/s when it has been on the ground for fewer than 16 steps and hits ground that is this steep
/// (0.89 to 0.98 upwards).
const HOP_STEPS: i32 = 16;
const HOP_FROM: i32 = 0xE3D;
const HOP_TO: i32 = 0xFAE;
const HOP_SPEED: i32 = 15 * ONE;
/// What is left of the speed after a crash: 93.5 %.
const CRASH_SPEED_KEPT: i32 = 0xEF6;
/// A crash takes a quarter off the drive a speed trap keeps.
const CRASH_DRIVE_LOSS: i32 = 0x400;
/// The drawn lean: 80 % of it stays, and 10 % less of that in a car that is tilted by more than 52 degrees.
const LEAN_KEPT: i32 = 0xCCD;
const LEAN_KEPT_TILTED: i32 = 0xE66;
const TILTED: i32 = 0x9C3;
/// The nose drops with full strength in a car that is tilted by less than 19 degrees.
const NOSE_FULL: i32 = 0xF29;

/// What a step gives back besides the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StepValues {
    /// Revolutions a minute, x 4096.
    pub rpm: i32,
    /// Along the car, u/s x 4096: negative backwards.
    pub forward_speed: i32,
    /// Across the car, u/s x 4096: positive to its left. Large when it slides.
    pub side_speed: i32,
    /// Corners of the body that hit something.
    pub corner_hits: u8,
    /// How fast the fastest of them went into it, u/s x 4096.
    pub hardest_hit: i32,
}

/// What a step works out for itself. Nothing of it is needed afterwards.
struct Now<'a> {
    numbers: &'a SurfaceNumbers,
    on_boost: bool,
    on_loop: bool,
    on_half_loop: bool,
    forward_speed: i32,
    side_speed: i32,
    speed_fraction: i32,
    /// The pull of the engine, the gearbox's brake and the slowing without gas.
    pull: i32,
    gearbox_brake: i32,
    coasting: i32,
    values: StepValues,
    /// The body before the step.
    before: Frame,
}

/// The car's own step alone (`CarPhysics::update`), without the race around it: for looking at single steps from states made by
/// hand. `buttons`: those held in this update; only a car in the air reads them here. A drive uses [`crate::step`]. The near pieces
/// have to belong to this map: see [`crate::World::check`].
pub fn step_car<T: Trace>(
    model: &CarModel,
    map: &TrackMap,
    near: &NearPieces,
    car: &mut CarState,
    buttons: Buttons,
    trace: &mut T,
) -> StepValues {
    let mut now = Now {
        numbers: model.numbers_on(-1),
        on_boost: false,
        on_loop: false,
        on_half_loop: false,
        forward_speed: 0,
        side_speed: 0,
        speed_fraction: 0,
        pull: 0,
        gearbox_brake: 0,
        coasting: 0,
        values: StepValues::default(),
        before: car.body,
    };
    update_surface(model, car, &mut now, trace);
    trace.car_stage(Stage::UpdateSurface, car, &now.before);
    update_steering_and_throttle(model, car, &mut now, trace);
    trace.car_stage(Stage::UpdateSteeringAndThrottle, car, &now.before);
    apply_drive_force(model, car, &mut now, trace);
    trace.car_stage(Stage::ApplyDriveForce, car, &now.before);
    apply_friction_and_gravity(model, car, &now, trace);
    trace.car_stage(Stage::ApplyFrictionAndGravity, car, &now.before);
    steer_and_move(model, car, &now, trace);
    trace.car_stage(Stage::SteerAndMove, car, &now.before);
    apply_air_control(model, car, buttons, trace);
    trace.car_stage(Stage::ApplyAirControl, car, &now.before);
    let (surfaces, corner_hits, hardest_hit) = update_contacts(model, map, near, car, &now, trace);
    trace.car_stage(Stage::UpdateContacts, car, &now.before);
    for w in &mut car.wheels {
        w.compression = clamp_compression(model, w.compression);
    }
    trace.car_stage(Stage::ClampCompression, car, &now.before);
    apply_suspension(model, car, &now, trace);
    trace.car_stage(Stage::ApplySuspension, car, &now.before);
    // C10 clamps the compressions again, which C9 did not change.
    fix_row(car);
    trace.car_stage(Stage::FixRow, car, &now.before);
    for (w, s) in car.wheels.iter_mut().zip(surfaces) {
        w.surface = s;
    }
    trace.car_stage(Stage::UpdateWheels, car, &now.before);
    StepValues {
        forward_speed: now.forward_speed,
        side_speed: now.side_speed,
        corner_hits,
        hardest_hit,
        ..now.values
    }
}

/// Changes the velocity, and tells the trace what did it.
#[inline(always)]
fn change_velocity<T: Trace>(car: &mut CarState, to: Vec3, cause: VelocityCause, trace: &mut T) {
    if T::DETAILS {
        let change = sub(to, car.velocity);
        trace.detail(&Detail::Velocity { cause, change });
    }
    car.velocity = to;
}

#[inline(always)]
fn change_spin<T: Trace>(car: &mut CarState, to: Vec3, cause: SpinCause, trace: &mut T) {
    if T::DETAILS {
        let change = sub(to, car.spin);
        trace.detail(&Detail::Spin { cause, change });
    }
    car.spin = to;
}

/// 7.1.
fn update_surface<'m, T: Trace>(
    model: &'m CarModel,
    car: &mut CarState,
    now: &mut Now<'m>,
    trace: &mut T,
) {
    // The surface under most wheels; of equally many, the lowest number.
    let mut wheels_on = [0u8; 13];
    let any = |surface| car.wheels.iter().any(|w| w.surface == surface);
    let (boost, trap) = (any(BOOST), any(TRAP));
    (now.on_loop, now.on_half_loop) = (any(LOOP), any(HALF_LOOP));
    for w in &car.wheels {
        if let Some(n) = usize::try_from(w.surface + 1)
            .ok()
            .and_then(|i| wheels_on.get_mut(i))
        {
            *n += 1;
        }
    }
    let mut counted = -1;
    let mut most = 0;
    for (surface, &n) in (-1..).zip(&wheels_on) {
        if n > most {
            (counted, most) = (surface, n);
        }
    }
    now.numbers = model.numbers_on(counted);

    if boost {
        car.pull_factor = model.numbers.speed_boost_torque;
    }
    now.on_boost = boost;
    if trap {
        if !car.on_trap {
            car.kept_drive = car.drive;
        }
        car.on_trap = true;
    }
    if car.on_trap && boost {
        car.on_trap = false;
    }
    car.steps_on_half_loop = if now.on_half_loop {
        car.steps_on_half_loop.wrapping_add(1)
    } else {
        0
    };
    if !boost && !car.on_trap {
        car.pull_factor = ONE;
    }
    if T::DETAILS {
        trace.detail(&Detail::Surface {
            counted,
            numbers: now.numbers,
            on_boost: boost,
            on_trap: car.on_trap,
            on_loop: now.on_loop,
            on_half_loop: now.on_half_loop,
            pull_factor: car.pull_factor,
        });
    }
}

/// 7.2.
fn update_steering_and_throttle<T: Trace>(
    model: &CarModel,
    car: &mut CarState,
    now: &mut Now<'_>,
    trace: &mut T,
) {
    let n = &model.numbers;
    let wanted = car.wanted_steering;
    if model.spring_steering {
        let pull = mul(wanted.wrapping_sub(car.steering), n.steer_spring);
        let slowing = mul(car.steering_spring_speed, n.steer_friction);
        car.steering_spring_speed = car
            .steering_spring_speed
            .wrapping_add(mul(pull.wrapping_sub(slowing), STEP_TIME));
        car.steering = car
            .steering
            .wrapping_add(mul(car.steering_spring_speed, STEP_TIME));
    } else if wanted > car.steering {
        let to = car.steering.wrapping_add(mul(n.steer_rate, STEP_TIME));
        car.steering = to.min(wanted);
    } else if wanted < car.steering {
        let to = car.steering.wrapping_sub(mul(n.steer_rate, STEP_TIME));
        car.steering = to.max(wanted);
    }

    now.forward_speed = dot(car.body.forward, car.velocity);
    now.side_speed = dot(car.body.left, car.velocity);
    if T::DETAILS {
        trace.detail(&Detail::CarSpeeds {
            forward: now.forward_speed,
            side: now.side_speed,
        });
    }

    car.drive = if now.on_boost {
        ONE
    } else if car.on_trap {
        car.pull_factor = mul(car.pull_factor, n.speed_trap_torque);
        if car.pull_factor < 32 {
            car.pull_factor = 0;
        }
        if now.forward_speed > TENTH && car.brake > 0 {
            car.brake.wrapping_neg()
        } else {
            car.kept_drive
        }
    } else if car.accelerator > 0 && car.brake > 0 {
        if car.speed < model.half_first_gear_speed {
            ONE
        } else {
            0
        }
    } else if car.accelerator > 0 {
        car.accelerator
    } else {
        car.brake.wrapping_neg()
    };
    run_engine(model, car, now, trace);

    // So full right is one raw unit less than full left.
    car.steering = car.steering.clamp(-0xFFF, ONE);
}

/// `Gearbox::update` (7.2).
fn run_engine<T: Trace>(model: &CarModel, car: &mut CarState, now: &mut Now<'_>, trace: &mut T) {
    let n = &model.numbers;
    let (drive, speed, gear_before) = (car.drive, now.forward_speed, car.gear);
    // 1, 2: the gas.
    let mut gas = if drive >= 0 && gear_before > 0 {
        drive
    } else if drive <= 0 && gear_before < 0 {
        drive.wrapping_neg()
    } else {
        0
    };
    if car.shift_pause > 0 {
        gas = 0;
        car.shift_pause = car.shift_pause.wrapping_sub(STEP_TIME).max(0);
    }
    // 3: the brake is what the driver asks for against the way the car rolls, or against its gear.
    let brake = if gear_before > 0 {
        if drive < 0 {
            drive.wrapping_neg()
        } else if drive > 0 && speed <= 0 {
            drive
        } else {
            0
        }
    } else if drive > 0 {
        drive
    } else if drive < 0 && speed >= 0 {
        drive.wrapping_neg()
    } else {
        0
    };
    // 4: from forward to reverse and back.
    let up = car.body.up[1];
    let slow = mul(ONE.wrapping_sub(up.wrapping_abs()), 10 * ONE).wrapping_add(205);
    if speed.wrapping_abs() < slow && brake > 0 {
        car.direction_hold_time = car.direction_hold_time.wrapping_add(STEP_TIME);
        if car.direction_hold_time > 205 {
            car.gear = if gear_before == -1 { 1 } else { -1 };
            car.direction_hold_time = 0;
        }
    }
    // 5: the engine's speed.
    let gear = car.gear;
    let ratio = model.gear(gear).map_or(0, |g| g.ratio);
    let mut rpm = div(speed, ratio).wrapping_shl(10);
    if rpm < n.rpm_min {
        rpm = n.rpm_min;
    }
    // 6, 7: its pull.
    let torque = model.gearbox.torque(gear, rpm).unwrap_or(0);
    let counts = if torque < 0 { ONE } else { gas.max(0) };
    let pull = div(mul(torque, counts), ratio);
    // 8.
    let coasting = if gas == 0 && ratio != 0 {
        n.falling_rpm_friction
    } else {
        0
    };
    // 9: changing up and down.
    if gear > 0 {
        let highest = model.gearbox.gears.len() as i32;
        let falls_back = model
            .gear(gear)
            .and_then(|g| g.downshift_rpm)
            .is_some_and(|least| rpm < least);
        if rpm > n.rpm_auto_upshift && gear < highest {
            car.gear += 1;
            car.shift_pause = n.gear_up_shift_delay;
        } else if falls_back && gear > 1 {
            car.gear -= 1;
        }
    }
    (now.pull, now.gearbox_brake, now.coasting) = (pull, brake, coasting);
    now.values.rpm = rpm;
    if T::DETAILS {
        trace.detail(&Detail::Engine(EngineReport {
            drive,
            gear_before,
            gear,
            gear_after: car.gear,
            gas,
            brake,
            ratio,
            rpm,
            torque,
            pull,
            coasting,
        }));
    }
}

/// 7.3.
fn apply_drive_force<T: Trace>(
    model: &CarModel,
    car: &mut CarState,
    now: &mut Now<'_>,
    trace: &mut T,
) {
    let touching = car.wheels.iter().filter(|w| w.touches);
    if car.wheels.iter().any(|w| w.touches) {
        let ground = unit(touching.fold([0; 3], |sum, w| add(sum, w.ground)));
        let along = without_part_along(car.body.forward, ground);
        let gain = mul(mul(car.pull_factor, now.pull), STEP_TIME);
        let to = add(car.velocity, scale(along, gain));
        change_velocity(car, to, VelocityCause::Engine, trace);
    }
    let n = &model.numbers;
    if car.brake != 0 && car.gear != -1 && car.wanted_steering.wrapping_abs() > ONE / 2 {
        car.lost_grip = car.lost_grip.wrapping_add(n.power_slide_increment);
        if car.lost_grip > MOST_LOST_GRIP {
            car.lost_grip = MOST_LOST_GRIP;
        }
    } else if car.lost_grip > 0 {
        car.lost_grip = car.lost_grip.wrapping_sub(n.power_slide_decrement).max(0);
    }
    now.speed_fraction = div(now.forward_speed, model.top_speed);
}

/// The change that stops `speed`, but at most `limit`.
#[inline(always)]
fn stopping(speed: i32, limit: i32) -> i32 {
    if speed < limit.wrapping_neg() {
        limit
    } else if speed < limit {
        speed.wrapping_neg()
    } else {
        limit.wrapping_neg()
    }
}

/// 7.4.
fn apply_friction_and_gravity<T: Trace>(
    model: &CarModel,
    car: &mut CarState,
    now: &Now<'_>,
    trace: &mut T,
) {
    if car.on_ground {
        let grip = if car.speed < SLIDES_FROM {
            500 * ONE
        } else {
            mul(now.numbers.side_friction, ONE.wrapping_sub(car.lost_grip))
        };
        let side_limit = mul(grip, STEP_TIME);
        let to = add(
            car.velocity,
            scale(car.body.left, stopping(now.side_speed, side_limit)),
        );
        change_velocity(car, to, VelocityCause::SideGrip, trace);

        let forward_limit = mul(forward_friction(model, car, now), STEP_TIME);
        let to = add(
            car.velocity,
            scale(car.body.forward, stopping(now.forward_speed, forward_limit)),
        );
        change_velocity(car, to, VelocityCause::Braking, trace);
        if T::DETAILS {
            trace.detail(&Detail::Friction {
                side_speed: now.side_speed,
                side_limit,
                forward_speed: now.forward_speed,
                forward_limit,
            });
        }

        let drag = mul(now.numbers.normal_driving_friction, STEP_TIME);
        let to = sub(car.velocity, scale(car.velocity, drag));
        change_velocity(car, to, VelocityCause::Drag, trace);
    }
    car.push = scale(car.push, PUSH_KEPT);

    // The mean direction of the ground; without a wheel on it, the old one, made a unit vector again.
    let mut touching = car.wheels.iter().filter(|w| w.touches).map(|w| w.ground);
    let direction = match touching.next() {
        Some(first) => {
            car.steps_on_ground = car.steps_on_ground.wrapping_add(1);
            car.steps_in_air = 0;
            touching.fold(first, add)
        }
        None => {
            car.steps_on_ground = 0;
            car.steps_in_air = car.steps_in_air.wrapping_add(1);
            car.ground_direction
        }
    };
    car.ground_direction = unit(direction);

    // On a loop, gravity leans towards the track the faster the car is.
    let g = model.gravity;
    let gravity = if now.on_loop || now.on_half_loop {
        let [x, y, z] = scale(scale(car.ground_direction, g), LOOP_GRAVITY);
        let lean = fraction_between(car.speed, LOOP_GRAVITY_SPEEDS.0, LOOP_GRAVITY_SPEEDS.1);
        // Products in 32 bits, cut.
        let part = |v: i32| lean.wrapping_mul(v) >> 12;
        [part(x), g.wrapping_add(part(y.wrapping_sub(g))), part(z)]
    } else {
        [0, g, 0]
    };
    let to = add(car.velocity, scale(gravity, STEP_TIME));
    change_velocity(car, to, VelocityCause::Gravity, trace);
}

/// `getForwardFriction` (7.4 step 2).
fn forward_friction(model: &CarModel, car: &CarState, now: &Now<'_>) -> i32 {
    let n = &model.numbers;
    let mut friction = 0;
    if now.gearbox_brake > 0 {
        friction = mul(now.gearbox_brake, n.brake_friction);
    }
    if car.shift_pause == 0 || car.accelerator == 0 {
        friction = friction.wrapping_add(now.coasting);
    }
    let steering = mul(car.slowed_steering.wrapping_abs(), n.steer_brake_friction);
    let part = fraction_between(
        car.speed,
        n.steer_brake_friction_low,
        n.steer_brake_friction_high,
    );
    friction.wrapping_add(mul(steering, part))
}

/// 7.5.
fn steer_and_move<T: Trace>(model: &CarModel, car: &mut CarState, now: &Now<'_>, trace: &mut T) {
    let n = &model.numbers;
    // 1: steering turns the car.
    if car.on_ground && model.top_speed > 0 {
        let mut fraction = now.speed_fraction;
        if car.accelerator == 0 {
            fraction = mul(fraction, n.steer_speed_multiplier);
        }
        let first = n.steer_effect_speed_fraction_1;
        let second = n.steer_effect_speed_fraction_2;
        let t = div(fraction.wrapping_sub(first), second.wrapping_sub(first)).clamp(0, ONE);
        let slow_part = mul(ONE - t, ONE - t);
        let (slow, fast) = (now.numbers.steer_when_slow, now.numbers.steer_when_fast);
        let strength = slow.wrapping_add(mul(fast.wrapping_sub(slow), ONE - slow_part));
        let turn = mul(
            mul(mul(car.steering, strength), now.forward_speed),
            STEP_TIME,
        );
        if T::DETAILS {
            trace.detail(&Detail::Turning {
                speed_fraction: fraction,
                strength,
                turn,
            });
        }
        let to = sub(car.spin, scale(car.body.up, turn));
        change_spin(car, to, SpinCause::Steering, trace);
    }
    // 2: a slide stores energy, straightening the wheels gives it back.
    let steering = car.steering.wrapping_abs();
    let straight = ONE.wrapping_sub(steering);
    if straight < NEARLY_STRAIGHT {
        let slid = mul(now.side_speed, STEP_TIME).wrapping_abs();
        car.slide_energy = car.slide_energy.wrapping_add(mul(slid, steering));
    }
    if car.accelerator > TENTH {
        let gain = mul(mul(car.slide_energy, n.drift_forward_multiplier), straight);
        let to = add(car.velocity, scale(car.body.forward, gain));
        change_velocity(car, to, VelocityCause::SlideEnergy, trace);
    }
    car.slide_energy = mul(car.slide_energy, n.drift_energy_decay);

    // 3: the move.
    let mut moving = add(car.velocity, car.push);
    let still = car.resting_on_roof || (car.accelerator == 0 && dot(moving, moving) < STILL);
    let mut angle = 0;
    if still {
        moving = [0; 3];
    } else {
        angle = mul(length(car.spin).wrapping_neg(), STEP_TIME);
        let turn = Frame::turn_about(unit(car.spin), angle);
        car.body = car.body.turned_by(&turn);
    }
    if T::DETAILS {
        trace.detail(&Detail::Move {
            velocity_with_push: moving,
            turn_angle: angle,
            still,
        });
    }
    car.body.position = add(car.body.position, scale(moving, STEP_TIME));

    // 4: the floor under a car on its roof, and the ground under any other.
    car.resting_on_roof = false;
    if car.body.up[1] < 0 && car.upside_down {
        if car.body.position[1] < car.floor_under_roof {
            car.body.position[1] = car.floor_under_roof;
            let [x, _, z] = car.velocity;
            change_velocity(
                car,
                [mul(x, ROOF_SPEED_KEPT), 0, mul(z, ROOF_SPEED_KEPT)],
                VelocityCause::RoofFloor,
                trace,
            );
            let to = scale(car.spin, ROOF_SPIN_KEPT);
            change_spin(car, to, SpinCause::RoofFloor, trace);
            car.push = scale(car.push, ROOF_SPIN_KEPT);
            car.resting_on_roof = true;
        }
    } else if car.body.position[1] < LIFTED_BELOW {
        let [x, _, z] = car.velocity;
        change_velocity(car, [x, 0, z], VelocityCause::LiftedOut, trace);
        car.body.position[1] = LIFTED_TO;
    }
    // 5: the edges of the world.
    for axis in [0, 2] {
        // By reference: the compiler for graphics cards cannot move pairs with a `bool` out of an array (docs/studio/gpu-experiment.md).
        for &(beyond, edge) in &[
            (car.body.position[axis] < WORLD_LOW, WORLD_LOW),
            (car.body.position[axis] > WORLD_HIGH, WORLD_HIGH),
        ] {
            if beyond {
                car.body.position[axis] = edge;
                let to = scale(car.velocity, EDGE_SPEED_KEPT);
                change_velocity(car, to, VelocityCause::WorldEdge, trace);
            }
        }
    }
    // 6, 7.
    car.speed = length(car.velocity);
    let behind = car.steering.wrapping_sub(car.slowed_steering);
    car.slowed_steering = car
        .slowed_steering
        .wrapping_add(mul(behind, n.steer_brake_ramp));
}

/// 7.6.
fn apply_air_control<T: Trace>(
    model: &CarModel,
    car: &mut CarState,
    buttons: Buttons,
    trace: &mut T,
) {
    if car.steps_in_air <= 8 {
        car.air_turn.active = false;
        return;
    }
    let n = &model.numbers;
    if !car.air_turn.active {
        car.air_turn.step = n.air_turn_factor;
        car.air_turn.left = false;
        car.air_turn.right = false;
        car.air_turn.start_velocity = car.velocity;
    }
    car.air_turn.active = true;
    if buttons.has(Buttons::LEFT) {
        car.air_turn.left |= !car.air_turn.right;
        if car.air_turn.left {
            let [x, y, z] = car.spin;
            let to = [x, y.wrapping_sub(car.air_turn.step), z];
            change_spin(car, to, SpinCause::AirTurn, trace);
            car.air_turn.step = mul(car.air_turn.step, n.air_turn_decay);
        }
    }
    if buttons.has(Buttons::RIGHT) {
        car.air_turn.right |= !car.air_turn.left;
        if car.air_turn.right {
            let [x, y, z] = car.spin;
            let to = [x, y.wrapping_add(car.air_turn.step), z];
            change_spin(car, to, SpinCause::AirTurn, trace);
            car.air_turn.step = mul(car.air_turn.step, n.air_turn_decay);
        }
    }
    let mut slow_down = |by: i32, cause| {
        let to = sub(car.velocity, scale(car.body.forward, by));
        if dot(to, car.air_turn.start_velocity) > 0 {
            change_velocity(car, to, cause, trace);
        }
    };
    if buttons.has(Buttons::BRAKE | Buttons::DOWN) {
        slow_down(n.air_brake_factor, VelocityCause::AirBrake);
    }
    if !buttons.has(Buttons::ACCELERATE) {
        slow_down(n.air_drag_factor, VelocityCause::AirDrag);
    }
}

/// The sums over the corners that hit something (7.8).
#[derive(Default)]
struct Crash {
    hits: i32,
    /// How fast the fastest corner went into something.
    hardest: i32,
    normals: Vec3,
    bounce: Vec3,
    spin: Vec3,
}

/// 7.7 and 7.8. Returns the surface under each wheel, for the next step; how many corners hit something, and how hard.
fn update_contacts<T: Trace>(
    model: &CarModel,
    map: &TrackMap,
    near: &NearPieces,
    car: &mut CarState,
    now: &Now<'_>,
    trace: &mut T,
) -> ([i32; 4], u8, i32) {
    let body = car.body;
    let up = body.up;
    let mut rays = Rays::new();
    let mut send = |ray: Ray| {
        if T::DETAILS {
            trace.detail(&Detail::Ray(ray));
        }
        rays.add(ray);
    };
    for (i, (&place, &radius)) in model.wheels.iter().zip(&model.wheel_radius).enumerate() {
        let bottom = sub(body.place(place), scale(up, radius));
        let mut start = add(bottom, scale(up, RAY_ABOVE));
        start[1] = start[1].max(20);
        send(Ray {
            kind: RayKind::Wheel(i as u8),
            start,
            direction: neg(up),
            length: RAY_ABOVE + RAY_BELOW,
        });
    }
    // In a loop nothing feels for walls.
    let feels_walls = !now.on_loop && car.steps_on_half_loop <= 6;
    let corners = model.corners.map(|c| body.place(c));
    if feels_walls {
        let roof = body.place(model.roof_point);
        for (i, &corner) in corners.iter().enumerate() {
            let way = sub(corner, roof);
            let length = length(way);
            let inverse = inverse_wide(length);
            send(Ray {
                kind: RayKind::Corner(i as u8),
                start: roof,
                direction: way.map(|c| mul_wide(c, inverse)),
                length,
            });
        }
    }
    car.upside_down = up[1] < 0;
    if car.upside_down {
        send(Ray {
            kind: RayKind::Roof,
            start: body.position,
            direction: up,
            length: ROOF_RAY,
        });
    }
    let in_loop = now.on_loop || now.on_half_loop;
    if in_loop {
        send(Ray {
            kind: RayKind::Loop,
            start: body.position,
            direction: neg(up),
            length: ONE,
        });
    }
    let hits = rays.cast(map, near, trace);
    // The rays were added in this order.
    let mut hits = hits.into_iter();
    let mut next = || hits.next().flatten();

    // The wheels.
    let mut surfaces = [0; 4];
    car.on_ground = false;
    for (i, w) in car.wheels.iter_mut().enumerate() {
        match next() {
            None => {
                w.touches = false;
                w.compression = model.wheel_radius[i].wrapping_sub(RAY_BELOW);
            }
            Some(hit) => {
                let compression = RAY_ABOVE.wrapping_sub(hit.distance);
                w.touches = compression > 0;
                w.ground = hit.normal;
                w.compression = clamp_compression(model, compression);
                car.on_ground |= w.touches;
                surfaces[i] = hit.surface;
            }
        }
    }

    // The corners.
    let mut crash = Crash::default();
    if feels_walls {
        for (i, &corner) in corners.iter().enumerate() {
            if let Some(hit) = next() {
                collide_corner(model, car, now, i, corner, hit, &mut crash, trace);
            }
        }
    }
    if car.upside_down {
        match next() {
            Some(hit) => car.floor_under_roof = hit.point[1].wrapping_add(ONE),
            None => car.upside_down = false,
        }
    }
    if in_loop && let Some(hit) = next() {
        let hold = mul(
            fraction_between(car.speed, LOOP_HOLD_SPEEDS.0, LOOP_HOLD_SPEEDS.1),
            LOOP_HOLD,
        );
        let towards = scale(neg(hit.normal), hit.distance.wrapping_abs());
        let to = add(car.velocity, scale(towards, hold));
        change_velocity(car, to, VelocityCause::LoopHold, trace);
    }
    if crash.hits > 0 {
        bounce_off(model, car, &crash, trace);
    }
    (surfaces, crash.hits as u8, crash.hardest)
}

/// `collideCorner` (7.8 steps 1 to 8).
#[allow(clippy::too_many_arguments)]
fn collide_corner<T: Trace>(
    model: &CarModel,
    car: &mut CarState,
    now: &Now<'_>,
    i: usize,
    corner: Vec3,
    hit: Hit,
    crash: &mut Crash,
    trace: &mut T,
) {
    let normal = hit.normal;
    let moved = sub(corner, now.before.place(model.corners[i]));
    let corner_velocity = scale(moved, div(ONE, STEP_TIME));
    let lever = sub(corner, car.body.position);
    let approach = dot(corner_velocity, normal).min(0);
    let arm = cross(lever, normal);
    let resistance = div(ONE, CRASH_MASS).wrapping_add(div(dot(arm, arm), CRASH_INERTIA));
    let wanted = mul(model.bounce.wrapping_add(ONE).wrapping_neg(), approach);
    let strength = div(wanted, resistance);
    let impulse = [
        mul(normal[0], strength),
        // Not like the other two.
        mul(mul(normal[1].wrapping_add(ONE), strength), normal[1]),
        mul(normal[2], strength),
    ];
    let mut spin = [0; 3];
    if car.steps_in_air > 8 {
        let mut back = neg(unit(lever));
        back[1] = mul(back[1], CORNER_LEVER_HEIGHT);
        let deep = (CORNER_DEPTH.wrapping_sub(hit.distance) / 2).max(0);
        spin = scale(cross(back, normal), mul(deep, 60 * ONE));
        let flat = mul(normal[1], CORNER_TIPPING).wrapping_abs();
        spin[0] = mul(spin[0], flat);
        spin[2] = mul(spin[2], flat);
        if model.car != Environment::Rally {
            spin[1] = spin[1].wrapping_neg();
        }
        crash.spin = add(crash.spin, spin);
    }
    let bounce = scale(impulse, div(ONE, CRASH_MASS));
    crash.bounce = add(crash.bounce, bounce);
    let away = unit(sub(normal, scale(lever, PUSH_LEVER)));
    let push = scale([away[0], 0, away[2]], mul(hit.distance, PUSH_STRENGTH));
    car.push = add(car.push, push);
    crash.normals = add(crash.normals, normal);
    crash.hits += 1;
    crash.hardest = crash.hardest.max(approach.wrapping_neg());
    if T::DETAILS {
        trace.detail(&Detail::Corner(CornerReport {
            corner: i as u8,
            hit,
            lever,
            corner_velocity,
            approach,
            strength,
            bounce,
            spin,
            push,
        }));
    }
}

/// 7.8 steps 11 to 15.
fn bounce_off<T: Trace>(model: &CarModel, car: &mut CarState, crash: &Crash, trace: &mut T) {
    let normal = crash.normals.map(|c| c.wrapping_div(crash.hits));
    let to = without_part_along(car.velocity, normal);
    change_velocity(car, to, VelocityCause::WallStop, trace);
    if car.resting_on_roof {
        return;
    }
    let share = div(ONE, crash.hits << 12);
    let to = add(car.velocity, scale(crash.bounce, share));
    change_velocity(car, to, VelocityCause::WallBounce, trace);
    let to = add(car.spin, scale(crash.spin, share));
    change_spin(car, to, SpinCause::WallBounce, trace);
    let desert = model.car == Environment::Desert;
    if desert {
        let direction = unit(crash.bounce);
        if car.steps_on_ground < HOP_STEPS && direction[1] > HOP_FROM && direction[1] < HOP_TO {
            let to = add(car.velocity, scale(direction, HOP_SPEED));
            change_velocity(car, to, VelocityCause::DesertHop, trace);
        }
    }
    let mut to = scale(car.velocity, CRASH_SPEED_KEPT);
    if desert {
        to[1] = car.velocity[1];
    }
    change_velocity(car, to, VelocityCause::WallDamping, trace);
    car.kept_drive = car.kept_drive.wrapping_sub(CRASH_DRIVE_LOSS).max(0);
}

/// 7.9.
#[inline(always)]
fn clamp_compression(model: &CarModel, compression: i32) -> i32 {
    let travel = model.numbers.wheel_travel_phys;
    // In this order, as in the game.
    let c = if compression > travel / 2 {
        travel / 2
    } else {
        compression
    };
    let least = travel.wrapping_neg() / 2;
    if c < least { least } else { c }
}

/// 7.10.
fn apply_suspension<T: Trace>(model: &CarModel, car: &mut CarState, now: &Now<'_>, trace: &mut T) {
    let n = &model.numbers;
    let body = car.body;
    let mut report = SuspensionReport::default();
    let (mut force, mut torque) = ([0; 3], [0; 3]);
    // 1: the springs.
    let mut springs = 0;
    for (i, w) in car.wheels.iter().enumerate() {
        if !w.touches || car.resting_on_roof {
            continue;
        }
        springs += 1;
        let press = scale(w.ground, w.compression);
        let f = [
            mul(press[0], n.suspension_force_linear_xz),
            mul(press[1], n.suspension_force_linear_y),
            mul(press[2], n.suspension_force_linear_xz),
        ];
        let place = model.wheels[i];
        let lever = body.turn([
            mul(place[0], n.suspension_force_roll),
            place[1],
            mul(place[2], n.suspension_force_pitch),
        ]);
        // The other way round than in a textbook; the turn of 7.5 has the opposite sign too.
        let t = cross(press, lever);
        force = add(force, f);
        torque = add(torque, t);
        if T::DETAILS {
            (report.spring_force[i], report.spring_torque[i]) = (f, t);
        }
    }
    // 2: friction against turning, about the car's own axes.
    let upright = if car.on_ground {
        now.numbers.angular_friction_y_ground
    } else {
        n.angular_friction_y_air
    };
    let directions = Frame {
        position: [0; 3],
        ..body
    };
    let spin = directions.undone().place(car.spin);
    let slowing = [
        mul(spin[0], n.angular_friction_xz_ground).wrapping_neg(),
        mul(spin[1], upright).wrapping_neg(),
        mul(spin[2], n.angular_friction_xz_ground).wrapping_neg(),
    ];
    // 3: the drawn lean.
    let more = mul(mul(car.speed, n.body_roll_multiplier), slowing[1]) >> 7;
    car.lean = car.lean.wrapping_add(more);
    if body.up[1] < TILTED {
        car.lean = mul(car.lean, LEAN_KEPT_TILTED);
    }
    car.lean = mul(car.lean, LEAN_KEPT);
    if car.lean > n.body_roll_max {
        car.lean = n.body_roll_max;
    } else if car.lean < n.body_roll_max.wrapping_neg() {
        car.lean = n.body_roll_max.wrapping_neg();
    }
    // 4: the nose drops.
    if !car.on_ground && car.steps_in_air > 4 {
        let pull = if body.up[1] >= NOSE_FULL {
            n.centre_of_gravity_in_z
        } else if body.up[1] > 0 {
            mul(n.centre_of_gravity_in_z, body.up[1] >> 2)
        } else {
            0
        };
        report.nose_torque = neg(scale(body.left, pull));
        torque = add(torque, report.nose_torque);
    }
    // 5.
    report.friction_torque = body.turn(slowing);
    torque = add(torque, report.friction_torque);
    // 6: damping of going up and down.
    if springs > 0 {
        let rising = dot(car.velocity, body.up);
        let damping = mul(rising, n.suspension_friction_linear.wrapping_mul(springs));
        report.damping_force = neg(scale(body.up, damping));
        force = add(force, report.damping_force);
    }
    if T::DETAILS {
        (report.force, report.torque) = (force, torque);
        trace.detail(&Detail::Suspension(report));
    }
    // 7.
    let to = add(car.velocity, scale(force, STEP_TIME));
    change_velocity(car, to, VelocityCause::Suspension, trace);
    let to = add(car.spin, scale(torque, STEP_TIME));
    change_spin(car, to, SpinCause::Suspension, trace);
    // 8, 9: the limits.
    if now.on_loop || now.on_half_loop {
        let most = if model.car == Environment::Desert {
            48 * ONE
        } else {
            64 * ONE
        };
        if length(car.velocity) > most {
            let to = scale(unit(car.velocity), most);
            change_velocity(car, to, VelocityCause::LoopLimit, trace);
        }
    }
    if length(car.spin) > 15 * ONE {
        let to = scale(unit(car.spin), 15 * ONE);
        change_spin(car, to, SpinCause::Limit, trace);
    }
}

/// 7.11.
fn fix_row(car: &mut CarState) {
    let b = &mut car.body;
    match car.row_to_repair {
        0 => b.forward = unit(b.forward),
        1 => b.left = cross(b.up, b.forward),
        2 => b.left = unit(b.left),
        _ => b.up = cross(b.forward, b.left),
    }
    car.row_to_repair = (car.row_to_repair + 1) & 3;
}
