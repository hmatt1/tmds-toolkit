//! The physics lab (R9, `docs/studio/physics-lab.md`): what happened to a car in the step that led to the picture, and which of it is shown.
//!
//! The step itself is explained by `tmds_sim::record`, which runs it once more beside the drive. Here is where the state before it comes from, what
//! is known of a ghost without buttons, and the sentences for people ([`words`]).

mod commands;
#[cfg(test)]
mod look_tests;
#[cfg(test)]
#[path = "../../../tmds-sim/tests/shown/mod.rs"]
mod shown;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod word_tests;
mod words;

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Deserializer};
use tmds_core::ghosts::{GhostRecord, REFRESH_RATE};
use tmds_sim::math::{Vec3, add, dot, length, neg, scale, sub};
use tmds_sim::record::{Felt, Phase, StepRecord};
use tmds_sim::{Buttons, Drive, Frame, NearPieces, Ray, RayKind, World, cast_rays};

pub use words::{
    Force, Pull, Text, forces, phase_line, phase_title, sentences, surface_name, text_of, with_unit,
};

use crate::commands::still_read;
use crate::drive::{COUNTDOWN, Check, why_no_buttons};
use crate::error::{Error, Kind};
use crate::names::GhostKey;
use crate::race::{Driver, Ground};
use crate::session::State;

/// What of a step is drawn into the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overlays {
    /// An arrow for each cause that changes the car's speed or direction.
    pub forces: bool,
    /// Where the car goes, and where it looks.
    pub speed: bool,
    /// Where each wheel meets the road, and what was hit.
    pub contacts: bool,
    /// The grip there is, and how much of it is needed.
    pub grip: bool,
    /// The shapes that can be hit now.
    pub collision: bool,
    /// The same, coloured by surface.
    pub surface: bool,
    /// The planes of checkpoints and finish lines.
    pub checkpoints: bool,
    /// The lines with which the car feels the track: all the hitbox it has.
    pub hit_lines: bool,
}

impl Default for Overlays {
    fn default() -> Self {
        Self {
            forces: true,
            speed: true,
            contacts: true,
            grip: true,
            collision: false,
            surface: false,
            checkpoints: false,
            hit_lines: false,
        }
    }
}

/// The lab as the person has it. Part of the view, so nothing of it is undone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lab {
    pub is_open: bool,
    pub overlays: Overlays,
    /// The part of a step that is looked at, and the step of the timeline it belongs to. It ends with that step.
    pub(crate) at: Option<(i64, Phase)>,
}

/// Whose step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// Whoever drives.
    Driver,
    Ghost(GhostKey),
}

/// A part of a step, as commands name it: [`Phase::name`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageName(pub Phase);

impl<'de> Deserialize<'de> for StageName {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let phase = Phase::parse(&String::deserialize(d)?);
        phase.map(Self).ok_or_else(|| {
            let all = Phase::ALL.map(Phase::name).join(", ");
            serde::de::Error::custom(format!("a stage of a step is one of {all}"))
        })
    }
}

/// What is known of a step of a ghost without buttons.
#[derive(Clone, Debug)]
pub struct Estimate {
    /// As recorded.
    pub frame: Frame,
    /// How far the car came since the record before, per second; a wall's push is in it. `None` where no record says it: after a jump, and after the
    /// last one.
    pub velocity: Option<Vec3>,
    /// The recording ended before this step: the place is its last one.
    pub has_ended: bool,
    pub steering: i32,
    /// The rays of wheels and corners as the game would send them from there. Only roughly what the car felt: a recording is rounded, and which
    /// pieces the game had ready to be hit depends on the whole drive. Empty while nobody has read the track's shapes.
    pub felt: Vec<Felt>,
    /// The pieces that can be hit there, by the same estimate.
    pub near: Option<NearPieces>,
    /// Why it is no more than that: `medal`, `plain_file`, `damaged`, `newer`, `not_yet`, `checking`, `differs`, `not_checked`.
    pub why: &'static str,
}

impl Estimate {
    pub fn touches(&self, wheel: usize) -> Option<bool> {
        let felt = self.felt.get(wheel)?;
        // The ray begins 1.5 u above the wheel's lowest point.
        Some(felt.hit.is_some_and(|h| h.distance < RAY_ABOVE))
    }

    pub fn side_speed(&self) -> Option<i32> {
        self.velocity.map(|v| dot(v, self.frame.left))
    }

