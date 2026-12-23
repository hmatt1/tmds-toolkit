//! Looking into a step (`docs/formats/physics.md` 11): the state after every stage, and every value with what it was made from.
//!
//! A [`Trace`] is a type parameter of [`crate::step`], and every method does nothing by default, so `&mut ()` costs nothing. It
//! gets references and cannot change the drive.

use tmds_core::cars::SurfaceNumbers;

use crate::math::{Frame, Vec3};
use crate::rays::{Hit, Ray};
use crate::state::{CarState, State};
use tmds_core::ghosts::CarSample;

/// The stages of one update, by the names in the game's code (physics.md 3 and 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Stage {
    RestartKeys,
    StepRecording,
    UpdateSurface,
    UpdateSteeringAndThrottle,
    ApplyDriveForce,
    ApplyFrictionAndGravity,
    SteerAndMove,
    ApplyAirControl,
    UpdateContacts,
    ClampCompression,
    ApplySuspension,
    FixRow,
    UpdateWheels,
    PlayerUpdate,
    RaceTrackUpdate,
    TriggerListUpdate,
    RaceHudUpdate,
    UpdateCountdown,
    Finish,
}

impl Stage {
    pub const ALL: [Stage; 19] = [
        Stage::RestartKeys,
        Stage::StepRecording,
        Stage::UpdateSurface,
        Stage::UpdateSteeringAndThrottle,
        Stage::ApplyDriveForce,
        Stage::ApplyFrictionAndGravity,
        Stage::SteerAndMove,
        Stage::ApplyAirControl,
        Stage::UpdateContacts,
        Stage::ClampCompression,
        Stage::ApplySuspension,
        Stage::FixRow,
        Stage::UpdateWheels,
        Stage::PlayerUpdate,
        Stage::RaceTrackUpdate,
        Stage::TriggerListUpdate,
        Stage::RaceHudUpdate,
        Stage::UpdateCountdown,
        Stage::Finish,
    ];

    /// The function of the game's code.
    pub fn game_name(self) -> &'static str {
        match self {
            Stage::RestartKeys => "updateRace",
            Stage::StepRecording => "stepRecording",
            Stage::UpdateSurface => "updateSurface",
            Stage::UpdateSteeringAndThrottle => "updateSteeringAndThrottle",
            Stage::ApplyDriveForce => "applyDriveForce",
            Stage::ApplyFrictionAndGravity => "applyFrictionAndGravity",
            Stage::SteerAndMove => "steerAndMove",
            Stage::ApplyAirControl => "applyAirControl",
            Stage::UpdateContacts => "updateContacts",
            Stage::ClampCompression => "clampCompression",
            Stage::ApplySuspension => "applySuspension",
            Stage::FixRow => "fixRow",
            Stage::UpdateWheels => "updateWheels",
            Stage::PlayerUpdate => "LocalPlayer::update",
            Stage::RaceTrackUpdate => "raceTrackUpdate",
            Stage::TriggerListUpdate => "triggerListUpdate",
            Stage::RaceHudUpdate => "raceHudUpdate",
            Stage::UpdateCountdown => "updateCountdown",
            Stage::Finish => "setFinishTime",
        }
    }

    /// What the stage is for, in one sentence.
    pub fn purpose(self) -> &'static str {
        match self {
            Stage::RestartKeys => "Puts the car back when respawn or restart was pressed.",
            Stage::StepRecording => "Writes down where the car was before this step.",
            Stage::UpdateSurface => {
                "Finds out what the wheels stand on and which special surface is at work."
            }
            Stage::UpdateSteeringAndThrottle => {
                "Turns the front wheels towards the wanted direction and lets the engine and gearbox work out their pull."
            }
            Stage::ApplyDriveForce => {
                "Pushes the car forward along the ground, and loosens the grip when braking in a turn."
            }
            Stage::ApplyFrictionAndGravity => {
                "Stops sideways sliding as far as the grip allows, brakes, and pulls the car down."
            }
            Stage::SteerAndMove => "Turns the car, moves it, and keeps it inside the world.",
            Stage::ApplyAirControl => "Lets the driver turn and slow the car in a long jump.",
            Stage::UpdateContacts => {
                "Feels for the ground under each wheel and for walls at the four corners, and bounces the car off."
            }
            Stage::ClampCompression => "Keeps the springs within their travel.",
            Stage::ApplySuspension => {
                "Lets the springs carry and level the car, and damps its turning."
            }
            Stage::FixRow => {
                "Repairs one of the three directions of the car, which wear out by rounding."
            }
            Stage::UpdateWheels => "Notes the surfaces under the wheels for the next step.",
            Stage::PlayerUpdate => {
                "Hands the buttons to the car for the next step, and shows the car at its new place."
            }
            Stage::RaceTrackUpdate => "Decides which pieces can be touched in the next step.",
            Stage::TriggerListUpdate => "Checks the checkpoints and the finish line.",
            Stage::RaceHudUpdate => "Lets the race clock tick.",
            Stage::UpdateCountdown => "Starts the race when the countdown reaches zero.",
            Stage::Finish => "Notes the finish time and lets the car roll out.",
        }
    }
}

