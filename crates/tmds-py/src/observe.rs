//! What an agent sees, and the named fields of a car (`docs/studio/training-environment.md` 2, `docs/studio/training.md` 3). Runs on graphics
//! cards as well: see [`crate::episode`].

use tmds_sim::State;
use tmds_sim::math::to_f64;

use crate::episode::{Car, Given, next, speedometer};
use crate::kit::{CAR, End, LIMIT, PRESSED, ROAD_M, See, Sense, UPDATES_PER_S};
use crate::tree::{V3, add, cross, dot, length, minus, plain, times, unit};
use crate::way::NO_POINT;

fn number(raw: i32) -> f32 {
    to_f64(raw) as f32
}

fn one(truth: bool) -> f32 {
    f32::from(u8::from(truth))
}

/// Writes numbers one after the other.
struct Pen<'a> {
    out: &'a mut [f32],
    at: usize,
}

impl Pen<'_> {
    fn put(&mut self, value: f32) {
        self.out[self.at] = value.clamp(-LIMIT, LIMIT);
        self.at += 1;
    }
    fn three(&mut self, v: V3, over: f32) {
        self.put(v[0] / over);
        self.put(v[1] / over);
        self.put(v[2] / over);
    }
}

/// The car's axes: forward, left, up.
struct Axes([V3; 3]);

impl Axes {
    fn of(car: &Car) -> Self {
        let b = &car.state.car.body;
        Self([plain(b.forward), plain(b.left), plain(b.up)])
    }
    /// A direction of the world as seen from the car.
    fn seen(&self, v: V3) -> V3 {
        [dot(self.0[0], v), dot(self.0[1], v), dot(self.0[2], v)]
    }
}

/// Writes all of these senses, one after the other.
pub fn observe(given: Given<'_>, car: &Car, sees: &[See], out: &mut [f32]) {
    let axes = Axes::of(car);
    let mut i = 0;
    while i < sees.len() {
        let see = &sees[i];
        let from = see.at as usize;
        let mut pen = Pen {
            out: &mut out[from..from + see.width as usize],
            at: 0,
        };
        match see.what {
            Sense::Car => the_car(car, &axes, &mut pen),
            Sense::Pressed => pressed(car, see, &mut pen),
            Sense::Compass => {
                let (goal, _) = next(given.world, given.way, &car.state);
                let to = minus(given.way.centres[goal as usize], car.place());
                let far = length(to);
                pen.three(axes.seen(times(to, 1.0 / far.max(1.0))), 1.0);
                pen.put((far / 200.0).min(3.0));
            }
            Sense::Lidar => lidar(given, car, see, &axes, &mut pen),
            Sense::Road => road(given, car, &axes, &mut pen),
            Sense::ToFinish => pen.put(car.to_finish_m / 1000.0),
            Sense::Everything => everything(given, car, &axes, &mut pen),
        }
        i += 1;
    }
}

fn the_car(car: &Car, axes: &Axes, pen: &mut Pen<'_>) {
    let c = &car.state.car;
    pen.three(axes.seen(plain(c.velocity)), 50.0);
    pen.three(axes.seen(plain(c.spin)), 5.0);
    pen.three([axes.0[0][1], axes.0[1][1], axes.0[2][1]], 1.0);
    let mut i = 0;
    while i < 4 {
        pen.put(one(c.wheels[i].touches));
        i += 1;
    }
    pen.put(c.steps_in_air.clamp(0, 60) as f32 / 60.0);
    pen.put(number(c.steering));
    pen.put(number(c.slowed_steering));
    pen.put(number(c.lost_grip));
    pen.put(number(c.pull_factor));
    pen.put(c.gear as f32 / 5.0);
    pen.put(one(c.on_trap));
}

fn pressed(car: &Car, see: &See, pen: &mut Pen<'_>) {
    let (last, actions) = (see.shape[0] as usize, see.shape[1] as usize);
    let mut k = 0;
    while k < last && k < PRESSED {
        let mut a = 0;
        while a < actions {
            pen.put(one(usize::from(car.pressed[k]) == a));
            a += 1;
        }
        k += 1;
    }
}

