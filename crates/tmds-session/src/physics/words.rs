//! What happened in a step, in sentences. Each is made from the numbers of the step, and none says more than the game reckons: one grip for the
//! whole car, accelerations and no forces of a weight, nothing about a single tyre.

use serde::Serialize;
use tmds_core::hzc::SurfaceType;
use tmds_sim::PutBack;
use tmds_sim::math::{STEP_TIME, length, to_f64};
use tmds_sim::record::{Cause, Equation, Part, Phase, StepRecord, Unit, Value, quantity};
use tmds_sim::trace::{SpinCause, VelocityCause};

use super::{Estimate, Known, Seen};

/// Steps in the air from which on it is worth a word that a car has landed: a sixth of a second. Below that a wheel has only hopped.
const JUMP: i32 = 10;
/// The most sentences on top.
const MOST: usize = 4;

fn kmh(speed: i32) -> f64 {
    to_f64(speed) * 3.6
}

fn seconds(steps: i32) -> f64 {
    f64::from(steps) * to_f64(STEP_TIME)
}

/// A change of speed within the step, as an acceleration.
pub(super) fn acceleration(change: i32) -> f64 {
    f64::from(change) / f64::from(STEP_TIME)
}

/// What a surface is called.
pub fn surface_name(surface: i32) -> &'static str {
    let kind = i16::try_from(surface)
        .ok()
        .and_then(SurfaceType::from_value);
    match kind {
        Some(SurfaceType::Tarmac) => "tarmac",
        Some(SurfaceType::Grass) => "grass",
        Some(SurfaceType::Gravel) => "gravel",
        Some(SurfaceType::Sand) => "sand",
        Some(SurfaceType::Rumble) => "rumble strip",
        Some(SurfaceType::Dirt) => "dirt",
        Some(SurfaceType::Wood) => "wood",
        Some(SurfaceType::SpeedBoost) => "speed boost",
        Some(SurfaceType::SpeedTrap) => "speed trap",
        Some(SurfaceType::LoopDeLoop) => "loop",
        Some(SurfaceType::HalfLoop) => "half loop",
        Some(SurfaceType::Stone) => "stone",
        None => "nothing in particular",
    }
}

const CORNERS: [&str; 4] = ["front left", "front right", "rear left", "rear right"];

/// Which wheel or corner, for people.
pub(super) fn part_words(p: Part) -> String {
    let place = |i: u8| CORNERS.get(usize::from(i)).copied().unwrap_or("?");
    match p {
        Part::Wheel(i) => format!("{} wheel", place(i)),
        Part::Corner(i) => format!("{} corner", place(i)),
        Part::Roof => "roof".into(),
        Part::Loop => "loop".into(),
    }
}

/// Something that changes how the car moves. The arrows of the picture, each the sum of a few causes of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Force {
    Engine,
    Grip,
    /// Along the car: the brakes, the engine without gas, and turned front wheels.
    Slowing,
    Drag,
    Gravity,
    Springs,
    Hit,
    /// What a slide gives back.
    Slide,
    /// Slowing in the air.
    Air,
    /// What holds a car in a loop, and limits it there.
    Loop,
    /// The edge of the world, the ground below everything, and the floor under a roof.
    Edge,
}

impl Force {
    pub const ALL: [Self; 11] = [
        Self::Engine,
        Self::Grip,
        Self::Slowing,
        Self::Drag,
        Self::Gravity,
        Self::Springs,
        Self::Hit,
        Self::Slide,
        Self::Air,
        Self::Loop,
        Self::Edge,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Engine => "Engine",
            Self::Grip => "Grip",
            Self::Slowing => "Slowing",
            Self::Drag => "Drag",
            Self::Gravity => "Gravity",
            Self::Springs => "Springs",
            Self::Hit => "Crash",
            Self::Slide => "After a slide",
            Self::Air => "Slowing in the air",
            Self::Loop => "Loop",
            Self::Edge => "Floor or edge",
        }
    }

    fn of(cause: VelocityCause) -> Self {
        match cause {
            VelocityCause::Engine => Self::Engine,
            VelocityCause::SideGrip => Self::Grip,
            VelocityCause::Braking => Self::Slowing,
            VelocityCause::Drag => Self::Drag,
            VelocityCause::Gravity => Self::Gravity,
            VelocityCause::SlideEnergy => Self::Slide,
            VelocityCause::RoofFloor | VelocityCause::LiftedOut | VelocityCause::WorldEdge => {
                Self::Edge
            }
            VelocityCause::AirBrake | VelocityCause::AirDrag => Self::Air,
            VelocityCause::LoopHold | VelocityCause::LoopLimit => Self::Loop,
            VelocityCause::WallStop
            | VelocityCause::WallBounce
            | VelocityCause::DesertHop
            | VelocityCause::WallDamping => Self::Hit,
            VelocityCause::Suspension => Self::Springs,
        }
    }
}