/// What changed the velocity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum VelocityCause {
    Engine,
    SideGrip,
    Braking,
    Drag,
    Gravity,
    SlideEnergy,
    /// A car on its roof is stopped by the floor.
    RoofFloor,
    /// A car under the ground is lifted out of it.
    LiftedOut,
    WorldEdge,
    AirBrake,
    AirDrag,
    LoopHold,
    /// The part of the velocity into a wall is taken away.
    WallStop,
    WallBounce,
    /// Only the Desert car: a hop when a corner touches ground.
    DesertHop,
    WallDamping,
    Suspension,
    /// The highest speed in a loop.
    LoopLimit,
}

/// What changed the spin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SpinCause {
    Steering,
    RoofFloor,
    AirTurn,
    WallBounce,
    /// Springs, turning friction and the falling nose together; [`Detail::Suspension`] has the parts.
    Suspension,
    Limit,
}

/// A value the step worked out, with what it was made from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Detail<'a> {
    /// C1. `counted`: the surface most wheels stand on, -1 for none.
    Surface {
        counted: i32,
        numbers: &'a SurfaceNumbers,
        on_boost: bool,
        on_trap: bool,
        on_loop: bool,
        on_half_loop: bool,
        pull_factor: i32,
    },
    /// C2: the speeds along and across the car.
    CarSpeeds { forward: i32, side: i32 },
    /// C2: the engine and the gearbox.
    Engine(EngineReport),
    /// The velocity changed by `change`.
    Velocity { cause: VelocityCause, change: Vec3 },
    /// The spin changed by `change`.
    Spin { cause: SpinCause, change: Vec3 },
    /// C4: the grip that is there to stop a side speed, and the friction along the car, both as the most speed they take away in
    /// this step.
    Friction {
        side_speed: i32,
        side_limit: i32,
        forward_speed: i32,
        forward_limit: i32,
    },
    /// C5: how strongly the steering turns the car.
    Turning {
        speed_fraction: i32,
        strength: i32,
        turn: i32,
    },
    /// C5: the move of this step. `still`: the car does not move at all.
    Move {
        velocity_with_push: Vec3,
        turn_angle: i32,
        still: bool,
    },
    /// C7: a ray and something it hit. `used`: the car takes only this one of the ray's hits.
    Hit { ray: Ray, hit: Hit, used: bool },
    /// C7: a ray was sent.
    Ray(Ray),
    /// C7: a corner of the body hit something.
    Corner(CornerReport),
    /// C9.
    Suspension(SuspensionReport),
    /// W5: the car's movement as shown, and its speed on the display.
    Shown { velocity: Vec3, speed: i32 },
    /// W1: the car was put back, to the start or to a checkpoint.
    PutBack { to_start: bool },
    /// W7: a checkpoint, at this race time.
    Checkpoint { piece: u8, time: i32 },
    /// W7: a lap ended that was not the last.
    Lap { left: i32, time: i32 },
    /// W9: the pedals work from now on.
    Started,
    /// W10: the finish time in full.
    Finished { time: i32 },
}

/// C2: one step of the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EngineReport {
    pub drive: i32,
    pub gear_before: i32,
    /// The gear the pull was worked out in.
    pub gear: i32,
    pub gear_after: i32,
    /// How far the accelerator counts.
    pub gas: i32,
    pub brake: i32,
    /// Speed per 1024 revolutions a minute.
    pub ratio: i32,
    pub rpm: i32,
    pub torque: i32,
    /// The acceleration, before the pull factor.
    pub pull: i32,
    /// The slowing without gas.
    pub coasting: i32,
}

