//! Everything an environment needs, made from what somebody asks for. The processor's cars and the graphics card's begin here alike.

use std::path::PathBuf;
use std::sync::Arc;

use tmds_core::ghosts::Ghost;
use tmds_sim::driver::COUNTDOWN;
use tmds_sim::ghost::{About, Extra, Misfit, read_extra, write_ghost_of_program};
use tmds_sim::{Buttons, Drive, RunStart, SIM_VERSION, State, World, step};

use crate::cars::fingerprint;
use crate::course::Course;
use crate::episode::{Began, Car, Given, Rows, Told, at_the_go, mix};
use crate::kit::{Asked, End, Kit, UPDATES_PER_S};

/// How tries begin.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    /// At the "go".
    Countdown,
    /// At a moment of a run, from the bytes of its ghost, which has its buttons; varied by changing some of the last seconds before.
    Run {
        file: Vec<u8>,
        at_s: f64,
        vary_s: f64,
    },
}

pub struct Setup {
    pub course: Arc<Course>,
    pub kit: Kit,
    /// Every try begins like this one, then drives the lead.
    pub first: Car,
    pub lead: Vec<Buttons>,
    /// The buttons from before the countdown up to `first`: they belong to every ghost.
    pub(crate) before: Vec<Buttons>,
    distances: u32,
}

/// For tries whose buttons nobody asks for.
struct Nowhere;

impl Rows for Nowhere {
    fn write(&mut self, _: usize, _: usize, _: u32) {}
}

impl Setup {
    pub fn new(
        track: &str,
        rom: Option<PathBuf>,
        asked: &Asked,
        start: &Start,
    ) -> Result<Self, String> {
        let course = Course::load(track, rom.as_deref())?;
        let kit = Kit::new(asked, &course.world.track)?;
        let way = course.way(asked.distances)?;
        let world = &course.world;
        let go = at_the_go(world).map_err(|e| e.to_string())?;
        let first = Car::new(world, way, &course.tree, &go, 0, Began::Countdown);
        let (first, before, lead) = match start {
            Start::Countdown => (first, vec![Buttons::NONE; COUNTDOWN], vec![]),
            Start::Run { file, at_s, vary_s } => {
                let buttons = buttons_of(file, world)?;
                let at = COUNTDOWN + (*at_s * f64::from(UPDATES_PER_S)).round() as usize;
                let vary = (*vary_s * f64::from(UPDATES_PER_S)).round() as usize;
                if *at_s < 0.0 || at > buttons.len() {
                    let long =
                        buttons.len().saturating_sub(COUNTDOWN) as f64 / f64::from(UPDATES_PER_S);
                    return Err(format!(
                        "this run is {long:.2} s long: at_s cannot be {at_s}"
                    ));
                }
                let there = drive(world, &buttons[..at])?;
                let there = there.state();
                if there.race.finished || there.race.finish_time != 0 || there.stopped.is_some() {
                    return Err(format!("{at_s} s into this run it has finished already"));
                }
                let from = at.saturating_sub(vary).max(COUNTDOWN);
                // Driven up to there, because in the middle of a jump nobody knows how far it is: then the last known distance counts.
                let first = first.driven(world, way, &course.tree, &buttons[..from])?;
                (first, buttons[..from].to_vec(), buttons[from..at].to_vec())
            }
        };
        Ok(Self {
            kit,
            first,
            lead,
            before,
            distances: asked.distances,
            course,
        })
    }

