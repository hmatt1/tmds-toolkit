//! The lab's commands and queries. What is written of them for people is in `commands.rs`, with all others.

use serde::Serialize;
use tmds_sim::RayKind;
use tmds_sim::math::{Vec3, to_f64};
use tmds_sim::record::{Equation, Input, Part, Phase, Source, Value, quantity};

use super::{Force, Known, Lab, Seen, Who, words};
use crate::commands::{
    Done, PhysicsClose, PhysicsExplain, PhysicsGetStep, PhysicsOpen, PhysicsSetOverlays,
    PhysicsStep, PhysicsStepStages, PlaybackStep, View, ViewCx, resolve, step_of, within,
};
use crate::drive::Driving;
use crate::error::Error;
use crate::names::{Change, GhostRef, Moment};
use crate::session::{Session, State};

/// Stages that one command may go: a little less than the steps that `playback.step` allows.
const STAGES: (f64, f64) = (-100_000.0, 100_000.0);
const PER_STEP: i32 = Phase::ALL.len() as i32;

impl View for PhysicsOpen {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        if cx.sight.race.is_none() {
            return Err(Error::needs("track", "no track with ghosts is open"));
        }
        cx.stage.lab.is_open = true;
        Ok(Done {})
    }
}

impl View for PhysicsClose {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        cx.stage.lab.is_open = false;
        cx.stage.lab.at = None;
        if let Driving::At(w) = &mut *cx.drive {
            w.look_no_more();
        }
        Ok(Done {})
    }
}

impl View for PhysicsSetOverlays {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        let usual = Lab::default().overlays;
        let now = &mut cx.stage.lab.overlays;
        for (to, change, usual) in [
            (&mut now.forces, self.forces, usual.forces),
            (&mut now.speed, self.speed, usual.speed),
            (&mut now.contacts, self.contacts, usual.contacts),
            (&mut now.grip, self.grip, usual.grip),
            (&mut now.collision, self.collision, usual.collision),
            (&mut now.surface, self.surface, usual.surface),
            (&mut now.checkpoints, self.checkpoints, usual.checkpoints),
            (&mut now.hit_lines, self.hit_lines, usual.hit_lines),
        ] {
            match change {
                Change::Keep => {}
                Change::Reset => *to = usual,
                Change::To(v) => *to = v,
            }
        }
        Ok(Done {})
    }
}

/// Where the lab is now.
#[derive(Serialize)]
pub struct AtStage {
    pub step: f64,
    /// The part of the step that was worked out last, as in `physics.explain`.
    pub stage: &'static str,
    /// While the caller drives: where the drive itself waits, whatever is looked at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits_at_step: Option<i64>,
}

/// The step that is looked at now.
#[derive(Serialize)]
pub struct AtLook {
    pub step: f64,
    /// While the caller drives: where the drive itself waits, whatever is looked at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits_at_step: Option<i64>,
}

/// Another step of whoever is looked at. A drive is only looked into.
fn look_on(cx: &mut ViewCx<'_>, steps: i32) -> Result<AtLook, Error> {
    if let Driving::At(w) = &mut *cx.drive
        && w.who == cx.by
    {
        let step = w.look_at(w.step_shown() + i64::from(steps))?;
        cx.stage.lab.at = None;
        return Ok(AtLook {
            step: step as f64,
            waits_at_step: Some(w.step_now()),
        });
    }
    let out = PlaybackStep { steps }.run(cx)?;
    Ok(AtLook {
        step: out.step,
        waits_at_step: None,
    })
}

impl View for PhysicsStep {
    type Out = AtLook;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<AtLook, Error> {
        look_on(cx, self.steps)
    }
}