    pub fn forward_speed(&self) -> Option<i32> {
        self.velocity.map(|v| dot(v, self.frame.forward))
    }

    /// As the display shows it.
    pub fn kmh(&self) -> Option<i32> {
        self.velocity.map(|v| tmds_sim::math::kmh(length(v)))
    }
}

#[derive(Clone, Debug)]
pub enum Known {
    /// Every value, as the game had it.
    Exact(Box<StepRecord>),
    Estimated(Box<Estimate>),
}

/// A step, looked at.
#[derive(Clone, Debug)]
pub struct Seen {
    pub who: Who,
    /// The step of its own drive that the picture shows after it.
    pub step: i64,
    pub known: Known,
    /// What it was driven on, if that is read.
    pub world: Option<World>,
}

impl Seen {
    pub fn record(&self) -> Option<&StepRecord> {
        match &self.known {
            Known::Exact(r) => Some(r),
            Known::Estimated(_) => None,
        }
    }

    /// Where the car is, at the end of a part of the step or of all of it.
    pub fn frame(&self, phase: Option<Phase>) -> Frame {
        match &self.known {
            Known::Exact(r) => r.car_after(phase.unwrap_or(Phase::Result)).body,
            Known::Estimated(e) => e.frame,
        }
    }

    pub fn near(&self) -> Option<&NearPieces> {
        match &self.known {
            Known::Exact(r) => Some(&r.near),
            Known::Estimated(e) => e.near.as_ref(),
        }
    }

    pub fn felt(&self) -> &[Felt] {
        match &self.known {
            Known::Exact(r) => &r.rays,
            Known::Estimated(e) => &e.felt,
        }
    }
}

/// The drive of one ghost, kept while its steps are looked at: driven once, and then any state is at most 60 steps away.
#[derive(Default)]
pub(crate) struct KeptDrive(Mutex<Option<(u32, Drive)>>);

impl KeptDrive {
    fn step(
        &self,
        number: u32,
        update: usize,
        make: impl FnOnce() -> Result<Drive, Error>,
    ) -> Result<(StepRecord, World), Error> {
        // Whoever failed while holding it has left a drive that is still one.
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if kept.as_ref().is_none_or(|(n, _)| *n != number) {
            *kept = Some((number, make()?));
        }
        let Some((_, drive)) = kept.as_mut() else {
            return Err(Error::new(Kind::Internal, "the drive is gone"));
        };
        let driven = drive.progress().driven;
        drive.advance((update + 1).saturating_sub(driven));
        record_of(drive, update).map(|r| (r, drive.world().clone()))
    }
}

/// The pieces that can be hit along one recording, kept while its steps are looked at: worked out once from its first record on, and then any record
/// is less than [`KEPT_EVERY`] away.
#[derive(Default)]
pub(crate) struct KeptNear(Mutex<Option<NearOf>>);

struct NearOf {
    /// Whose, and on which of the track's variants.
    driver: Arc<Driver>,
    balloon: u8,
    /// After every so many records, from the first one on.
    after: Vec<NearPieces>,
}

const KEPT_EVERY: usize = 60;

impl KeptNear {
    /// After a record, if the game had read ahead all the way as it does.
    fn at(&self, world: &World, d: &Arc<Driver>, balloon: u8, record: usize) -> NearPieces {
        // Whoever failed while holding it has left whole ones.
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let is_it = |k: &NearOf| Arc::ptr_eq(&k.driver, d) && k.balloon == balloon;
        if !kept.as_ref().is_some_and(is_it) {
            *kept = None;
        }
        let kept = kept.get_or_insert_with(|| NearOf {
            driver: Arc::clone(d),
            balloon,
            after: vec![next_near(world, d, None, 0)],
        });
        let wanted = record / KEPT_EVERY;
        while kept.after.len() <= wanted {
            let from = (kept.after.len() - 1) * KEPT_EVERY;
            let mut near = kept.after[kept.after.len() - 1];
            for r in from + 1..=from + KEPT_EVERY {
                near = next_near(world, d, Some(near), r);
            }
            kept.after.push(near);
        }
        let from = wanted * KEPT_EVERY;
        (from + 1..=record).fold(kept.after[wanted], |near, r| {
            next_near(world, d, Some(near), r)
        })
    }

