//! One step in full, to explain it: the car after every stage, every value with what it was made from, and each rule as an equation that can be
//! worked out again. For the physics lab (`docs/studio/physics-lab.md`).
//!
//! A record is made **beside** a drive: [`StepRecord::of`] runs one update once more, on a copy of the state before it, and watches it with a
//! [`Trace`]. The drive itself neither knows nor pays for it, and the record ends in the same state to the last bit.
//!
//! ```no_run
//! # fn demo(world: &tmds_sim::World, before: &tmds_sim::State) -> Result<(), tmds_sim::Stop> {
//! use tmds_sim::{Buttons, record::StepRecord};
//! let record = StepRecord::of(world, before, Buttons::ACCELERATE)?;
//! for e in record.equations(world) {
//!     assert_eq!(e.recompute(), e.result);
//!     println!("{} = {}", e.rule.result_name(), e.formula());
//! }
//! # Ok(()) }
//! ```

mod build;
mod rules;

pub use rules::{Rule, Unit, quantity};

use crate::math::{Frame, Vec3};
use crate::rays::{Hit, Ray};
use crate::state::RaceState;
use crate::trace::{
    CornerReport, Detail, EngineReport, SpinCause, Stage, SuspensionReport, Trace, VelocityCause,
};
use crate::{Buttons, CarState, Events, NearPieces, State, Stop, World, step};

/// The parts of a step that a person can stop at. Each is one or a few of the game's own stages ([`Phase::last_stage`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Phase {
    /// What the driver does: the pedals and the steering that act in this step.
    Input,
    /// What the wheels stand on.
    Surface,
    /// Steering, engine and gears.
    Engine,
    /// The engine pushes the car.
    Push,
    /// Grip, brakes and gravity.
    Grip,
    /// The car turns and moves.
    Move,
    /// Control in a long jump.
    Air,
    /// The wheels feel for the road, and the corners for walls.
    Contacts,
    /// The springs, and what turns the car besides steering.
    Springs,
    /// Everything added up, the display and the clock.
    Result,
}

impl Phase {
    pub const ALL: [Phase; 10] = [
        Phase::Input,
        Phase::Surface,
        Phase::Engine,
        Phase::Push,
        Phase::Grip,
        Phase::Move,
        Phase::Air,
        Phase::Contacts,
        Phase::Springs,
        Phase::Result,
    ];

    /// For commands.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Input => "input",
            Phase::Surface => "surface",
            Phase::Engine => "engine",
            Phase::Push => "push",
            Phase::Grip => "grip",
            Phase::Move => "move",
            Phase::Air => "air",
            Phase::Contacts => "contacts",
            Phase::Springs => "springs",
            Phase::Result => "result",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    /// The game's stage that ends it.
    pub fn last_stage(self) -> Stage {
        match self {
            Phase::Input => Stage::RestartKeys,
            Phase::Surface => Stage::UpdateSurface,
            Phase::Engine => Stage::UpdateSteeringAndThrottle,
            Phase::Push => Stage::ApplyDriveForce,
            Phase::Grip => Stage::ApplyFrictionAndGravity,
            Phase::Move => Stage::SteerAndMove,
            Phase::Air => Stage::ApplyAirControl,
            Phase::Contacts => Stage::ClampCompression,
            Phase::Springs => Stage::ApplySuspension,
            Phase::Result => Stage::Finish,
        }
    }

    fn of(stage: Stage) -> Phase {
        match stage {
            Stage::RestartKeys | Stage::StepRecording => Phase::Input,
            Stage::UpdateSurface => Phase::Surface,
            Stage::UpdateSteeringAndThrottle => Phase::Engine,
            Stage::ApplyDriveForce => Phase::Push,
            Stage::ApplyFrictionAndGravity => Phase::Grip,
            Stage::SteerAndMove => Phase::Move,
            Stage::ApplyAirControl => Phase::Air,
            Stage::UpdateContacts | Stage::ClampCompression => Phase::Contacts,
            Stage::ApplySuspension => Phase::Springs,
            _ => Phase::Result,
        }
    }
}

/// A number of a step. All of them are whole numbers, as in the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    /// In 4096ths.
    Number(i32),
    /// x, y (up) and z, in 4096ths.
    Vector(Vec3),
    /// Counts and numbers of things.
    Count(i32),
    Flag(bool),
}

/// Which wheel, corner or other ray an equation is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// Front left, front right, rear left, rear right.
    Wheel(u8),
    /// In the same order.
    Corner(u8),
    /// The ray out of the roof of a car that is upside down.
    Roof,
    /// The ray down from the middle of a car in a loop.
    Loop,
}