    pub fn given(&self) -> Result<Given<'_>, String> {
        Ok(Given {
            world: &self.course.world,
            kit: &self.kit,
            way: self.course.way(self.distances)?,
            tree: &self.course.tree,
            first: &self.first,
            lead: &self.lead,
        })
    }

    /// Entries that a row of buttons needs for the longest try.
    pub fn row(&self) -> usize {
        self.kit.kept as usize / self.kit.steps as usize
            + self.lead.len()
            + self.kit.vary as usize
            + 3
    }

    /// The chances of `tries` cars whose tries all begin differently, for a test that is the same for every agent; and how many of them really
    /// do, should there not be as many beginnings. What the agent can do and how often it decides is not in it.
    pub fn openings(&self, seed: u64, tries: usize) -> Result<(Vec<u64>, usize), String> {
        let given = self.given()?;
        let mut known = std::collections::HashSet::new();
        let (mut out, mut again) = (Vec::new(), Vec::new());
        for k in 0..(tries * 50) as u64 {
            if out.len() == tries {
                break;
            }
            let mut car = self.first;
            car.random = mix(seed.wrapping_add(k));
            let chance = car.random;
            car.begin(given, &mut Nowhere);
            if known.insert(fingerprint(&car.state)) {
                out.push(chance);
            } else {
                again.push(chance);
            }
        }
        let different = out.len();
        out.extend(again.iter().cycle().take(tries - different));
        Ok((out, different))
    }

    /// A try as a ghost file, when its buttons, driven again, lead to the state it ended in.
    pub fn ghost(
        &self,
        began: Began,
        told: &Told,
        buttons: &[Buttons],
        about: &About,
    ) -> Result<Vec<u8>, String> {
        if began == Began::Placed {
            return Err(
                "this car was put on the road, and no buttons lead there: it cannot become a ghost"
                    .into(),
            );
        }
        let mut all = self.before.clone();
        all.extend(buttons);
        let mut drive = drive(&self.course.world, &all)?;
        if !self.is_same(
            &drive,
            self.before.len() + told.updates as usize,
            &told.last,
        ) {
            return Err(
                "the drive is not the same when it is driven again: a mistake in this program"
                    .into(),
            );
        }
        if told.end == End::Finished {
            // Until the race is over, as in the game.
            drive
                .extend(&[Buttons::NONE; 100])
                .map_err(|e| e.to_string())?;
            drive.advance(usize::MAX);
        }
        write_ghost_of_program(&drive, about).map_err(|e| e.to_string())
    }

    /// Whether a drive has this state after so many updates.
    fn is_same(&self, drive: &Drive, updates: usize, last: &State) -> bool {
        let Some(mut state) = drive.state_at(updates) else {
            return false;
        };
        if last.stopped.is_some() {
            // The update that could not be driven is not in the drive.
            let buttons = drive.buttons().get(updates).copied().unwrap_or_default();
            let _ = step(&self.course.world, &mut state, buttons, &mut ());
        }
        state == *last
    }
}

/// Buttons, driven from before the countdown on.
fn drive(world: &World, buttons: &[Buttons]) -> Result<Drive, String> {
    let mut drive = Drive::new(world.clone(), RunStart::default());
    drive.extend(buttons).map_err(|e| e.to_string())?;
    drive.advance(usize::MAX);
    Ok(drive)
}

fn buttons_of(file: &[u8], world: &World) -> Result<Vec<Buttons>, String> {
    let ghost = Ghost::decode(file).map_err(|e| format!("this is no ghost: {e}"))?;
    let Extra::Good(block) = read_extra(file, &ghost) else {
        return Err("this ghost has no buttons in it, as all from the game itself, medals included: only a drive made with the toolkit or by an agent has".into());
    };
    if block.sim_version != SIM_VERSION {
        return Err(format!(
            "this run was driven with version {} of the simulation, this is {SIM_VERSION}: its buttons may lead elsewhere",
            block.sim_version
        ));
    }
    if let Err(misfit) = block.fits(world) {
        return Err(match misfit {
            Misfit::Track => "this run was driven on another track".into(),
            other => format!(
                "this run was driven on the track with something else in it ({other:?}): its buttons would lead elsewhere"
            ),
        });
    }
    if block.start != RunStart::default() {
        return Err("this run began after another one, with something held or seen: only runs from a fresh start can be used".into());
    }
    Ok(block.buttons)
}
