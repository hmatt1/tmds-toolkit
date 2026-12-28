//! What happened in a step, in sentences. Each is made from the numbers of the step, and none says more than the game reckons: one grip for the
//! whole car, accelerations and no forces of a weight, nothing about a single tyre.

use std::cmp::Ordering;

use serde::Serialize;
use tmds_core::hzc::SurfaceType;
use tmds_sim::math::{STEP_TIME, add, length, to_f64};
use tmds_sim::record::{Cause, Equation, Part, Phase, StepRecord, Unit, Value, quantity};
use tmds_sim::trace::{SpinCause, VelocityCause};
use tmds_sim::{Buttons, PutBack};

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
            Self::Slide => "Given back by the slide",
            Self::Air => "Slowing in the air",
            Self::Loop => "Loop",
            Self::Edge => "Floor or edge",
        }
    }

    /// The same where there is room for a word more.
    pub fn legend(self) -> &'static str {
        match self {
            Self::Slowing => "Slowing (brakes, turned wheels)",
            _ => self.label(),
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
    if e.has_ended {
        all.push(
            "The recording has ended. The picture shows its last place, and nothing is known of what came after."
                .into(),
        );
    }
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
        all.push("The car is in a loop: the game turns gravity towards the track, and the car is held to it.".into());
    }
    if slides(r) {
        all.push("The car slides sideways: it needs more grip than there is.".into());
        all.extend(lost_grip_words(r));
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
        format!(
            "The car hits something with its {which}, which goes straight into it at {hard:.0} km/h."
        )
    } else {
        format!(
            "The car hits something with {} of its corners, hardest with its {which}: it goes straight into it at {hard:.0} km/h.",
            r.corners.len()
        )
    });
    let before = length(r.car_after(Phase::Air).velocity);
    let after = length(r.car_after(Phase::Contacts).velocity);
    let (before, after) = (kmh(before), kmh(after));
    if (before - after).abs() >= 1.0 {
        let what = if after < before {
            "slows the car"
        } else {
            "makes the car faster"
        };
        // The car moves before its corners feel for walls, and the display goes by how far it moved.
        let shown = tmds_sim::math::kmh(r.shown_speed);
        let display = if (f64::from(shown) - after).abs() >= 2.0 {
            format!(" The display shows how far it came in this step: {shown}.")
        } else {
            String::new()
        };
        let whole = lost_in_the_crash(r);
        // Beside a wall that stops the car it is nothing.
        let whole = if whole >= 5.0 && before.round() - after.round() >= whole.round() {
            format!(
                " About {whole:.0} of that is the 6.5 % that the game takes whenever the body hits something."
            )
        } else {
            String::new()
        };
        all.push(format!(
            "The hit {what} from {before:.0} to {after:.0} km/h.{whole}{display}"
        ));
    }
}

/// How much slower the 6.5 % make the car that has hit something, km/h. In the Desert its speed up and down stays.
fn lost_in_the_crash(r: &StepRecord) -> f64 {
    let mut velocity = r.car_before().velocity;
    let mut lost = 0.0;
    for (_, cause, change) in &r.velocity_changes {
        let next = add(velocity, *change);
        if *cause == VelocityCause::WallDamping {
            lost += kmh(length(velocity)) - kmh(length(next));
        }
        velocity = next;
    }
    lost
}

/// What braking in a turn costs of the grip now, if it is worth a word.
fn lost_grip_words(r: &StepRecord) -> Option<String> {
    let (was, is) = (r.car_before().lost_grip, r.car_after(Phase::Push).lost_grip);
    let percent = (to_f64(is) * 100.0).round();
    // A car that hardly moves has all grip there is.
    if percent < 1.0 || r.car_before().speed < SLOW {
        return None;
    }
    Some(match is.cmp(&was) {
        Ordering::Greater => {
            format!("Braking in the turn costs {percent} % of the grip, and more with every step.")
        }
        Ordering::Equal => format!("Braking in the turn costs {percent} % of the grip."),
        Ordering::Less => format!(
            "Braking in the turn before still costs {percent} % of the grip; it is coming back."
        ),
    })
}