    #[cfg(test)]
    fn kept(&self) -> usize {
        let kept = self.0.lock().unwrap();
        kept.as_ref().map_or(0, |k| k.after.len())
    }
}

/// The pieces that can be hit after a record, from those after the record before.
fn next_near(world: &World, d: &Driver, before: Option<NearPieces>, record: usize) -> NearPieces {
    let fresh = || world.start(Buttons::NONE).near;
    let mut near = before.unwrap_or_else(fresh);
    let at = |r: usize| d.ghost.records().get(r).map(GhostRecord::position);
    if let Some(here) = at(record) {
        let was = record.checked_sub(1).and_then(at).unwrap_or(here);
        let velocity = scale(sub(here, was), REFRESH_RATE);
        if near.update(&world.track, here, velocity).is_err() {
            // More pieces than the game has room for: it cannot have been like this. Begin again.
            near = fresh();
        }
    }
    near
}

/// How the wheels' rays go: [`tmds_sim::record`] has the same in its rules.
const RAY_ABOVE: i32 = 0x1800;
const RAY_LENGTH: i32 = 0x1800 + 0x1332;

/// An update of a drive, once more.
fn record_of(drive: &Drive, update: usize) -> Result<StepRecord, Error> {
    let gone = || Error::new(Kind::NotFound, "this drive has no such step");
    if update >= drive.progress().driven {
        return Err(gone());
    }
    let before = drive.state_at(update).ok_or_else(gone)?;
    let buttons = drive
        .buttons()
        .get(update)
        .copied()
        .unwrap_or(Buttons::NONE);
    StepRecord::of(drive.world(), &before, buttons)
        .map_err(|e| Error::new(Kind::Failed, format!("{e}.")))
}

/// The update that leads to a step, counted from the first one of the countdown.
fn update_of(step: i64, lead: i64) -> Result<usize, Error> {
    let before = || {
        let text = "nothing has happened yet: the first step is -180";
        Error::not_now("not_started", text).with("min", 1 - lead)
    };
    usize::try_from(step + lead - 1).map_err(|_| before())
}

/// What a car at this place feels, with the rays the game would send: the wheels' first, then the corners'.
fn feel(world: &World, near: &NearPieces, at: &Frame) -> Vec<Felt> {
    let car = &world.car;
    let mut rays = Vec::with_capacity(8);
    for (i, (&place, &radius)) in (0..).zip(car.wheels.iter().zip(&car.wheel_radius)) {
        let bottom = sub(at.place(place), scale(at.up, radius));
        let mut start = add(bottom, scale(at.up, RAY_ABOVE));
        start[1] = start[1].max(20);
        rays.push(Ray {
            kind: RayKind::Wheel(i),
            start,
            direction: neg(at.up),
            length: RAY_LENGTH,
        });
    }
    let hits = cast_rays(&world.track, near, &rays, &mut ()).unwrap_or_default();
    let felt = rays.into_iter().zip(hits);
    felt.map(|(ray, hit)| Felt { ray, hit }).collect()
}

fn estimate(
    world: Option<&World>,
    d: &Driver,
    step: i64,
    why: &'static str,
    near_at: impl FnOnce(&World, usize) -> NearPieces,
) -> Option<Estimate> {
    let record = usize::try_from(step.max(0)).ok()?;
    let record = record.min(d.ghost.records().len().checked_sub(1)?);
    let pose = d.ghost.pose(record)?;
    let frame = Frame::from(pose.matrix);
    let has_ended = step > record as i64;
    let velocity = if has_ended || d.ghost.is_jump(record) {
        None
    } else if step <= 0 {
        // Before the start it stands.
        Some([0; 3])
    } else {
        let before = record.checked_sub(1).and_then(|r| d.ghost.pose(r));
        before.map(|b| scale(sub(frame.position, b.matrix.m[3]), REFRESH_RATE))
    };
    let near = world.map(|w| near_at(w, record));
    let felt = world.zip(near.as_ref());
    Some(Estimate {
        frame,
        velocity,
        has_ended,
        steering: pose.steering,
        felt: felt.map_or_else(Vec::new, |(w, n)| feel(w, n, &frame)),
        near,
        why,
    })
}

impl State {
    /// Whose steps are looked at: those of whoever drives, or of the followed ghost.
    pub fn looked_into(&self) -> Option<Who> {
        if self.drive.wheel().is_some() {
            return Some(Who::Driver);
        }
        self.focus().map(|(k, _)| Who::Ghost(k))
    }