impl View for PhysicsStepStages {
    type Out = AtStage;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<AtStage, Error> {
        within("stages", f64::from(self.stages), STAGES)?;
        let now = |cx: &ViewCx<'_>| match cx.drive.wheel() {
            Some(w) => w.step_shown(),
            None => cx.stage.transport.ticks().floor() as i64,
        };
        let was = now(cx);
        // Whoever has not begun with a stage has seen all of the step.
        let at = cx.stage.lab.at.filter(|(step, _)| *step == was);
        let at = at.map_or(PER_STEP - 1, |(_, p)| p as i32) + self.stages;
        let (steps, stage) = (at.div_euclid(PER_STEP), at.rem_euclid(PER_STEP));
        let out = look_on(cx, steps)?;
        let is = now(cx);
        // At an end of the race the last stage there is stays.
        let phase = match is - was {
            went if went == i64::from(steps) => Phase::ALL[stage as usize],
            _ if steps > 0 => Phase::Result,
            _ => Phase::Input,
        };
        cx.stage.lab.at = Some((is, phase));
        Ok(AtStage {
            step: out.step,
            stage: phase.name(),
            waits_at_step: out.waits_at_step,
        })
    }
}

/// Whose step, and which one.
fn look(s: &State, ghost: Option<GhostRef>, at: Option<Moment>) -> Result<Seen, Error> {
    let who = match ghost {
        Some(g) => Who::Ghost(resolve(&s.sight(), g)?),
        None => s
            .looked_into()
            .ok_or_else(|| Error::needs("ghost", "no ghost is shown"))?,
    };
    let step = at.map(|at| step_of(&s.sight(), at)).transpose()?;
    let own = |step: f64| match who {
        Who::Driver => step,
        Who::Ghost(key) => {
            let entry = s.race.as_ref().and_then(|r| r.entry(key));
            entry.map_or(step, |e| e.own_ticks(step))
        }
    };
    s.look_into_step(who, step.map(|t| own(t).floor() as i64))
}

fn who(seen: &Seen) -> Option<String> {
    match seen.who {
        Who::Driver => None,
        Who::Ghost(key) => Some(key.to_string()),
    }
}

/// What nobody can know of a ghost without buttons.
const UNKNOWN: [&str; 6] = ["pedals", "engine", "gear", "grip", "forces", "crash"];

fn plain(v: Vec3) -> [f64; 3] {
    v.map(to_f64)
}

/// A car after a step.
#[derive(Serialize)]
pub struct CarIs {
    /// `null` for whoever drives.
    pub ghost: Option<String>,
    /// Of its own drive.
    pub step: i64,
    /// `exact`, or `estimated` for a ghost without usable buttons: its place, speed and steering are as recorded, its wheels are felt from there.
    pub how: &'static str,
    /// Why it is only estimated: `medal`, `plain_file`, `damaged`, `newer`, `not_yet`, `checking`, `differs`, `not_checked`.
    pub why: Option<&'static str>,
    /// What is not known then. Those fields are `null`.
    pub unknown: &'static [&'static str],
    pub position_m: [f64; 3],
    /// Unit vectors.
    pub forward: [f64; 3],
    pub up: [f64; 3],
    pub left: [f64; 3],
    /// This and the three below: `null` where a recording does not say it, which is after a jump and after its last record.
    pub velocity_m_per_s: Option<[f64; 3]>,
    /// Along the car and across it, to its left above 0, as the step found them.
    pub forward_speed_m_per_s: Option<f64>,
    pub side_speed_m_per_s: Option<f64>,
    /// As the display shows it: how far the car came in this step. In a crash that is the way before the hit.
    pub kmh: Option<i32>,
    /// The recording of a ghost without buttons ended before this step. Its place is the last one.
    pub has_ended: bool,
    /// 1 is full left, -1 full right.
    pub steering: f64,
    pub accelerator: Option<bool>,
    pub brake: Option<bool>,
    /// -1 is reverse.
    pub gear: Option<i32>,
    pub rpm: Option<f64>,
    pub grip: Option<GripIs>,
    /// What changed the velocity in this step.
    pub forces: Option<Vec<ForceIs>>,
    /// Front left, front right, rear left, rear right. Empty while the track's shapes are not read (`physics.open` has them read).
    pub wheels: Vec<WheelIs>,
    /// Corners of the body that hit something.
    pub crash: Option<Vec<CornerIs>>,
}