/// Below 2 m/s the game lets nothing slide.
const SLOW: i32 = 0x2000;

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
    all.push(engine_words(r));
    all.extend(wheels_turn_words(r));
    if !r.still {
        all.push(gain_words(gain(r)));
    }
    all
}

/// What engine and brakes do to a car with a wheel on the ground.
fn engine_words(r: &StepRecord) -> String {
    let (car, e) = (r.car_before(), r.engine);
    let factor = r.car_after(Phase::Engine).pull_factor;
    // Not by the pull's own sign: backwards a pull is below 0, too.
    let strength = i64::from(factor) * i64::from(e.pull.wrapping_abs());
    let brakes = strength > 0 && e.torque < 0;
    let gear = match e.gear {
        -1 => "reverse gear".into(),
        n => format!("gear {n}"),
    };
    if r.still {
        "The car stands.".into()
    } else if e.brake > 0 && r.forward_speed.abs() > 0x1000 {
        "The brakes slow the car.".into()
    } else if e.brake > 0 && e.gas == 0 {
        "The brakes hold the car.".into()
    } else if brakes {
        format!("The engine turns too fast for {gear}, and slows the car.")
    } else if strength > 0 {
        format!("The engine pulls in {gear}.")
    } else if r.surface.on_trap && e.gas > 0 && factor == 0 {
        "The speed trap has taken all of the engine's pull.".into()
    } else if e.gas > 0 {
        "The engine does not pull now.".into()
    } else if e.drive > 0 && car.shift_pause > 0 {
        "The gearbox has just changed up, so the engine does not pull for a moment.".into()
    } else if r.surface.on_trap && car.accelerator > 0 {
        "The speed trap keeps the gas as it was when the car came onto it, and there was none."
            .into()
    } else if car.accelerator > 0 && car.brake > 0 {
        "Both pedals are held: the engine does not pull, and slows the car a little.".into()
    } else {
        "The car rolls without gas, and the engine slows it a little.".into()
    }
}

fn side(steering: i32) -> &'static str {
    if steering > 0 { "left" } else { "right" }
}

/// Which way the front wheels point, turn the car, and are on their way.
fn wheels_turn_words(r: &StepRecord) -> Option<String> {
    let turn = r.turning.map_or(0, |t| t.turn);
    if turn.abs() <= 4 {
        return None;
    }
    let (is, wanted) = (
        r.car_after(Phase::Engine).steering,
        r.car_before().wanted_steering,
    );
    let points = side(is);
    let turns = side(turn);
    let goes = match wanted.signum() {
        s if s == is.signum() => None,
        0 => Some("their way back to straight ahead"),
        1 => Some("their way to the left"),
        _ => Some("their way to the right"),
    };
    // Backwards the front wheels turn the car the other way.
    let backwards = points != turns;
    Some(match goes {
        Some(goes) if backwards => format!(
            "The front wheels still point {points}, which backwards turns the car to the {turns}; they are on {goes}."
        ),
        Some(goes) => format!(
            "The front wheels still point {points} and turn it that way; they are on {goes}."
        ),
        None if backwards => format!(
            "The front wheels point {points}, which backwards turns the car to the {turns}."
        ),
        None if slides(r) => format!("The front wheels turn it to the {turns}."),
        None => format!("The front wheels turn it to the {turns}, and the grip is enough for it."),
    })
}