    /// The part of the step that is looked at; `None` for all of it.
    pub fn lab_phase(&self) -> Option<Phase> {
        let (step, phase) = self.stage.lab.at?;
        let is_there = self.stands() && step == self.step_of_the_clock();
        is_there.then_some(phase)
    }

    pub(crate) fn step_of_the_clock(&self) -> i64 {
        self.stage.transport.moment().floor() as i64
    }

    /// The step that the picture shows, of whoever is looked at.
    pub fn look_into(&self) -> Result<Seen, Error> {
        let nobody = || Error::needs("ghost", "no ghost is shown");
        let who = self.looked_into().ok_or_else(nobody)?;
        self.look_into_step(who, None)
    }

    /// `step`: of its own drive. The one that is shown, if it is left out.
    ///
    /// # Errors
    /// Nobody drives, there is no such ghost or step, or it is still being read.
    pub fn look_into_step(&self, who: Who, step: Option<i64>) -> Result<Seen, Error> {
        match who {
            Who::Driver => {
                let nobody = || Error::needs("drive", "nobody drives");
                let w = self.drive.wheel().ok_or_else(nobody)?;
                let step = step.unwrap_or(w.step_shown());
                let update = w.drive().attempt().first + update_of(step, w.lead())?;
                let record = record_of(w.drive(), update)?;
                Ok(Seen {
                    who,
                    step,
                    known: Known::Exact(Box::new(record)),
                    world: Some(w.world().clone()),
                })
            }
            Who::Ghost(key) => {
                let shown = self.own_ticks(key).floor() as i64;
                self.look_into_ghost(key, step.unwrap_or(shown))
            }
        }
    }

    fn look_into_ghost(&self, key: GhostKey, step: i64) -> Result<Seen, Error> {
        let race = self.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let who = Who::Ghost(key);
        let exact = |(record, world): (StepRecord, World)| Seen {
            who,
            step,
            known: Known::Exact(Box::new(record)),
            world: Some(world),
        };
        if let GhostKey::Number(n) = key {
            if let Some(d) = self.driven(n) {
                let record = record_of(d.drive(), update_of(step, COUNTDOWN)?)?;
                return Ok(exact((record, d.drive().world().clone())));
            }
            if matches!(self.checks.get(&n), Some(Check::Same))
                && let Some(block) = self.doc.file(n).and_then(|f| f.block())
                && let Some(Ground::Ready(world)) = race.grounds.get(usize::from(block.balloon))
            {
                let make = || {
                    let drive = block.drive(world.clone());
                    drive.map_err(|e| Error::new(Kind::Failed, format!("{e}.")))
                };
                let update = update_of(step, COUNTDOWN)?;
                return self.kept_drive.step(n, update, make).map(exact);
            }
        }
        let gone = || Error::new(Kind::NotFound, "there is no such ghost on this track");
        let entry = race.entry(key).ok_or_else(gone)?;
        let driver = match &entry.recording {
            crate::race::Recording::Ready(d) => d,
            crate::race::Recording::Reading(job) => return Err(still_read(*job)),
            crate::race::Recording::Waiting => {
                return Err(Error::new(Kind::NotReady, "this ghost is still being read"));
            }
            crate::race::Recording::Failed(why) => {
                return Err(Error::new(Kind::Failed, why.clone()));
            }
        };
        let why = self.why_estimated(key);
        let world = race.world();
        let near = |w: &World, record| self.kept_near.at(w, driver, race.balloon, record);
        let known = estimate(world, driver, step, why, near);
        let known = known.ok_or_else(|| Error::new(Kind::NotFound, "nothing is recorded"))?;
        Ok(Seen {
            who,
            step,
            known: Known::Estimated(Box::new(known)),
            world: world.cloned(),
        })
    }

    fn why_estimated(&self, key: GhostKey) -> &'static str {
        let GhostKey::Number(n) = key else {
            return "medal";
        };
        if let Some(why) = why_no_buttons(self.doc.file(n).map(|f| &f.extra)) {
            return why;
        }
        match self.checks.get(&n) {
            None | Some(Check::Same) => "not_yet",
            Some(Check::Checking(_)) => "checking",
            Some(Check::Differs { .. }) => "differs",
            Some(Check::NotChecked(_)) => "not_checked",
        }
    }
}