/// The game has one grip for the whole car, and only across it.
#[derive(Serialize)]
pub struct GripIs {
    /// What it would take to stop all sideways movement in this step.
    pub needed_acceleration_m_per_s2: f64,
    /// What there is.
    pub limit_acceleration_m_per_s2: f64,
    /// More is needed than there is.
    pub slides: bool,
}

#[derive(Serialize)]
pub struct ForceIs {
    pub force: Force,
    /// Whose spring.
    pub wheel: Option<&'static str>,
    pub acceleration_m_per_s2: [f64; 3],
    pub stage: &'static str,
}

#[derive(Serialize)]
pub struct WheelIs {
    pub wheel: &'static str,
    pub touches: bool,
    /// How far its spring is pressed, below 0 stretched. Not for an estimate.
    pub compression_m: Option<f64>,
    #[serde(flatten)]
    pub on: Option<HitIs>,
}

/// What a ray met.
#[derive(Serialize)]
pub struct HitIs {
    pub point_m: [f64; 3],
    pub normal: [f64; 3],
    /// Like `tarmac`.
    pub surface: &'static str,
    /// The piece's place in the track's list; `null` for the endless ground.
    pub piece: Option<u8>,
    /// The triangle of its shape.
    pub triangle: Option<u16>,
}

impl HitIs {
    fn new(seen: &Seen, hit: &tmds_sim::Hit) -> Self {
        let (piece, triangle) = match hit.target {
            tmds_sim::Target::Ground => (None, None),
            tmds_sim::Target::Mesh {
                placed_as,
                triangle,
                ..
            } => {
                let bodies = seen.world.as_ref().map(|w| &w.track.bodies);
                let body = bodies.and_then(|b| b.get(usize::from(placed_as)));
                (body.map(|b| b.piece), Some(triangle))
            }
        };
        Self {
            point_m: plain(hit.point),
            normal: plain(hit.normal),
            surface: words::surface_name(hit.surface),
            piece,
            triangle,
        }
    }
}

#[derive(Serialize)]
pub struct CornerIs {
    pub corner: &'static str,
    /// How fast it went into it.
    pub speed_m_per_s: f64,
    #[serde(flatten)]
    pub on: HitIs,
}

const PLACES: [&str; 4] = ["front_left", "front_right", "rear_left", "rear_right"];

fn place(i: u8) -> &'static str {
    PLACES[usize::from(i).min(3)]
}

