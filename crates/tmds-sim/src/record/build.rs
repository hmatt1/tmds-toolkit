//! A record's values, put together as equations: which rules applied in this step, with which numbers.
//!
//! Every result here is a number the simulation reported. What the rules make of the inputs is only compared with it, in the tests.

use tmds_core::pieces::Environment;

use super::{Cause, Equation, Input, Part, Phase, Rule, Source, StepRecord, Value};
use crate::math::{STEP_TIME, add};
use crate::rays::{RayKind, Target};
use crate::trace::{SpinCause, VelocityCause};
use crate::{Buttons, CarState, World};

use Value::{Count, Flag, Number, Vector};

/// Something an equation can use: the newest value of each name.
struct Known {
    name: &'static str,
    part: Option<Part>,
    value: Value,
    from: Source,
}

struct Builder<'a> {
    record: &'a StepRecord,
    known: Vec<Known>,
    equations: Vec<Equation>,
    /// How many of the changes are used up.
    velocity_changes: usize,
    spin_changes: usize,
    unexplained: Vec<(Phase, &'static str)>,
}

impl Builder<'_> {
    fn set_part(&mut self, name: &'static str, part: Option<Part>, value: Value, from: Source) {
        let new = Known {
            name,
            part,
            value,
            from,
        };
        match self
            .known
            .iter_mut()
            .find(|k| k.name == name && k.part == part)
        {
            Some(k) => *k = new,
            None => self.known.push(new),
        }
    }

    fn set(&mut self, name: &'static str, value: Value, from: Source) {
        self.set_part(name, None, value, from);
    }

    fn forget(&mut self, name: &str) {
        self.known.retain(|k| k.name != name);
    }

    fn value(&self, name: &str) -> Option<Value> {
        self.known
            .iter()
            .find(|k| k.name == name && k.part.is_none())
            .map(|k| k.value)
    }

    /// Takes the inputs by their names. A rule for one wheel or corner gets that one's, and what belongs to the whole car; a rule for the whole car
    /// gets those of all wheels or corners.
    fn put(&mut self, rule: Rule, part: Option<Part>, result: Value, cause: Option<Cause>) {
        let mut inputs = Vec::new();
        for &name in rule.input_names() {
            let own = self
                .known
                .iter()
                .find(|k| k.name == name && k.part == part && part.is_some());
            let input = |k: &Known| Input {
                name: k.name,
                part: k.part,
                value: k.value,
                from: k.from,
            };
            match own {
                Some(k) => inputs.push(input(k)),
                None if part.is_some() => inputs.extend(
                    self.known
                        .iter()
                        .filter(|k| k.name == name && k.part.is_none())
                        .map(input),
                ),
                None => inputs.extend(self.known.iter().filter(|k| k.name == name).map(input)),
            }
        }
        let from = Source::Equation(self.equations.len());
        self.equations.push(Equation {
            rule,
            part,
            inputs,
            result,
            cause,
        });
        let name = rule.result_name();
        if cause.is_some() {
            // One more change, beside the others.
            self.known.push(Known {
                name,
                part: None,
                value: result,
                from,
            });
        } else {
            self.set_part(name, part, result, from);
        }
    }

    fn eq(&mut self, rule: Rule, result: Value) {
        self.put(rule, None, result, None);
    }

    fn eq_of(&mut self, rule: Rule, part: Part, result: Value) {
        self.put(rule, Some(part), result, None);
    }

    /// The next change of the velocity, if this is what caused it.
    fn velocity(&mut self, rule: Rule, cause: VelocityCause, part: Option<Part>) -> bool {
        let next = self.record.velocity_changes.get(self.velocity_changes);
        let Some(&(_, _, change)) = next.filter(|c| c.1 == cause) else {
            return false;
        };
        self.velocity_changes += 1;
        self.put(rule, part, Vector(change), Some(Cause::Velocity(cause)));
        self.go_on("velocity", change);
        true
    }

    fn spin(&mut self, rule: Rule, cause: SpinCause) -> bool {
        let next = self.record.spin_changes.get(self.spin_changes);
        let Some(&(_, _, change)) = next.filter(|c| c.1 == cause) else {
            return false;
        };
        self.spin_changes += 1;
        self.put(rule, None, Vector(change), Some(Cause::Spin(cause)));
        self.go_on("spin", change);
        true
    }

    /// The velocity or the turning after one more change.
    fn go_on(&mut self, name: &'static str, change: [i32; 3]) {
        if let Some(Vector(v)) = self.value(name) {
            self.set(name, Vector(add(v, change)), Source::SoFar);
        }
    }

    /// Whether everything known of the car is what the simulation has at the end of a part of the step.
    fn check(&mut self, phase: Phase) {
        let car = self.record.car_after(phase);
        for (name, part, value) in of_car(car) {
            // The surface of the next step is taken over at the very end.
            let wrong = |k: &Known| k.name == name && k.part == part && k.value != value;
            if self.known.iter().any(wrong) {
                self.unexplained.push((phase, name));
            }
        }
    }
}

