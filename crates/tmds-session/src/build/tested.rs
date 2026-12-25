//! Test drives (`docs/studio/track-builder.md` 2.4): the person drives on the track that is in the builder.
//!
//! None of them is a drive like others: it is neither held nor offered, nobody is asked about it, and whoever stores finished drives gets none. Only
//! the best time on each layout stays, with the buttons it was driven with, in the track itself.
//!
//! **On a solution of a puzzle it is more than a test:** in the game that drive is the puzzle. Where finished drives are stored by themselves, such a finish is
//! stored as well ([`Wheel::solves`]). Otherwise it is as above.

use serde_json::{Value as Json, json};
use tmds_core::tracks::CustomSource;
use tmds_sim::{Buttons, DriveError, MAX_UPDATES, RunStart, SIM_VERSION, World};

use crate::drive::{Driving, Wheel};
use crate::history::Caller;
use crate::session::{Session, State};

/// What a drive tests: the track by its number, and the layout it had when the drive began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tested {
    pub number: u32,
    pub layout: [u8; 20],
    /// The track is a solution of a puzzle, finished or not.
    pub solves: bool,
}

/// A drive that has got to the finish.
#[derive(Clone, Copy, Debug)]
pub struct Finished<'a> {
    pub time_raw: u32,
    pub retries: u32,
    /// [`tmds_sim::ghost::WENT_BACK`] and the like; 0 if it was driven in one go.
    pub not_in_one_go: u32,
    pub drive: Option<&'a TestDrive>,
}

/// The buttons of a drive, and what else it takes to drive it again, to the last bit. It is a fraction of what the recording of the car would be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestDrive {
    /// The physics it was driven with.
    pub sim: u16,
    pub skin: u8,
    pub balloon: u8,
    pub start: RunStart,
    /// One for each update, the countdown included.
    pub buttons: Vec<Buttons>,
}

impl TestDrive {
    fn of(w: &Wheel, balloon: u8) -> Self {
        let d = w.drive();
        Self {
            sim: SIM_VERSION,
            skin: w.skin,
            balloon,
            start: d.attempt().start,
            buttons: d.run().to_vec(),
        }
    }

    /// Of a track's file. The buttons are pairs: which are held, and for how many updates.
    pub(super) fn json(&self) -> Json {
        let held = self.buttons.chunk_by(|a, b| a == b);
        let held: Vec<(u16, usize)> = held.map(|c| (c[0].0, c.len())).collect();
        json!({
            "sim": self.sim,
            "skin": self.skin,
            "balloon": self.balloon,
            "before": self.start.before.0,
            "ahead": self.start.piece_ahead,
            "buttons": held,
        })
    }

    /// `None` for what is no such drive, or is one that this version can't read.
    pub(super) fn read(j: &Json) -> Option<Self> {
        let number = |field: &str| j.get(field)?.as_u64();
        let mut buttons = Vec::new();
        for pair in j.get("buttons")?.as_array()? {
            let held = Buttons(pair.get(0)?.as_u64()?.try_into().ok()?);
            let count = usize::try_from(pair.get(1)?.as_u64()?).ok()?;
            if !held.is_possible() || count > MAX_UPDATES - buttons.len() {
                return None;
            }
            buttons.resize(buttons.len() + count, held);
        }
        Some(Self {
            sim: number("sim")?.try_into().ok()?,
            skin: number("skin")?.try_into().ok()?,
            balloon: number("balloon")?.try_into().ok()?,
            start: RunStart {
                before: Buttons(number("before")?.try_into().ok()?),
                piece_ahead: number("ahead")?.try_into().ok()?,
            },
            buttons,
        })
    }

    /// The drive once more, not driven yet.
    ///
    /// # Errors
    /// Its buttons can't be driven on this track.
    pub fn again(&self, world: World) -> Result<tmds_sim::Drive, DriveError> {
        let ahead = self.start.piece_ahead;
        let is_there = usize::from(ahead) < world.track.pieces.len();
        if !is_there && ahead != tmds_sim::NO_PIECE {
            return Err(DriveError::NoSuchPiece);
        }
        let mut d = tmds_sim::Drive::new(world, self.start);
        d.extend(&self.buttons)?;
        Ok(d)
    }

    /// Whether it still takes this time with the physics of this version, on the same track as then.
    fn still_takes(&self, time_raw: u32, world: &World) -> bool {
        self.sim == SIM_VERSION
            || self.again(world.clone()).is_ok_and(|mut d| {
                d.advance(usize::MAX);
                d.finish_time().map(i32::unsigned_abs) == Some(time_raw)
            })
    }
}

impl State {
    /// What a drive of this caller would test: the open race is on the track in the builder, as it is now.
    pub(crate) fn tested_by(&self, who: Caller) -> Option<Tested> {
        let number = self.building.open().filter(|_| who == Caller::Person)?;
        let kit = self.building.kit()?;
        let (track, record) = (self.doc.built(number)?, self.building.record(number)?);
        let layout = kit.fingerprint(track);
        let on = self.race.as_ref()?.source;
        let is_it = match record.solves() {
            // The same blocks as a race are another track, and so is the free copy of a puzzle.
            Some(_) => on == kit.source(track, record),
            None => on.as_custom() == Some(CustomSource::Layout(layout)),
        };
        let solves = record.solves().is_some();
        is_it.then_some(Tested {
            number,
            layout,
            solves,
        })
    }
}

impl State {
    /// The solution that the person races on, outside of the builder, as it is laid out now. Of two that are alike the first one.
    fn raced_solution(&self) -> Option<Tested> {
        self.drive.wheel().filter(|w| w.counts())?;
        let on = self.race.as_ref()?.source;
        let layout = on.puzzle().and(on.layout)?;
        let kit = self.building.kit()?;
        let mut all = self.doc.all_built();
        all.find_map(|(number, track)| {
            let record = self.building.record(number)?;
            let is_it = record.solves().is_some() && kit.source(track, record) == on;
            is_it.then_some(Tested {
                number,
                layout,
                solves: true,
            })
        })
    }
}

impl Session {
    /// A test drive has got to the finish: its time stays with the track, if it is the best one on that layout. So does that of a race on the solution of a puzzle.
    /// Once for each finish.
    pub(crate) fn note_test_drive(&mut self) {
        let is_new = |w: &Wheel| w.finish_raw().is_some() && !w.is_noted;
        if !self.state().drive.wheel().is_some_and(is_new) {
            return;
        }
        let raced = self.state().raced_solution();
        let s = self.state_mut();
        let balloon = s.race.as_ref().map_or(0, |r| r.balloon);
        let Driving::At(w) = &mut s.drive else { return };
        let (Some(t), Some(time)) = (w.tests.or(raced), w.finish_raw()) else {
            return;
        };
        if std::mem::replace(&mut w.is_noted, true) {
            return;
        }
        let Ok(time) = u32::try_from(time) else {
            return;
        };
        let drive = TestDrive::of(w, balloon);
        let new = Finished {
            time_raw: time,
            retries: w.respawns_at_the_end(),
            not_in_one_go: w.not_in_one_go,
            drive: Some(&drive),
        };
        let world = w.world().clone();
        if let Some(r) = s.building.records.get_mut(&t.number) {
            // What another version of the physics has let somebody drive counts only if it still can be driven.
            r.times.retain(|old| {
                let still = |d: TestDrive| d.still_takes(old.time_raw, &world);
                old.layout != t.layout || old.drive().is_none_or(still)
            });
        }
        self.add_time_on(t.number, t.layout, &new);
    }
}