/// An arrow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    pub force: Force,
    /// The wheel whose spring it is.
    pub wheel: Option<u8>,
    /// Which way and how strongly, m/s².
    pub acceleration: [f64; 3],
    /// The part of the step in which it acts.
    pub phase: Phase,
}

/// Everything that changed the car's velocity in a step, or in its parts up to `until`. All of them together are the whole change; the springs
/// are given wheel by wheel, each with its share of the damping, as the game adds them up.
pub fn forces(r: &StepRecord, until: Option<Phase>) -> Vec<Pull> {
    let mut all: Vec<Pull> = Vec::new();
    let until = until.unwrap_or(Phase::Result);
    let s = &r.suspension;
    let springs = r.car_after(Phase::Contacts).wheels.iter().enumerate();
    let pressed = |i: usize| s.spring_force[i] != [0; 3] || s.spring_torque[i] != [0; 3];
    let springs: Vec<usize> = springs
        .filter(|(i, w)| w.touches && pressed(*i))
        .map(|(i, _)| i)
        .collect();
    for &(phase, cause, change) in &r.velocity_changes {
        if phase > until {
            continue;
        }
        let force = Force::of(cause);
        if force == Force::Springs && !springs.is_empty() {
            for &i in &springs {
                let share = |k: usize| to_f64(s.damping_force[k]) / springs.len() as f64;
                all.push(Pull {
                    force,
                    wheel: Some(i as u8),
                    acceleration: [0, 1, 2].map(|k| to_f64(s.spring_force[i][k]) + share(k)),
                    phase,
                });
            }
            continue;
        }
        let more = change.map(acceleration);
        match all.iter_mut().find(|p| p.force == force) {
            Some(p) => {
                p.acceleration = [0, 1, 2].map(|k| p.acceleration[k] + more[k]);
                p.phase = phase;
            }
            None => all.push(Pull {
                force,
                wheel: None,
                acceleration: more,
                phase,
            }),
        }
    }
    all.retain(|p| p.acceleration != [0.0; 3]);
    all
}

// ---- sentences ----

/// What matters in a step, the most important first: two to four sentences.
pub fn sentences(seen: &Seen) -> Vec<String> {
    match &seen.known {
        Known::Exact(r) => of_a_record(r),
        Known::Estimated(e) => of_an_estimate(e),
    }
}

fn of_an_estimate(e: &Estimate) -> Vec<String> {
    let why = match e.why {
        "medal" => "The game's medal ghosts do not say which buttons were pressed.",
        "not_yet" | "checking" => {
            "This ghost's buttons are still being tried. Until then only its recording is known."
        }
        "differs" => "This ghost's buttons do not give exactly its drive, so they explain nothing.",
        "not_checked" => "This ghost's buttons could not be tried here.",
        "damaged" => "This ghost's buttons are damaged.",
        "newer" => "This ghost's buttons are from a newer version of this app.",
        _ => "This ghost does not say which buttons were pressed.",
    };
    let mut all = vec![
        why.to_owned(),
        "Known are its place, its speed and its steering. The engine, the grip and all forces are unknown.".into(),
    ];
    if !e.felt.is_empty() {
        let on = (0..4).filter(|i| e.touches(*i) == Some(true)).count();
        all.push(match on {
            0 => "From where it is, no wheel seems to touch the road.".into(),
            4 => "From where it is, all four wheels seem to touch the road.".into(),
            n => format!("From where it is, {} seem to touch the road.", wheels(n)),
        });
    }
    all
}

fn wheels(n: usize) -> String {
    match n {
        1 => "1 wheel".into(),
        n => format!("{n} wheels"),
    }
}