fn lidar(given: Given<'_>, car: &Car, see: &See, axes: &Axes, pen: &mut Pen<'_>) {
    let [mut forward, mut left, mut up] = axes.0;
    let from = add(car.place(), times(up, 0.8));
    if see.level {
        let flat = [forward[0], 0.0, forward[2]];
        // Straight up or down there is no ahead: then as the car lies.
        if length(flat) > 0.1 {
            forward = unit(flat);
            up = [0.0, 1.0, 0.0];
            left = cross(up, forward);
        }
    }
    let n = see.shape[0] * see.shape[1];
    let mut k = 0;
    while k < n {
        let ray = given.kit.rays[(see.first + k) as usize];
        let way = add(
            add(times(forward, ray[0]), times(left, ray[1])),
            times(up, ray[2]),
        );
        let hit = given.tree.hit(from, way, see.far_m);
        pen.put(match hit {
            Some(h) => 1.0 / (1.0 + h.far_m / 20.0),
            None => 0.0,
        });
        if see.slope {
            pen.put(match hit {
                Some(h) => dot(given.tree.normal(h.triangle), axes.0[2]),
                None => 0.0,
            });
        }
        if see.surface {
            pen.put(match hit {
                Some(h) => given.tree.surface(h.triangle) as f32 / 10.0,
                None => 0.0,
            });
        }
        k += 1;
    }
}

/// Places on the way ahead. Behind the next checkpoint it goes on to the one after it.
fn road(given: Given<'_>, car: &Car, axes: &Axes, pen: &mut Pen<'_>) {
    let way = given.way;
    let triggers = car.state.race.triggers(&given.world.track);
    let (goal, _) = next(given.world, way, &car.state);
    let last = way.order.len() - 1;
    let mut k = 0;
    while way.order[k] != goal {
        k += 1;
    }
    let mut laps = car.state.race.laps_left;
    let (mut at, mut gone, mut knows) = (car.road, 0.0, true);
    let mut i = 0;
    while i < ROAD_M.len() {
        let mut metres = ROAD_M[i] - gone;
        let mut legs = 0;
        while knows && metres > 0.0 && legs < 3 {
            match way.along(way.order[k], at, metres) {
                Some((there, missing)) => {
                    (at, metres) = (there, missing);
                    if metres > 0.0 {
                        // The next one that still counts; behind the line all of them do, if there is another lap.
                        if k == last {
                            laps -= 1;
                            if laps < 1 {
                                break;
                            }
                            k = 0;
                        } else {
                            k += 1;
                            while laps == car.state.race.laps_left
                                && k < last
                                && !triggers[way.order[k] as usize].armed
                            {
                                k += 1;
                            }
                        }
                        legs += 1;
                    }
                }
                None => knows = false,
            }
        }
        gone = ROAD_M[i];
        let to = if at == NO_POINT || !knows && i == 0 {
            [0.0; 3]
        } else {
            minus(way.point(at), car.place())
        };
        pen.three(axes.seen(to), ROAD_M[i]);
        i += 1;
    }
}