/// An acceleration, as people feel it: so much faster or slower in a second.
fn in_a_second(acceleration: f64) -> String {
    format!("{:.0} km/h", (acceleration * 3.6).abs())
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
        Phase::Input => input_line(r),
        Phase::Surface => {
            let on = car.wheels.iter().filter(|w| w.touches).count();
            if on == 0 {
                return "No wheel touches the ground.".into();
            }
            let touch = if on == 1 { "touches" } else { "touch" };
            let counted = r.surface.counted;
            let name = surface_name(counted);
            // Things that lie on the road, and what a road is made of.
            let is_thing = matches!(
                name,
                "rumble strip" | "speed boost" | "speed trap" | "loop" | "half loop"
            );
            let surface = if is_thing {
                format!("a {name}")
            } else {
                name.into()
            };
            let text = format!(
                "{} {touch} the ground. Grip, drag and steering are those of {surface}",
                wheels(on)
            );
            let is_felt = car.wheels.iter().any(|w| w.touches && w.surface == counted);
            // The game has 0, tarmac, for a wheel whose ray meets nothing.
            text + if is_felt || counted != 0 {
                "."
            } else {
                ", which the game takes for wheels with nothing below them."
            }
        }
        Phase::Engine => {
            let e = r.engine;
            let gear = match e.gear {
                -1 => "Reverse".into(),
                n => format!("Gear {n}"),
            };
            let shift = match e.gear_after.cmp(&e.gear) {
                Ordering::Greater => ", and it changes up",
                Ordering::Less => ", and it changes down",
                Ordering::Equal => "",
            };
            let much = in_a_second(to_f64(e.pull));
            let pull = if e.pull == 0 {
                "no pull now".into()
            } else if e.torque < 0 {
                format!("too fast, so it brakes, by {much} in a second")
            } else {
                format!("strong enough for {much} more in a second")
            };
            format!(
                "{gear}, {:.0} revolutions a minute: {pull}{shift}.",
                to_f64(e.rpm)
            )
        }
        Phase::Push => {
            if car.wheels.iter().all(|w| !w.touches) {
                return "No wheel touches the ground, so the engine cannot push.".into();
            }
            let pull = pull_of(r, phase, Force::Engine);
            if pull < 0.05 {
                "The engine does not push now.".into()
            } else if r.engine.torque < 0 {
                format!(
                    "The engine holds the car back. Alone that would be {} less in a second.",
                    in_a_second(pull)
                )
            } else {
                let way = if r.engine.gear < 0 {
                    "backwards"
                } else {
                    "along the road"
                };
                format!(
                    "It pushes the car {way}. Alone that would be {} more in a second.",
                    in_a_second(pull)
                )
            }
        }
        Phase::Grip => match r.friction {
            Some(f) => {
                let need = f64::from(f.side_speed.wrapping_abs());
                let part = need / f64::from(f.side_limit.max(1));
                if car.speed < SLOW {
                    "So slow a car does not slide.".into()
                } else if slides(r) {
                    let times = if part >= 9.95 {
                        format!("{part:.0}")
                    } else {
                        // More than 1.0 times, or it would not slide.
                        format!("{:.1}", part.max(1.1))
                    };
                    format!(
                        "To stop all sideways movement at once would take {times} times the grip there is."
                    )
                } else {
                    format!(
                        "{:.0} % of the grip there is stops all sideways movement: enough.",
                        (part * 100.0).ceil().min(100.0)
                    )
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
            let crash = match r.corners.len() {
                0 => "",
                1 => {
                    text.push_str(", and 1 corner hits something");
                    "The crash acts at once. "
                }
                n => {
                    text.push_str(&format!(", and {n} corners hit something"));
                    "The crash acts at once. "
                }
            };
            let springs = if on == 0 || now.resting_on_roof {
                ""
            } else {
                "The springs push where the wheels are now. "
            };
            format!("{text}. {crash}{springs}Engine, grip and surface go by it in the next step.")
        }
        Phase::Springs => {
            let push = pull_of(r, phase, Force::Springs);
            if push < 0.05 {
                "The springs do not carry the car.".into()
            } else {
                let gravity = r
                    .velocity_changes
                    .iter()
                    .find(|c| c.1 == VelocityCause::Gravity);
                let gravity = acceleration(gravity.map_or(1, |c| length(c.2)));
                let times = push / gravity;
                if (0.95..1.05).contains(&times) {
                    "Together the springs push about as hard as gravity pulls.".into()
                } else {
                    format!("Together the springs push {times:.1} times as hard as gravity pulls.")
                }
            }
        }
        Phase::Result => {
            let shown = tmds_sim::math::kmh(r.shown_speed);
            if r.corners.is_empty() {
                format!("{shown} km/h on the display. {}", gain_words(gain(r)))
            } else {
                // The car moves before its corners feel for walls.
                format!(
                    "{shown} km/h on the display: that is how far the car came in this step, before the hit. Now it goes at {:.0} km/h.",
                    kmh(length(r.after.car.velocity))
                )
            }
        }
    }
}

/// Which pedals and which steering act in this step, and which of those that are held in it.
fn input_line(r: &StepRecord) -> String {
    let car = r.car_before();
    let words = |all: [(bool, &'static str); 4]| {
        let all = all.into_iter().filter(|(is, _)| *is).map(|(_, what)| what);
        let all: Vec<&str> = all.collect();
        if all.is_empty() {
            "nothing".to_owned()
        } else {
            all.join(", ")
        }
    };
    let (left, right) = (car.wanted_steering > 0, car.wanted_steering < 0);
    let steering = words([
        (false, ""),
        (false, ""),
        (left, "steering left"),
        (right, "steering right"),
    ]);
    const NEXT: &str =
        "The game reads the pedals and the steering at the end of a step, for the next one.";
    if r.events.put_back.is_some() {
        return format!("The car has just been put back, so nothing acts yet. {NEXT}");
    }
    let race = &r.start.race;
    if !race.started {
        return format!(
            "The countdown is running: the pedals do nothing yet. The front wheels turn: {steering}."
        );
    }
    if race.finish_time != 0 {
        return format!(
            "The race is over: the pedals do nothing any more. The front wheels turn: {steering}."
        );
    }
    if r.car_after(Phase::Move).steps_in_air > 8 {
        let b = |of: Buttons| r.buttons.has(of);
        let held = words([
            (b(Buttons::ACCELERATE), "accelerator"),
            (b(Buttons::BRAKE | Buttons::DOWN), "brake"),
            (b(Buttons::LEFT), "left"),
            (b(Buttons::RIGHT), "right"),
        ]);
        return format!(
            "{}. In a long jump what is held in this very step acts at once.",
            capital(&held)
        );
    }
    let acts = words([
        (car.accelerator > 0, "accelerator"),
        (car.brake > 0, "brake"),
        (left, "steering left"),
        (right, "steering right"),
    ]);
    format!("{}: that acts in this step. {NEXT}", capital(&acts))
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
    /// Why it is this case of the rule, with the numbers that decide it: "because speed (1.2 m/s) is below 2". Empty where a rule has only one, or
    /// the formula says it.
    pub why: String,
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
        VelocityCause::SlideEnergy => "given back by the slide",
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
        // The sum comes before whatever is done with it.
        let after_a_minus = numbers.trim_end().ends_with('−');
        numbers.push_str(&match (all.len(), adds_up) {
            (1, _) if after_a_minus && words[0].starts_with('−') => format!("({})", words[0]),
            (0 | 1, _) => words.concat(),
            (_, true) => format!("({})", words.join(" + ")),
            (_, false) => words.join(", "),
        });
    }
    formula.push_str(rest);
    numbers.push_str(rest);
    Text {
        title,
        formula,
        numbers,
        result: with_unit(name, e.result),
        why: why_words(e),
    }
}

fn why_words(e: &Equation) -> String {
    let mut out = String::new();
    let mut rest = e.why();
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after.split_once('}').unwrap_or((after, ""));
        rest = after;
        // Signs in words: this is a sentence.
        if let Some(before) = before.strip_suffix('−') {
            out.push_str(before);
            out.push_str("minus ");
        } else if let (Some(before), Some(after)) =
            (before.strip_suffix('|'), after.strip_prefix('|'))
        {
            out.push_str(before);
            out.push_str("the size of ");
            rest = after;
        } else {
            out.push_str(before);
        }
        let value = e.inputs.iter().find(|i| i.name == name);
        let value = value.map_or_else(String::new, |i| with_unit(name, i.value));
        out.push_str(&format!("{} ({value})", quantity(name).1));
    }
    out + rest
}