/// How much faster or slower the car is after the step, in km/h.
fn gain(r: &StepRecord) -> f64 {
    kmh(length(r.after.car.velocity)) - kmh(length(r.car_before().velocity))
}

/// "Gets faster by 0.42 km/h", or nothing to speak of.
fn gain_words(gain: f64) -> String {
    let much = gain.abs();
    let text = if much >= 1.0 {
        format!("{much:.0} km/h")
    } else {
        format!("{much:.2} km/h")
    };
    if much < 0.005 {
        "Its speed stays the same in this step.".into()
    } else if gain > 0.0 {
        format!("It gets {text} faster in this step.")
    } else {
        format!("It gets {text} slower in this step.")
    }
}

/// The car needs more grip than there is.
fn slides(r: &StepRecord) -> bool {
    r.friction
        .is_some_and(|f| f.side_speed.wrapping_abs() > f.side_limit)
}

fn of_a_record(r: &StepRecord) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let (car, now) = (r.car_before(), &r.after.car);
    match r.events.put_back {
        Some(PutBack::Start) => {
            all.push("The car has been put back to the start, and a new attempt begins.".into());
        }
        Some(PutBack::Checkpoint) => {
            all.push("The car has been put back to its last checkpoint.".into());
        }
        None => {}
    }
    if r.events.started {
        all.push("Go! From the next step on the pedals work.".into());
    } else if !r.start.race.started {
        all.push("The countdown is still running: the pedals do nothing yet.".into());
    }
    if r.events.finish.is_some() {
        all.push("The car has crossed the finish line.".into());
    } else if r.events.laps_ended > 0 {
        all.push("The car has finished a lap.".into());
    } else if r.events.checkpoints != 0 {
        all.push("The car has reached a checkpoint.".into());
    }
    crash(r, &mut all);
    let landed = !car.on_ground && now.on_ground;
    let in_air = r.car_after(Phase::Move).steps_in_air;
    if landed && in_air < JUMP {
        all.push("A wheel touches the ground again: from the next step on there is grip.".into());
    } else if landed {
        all.push(format!(
            "The car lands after {:.1} seconds in the air: {} the road again, and from the next step on there is grip.",
            seconds(in_air),
            match now.wheels.iter().filter(|w| w.touches).count() {
                1 => "1 wheel touches".into(),
                n => format!("{n} wheels touch"),
            }
        ));
    }
    if car.on_ground && !now.on_ground {
        all.push("The last wheel leaves the ground: from the next step on there is no grip, no pull and no brake.".into());
    }
    if r.surface.on_loop || r.surface.on_half_loop {
        all.push("The car is in a loop: the game turns gravity towards the track, and pulls the car to it.".into());
    }
    if slides(r) {
        all.push("The car slides sideways: it needs more grip than the road gives.".into());
        if car.lost_grip > 0 || now.lost_grip > 0 {
            all.push(format!(
                "Braking while steering has loosened the grip: {:.0} % of it is gone.",
                to_f64(r.car_after(Phase::Push).lost_grip) * 100.0
            ));
        }
    }
    if r.surface.on_boost {
        all.push(
            "A boost pad pushes the car: the engine pulls much harder, whatever the driver does."
                .into(),
        );
    } else if r.surface.on_trap {
        all.push("A speed trap holds the car: its engine gets weaker with every step, until a boost or a checkpoint.".into());
    }
    // Whoever has just landed was in the air in this step: enough is said.
    if all.len() < MOST && r.start.race.started && !landed {
        all.extend(drives(r));
    }
    all.truncate(MOST);
    all
}

fn crash(r: &StepRecord, all: &mut Vec<String>) {
    let Some(worst) = r.corners.iter().min_by_key(|c| c.approach) else {
        return;
    };
    let which = part_words(Part::Corner(worst.corner));
    let hard = kmh(-worst.approach);
    all.push(if r.corners.len() == 1 {
        format!("The car hits something with its {which}, at {hard:.0} km/h.")
    } else {
        format!(
            "The car hits something with {} of its corners, hardest with its {which}: at {hard:.0} km/h.",
            r.corners.len()
        )
    });
    let before = length(r.car_after(Phase::Air).velocity);
    let after = length(r.car_after(Phase::Contacts).velocity);
    let (before, after) = (kmh(before), kmh(after));
    if (before - after).abs() >= 1.0 {
        let what = if after < before {
            "slows it"
        } else {
            "makes it faster"
        };
        all.push(format!("That {what} from {before:.0} to {after:.0} km/h."));
    }
}