/// C7: one corner's part of a crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CornerReport {
    pub corner: u8,
    pub hit: Hit,
    /// From the middle of the car to the corner.
    pub lever: Vec3,
    pub corner_velocity: Vec3,
    /// How fast it goes into the wall (0 or less).
    pub approach: i32,
    /// The strength of the bounce.
    pub strength: i32,
    /// The change of velocity the bounce asks for.
    pub bounce: Vec3,
    /// The spin it asks for, only after more than 8 steps in the air.
    pub spin: Vec3,
    /// What is added to the car's push.
    pub push: Vec3,
}

/// C9: forces (as accelerations) and torques (as changes of spin per second), by their causes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SuspensionReport {
    pub spring_force: [Vec3; 4],
    pub spring_torque: [Vec3; 4],
    /// Against going up and down.
    pub damping_force: Vec3,
    /// Against turning.
    pub friction_torque: Vec3,
    pub nose_torque: Vec3,
    pub force: Vec3,
    pub torque: Vec3,
}

/// Watches a step. Every method does nothing unless it is written.
pub trait Trace {
    /// Whether [`Trace::detail`] is wanted. Without it the step does not even work out what only a trace would see, such as
    /// the hits a ray has beyond the first.
    const DETAILS: bool = false;

    /// After each stage of the car's own step. `before`: the body before this step.
    #[inline(always)]
    fn car_stage(&mut self, _stage: Stage, _car: &CarState, _before: &Frame) {}

    /// After each other stage.
    #[inline(always)]
    fn stage(&mut self, _stage: Stage, _state: &State) {}

    /// The car's next steps are number `step` (0 to 15) of the 16 in which it settles after a reset, or, with `None`, the one step of
    /// the update again. So [`Trace::car_stage`] and [`Trace::detail`] can be told apart.
    #[inline(always)]
    fn settling(&mut self, _step: Option<u8>) {}

    /// The record a ghost gets in this update. See [`tmds_core::ghosts::RecordWriter`].
    #[inline(always)]
    fn record(&mut self, _sample: &CarSample) {}

    /// A recording begins anew, after a restart.
    #[inline(always)]
    fn record_begins(&mut self) {}

    #[inline(always)]
    fn detail(&mut self, _detail: &Detail<'_>) {}
}

/// Watches nothing.
impl Trace for () {}

/// Two traces at once.
impl<A: Trace, B: Trace> Trace for (A, B) {
    const DETAILS: bool = A::DETAILS || B::DETAILS;
    #[inline(always)]
    fn car_stage(&mut self, stage: Stage, car: &CarState, before: &Frame) {
        self.0.car_stage(stage, car, before);
        self.1.car_stage(stage, car, before);
    }
    #[inline(always)]
    fn stage(&mut self, stage: Stage, state: &State) {
        self.0.stage(stage, state);
        self.1.stage(stage, state);
    }
    #[inline(always)]
    fn settling(&mut self, step: Option<u8>) {
        self.0.settling(step);
        self.1.settling(step);
    }
    #[inline(always)]
    fn record(&mut self, sample: &CarSample) {
        self.0.record(sample);
        self.1.record(sample);
    }
    #[inline(always)]
    fn record_begins(&mut self) {
        self.0.record_begins();
        self.1.record_begins();
    }
    #[inline(always)]
    fn detail(&mut self, detail: &Detail<'_>) {
        self.0.detail(detail);
        self.1.detail(detail);
    }
}

/// A trace behind a reference.
impl<T: Trace> Trace for &mut T {
    const DETAILS: bool = T::DETAILS;
    #[inline(always)]
    fn car_stage(&mut self, stage: Stage, car: &CarState, before: &Frame) {
        (**self).car_stage(stage, car, before);
    }
    #[inline(always)]
    fn stage(&mut self, stage: Stage, state: &State) {
        (**self).stage(stage, state);
    }
    #[inline(always)]
    fn settling(&mut self, step: Option<u8>) {
        (**self).settling(step);
    }
    #[inline(always)]
    fn record(&mut self, sample: &CarSample) {
        (**self).record(sample);
    }
    #[inline(always)]
    fn record_begins(&mut self) {
        (**self).record_begins();
    }
    #[inline(always)]
    fn detail(&mut self, detail: &Detail<'_>) {
        (**self).detail(detail);
    }
}
