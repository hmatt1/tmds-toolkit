//! What an agent sees, and the named fields of a car (`docs/studio/training.md` 3 and 4). Runs on graphics cards as well: see
//! [`crate::episode`].

use tmds_sim::State;
use tmds_sim::math::to_f64;

use crate::episode::{Car, speedometer};
use crate::line::{Line, V3, dot, minus, plain};

/// Numbers in an observation.
pub const OBSERVATION: usize = 57;
/// Nothing in it is larger, whatever the car does.
pub const LIMIT: f32 = 5.0;
/// The places ahead on the line.
pub const AHEAD_M: [f32; 10] = [5.0, 10.0, 15.0, 20.0, 30.0, 40.0, 55.0, 70.0, 90.0, 110.0];

fn number(raw: i32) -> f32 {
    to_f64(raw) as f32
}

pub fn observe(line: &Line, car: &Car, out: &mut [f32]) {
    let c = &car.state.car;
    let axes = [c.body.forward, c.body.left, c.body.up].map(plain);
    let place = plain(c.body.position);
    // As seen from the car: forward, left, up.
    let seen = |v: V3| axes.map(|a| dot(a, v));
    let mut at = 0;
    let mut put = |values: &[f32], over: f32| {
        for v in values {
            out[at] = (v / over).clamp(-LIMIT, LIMIT);
            at += 1;
        }
    };
    put(&seen(plain(c.velocity)), 50.0);
    put(&seen(plain(c.spin)), 5.0);
    put(&axes.map(|a| a[1]), 1.0);
    put(&c.wheels.map(|w| f32::from(u8::from(w.touches))), 1.0);
    put(&[c.steps_in_air.clamp(0, 60) as f32], 60.0);
    put(
        &[c.steering, c.slowed_steering, c.lost_grip, c.pull_factor].map(number),
        1.0,
    );
    put(&[c.gear as f32], 5.0);
    put(&[f32::from(u8::from(c.on_trap))], 1.0);
    put(&seen(minus(line.place(car.at_m), place)), 10.0);
    put(&seen(line.direction(car.at_m)), 1.0);
    for ahead in AHEAD_M {
        put(&seen(minus(line.place(car.at_m + ahead), place)), ahead);
    }
    put(&[car.to_next_gate_m(line)], 100.0);
    debug_assert_eq!(at, OBSERVATION);
}

/// What kind of numbers a field has, and how many for each car.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Floats(usize),
    Whole,
    Truth(usize),
}

impl Kind {
    pub fn width(self) -> usize {
        match self {
            Kind::Floats(n) | Kind::Truth(n) => n,
            Kind::Whole => 1,
        }
    }
}

/// A field of a car, by its place in [`FIELDS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Field {
    Position,
    Velocity,
    Forward,
    Up,
    Left,
    Spin,
    Speed,
    Steering,
    RaceTime,
    Gear,
    StepsInAir,
    Checkpoints,
    LapsLeft,
    Respawns,
    WheelsTouch,
    Started,
    Finished,
    Stopped,
    Kmh,
    // Only a car with a task has these.
    Progress,
    Gained,
    LineAt,
    LineDistance,
    NextCheckpoint,
    Step,
    FinishTime,
    EpisodeReward,
    EpisodeDecisions,
    BestTime,
}

/// The first of [`FIELDS`] that only a car with a task has.
pub const TASK_FIELDS_FROM: usize = Field::Progress as usize;