/// Nothing special: what the pedals and the front wheels do.
fn drives(r: &StepRecord) -> Vec<String> {
    let car = r.car_before();
    let mut all = Vec::new();
    if !car.on_ground {
        let steps = r.car_after(Phase::Move).steps_in_air;
        all.push(
            "No wheel touches the ground: there is no grip and no push from the engine, and gravity pulls the car down."
                .to_owned(),
        );
        all.push(if steps > 8 {
            phase_line(r, Phase::Air)
        } else {
            "The driver cannot do anything yet: that begins after 8 steps in the air.".into()
        });
        return all;
    }
    let engine = r.engine;
    if engine.brake > 0 && r.forward_speed.abs() > 0x1000 {
        all.push("The brakes slow the car.".into());
    } else if engine.gas > 0 {
        let gear = match engine.gear {
            -1 => "reverse".into(),
            n => format!("gear {n}"),
        };
        all.push(format!("The engine pulls in {gear}."));
    } else if car.shift_pause > 0 && car.accelerator > 0 {
        all.push(
            "The gearbox has just changed up, so the engine does not pull for a moment.".into(),
        );
    } else if r.still {
        all.push("The car stands.".into());
    } else {
        all.push("The car rolls without gas, and the engine slows it a little.".into());
    }
    let turn = r.turning.map_or(0, |t| t.turn);
    if turn.abs() > 4 {
        // Backwards the front wheels turn the car the other way.
        let side = if turn > 0 { "left" } else { "right" };
        let enough = if slides(r) {
            ""
        } else {
            ", and the grip is enough for it"
        };
        all.push(format!("The front wheels turn it to the {side}{enough}."));
    }
    if !r.still {
        all.push(gain_words(gain(r)));
    }
    all
}

// ---- the parts of a step ----

/// What a part of a step is called.
pub fn phase_title(p: Phase) -> &'static str {
    match p {
        Phase::Input => "What the driver does",
        Phase::Surface => "What the wheels stand on",
        Phase::Engine => "Steering and engine",
        Phase::Push => "The engine pushes",
        Phase::Grip => "Grip, brakes, gravity",
        Phase::Move => "Turning and moving",
        Phase::Air => "In the air",
        Phase::Contacts => "Wheels and walls",
        Phase::Springs => "Springs",
        Phase::Result => "The result",
    }
}

fn pull_of(r: &StepRecord, phase: Phase, force: Force) -> f64 {
    let all = forces(r, Some(phase));
    let of = all.iter().filter(|p| p.force == force && p.phase == phase);
    let sum = of.fold([0.0; 3], |s, p| [0, 1, 2].map(|k| s[k] + p.acceleration[k]));
    sum.iter().map(|v| v * v).sum::<f64>().sqrt()
}