/// Where an input is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The car or the race, as the step found it.
    Before,
    /// The result of another equation: its place in the list.
    Equation(usize),
    /// The car as the equations so far have left it. For the velocity and the turning: all changes so far added up. For the rest: what needs no
    /// equation, because nothing happened to it.
    SoFar,
    /// A number of this car, by its key in the game's `config/vehicles`.
    Car(&'static str),
    /// A number of this car on the surface that counts, by its key.
    Surface(&'static str),
    /// The shape of the track.
    Track,
    /// How the game sends the ray: straight down from the car, or from under the roof to the corner.
    Ray,
    /// The same everywhere in the game.
    Constant,
    /// A button that is held in this step.
    Button,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    /// See [`quantity`] for its unit and what people call it.
    pub name: &'static str,
    pub part: Option<Part>,
    pub value: Value,
    pub from: Source,
}

/// One rule of the game at work, with this step's numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Equation {
    pub rule: Rule,
    /// The wheel or corner, for a rule that works for each of them.
    pub part: Option<Part>,
    pub inputs: Vec<Input>,
    /// The number the simulation had, not [`Equation::recompute`]'s.
    pub result: Value,
    /// What changed the velocity or the turning, if that is what the equation is about.
    pub cause: Option<Cause>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cause {
    Velocity(VelocityCause),
    Spin(SpinCause),
}

/// The surface that counts, and what is special about the ones the wheels stand on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SurfaceReport {
    /// The surface most wheels stand on, -1 for none.
    pub counted: i32,
    pub on_boost: bool,
    pub on_trap: bool,
    pub on_loop: bool,
    pub on_half_loop: bool,
}

/// Grip and brakes, each as the most speed taken away in this step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrictionReport {
    pub side_speed: i32,
    pub side_limit: i32,
    pub forward_speed: i32,
    pub forward_limit: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurningReport {
    pub speed_fraction: i32,
    pub strength: i32,
    pub turn: i32,
}

/// A ray, and what the car took it to hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Felt {
    pub ray: Ray,
    pub hit: Option<Hit>,
}

/// See the module's text.
#[derive(Debug, Clone)]
pub struct StepRecord {
    pub buttons: Buttons,
    /// Before the update.
    pub before: State,
    /// The state the car's own step begins with: another one than before when X or Y put the car back.
    pub start: State,
    pub after: State,
    pub events: Events,
    /// Which pieces could be hit in this step, and in which order the rays were tested.
    pub near: NearPieces,
    pub surface: SurfaceReport,
    /// Along the car and across it, as the step found them.
    pub forward_speed: i32,
    pub side_speed: i32,
    pub engine: EngineReport,
    /// `None` in the air.
    pub friction: Option<FrictionReport>,
    pub turning: Option<TurningReport>,
    /// The movement, with a wall's push in it.
    pub moving: Vec3,
    pub turn_angle: i32,
    /// The car does not move at all.
    pub still: bool,
    /// Everything that changed the velocity, in order, and the part of the step it happened in.
    pub velocity_changes: Vec<(Phase, VelocityCause, Vec3)>,
    pub spin_changes: Vec<(Phase, SpinCause, Vec3)>,
    pub rays: Vec<Felt>,
    pub corners: Vec<CornerReport>,
    pub suspension: SuspensionReport,
    /// The speed on the display.
    pub shown_speed: i32,
    /// The car at the end of each part.
    cars: [CarState; 10],
    race_before_clock: RaceState,
    race_after_clock: RaceState,
}

impl StepRecord {
    /// Runs the update from `before` with these buttons once more, and writes down everything. `before` stays as it is.
    pub fn of(world: &World, before: &State, buttons: Buttons) -> Result<Self, Stop> {
        let mut watch = Watch {
            record: StepRecord {
                buttons,
                before: *before,
                start: *before,
                after: *before,
                events: Events::default(),
                near: before.near,
                surface: SurfaceReport::default(),
                forward_speed: 0,
                side_speed: 0,
                engine: EngineReport::default(),
                friction: None,
                turning: None,
                moving: [0; 3],
                turn_angle: 0,
                still: false,
                velocity_changes: Vec::new(),
                spin_changes: Vec::new(),
                rays: Vec::new(),
                corners: Vec::new(),
                suspension: SuspensionReport::default(),
                shown_speed: 0,
                cars: [before.car; 10],
                race_before_clock: before.race,
                race_after_clock: before.race,
            },
            now: Phase::Input,
            settles: false,
        };
        let mut after = *before;
        let events = step(world, &mut after, buttons, &mut watch)?;
        let mut record = watch.record;
        record.after = after;
        record.events = events;
        record.cars[Phase::Result as usize] = after.car;
        Ok(record)
    }