/// All fields in the order of [`Field`], by their names with their units.
pub const FIELDS: [(&str, Field, Kind); 29] = {
    use Field::*;
    use Kind::{Floats, Truth, Whole};
    [
        ("position_m", Position, Floats(3)),
        ("velocity_m_per_s", Velocity, Floats(3)),
        ("forward", Forward, Floats(3)),
        ("up", Up, Floats(3)),
        ("left", Left, Floats(3)),
        ("spin_rad_per_s", Spin, Floats(3)),
        ("speed_m_per_s", Speed, Floats(1)),
        ("steering", Steering, Floats(1)),
        ("race_time_s", RaceTime, Floats(1)),
        ("gear", Gear, Whole),
        ("steps_in_air", StepsInAir, Whole),
        ("checkpoints", Checkpoints, Whole),
        ("laps_left", LapsLeft, Whole),
        ("respawns", Respawns, Whole),
        ("wheels_touch", WheelsTouch, Truth(4)),
        ("started", Started, Truth(1)),
        ("finished", Finished, Truth(1)),
        ("stopped", Stopped, Truth(1)),
        ("kmh", Kmh, Whole),
        ("progress_m", Progress, Floats(1)),
        ("gained_m", Gained, Floats(1)),
        ("line_m", LineAt, Floats(1)),
        ("line_distance_m", LineDistance, Floats(1)),
        ("next_checkpoint_m", NextCheckpoint, Floats(1)),
        ("step", Step, Whole),
        ("finish_time_s", FinishTime, Floats(1)),
        ("episode_reward", EpisodeReward, Floats(1)),
        ("episode_decisions", EpisodeDecisions, Whole),
        ("best_time_s", BestTime, Floats(1)),
    ]
};

/// What fields are read from. `was`: where the car was shown one update before.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub state: &'a State,
    pub was: [i32; 3],
    pub task: Option<(&'a Line, &'a Car)>,
}

impl<'a> Seen<'a> {
    pub fn car(line: &'a Line, car: &'a Car) -> Self {
        Self {
            state: &car.state,
            was: car.was,
            task: Some((line, car)),
        }
    }
}

impl Field {
    /// Its numbers, as the bits of `f32`, `i32`, or 0 and 1, as many as its [`Kind`] says. 0 for a field of the task without one.
    pub fn read(self, from: Seen<'_>) -> [u32; 4] {
        let s = from.state;
        let three = |v: [i32; 3]| {
            let v = plain(v);
            [v[0].to_bits(), v[1].to_bits(), v[2].to_bits(), 0]
        };
        let float = |v: f32| [v.to_bits(), 0, 0, 0];
        let whole = |v: i32| [v as u32, 0, 0, 0];
        let truth = |v: bool| [u32::from(v), 0, 0, 0];
        match self {
            Field::Position => return three(s.car.body.position),
            Field::Velocity => return three(s.car.velocity),
            Field::Forward => return three(s.car.body.forward),
            Field::Up => return three(s.car.body.up),
            Field::Left => return three(s.car.body.left),
            Field::Spin => return three(s.car.spin),
            Field::Speed => return float(number(s.car.speed)),
            Field::Steering => return float(number(s.car.steering)),
            Field::RaceTime => return float(number(s.race.clock)),
            Field::Gear => return whole(s.car.gear),
            Field::StepsInAir => return whole(s.car.steps_in_air),
            Field::Checkpoints => return whole(s.race.checkpoints_passed as i32),
            Field::LapsLeft => return whole(s.race.laps_left),
            Field::Respawns => return whole(s.race.respawn_count as i32),
            Field::WheelsTouch => return s.car.wheels.map(|w| u32::from(w.touches)),
            Field::Started => return truth(s.race.started),
            Field::Finished => return truth(s.race.finish_time != 0),
            Field::Stopped => return truth(s.stopped.is_some()),
            Field::Kmh => return whole(speedometer(from.was, s)),
            _ => {}
        }
        let Some((line, car)) = from.task else {
            return [0; 4];
        };
        match self {
            Field::Progress => float(car.progress_m),
            Field::Gained => float(car.gained_m),
            Field::LineAt => float(car.at_m),
            Field::LineDistance => float(car.distance_m),
            Field::NextCheckpoint => float(car.to_next_gate_m(line)),
            Field::Step => whole(car.step),
            Field::FinishTime => float(car.finish_time.map_or(f32::NAN, number)),
            Field::EpisodeReward => float(car.episode_reward),
            Field::EpisodeDecisions => whole(car.episode_decisions as i32),
            Field::BestTime => float(car.fastest().finish_time.map_or(f32::NAN, number)),
            _ => [0; 4],
        }
    }
}