/// What happened in one part of a step, in one line.
pub fn phase_line(r: &StepRecord, phase: Phase) -> String {
    let car = r.car_before();
    match phase {
        Phase::Input => {
            let mut does: Vec<&str> = Vec::new();
            if car.accelerator > 0 {
                does.push("accelerator");
            }
            if car.brake > 0 {
                does.push("brake");
            }
            if car.wanted_steering > 0 {
                does.push("steering left");
            } else if car.wanted_steering < 0 {
                does.push("steering right");
            }
            let what = if does.is_empty() {
                "Nothing".to_owned()
            } else {
                capital(&does.join(", "))
            };
            format!(
                "{what}. That was held in the step before; the game reads the buttons at the end of a step."
            )
        }
        Phase::Surface => {
            let on = car.wheels.iter().filter(|w| w.touches).count();
            if on == 0 {
                return "No wheel touches the ground.".into();
            }
            let touch = if on == 1 { "touches" } else { "touch" };
            let on = wheels(on);
            let surface = surface_name(r.surface.counted);
            format!("{on} {touch} the ground. The surface that counts: {surface}.")
        }
        Phase::Engine => {
            let e = r.engine;
            let gear = match e.gear {
                -1 => "Reverse".into(),
                n => format!("Gear {n}"),
            };
            let shift = match e.gear_after.cmp(&e.gear) {
                std::cmp::Ordering::Greater => ", and it changes up",
                std::cmp::Ordering::Less => ", and it changes down",
                std::cmp::Ordering::Equal => "",
            };
            format!(
                "{gear}, {:.0} revolutions a minute: a pull of {:.1} m/s²{shift}.",
                to_f64(e.rpm),
                to_f64(e.pull)
            )
        }
        Phase::Push => {
            if car.wheels.iter().all(|w| !w.touches) {
                return "No wheel touches the ground, so the engine cannot push.".into();
            }
            let pull = pull_of(r, phase, Force::Engine);
            if pull < 0.05 {
                "The engine does not push now.".into()
            } else if r.engine.pull < 0 {
                format!("The engine holds the car back with {pull:.1} m/s².")
            } else {
                format!("It pushes the car along the road with {pull:.1} m/s².")
            }
        }
        Phase::Grip => match r.friction {
            Some(f) => {
                let (need, have) = (
                    acceleration(f.side_speed.wrapping_abs()),
                    acceleration(f.side_limit),
                );
                if car.speed < 0x2000 {
                    "So slow a car does not slide.".into()
                } else if slides(r) {
                    format!(
                        "{need:.0} m/s² of grip would be needed to stop all sideways movement at once, but there are only {have:.0}."
                    )
                } else {
                    format!("{need:.0} m/s² of grip are needed, and there are {have:.0}: enough.")
                }
            }
            None => "Only gravity: without a wheel on the ground there is neither grip nor brakes."
                .into(),
        },
        Phase::Move => {
            if r.still {
                return "The car does not move.".into();
            }
            let way = to_f64(length(r.moving)) * to_f64(STEP_TIME);
            let turn = to_f64(r.turn_angle).abs().to_degrees();
            format!("It moves on by {way:.2} m and turns by {turn:.1} degrees.")
        }
        Phase::Air => {
            let steps = r.car_after(Phase::Move).steps_in_air;
            if steps == 0 {
                "Nothing: this is only for long jumps.".into()
            } else if steps <= 8 {
                format!(
                    "Nothing yet: the driver can turn the car after 8 steps in the air, and these are {steps}."
                )
            } else {
                let turns = r.spin_changes.iter().any(|c| c.0 == Phase::Air);
                let slows = r.velocity_changes.iter().any(|c| c.0 == Phase::Air);
                match (turns, slows) {
                    (true, true) => "The driver turns the car a little, and it is slowed.",
                    (true, false) => "The driver turns the car a little.",
                    (false, true) => {
                        "The car is slowed: by the brake, or because the accelerator is not held."
                    }
                    (false, false) => {
                        "The driver could turn the car a little now, or slow it, and does neither."
                    }
                }
                .into()
            }
        }
        Phase::Contacts => {
            let now = r.car_after(Phase::Contacts);
            let on = now.wheels.iter().filter(|w| w.touches).count();
            let mut text = match on {
                0 => "No wheel touches the road".to_owned(),
                1 => "1 wheel touches the road".into(),
                n => format!("{n} wheels touch the road"),
            };
            match r.corners.len() {
                0 => {}
                1 => text.push_str(", and 1 corner hits something"),
                n => text.push_str(&format!(", and {n} corners hit something")),
            }
            text + ". That counts in the next step."
        }
        Phase::Springs => {
            let push = pull_of(r, phase, Force::Springs);
            if push < 0.05 {
                "The springs do not carry the car.".into()
            } else {
                let weight = acceleration(
                    r.velocity_changes
                        .iter()
                        .find(|c| c.1 == VelocityCause::Gravity)
                        .map_or(0, |c| length(c.2)),
                );
                format!(
                    "Together the springs push with {push:.0} m/s²; gravity pulls with {weight:.0}."
                )
            }
        }
        Phase::Result => format!(
            "{} km/h on the display. {}",
            tmds_sim::math::kmh(r.shown_speed),
            gain_words(gain(r))
        ),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

// ---- equations to read ----

/// An equation for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    /// What it gives, and for which wheel or corner.
    pub title: String,
    /// The formula, with what people call each input, in brackets.
    pub formula: String,
    /// The same with this step's numbers, rounded.
    pub numbers: String,
    /// What comes out, with its unit.
    pub result: String,
}

/// A number short enough to read, and long enough to be told from 0.
fn short(raw: i32) -> String {
    let v = to_f64(raw);
    let size = v.abs();
    let digits = if raw == 0 {
        0
    } else if size >= 100.0 {
        1
    } else if size >= 1.0 {
        2
    } else {
        4
    };
    let text = format!("{v:.digits$}");
    let text = if digits > 0 {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    text.replace('-', "−")
}

/// A value without its unit.
pub(super) fn value_words(v: Value, unit: Unit) -> String {
    match v {
        Value::Number(n) => short(n),
        Value::Vector(v) => format!("({}, {}, {})", short(v[0]), short(v[1]), short(v[2])),
        Value::Count(n) if unit == Unit::Surface => surface_name(n).into(),
        Value::Count(n) => n.to_string().replace('-', "−"),
        Value::Flag(true) => "yes".into(),
        Value::Flag(false) => "no".into(),
    }
}

/// A value with its unit.
pub fn with_unit(name: &str, v: Value) -> String {
    let unit = quantity(name).0;
    let (text, sign) = (value_words(v, unit), unit.sign());
    if sign.is_empty() {
        text
    } else {
        format!("{text} {sign}")
    }
}

fn velocity_words(c: VelocityCause) -> &'static str {
    match c {
        VelocityCause::Engine => "the engine",
        VelocityCause::SideGrip => "the grip",
        VelocityCause::Braking => "slowing",
        VelocityCause::Drag => "the drag",
        VelocityCause::Gravity => "gravity",
        VelocityCause::SlideEnergy => "after a slide",
        VelocityCause::RoofFloor => "the roof on the ground",
        VelocityCause::LiftedOut => "lifted out of the ground",
        VelocityCause::WorldEdge => "the edge of the world",
        VelocityCause::AirBrake => "the brake in the air",
        VelocityCause::AirDrag => "no accelerator in the air",
        VelocityCause::LoopHold => "held in the loop",
        VelocityCause::WallStop => "stopped by what it hit",
        VelocityCause::WallBounce => "the bounce",
        VelocityCause::DesertHop => "the Desert car's hop",
        VelocityCause::WallDamping => "lost in the crash",
        VelocityCause::Suspension => "the springs",
        VelocityCause::LoopLimit => "the limit in a loop",
    }
}

fn spin_words(c: SpinCause) -> &'static str {
    match c {
        SpinCause::Steering => "steering",
        SpinCause::RoofFloor => "the roof on the ground",
        SpinCause::AirTurn => "the driver, in the air",
        SpinCause::WallBounce => "the hit",
        SpinCause::Suspension => "springs and friction",
        SpinCause::Limit => "the limit",
    }
}