    /// The car at the end of a part of the step.
    pub fn car_after(&self, phase: Phase) -> &CarState {
        &self.cars[phase as usize]
    }

    /// The car's own step begins with it.
    pub fn car_before(&self) -> &CarState {
        &self.start.car
    }

    /// The step's equations, in the order the game works them out. An input that comes from another equation comes from one before it.
    pub fn equations(&self, world: &World) -> Vec<Equation> {
        build::equations(self, world).0
    }

    /// The parts of the car whose value the equations do not lead to, and after which part of the step. Always empty, unless this module is wrong
    /// somewhere: the tests ask for it in every step of every drive.
    pub fn unexplained(&self, world: &World) -> Vec<(Phase, &'static str)> {
        build::equations(self, world).1
    }
}

/// Watches one update.
struct Watch {
    record: StepRecord,
    /// The part of the step that is being worked out.
    now: Phase,
    /// The car settles after a reset: not part of what is explained.
    settles: bool,
}

impl Trace for Watch {
    const DETAILS: bool = true;

    fn car_stage(&mut self, stage: Stage, car: &CarState, _before: &Frame) {
        if self.settles {
            return;
        }
        let phase = Phase::of(stage);
        self.record.cars[phase as usize] = *car;
        self.now = match stage {
            Stage::UpdateContacts => Phase::Contacts,
            _ => Phase::ALL[(phase as usize + 1).min(9)],
        };
    }

    fn stage(&mut self, stage: Stage, state: &State) {
        match stage {
            Stage::RestartKeys => {
                self.record.start = *state;
                self.record.near = state.near;
                self.record.cars[Phase::Input as usize] = state.car;
                self.now = Phase::Surface;
            }
            Stage::TriggerListUpdate => self.record.race_before_clock = state.race,
            Stage::RaceHudUpdate => self.record.race_after_clock = state.race,
            _ => {}
        }
    }

    fn settling(&mut self, step: Option<u8>) {
        self.settles = step.is_some();
    }

    fn detail(&mut self, detail: &Detail<'_>) {
        if self.settles {
            return;
        }
        let r = &mut self.record;
        match *detail {
            Detail::Surface {
                counted,
                on_boost,
                on_trap,
                on_loop,
                on_half_loop,
                ..
            } => {
                r.surface = SurfaceReport {
                    counted,
                    on_boost,
                    on_trap,
                    on_loop,
                    on_half_loop,
                }
            }
            Detail::CarSpeeds { forward, side } => {
                (r.forward_speed, r.side_speed) = (forward, side)
            }
            Detail::Engine(e) => r.engine = e,
            Detail::Velocity { cause, change } => {
                r.velocity_changes.push((self.now, cause, change));
            }
            Detail::Spin { cause, change } => r.spin_changes.push((self.now, cause, change)),
            Detail::Friction {
                side_speed,
                side_limit,
                forward_speed,
                forward_limit,
            } => {
                r.friction = Some(FrictionReport {
                    side_speed,
                    side_limit,
                    forward_speed,
                    forward_limit,
                })
            }
            Detail::Turning {
                speed_fraction,
                strength,
                turn,
            } => {
                r.turning = Some(TurningReport {
                    speed_fraction,
                    strength,
                    turn,
                })
            }
            Detail::Move {
                velocity_with_push,
                turn_angle,
                still,
            } => (r.moving, r.turn_angle, r.still) = (velocity_with_push, turn_angle, still),
            Detail::Ray(ray) => r.rays.push(Felt { ray, hit: None }),
            Detail::Hit { ray, hit, used } => {
                if used && let Some(f) = r.rays.iter_mut().find(|f| f.ray.kind == ray.kind) {
                    f.hit = Some(hit);
                }
            }
            Detail::Corner(c) => r.corners.push(c),
            Detail::Suspension(s) => r.suspension = s,
            Detail::Shown { speed, .. } => r.shown_speed = speed,
            // Read from the events.
            Detail::PutBack { .. }
            | Detail::Checkpoint { .. }
            | Detail::Lap { .. }
            | Detail::Started
            | Detail::Finished { .. } => {}
        }
    }
}