/// Everything of the car that rules use, by name.
fn of_car(car: &CarState) -> Vec<(&'static str, Option<Part>, Value)> {
    let mut all = vec![
        ("left", None, Vector(car.body.left)),
        ("up", None, Vector(car.body.up)),
        ("forward", None, Vector(car.body.forward)),
        ("position", None, Vector(car.body.position)),
        ("velocity", None, Vector(car.velocity)),
        ("spin", None, Vector(car.spin)),
        ("push", None, Vector(car.push)),
        ("speed", None, Number(car.speed)),
        ("on_ground", None, Flag(car.on_ground)),
        ("ground_direction", None, Vector(car.ground_direction)),
        ("steps_on_ground", None, Count(car.steps_on_ground)),
        ("steps_in_air", None, Count(car.steps_in_air)),
        ("upside_down", None, Flag(car.upside_down)),
        ("floor_under_roof", None, Number(car.floor_under_roof)),
        ("resting_on_roof", None, Flag(car.resting_on_roof)),
        ("steps_on_half_loop", None, Count(car.steps_on_half_loop)),
        ("accelerator", None, Number(car.accelerator)),
        ("brake", None, Number(car.brake)),
        ("wanted_steering", None, Number(car.wanted_steering)),
        ("steering", None, Number(car.steering)),
        ("slowed_steering", None, Number(car.slowed_steering)),
        (
            "steering_spring_speed",
            None,
            Number(car.steering_spring_speed),
        ),
        ("drive", None, Number(car.drive)),
        ("lost_grip", None, Number(car.lost_grip)),
        ("slide_energy", None, Number(car.slide_energy)),
        ("pull_factor", None, Number(car.pull_factor)),
        ("on_trap", None, Flag(car.on_trap)),
        ("kept_drive", None, Number(car.kept_drive)),
        ("gear", None, Count(car.gear)),
        ("shift_pause", None, Number(car.shift_pause)),
        ("hold_time", None, Number(car.direction_hold_time)),
        ("lean", None, Number(car.lean)),
    ];
    for (i, w) in (0..).zip(&car.wheels) {
        let part = Some(Part::Wheel(i));
        all.push(("touches", part, Flag(w.touches)));
        all.push(("compression", part, Number(w.compression)));
        all.push(("surface", part, Count(w.surface)));
        if w.touches {
            all.push(("ground", part, Vector(w.ground)));
        }
    }
    all
}