fn everything(given: Given<'_>, car: &Car, axes: &Axes, pen: &mut Pen<'_>) {
    the_car(car, axes, pen);
    let s = &car.state;
    pen.three(car.place(), 300.0);
    let mut i = 0;
    while i < 3 {
        pen.three(axes.0[i], 1.0);
        i += 1;
    }
    pen.three(plain(s.car.velocity), 50.0);
    pen.put(number(s.race.clock) / 60.0);
    pen.put(car.to_finish_m / 1000.0);
    pen.put(s.race.laps_left as f32 / 5.0);
    // The clocks: how much of the time for each end is gone.
    let since = [
        (End::Stuck, car.closer_at),
        (End::TimeLimit, 0),
        (End::OffTrack, car.track_at),
        (End::UpsideDown, car.upright_at),
    ];
    let mut i = 0;
    while i < 4 {
        let mut gone = 0.0;
        let mut k = 0;
        while k < given.kit.ends.len() {
            let close = given.kit.ends[k];
            if close.what as u8 == since[i].0 as u8 {
                gone = (car.updates - since[i].1) as f32 / close.updates as f32;
            }
            k += 1;
        }
        // The test lets cars drive on after the ends that they have learned with, and they are to see nothing that they never saw.
        pen.put(gone.min(1.0));
        i += 1;
    }
    pen.put(s.race.respawn_count.min(10) as f32 / 10.0);
    pen.put(one(s.race.started));
    let triggers = s.race.triggers(&given.world.track);
    let mut i = 0;
    while i < triggers.len() {
        pen.put(one(triggers[i].armed));
        i += 1;
    }
    debug_assert_eq!(pen.at, CAR + 24 + triggers.len());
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
    /// "f", "i" or "b".
    pub fn letter(self) -> &'static str {
        match self {
            Kind::Floats(_) => "f",
            Kind::Whole => "i",
            Kind::Truth(_) => "b",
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
    UpsideDown,
    Started,
    Finished,
    Stopped,
    Kmh,
    // Only a car with a task has these.
    ToFinish,
    Gained,
    Unsettled,
    Driven,
    BackAtStart,
    ToCheckpoint,
    Counted,
    Crashed,
    OnTrack,
    Step,
    TryS,
    TookS,
    Began,
    FinishTime,
    BestTime,
    Decisions,
    Pressed,
}

/// The first of [`FIELDS`] that only a car with a task has.
pub const TASK_FIELDS_FROM: usize = Field::ToFinish as usize;

/// All fields in the order of [`Field`], by their names with their units.
pub const FIELDS: [(&str, Field, Kind); 37] = {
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
        ("upside_down", UpsideDown, Truth(1)),
        ("started", Started, Truth(1)),
        ("finished", Finished, Truth(1)),
        ("stopped", Stopped, Truth(1)),
        ("kmh", Kmh, Whole),
        ("to_finish_m", ToFinish, Floats(1)),
        ("gained_m", Gained, Floats(1)),
        ("unsettled_m", Unsettled, Floats(1)),
        ("driven_m", Driven, Floats(1)),
        ("back_at_start", BackAtStart, Truth(1)),
        ("to_checkpoint_m", ToCheckpoint, Floats(3)),
        ("counted", Counted, Whole),
        ("crashed", Crashed, Truth(1)),
        ("on_track", OnTrack, Truth(1)),
        ("step", Step, Whole),
        ("try_s", TryS, Floats(1)),
        ("took_s", TookS, Floats(1)),
        ("began", Began, Whole),
        ("finish_time_s", FinishTime, Floats(1)),
        ("best_time_s", BestTime, Floats(1)),
        ("decisions", Decisions, Whole),
        ("pressed", Pressed, Whole),
    ]
};

/// What fields are read from. `was`: where the car was shown one update before.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub state: &'a State,
    pub was: [i32; 3],
    pub task: Option<(Given<'a>, &'a Car)>,
}

impl<'a> Seen<'a> {
    pub fn car(given: Given<'a>, car: &'a Car) -> Self {
        Self {
            state: &car.state,
            was: car.was,
            task: Some((given, car)),
        }
    }
}

impl Field {
    /// Its numbers, as the bits of `f32`, `i32`, or 0 and 1, as many as its [`Kind`] says. 0 for a field of the task without one.
    pub fn read(self, from: Seen<'_>) -> [u32; 4] {
        let s = from.state;
        let floats = |v: V3| [v[0].to_bits(), v[1].to_bits(), v[2].to_bits(), 0];
        let three = |v: [i32; 3]| floats(plain(v));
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
            Field::UpsideDown => return truth(s.car.upside_down),
            Field::Started => return truth(s.race.started),
            Field::Finished => return truth(s.race.finish_time != 0),
            Field::Stopped => return truth(s.stopped.is_some()),
            Field::Kmh => return whole(speedometer(from.was, s)),
            _ => {}
        }
        let Some((given, car)) = from.task else {
            return [0; 4];
        };
        match self {
            Field::ToFinish => float(car.to_finish_m),
            Field::Gained => float(car.gained_m),
            Field::Unsettled => float(car.unsettled_m()),
            Field::Driven => float(car.driven_m),
            Field::BackAtStart => truth(car.back_at_start),
            Field::ToCheckpoint => {
                let (goal, _) = next(given.world, given.way, s);
                floats(minus(given.way.centres[goal as usize], car.place()))
            }
            Field::Counted => whole(car.counted as i32),
            Field::Crashed => truth(car.crashed),
            Field::OnTrack => truth(given.way.is_on_track(car.place())),
            Field::Step => whole(car.step),
            Field::TryS => float(car.updates as f32 / UPDATES_PER_S),
            Field::TookS => float(car.took as f32 / UPDATES_PER_S),
            Field::Began => whole(car.began as i32),
            Field::FinishTime => float(match car.finish_time {
                Some(t) => number(t),
                None => f32::NAN,
            }),
            Field::BestTime => float(match car.fastest().finish_time {
                Some(t) => number(t),
                None => f32::NAN,
            }),
            Field::Decisions => whole(car.decisions as i32),
            Field::Pressed => whole(match car.pressed[0] {
                255 => -1,
                a => i32::from(a),
            }),
            _ => [0; 4],
        }
    }
}