pub fn text_of(e: &Equation) -> Text {
    let name = e.rule.result_name();
    let mut title = capital(quantity(name).1);
    // Several rules change the velocity or the turning.
    match e.cause {
        Some(Cause::Velocity(c)) => title = format!("{title}: {}", velocity_words(c)),
        Some(Cause::Spin(c)) => title = format!("{title}: {}", spin_words(c)),
        None => {}
    }
    if let Some(p) = e.part {
        title = format!("{title}, {}", part_words(p));
    }
    let (mut formula, mut numbers) = (String::new(), String::new());
    let mut rest = e.formula();
    while let Some((before, after)) = rest.split_once('{') {
        formula.push_str(before);
        numbers.push_str(before);
        let (name, after) = after.split_once('}').unwrap_or((after, ""));
        rest = after;
        let (unit, label) = quantity(name);
        let all: Vec<Value> = e
            .inputs
            .iter()
            .filter(|i| i.name == name)
            .map(|i| i.value)
            .collect();
        formula.push('[');
        formula.push_str(label);
        if all.len() > 1 {
            formula.push_str(&format!(", {} of them", all.len()));
        }
        formula.push(']');
        let adds_up = matches!(all.first(), Some(Value::Vector(_)));
        let words: Vec<String> = all.iter().map(|v| value_words(*v, unit)).collect();
        numbers.push_str(&words.join(if adds_up { " + " } else { ", " }));
    }
    formula.push_str(rest);
    numbers.push_str(rest);
    Text {
        title,
        formula,
        numbers,
        result: with_unit(name, e.result),
    }
}