/// The equations, and what they do not explain.
pub(super) fn equations(
    r: &StepRecord,
    world: &World,
) -> (Vec<Equation>, Vec<(Phase, &'static str)>) {
    let mut b = Builder {
        record: r,
        known: Vec::with_capacity(120),
        equations: Vec::with_capacity(80),
        velocity_changes: 0,
        spin_changes: 0,
        unexplained: Vec::new(),
    };
    let start = r.car_before();
    for (name, part, value) in of_car(start) {
        b.set_part(name, part, value, Source::Before);
    }
    b.set("step_time", Number(STEP_TIME), Source::Constant);
    car_numbers(&mut b, world);
    surface(&mut b, start);
    b.check(Phase::Surface);
    engine(&mut b, world, start);
    b.check(Phase::Engine);
    push(&mut b, start);
    b.check(Phase::Push);
    grip(&mut b, start);
    b.check(Phase::Grip);
    moving(&mut b, start);
    b.check(Phase::Move);
    air(&mut b, world);
    b.check(Phase::Air);
    contacts(&mut b, world);
    b.check(Phase::Contacts);
    springs(&mut b, world);
    b.check(Phase::Springs);
    result(&mut b, start);
    b.check(Phase::Result);
    if (b.velocity_changes, b.spin_changes) != (r.velocity_changes.len(), r.spin_changes.len()) {
        b.unexplained.push((Phase::Result, "velocity_change"));
    }
    (b.equations, b.unexplained)
}

fn car_numbers(b: &mut Builder<'_>, world: &World) {
    let n = &world.car.numbers;
    for (name, key, v) in [
        ("air_brake", "AirBrakeFactor", n.air_brake_factor),
        ("air_drag", "AirDragFactor", n.air_drag_factor),
        ("air_turn_decay", "AirTurnDecay", n.air_turn_decay),
        ("body_roll_max", "BodyRollMax", n.body_roll_max),
        (
            "body_roll_multiplier",
            "BodyRollMultiplier",
            n.body_roll_multiplier,
        ),
        ("brake_friction", "BrakeFriction", n.brake_friction),
        (
            "collision_elasticity",
            "CollisionElasticity",
            world.car.bounce,
        ),
        (
            "drift_energy_decay",
            "DriftEnergyDecay",
            n.drift_energy_decay,
        ),
        (
            "drift_forward_multiplier",
            "DriftForwardMultiplier",
            n.drift_forward_multiplier,
        ),
        (
            "falling_rpm_friction",
            "FallingRpmFriction",
            n.falling_rpm_friction,
        ),
        (
            "gear_up_shift_delay",
            "GearUpShiftDelay",
            n.gear_up_shift_delay,
        ),
        ("nose_drop", "CentreOfGravityInZ", n.centre_of_gravity_in_z),
        (
            "power_slide_decrement",
            "PowerSlideDecrement",
            n.power_slide_decrement,
        ),
        (
            "power_slide_increment",
            "PowerSlideIncrement",
            n.power_slide_increment,
        ),
        ("rpm_min", "RpmMin", n.rpm_min),
        (
            "speed_boost_torque",
            "SpeedBoostTorque",
            n.speed_boost_torque,
        ),
        ("speed_trap_torque", "SpeedTrapTorque", n.speed_trap_torque),
        (
            "steer_brake_friction",
            "SteerBrakeFriction",
            n.steer_brake_friction,
        ),
        (
            "steer_brake_friction_high",
            "SteerBrakeFrictionHigh",
            n.steer_brake_friction_high,
        ),
        (
            "steer_brake_friction_low",
            "SteerBrakeFrictionLow",
            n.steer_brake_friction_low,
        ),
        ("steer_brake_ramp", "SteerBrakeRamp", n.steer_brake_ramp),
        (
            "steer_effect_speed_fraction_1",
            "SteerEffectSpeedFraction1",
            n.steer_effect_speed_fraction_1,
        ),
        (
            "steer_effect_speed_fraction_2",
            "SteerEffectSpeedFraction2",
            n.steer_effect_speed_fraction_2,
        ),
        ("steer_friction", "SteerFriction", n.steer_friction),
        ("steer_rate", "SteerRate", n.steer_rate),
        (
            "steer_speed_multiplier",
            "SteerSpeedMultiplier",
            n.steer_speed_multiplier,
        ),
        ("steer_spring", "SteerSpring", n.steer_spring),
        (
            "suspension_force_pitch",
            "SuspensionForcePitch",
            n.suspension_force_pitch,
        ),
        (
            "suspension_force_roll",
            "SuspensionForceRoll",
            n.suspension_force_roll,
        ),
        (
            "suspension_force_xz",
            "SuspensionForceLinearXZ",
            n.suspension_force_linear_xz,
        ),
        (
            "suspension_force_y",
            "SuspensionForceLinearY",
            n.suspension_force_linear_y,
        ),
        (
            "suspension_friction",
            "SuspensionFrictionLinear",
            n.suspension_friction_linear,
        ),
        (
            "tilting_friction",
            "AngularFrictionXZGround",
            n.angular_friction_xz_ground,
        ),
        ("rpm_auto_upshift", "RpmAutoUpshift", n.rpm_auto_upshift),
        ("rpm_max", "RpmMax", world.car.gearbox.rpm_max),
        (
            "full_engine_braking_rpm",
            "RpmFullEngineBraking",
            world.car.gearbox.rpm_full_engine_braking,
        ),
        (
            "over_rpm_torque",
            "TorqueEngineBraking",
            world.car.gearbox.torque_engine_braking,
        ),
        ("wheel_travel", "WheelTravelPhys", n.wheel_travel_phys),
        // What the car's own part of `config/vehicles` gives when it is loaded.
        (
            "half_first_gear_speed",
            "Gears",
            world.car.half_first_gear_speed,
        ),
        ("top_speed", "Gears", world.car.top_speed),
    ] {
        b.set(name, Number(v), Source::Car(key));
    }
    b.set("gravity", Number(world.car.gravity), Source::Constant);
    let gears = world.car.gearbox.gears.len() as i32;
    b.set("gears", Count(gears), Source::Car("Gears"));
    let kind = world.car.car;
    b.set(
        "is_desert",
        Flag(kind == Environment::Desert),
        Source::Car("car"),
    );
    b.set(
        "is_rally",
        Flag(kind == Environment::Rally),
        Source::Car("car"),
    );
    for (i, (&place, &radius)) in (0..).zip(world.car.wheels.iter().zip(&world.car.wheel_radius)) {
        let (place_key, radius_key) = if i < 2 {
            ("FrontWheel", "FrontRadius")
        } else {
            ("RearWheel", "RearRadius")
        };
        let part = Some(Part::Wheel(i));
        b.set_part("wheel_place", part, Vector(place), Source::Car(place_key));
        b.set_part("radius", part, Number(radius), Source::Car(radius_key));
    }
    for (i, &place) in (0..).zip(&world.car.corners) {
        let key = if i < 2 {
            "ChassisExtentRightFront"
        } else {
            "ChassisExtentRightRear"
        };
        b.set_part(
            "corner_place",
            Some(Part::Corner(i)),
            Vector(place),
            Source::Car(key),
        );
    }
    // On the surface that counts.
    let s = world.car.numbers_on(b.record.surface.counted);
    for (name, key, v) in [
        ("side_friction", "SideFriction", s.side_friction),
        ("steer_when_fast", "SteerWhenFast", s.steer_when_fast),
        ("steer_when_slow", "SteerWhenSlow", s.steer_when_slow),
        ("drag", "NormalDrivingFriction", s.normal_driving_friction),
    ] {
        b.set(name, Number(v), Source::Surface(key));
    }
}

fn surface(b: &mut Builder<'_>, start: &CarState) {
    let s = b.record.surface;
    let now = *b.record.car_after(Phase::Surface);
    b.eq(Rule::CountedSurface, Count(s.counted));
    for (rule, name, is) in [
        (Rule::OnBoost, "on_boost", s.on_boost),
        (Rule::OnLoop, "on_loop", s.on_loop),
        (Rule::OnHalfLoop, "on_half_loop", s.on_half_loop),
    ] {
        if is {
            b.eq(rule, Flag(true));
        } else {
            b.set(name, Flag(false), Source::SoFar);
        }
    }
    let touches_trap = start.wheels.iter().any(|w| w.surface == 8);
    if touches_trap && !start.on_trap {
        b.eq(Rule::KeepsDrive, Number(now.kept_drive));
    }
    if touches_trap || start.on_trap {
        b.eq(Rule::OnTrap, Flag(now.on_trap));
    }
    if s.on_half_loop || start.steps_on_half_loop != 0 {
        b.eq(Rule::StepsOnHalfLoop, Count(now.steps_on_half_loop));
    }
    if s.on_boost || now.on_trap || now.pull_factor != start.pull_factor {
        b.eq(Rule::PullFactor, Number(now.pull_factor));
    }
}

fn engine(b: &mut Builder<'_>, world: &World, start: &CarState) {
    let r = b.record;
    let (now, e) = (*r.car_after(Phase::Engine), r.engine);
    if world.car.spring_steering {
        b.eq(Rule::SteeringSpringSpeed, Number(now.steering_spring_speed));
        b.eq(Rule::SpringSteering, Number(now.steering));
    } else {
        b.eq(Rule::Steering, Number(now.steering));
    }
    b.eq(Rule::ForwardSpeed, Number(r.forward_speed));
    b.eq(Rule::SideSpeed, Number(r.side_speed));
    if r.surface.on_trap && !r.surface.on_boost {
        b.eq(Rule::TrapPull, Number(now.pull_factor));
    }
    b.eq(Rule::Drive, Number(e.drive));
    b.eq(Rule::Gas, Number(e.gas));
    b.eq(Rule::Braking, Number(e.brake));
    if e.gear != e.gear_before {
        b.eq(Rule::OtherDirection, Count(e.gear));
    }
    if now.direction_hold_time != start.direction_hold_time {
        b.eq(Rule::DirectionHoldTime, Number(now.direction_hold_time));
    }
    b.set("ratio", Number(e.ratio), Source::Car("Gears"));
    b.eq(Rule::Rpm, Number(e.rpm));
    if let Some(g) = world.car.gear(e.gear) {
        b.set("gear_torque", Number(g.torque), Source::Car("Gears"));
        b.set("start_rpm", Number(g.start_rpm), Source::Car("Gears"));
        if let Some(rpm) = g.downshift_rpm {
            b.set("downshift_rpm", Number(rpm), Source::Car("Gears"));
        }
    }
    if e.gear == 0 || world.car.gear(e.gear).is_some() {
        b.eq(Rule::Torque, Number(e.torque));
    } else {
        b.set("torque", Number(e.torque), Source::SoFar);
    }
    b.eq(Rule::Pull, Number(e.pull));
    b.eq(Rule::Coasting, Number(e.coasting));
    if now.shift_pause != 0 || start.shift_pause != 0 {
        b.eq(Rule::ShiftPause, Number(now.shift_pause));
    }
    if e.gear_after != e.gear {
        b.eq(Rule::NextGear, Count(e.gear_after));
    }
}

fn push(b: &mut Builder<'_>, start: &CarState) {
    let r = b.record;
    if start.wheels.iter().any(|w| w.touches) {
        // The next part of the step works the same direction out once more, and keeps it.
        let direction = r.car_after(Phase::Grip).ground_direction;
        b.eq(Rule::RoadDirection, Vector(direction));
        b.velocity(Rule::EnginePush, VelocityCause::Engine, None);
    }
    let lost = r.car_after(Phase::Push).lost_grip;
    if lost != 0 || start.lost_grip != 0 {
        b.eq(Rule::LostGrip, Number(lost));
    }
}

fn grip(b: &mut Builder<'_>, start: &CarState) {
    let r = b.record;
    let now = *r.car_after(Phase::Grip);
    if let Some(f) = r.friction {
        b.eq(Rule::SideLimit, Number(f.side_limit));
        b.velocity(Rule::SideGrip, VelocityCause::SideGrip, None);
        b.eq(Rule::ForwardLimit, Number(f.forward_limit));
        b.velocity(Rule::Slowing, VelocityCause::Braking, None);
        b.velocity(Rule::Drag, VelocityCause::Drag, None);
    }
    if start.push != [0; 3] {
        b.eq(Rule::PushFades, Vector(now.push));
    }
    if start.wheels.iter().any(|w| w.touches) {
        let known = b.known.iter().find(|k| k.name == "road_direction");
        if let Some((value, from)) = known.map(|k| (k.value, k.from)) {
            b.set("ground_direction", value, from);
        }
        b.set("steps_in_air", Count(0), Source::SoFar);
        b.eq(Rule::StepsOnGround, Count(now.steps_on_ground));
    } else {
        b.eq(Rule::KeptDirection, Vector(now.ground_direction));
        b.set("steps_on_ground", Count(0), Source::SoFar);
        b.eq(Rule::StepsInAir, Count(now.steps_in_air));
    }
    let gravity = if r.surface.on_loop || r.surface.on_half_loop {
        Rule::LoopGravity
    } else {
        Rule::Gravity
    };
    b.velocity(gravity, VelocityCause::Gravity, None);
}

fn moving(b: &mut Builder<'_>, start: &CarState) {
    let r = b.record;
    let now = *r.car_after(Phase::Move);
    if let Some(t) = r.turning {
        b.eq(Rule::SpeedFraction, Number(t.speed_fraction));
        b.eq(Rule::TurningStrength, Number(t.strength));
        b.eq(Rule::Turn, Number(t.turn));
        b.spin(Rule::SteeringTurn, SpinCause::Steering);
    }
    b.velocity(Rule::SlideBoost, VelocityCause::SlideEnergy, None);
    if start.slide_energy != 0 || now.slide_energy != 0 {
        b.eq(Rule::SlideEnergy, Number(now.slide_energy));
    }
    if r.still {
        b.eq(Rule::Still, Flag(true));
    } else {
        b.set("still", Flag(false), Source::SoFar);
    }
    b.eq(Rule::Moving, Vector(r.moving));
    b.eq(Rule::TurnAngle, Number(r.turn_angle));
    if !r.still {
        // All three are turned from what they were, so each uses only itself.
        b.eq(Rule::TurnedLeft, Vector(now.body.left));
        b.eq(Rule::TurnedUp, Vector(now.body.up));
        b.eq(Rule::TurnedForward, Vector(now.body.forward));
    }
    b.eq(Rule::Position, Vector(now.body.position));
    if b.velocity(Rule::RoofFloor, VelocityCause::RoofFloor, None) {
        b.spin(Rule::RoofFloorTurn, SpinCause::RoofFloor);
        b.eq(Rule::RoofFloorPush, Vector(now.push));
    }
    b.set("resting_on_roof", Flag(now.resting_on_roof), Source::SoFar);
    b.velocity(Rule::LiftedOut, VelocityCause::LiftedOut, None);
    while b.velocity(Rule::WorldEdge, VelocityCause::WorldEdge, None) {}
    b.eq(Rule::Speed, Number(now.speed));
    if start.slowed_steering != 0 || now.steering != 0 {
        b.eq(Rule::SlowedSteering, Number(now.slowed_steering));
    }
}

fn air(b: &mut Builder<'_>, world: &World) {
    let r = b.record;
    if r.car_after(Phase::Move).steps_in_air <= 8 {
        return;
    }
    let before = r.car_before().air_turn;
    if before.active {
        b.set("air_step", Number(before.step), Source::Before);
    } else {
        let first = world.car.numbers.air_turn_factor;
        b.set("air_step", Number(first), Source::Car("AirTurnFactor"));
    }
    let now = r.car_after(Phase::Air).air_turn;
    b.set("held_left", Flag(now.left), Source::Button);
    while b.spin(Rule::AirTurn, SpinCause::AirTurn) {
        b.eq(Rule::AirTurnFades, Number(now.step));
    }
    b.velocity(Rule::AirBrake, VelocityCause::AirBrake, None);
    b.velocity(Rule::AirDrag, VelocityCause::AirDrag, None);
}

fn part_of(kind: RayKind) -> Part {
    match kind {
        RayKind::Wheel(i) => Part::Wheel(i),
        RayKind::Corner(i) => Part::Corner(i),
        RayKind::Roof => Part::Roof,
        RayKind::Loop => Part::Loop,
    }
}

fn contacts(b: &mut Builder<'_>, world: &World) {
    let r = b.record;
    let now = *r.car_after(Phase::Contacts);
    // The rays, and how far each got.
    for f in &r.rays {
        let part = part_of(f.ray.kind);
        let of = Some(part);
        b.set_part("ray_start", of, Vector(f.ray.start), Source::Ray);
        if matches!(part, Part::Wheel(_)) {
            b.eq_of(Rule::WheelRay, part, Vector(f.ray.start));
        }
        b.set_part("ray_direction", of, Vector(f.ray.direction), Source::Ray);
        b.set_part("ray_length", of, Number(f.ray.length), Source::Ray);
        let Some(hit) = &f.hit else {
            continue;
        };
        match hit.target {
            Target::Ground => b.eq_of(Rule::HitGround, part, Number(hit.distance)),
            Target::Mesh {
                placed_as,
                triangle,
                ..
            } => {
                let body = &world.track.bodies[usize::from(placed_as)];
                let t = &body.triangles[usize::from(triangle)];
                b.set_part("triangle_corner", of, Vector(t.corner), Source::Track);
                b.set_part("triangle_cross", of, Vector(t.cross), Source::Track);
                b.eq_of(Rule::HitTriangle, part, Number(hit.distance));
            }
        }
        match part {
            Part::Corner(_) => b.set_part("normal", of, Vector(hit.normal), Source::Track),
            Part::Loop => b.set_part("loop_normal", of, Vector(hit.normal), Source::Track),
            Part::Roof => b.set_part("hit_point", of, Vector(hit.point), Source::Ray),
            Part::Wheel(_) => {}
        }
    }
    // The wheels.
    b.forget("ground");
    for (i, w) in (0..).zip(&now.wheels) {
        let part = Part::Wheel(i);
        b.eq_of(Rule::WheelTouches, part, Flag(w.touches));
        b.eq_of(Rule::SpringPressed, part, Number(w.compression));
        if w.touches {
            b.set_part("ground", Some(part), Vector(w.ground), Source::Track);
        }
    }
    b.eq(Rule::OnGround, Flag(now.on_ground));
    // The corners.
    let old = r.car_before().body;
    for (name, v) in [
        ("old_left", old.left),
        ("old_up", old.up),
        ("old_forward", old.forward),
        ("old_position", old.position),
    ] {
        b.set(name, Vector(v), Source::Before);
    }
    for c in &r.corners {
        let part = Part::Corner(c.corner);
        b.eq_of(Rule::Lever, part, Vector(c.lever));
        b.eq_of(Rule::CornerVelocity, part, Vector(c.corner_velocity));
        b.eq_of(Rule::Approach, part, Number(c.approach));
        b.eq_of(Rule::BounceStrength, part, Number(c.strength));
        b.eq_of(Rule::CornerBounce, part, Vector(c.bounce));
        if now.steps_in_air > 8 {
            b.eq_of(Rule::CornerTurn, part, Vector(c.spin));
        }
        b.eq_of(Rule::CornerPush, part, Vector(c.push));
    }
    if !r.corners.is_empty() {
        b.eq(Rule::PushAdded, Vector(now.push));
    }
    // The roof and the loop.
    let roof = r.rays.iter().find(|f| f.ray.kind == RayKind::Roof);
    if let Some(f) = roof {
        b.set("roof_hit", Flag(f.hit.is_some()), Source::Ray);
        b.eq(Rule::UpsideDown, Flag(now.upside_down));
        if f.hit.is_some() {
            b.eq(Rule::FloorUnderRoof, Number(now.floor_under_roof));
        }
    } else {
        b.set("upside_down", Flag(now.upside_down), Source::SoFar);
    }
    b.velocity(Rule::LoopHold, VelocityCause::LoopHold, Some(Part::Loop));
    // The crash as a whole.
    if !r.corners.is_empty() {
        let hits = r.corners.len() as i32;
        b.set("hits", Count(hits), Source::SoFar);
        b.velocity(Rule::WallStop, VelocityCause::WallStop, None);
        if !now.resting_on_roof {
            b.velocity(Rule::WallBounce, VelocityCause::WallBounce, None);
            b.spin(Rule::WallTurn, SpinCause::WallBounce);
            b.velocity(Rule::DesertHop, VelocityCause::DesertHop, None);
            b.velocity(Rule::WallDamping, VelocityCause::WallDamping, None);
            if now.kept_drive != 0 || r.car_after(Phase::Air).kept_drive != 0 {
                b.eq(Rule::CrashDriveLoss, Number(now.kept_drive));
            }
        }
    }
}

fn springs(b: &mut Builder<'_>, world: &World) {
    let r = b.record;
    let (then, now) = (r.car_after(Phase::Contacts), r.car_after(Phase::Springs));
    let s = &r.suspension;
    let n = &world.car.numbers;
    let mut springs = 0;
    for (i, w) in then.wheels.iter().enumerate() {
        if w.touches && !then.resting_on_roof {
            springs += 1;
            let part = Part::Wheel(i as u8);
            b.eq_of(Rule::SpringForce, part, Vector(s.spring_force[i]));
            b.eq_of(Rule::SpringTurning, part, Vector(s.spring_torque[i]));
        }
    }
    b.set("springs", Count(springs), Source::SoFar);
    let (friction, from) = if then.on_ground {
        let key = Source::Surface("AngularFrictionYGround");
        let on = world.car.numbers_on(r.surface.counted);
        (on.angular_friction_y_ground, key)
    } else {
        (n.angular_friction_y_air, Source::Car("AngularFrictionYAir"))
    };
    b.set("turning_friction", Number(friction), from);
    b.eq(Rule::TurningSlowed, Vector(s.friction_torque));
    if then.lean != 0 || now.lean != 0 {
        b.eq(Rule::Lean, Number(now.lean));
    }
    if !then.on_ground && then.steps_in_air > 4 {
        b.eq(Rule::NoseDrops, Vector(s.nose_torque));
    }
    if springs > 0 {
        b.eq(Rule::SpringDamping, Vector(s.damping_force));
    }
    b.velocity(Rule::Springs, VelocityCause::Suspension, None);
    b.spin(Rule::SpringsTurn, SpinCause::Suspension);
    b.velocity(Rule::LoopLimit, VelocityCause::LoopLimit, None);
    b.spin(Rule::SpinLimit, SpinCause::Limit);
}

fn result(b: &mut Builder<'_>, start: &CarState) {
    let r = b.record;
    let now = r.after.car;
    match start.row_to_repair {
        0 => b.eq(Rule::RepairForward, Vector(now.body.forward)),
        1 => b.eq(Rule::RepairLeftAngle, Vector(now.body.left)),
        2 => b.eq(Rule::RepairLeft, Vector(now.body.left)),
        _ => b.eq(Rule::RepairUp, Vector(now.body.up)),
    }
    for f in &r.rays {
        if let RayKind::Wheel(i) = f.ray.kind {
            // In the air 0, tarmac.
            let surface = f.hit.map_or(0, |h| h.surface);
            b.set_part(
                "surface",
                Some(Part::Wheel(i)),
                Count(surface),
                Source::Track,
            );
        }
    }
    b.set("old_velocity", Vector(start.velocity), Source::Before);
    b.eq(Rule::NewVelocity, Vector(now.velocity));
    b.set("old_spin", Vector(start.spin), Source::Before);
    b.eq(Rule::NewSpin, Vector(now.spin));
    let shown = r.start.race.shown.position;
    b.set("old_shown_position", Vector(shown), Source::Before);
    b.eq(Rule::ShownSpeed, Number(r.shown_speed));
    // A checkpoint ends a speed trap.
    if r.events.checkpoints != 0 || r.events.laps_ended != 0 {
        b.set("on_trap", Flag(now.on_trap), Source::SoFar);
    }
    let race = &r.race_before_clock;
    if race.clock_runs {
        b.set("clock", Number(race.clock), Source::Before);
        b.set("counting_down", Flag(race.counting_down), Source::Before);
        b.eq(Rule::Clock, Number(r.race_after_clock.clock));
    }
    let race = &r.start.race;
    let work = race.started && race.finish_time == 0;
    b.set("pedals_work", Flag(work), Source::Before);
    for (name, button) in [
        ("held", Buttons::ACCELERATE),
        ("held_brake", Buttons::BRAKE),
        ("held_left", Buttons::LEFT),
        ("held_right", Buttons::RIGHT),
    ] {
        b.set(name, Flag(r.buttons.has(button)), Source::Button);
    }
    b.eq(Rule::NextAccelerator, Number(now.accelerator));
    b.eq(Rule::NextBrake, Number(now.brake));
    b.eq(Rule::NextSteering, Number(now.wanted_steering));
}