impl PhysicsGetStep {
    pub(crate) fn get(self, s: &Session) -> Result<CarIs, Error> {
        let seen = look(s.state(), self.ghost, self.at)?;
        let wheels = |compression: &dyn Fn(usize) -> Option<i32>| {
            let felt = seen.felt().iter();
            let wheel = |f: &tmds_sim::record::Felt| match f.ray.kind {
                RayKind::Wheel(i) => Some(i),
                _ => None,
            };
            felt.filter_map(|f| wheel(f).map(|i| (i, f)))
                .map(|(i, f)| WheelIs {
                    wheel: place(i),
                    touches: f.hit.is_some_and(|h| h.distance < super::RAY_ABOVE),
                    compression_m: compression(usize::from(i)).map(to_f64),
                    on: f.hit.as_ref().map(|h| HitIs::new(&seen, h)),
                })
                .collect()
        };
        Ok(match &seen.known {
            Known::Exact(r) => {
                let car = &r.after.car;
                CarIs {
                    ghost: who(&seen),
                    step: seen.step,
                    how: "exact",
                    why: None,
                    unknown: &[],
                    position_m: plain(car.body.position),
                    forward: plain(car.body.forward),
                    up: plain(car.body.up),
                    left: plain(car.body.left),
                    velocity_m_per_s: Some(plain(car.velocity)),
                    forward_speed_m_per_s: Some(to_f64(r.forward_speed)),
                    side_speed_m_per_s: Some(to_f64(r.side_speed)),
                    kmh: Some(tmds_sim::math::kmh(r.shown_speed)),
                    has_ended: false,
                    steering: to_f64(car.steering),
                    // Those that act in this step, not those that are held in it.
                    accelerator: Some(r.car_before().accelerator > 0),
                    brake: Some(r.car_before().brake > 0),
                    gear: Some(r.engine.gear),
                    rpm: Some(to_f64(r.engine.rpm)),
                    grip: r.friction.map(|f| GripIs {
                        needed_acceleration_m_per_s2: words::acceleration(
                            f.side_speed.wrapping_abs(),
                        ),
                        limit_acceleration_m_per_s2: words::acceleration(f.side_limit),
                        slides: f.side_speed.wrapping_abs() > f.side_limit,
                    }),
                    forces: Some(
                        words::forces(r, None)
                            .into_iter()
                            .map(|p| ForceIs {
                                force: p.force,
                                wheel: p.wheel.map(place),
                                acceleration_m_per_s2: p.acceleration,
                                stage: p.phase.name(),
                            })
                            .collect(),
                    ),
                    wheels: wheels(&|i| Some(car.wheels[i].compression)),
                    crash: Some(
                        r.corners
                            .iter()
                            .map(|c| CornerIs {
                                corner: place(c.corner),
                                speed_m_per_s: -to_f64(c.approach),
                                on: HitIs::new(&seen, &c.hit),
                            })
                            .collect(),
                    ),
                }
            }
            Known::Estimated(e) => CarIs {
                ghost: who(&seen),
                step: seen.step,
                how: "estimated",
                why: Some(e.why),
                unknown: &UNKNOWN,
                position_m: plain(e.frame.position),
                forward: plain(e.frame.forward),
                up: plain(e.frame.up),
                left: plain(e.frame.left),
                velocity_m_per_s: e.velocity.map(plain),
                forward_speed_m_per_s: e.forward_speed().map(to_f64),
                side_speed_m_per_s: e.side_speed().map(to_f64),
                kmh: e.kmh(),
                has_ended: e.has_ended,
                steering: to_f64(e.steering),
                accelerator: None,
                brake: None,
                gear: None,
                rpm: None,
                grip: None,
                forces: None,
                wheels: wheels(&|_| None),
                crash: None,
            },
        })
    }
}

/// A step in sentences and equations.
#[derive(Serialize)]
pub struct Explained {
    pub ghost: Option<String>,
    pub step: i64,
    /// As in `physics.get_step`.
    pub how: &'static str,
    pub why: Option<&'static str>,
    pub unknown: &'static [&'static str],
    /// What matters most, for people.
    pub sentences: Vec<String>,
    /// In the order the game works them out. Empty for an estimate.
    pub stages: Vec<StageIs>,
}

#[derive(Serialize)]
pub struct StageIs {
    pub stage: &'static str,
    pub title: &'static str,
    /// What happened in it, for people.
    pub sentence: String,
    pub equations: Vec<EquationIs>,
}

#[derive(Serialize)]
pub struct EquationIs {
    /// Its place in the whole step. Inputs name each other by it.
    pub equation: usize,
    /// The name of the rule, which never changes.
    pub rule: &'static str,
    /// Like `wheel_front_left`, for a rule that works for each wheel or corner.
    pub part: Option<String>,
    /// The rule in plain words.
    pub about: &'static str,
    /// The case that applied, with what people call each input.
    pub formula: String,
    /// The same with this step's numbers, rounded.
    pub with_numbers: String,
    /// Why this case applied, with the numbers that decide it. Empty if there is nothing to say.
    pub why: String,
    pub result: ValueIs,
    pub inputs: Vec<InputIs>,
}

#[derive(Serialize)]
pub struct ValueIs {
    pub name: &'static str,
    /// Like `m_per_s`.
    pub unit: &'static str,
    /// A number, three of them (x, y up, z), or `true` or `false`.
    pub value: Plain,
    /// The game's own whole numbers: 4096 of them are 1.
    pub raw: Option<Plain>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Plain {
    Whole(i32),
    Number(f64),
    Wholes([i32; 3]),
    Numbers([f64; 3]),
    Flag(bool),
}

impl ValueIs {
    fn new(name: &'static str, v: Value) -> Self {
        let (value, raw) = match v {
            Value::Number(n) => (Plain::Number(to_f64(n)), Some(Plain::Whole(n))),
            Value::Vector(v) => (Plain::Numbers(plain(v)), Some(Plain::Wholes(v))),
            Value::Count(n) => (Plain::Whole(n), None),
            Value::Flag(f) => (Plain::Flag(f), None),
        };
        Self {
            name,
            unit: quantity(name).0.name(),
            value,
            raw,
        }
    }
}

#[derive(Serialize)]
pub struct InputIs {
    #[serde(flatten)]
    pub value: ValueIs,
    pub part: Option<String>,
    /// `before` the step; `equation`; `so_far`, the car as the equations before have left it; `car` and `surface`, a number of this car, there on the
    /// surface that counts; `track`; `ray`; `constant`; `button`.
    pub from: &'static str,
    /// Which one.
    pub equation: Option<usize>,
    /// The key in the game's `config/vehicles`.
    pub key: Option<&'static str>,
}

fn part_name(p: Part) -> String {
    match p {
        Part::Wheel(i) => format!("wheel_{}", place(i)),
        Part::Corner(i) => format!("corner_{}", place(i)),
        Part::Roof => "roof".into(),
        Part::Loop => "loop".into(),
    }
}

impl InputIs {
    fn new(i: &Input) -> Self {
        let (from, equation, key) = match i.from {
            Source::Before => ("before", None, None),
            Source::Equation(n) => ("equation", Some(n), None),
            Source::SoFar => ("so_far", None, None),
            Source::Car(key) => ("car", None, Some(key)),
            Source::Surface(key) => ("surface", None, Some(key)),
            Source::Track => ("track", None, None),
            Source::Ray => ("ray", None, None),
            Source::Constant => ("constant", None, None),
            Source::Button => ("button", None, None),
        };
        Self {
            value: ValueIs::new(i.name, i.value),
            part: i.part.map(part_name),
            from,
            equation,
            key,
        }
    }
}

impl EquationIs {
    fn new(at: usize, e: &Equation) -> Self {
        let text = words::text_of(e);
        Self {
            equation: at,
            rule: e.rule.name(),
            part: e.part.map(part_name),
            about: e.rule.about(),
            formula: text.formula,
            with_numbers: text.numbers,
            why: text.why,
            result: ValueIs::new(e.rule.result_name(), e.result),
            inputs: e.inputs.iter().map(InputIs::new).collect(),
        }
    }
}

impl PhysicsExplain {
    pub(crate) fn get(self, s: &Session) -> Result<Explained, Error> {
        let seen = look(s.state(), self.ghost, self.at)?;
        let mut out = Explained {
            ghost: who(&seen),
            step: seen.step,
            how: "exact",
            why: None,
            unknown: &[],
            sentences: words::sentences(&seen),
            stages: Vec::new(),
        };
        let (r, world) = match (&seen.known, &seen.world) {
            (Known::Exact(r), Some(world)) => (r, world),
            (Known::Estimated(e), _) => {
                (out.how, out.why, out.unknown) = ("estimated", Some(e.why), &UNKNOWN);
                return Ok(out);
            }
            _ => return Ok(out),
        };
        let all = r.equations(world);
        let wanted = |p: &Phase| self.stage.is_none_or(|s| s.0 == *p);
        out.stages = Phase::ALL
            .into_iter()
            .filter(wanted)
            .map(|p| StageIs {
                stage: p.name(),
                title: words::phase_title(p),
                sentence: words::phase_line(r, p),
                equations: all
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.rule.phase() == p)
                    .map(|(i, e)| EquationIs::new(i, e))
                    .collect(),
            })
            .collect();
        Ok(out)
    }
}
