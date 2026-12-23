//! What becomes of a drive: how it is made a ghost of the project, and that none is lost by mistake.
//!
//! - The person's **last finished drive** that they have not kept is held ([`State::last`]), whatever took it away: a restart, going back over
//!   the finish, another track, a closed game.
//! - A kept drive that Ctrl+Z has taken away can come back ([`State::undone`]).
//! - Kept drives that are nowhere but here have to be named before they go ([`State::unsaved`]). When a game is closed they are set aside, and they are
//!   back as soon as a game is open again.

use std::collections::BTreeSet;
use std::sync::Arc;

use tmds_core::ghosts::Ghost;
use tmds_core::tracks::TrackSource;

use crate::document::{Document, EditCx, Part, Value, Whose};
use crate::drive::{Driving, Grade, file_of};
use crate::error::{Error, Kind};
use crate::history::{By, Caller};
use crate::names::GhostKey;
use crate::race::{Driver, Origin};
use crate::session::{Session, State};

/// Kept drives of one track that stay shown. Of more, the oldest are switched off: they would fill the track, and the list still has them.
const SHOWN: usize = 5;

/// A drive that is over and is no ghost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastDrive {
    pub track: TrackSource,
    pub time_raw: Option<i32>,
    pub won: Option<Grade>,
    /// It has been a ghost, with this number and name.
    pub was: Option<(u32, Arc<str>)>,
    pub skin: u8,
    /// Its driver has seen its end and left it without keeping it.
    pub declined: bool,
    file: Arc<[u8]>,
}

/// For tests.
#[cfg(any(test, feature = "made-up"))]
impl LastDrive {
    pub(crate) fn like(s: &State, number: u32) -> Option<Self> {
        let file = s.doc.file(number)?;
        Some(Self {
            track: file.track,
            time_raw: None,
            won: None,
            was: None,
            skin: 0,
            declined: false,
            file: Arc::clone(&file.bytes),
        })
    }

    pub(crate) fn once(mut self, number: u32, name: &str) -> Self {
        self.was = Some((number, name.into()));
        self
    }
}

impl LastDrive {
    /// Tells one from another.
    pub fn id(&self) -> usize {
        self.file.as_ptr() as usize
    }
}

/// What a closed game leaves behind: the parts of a kept drive.
pub(crate) struct Parked {
    number: u32,
    parts: Vec<(Part, Value)>,
}

/// The drives of this session.
#[derive(Default)]
pub(crate) struct Drives {
    pub parked: Vec<Parked>,
}

impl State {
    /// What would be gone with this window, in words: kept drives that are in no file and in no library, runs that were changed, and a finished one that nobody has
    /// decided about.
    pub fn unsaved(&self) -> Vec<String> {
        let kept = self.unsaved.iter().filter(|n| self.doc.has(**n));
        let changed = self.changed_runs();
        let kept: BTreeSet<u32> = kept.copied().chain(changed).collect();
        let name = |n: u32| {
            let key = GhostKey::Number(n);
            let name = self.doc.name(key).map(str::to_owned);
            name.unwrap_or_else(|| key.to_string())
        };
        let mut all: Vec<String> = kept.into_iter().map(name).collect();
        let waits = self.last.as_ref().is_some_and(|l| !l.declined);
        let is_over = self.persons_finish().is_some();
        if waits || is_over {
            all.push("your last drive".into());
        }
        all
    }

    /// Whether [`State::unsaved`] has anything.
    pub fn has_unsaved(&self) -> bool {
        let last = self.last.as_ref();
        self.unsaved.iter().any(|n| self.doc.has(*n))
            || self.changed_runs().next().is_some()
            || last.is_some_and(|l| !l.declined)
            || self.persons_finish().is_some()
    }

    /// The newest kept drive that is there.
    pub fn newest_drive(&self) -> Option<u32> {
        let mut all = self.drives.iter().rev();
        all.find(|n| self.doc.file(**n).is_some()).copied()
    }

    /// The person is at the wheel, has finished, and has not kept it.
    fn persons_finish(&self) -> Option<i32> {
        let w = self.drive.wheel()?;
        let open = w.who == Caller::Person && !w.is_kept;
        open.then(|| w.finish_raw()).flatten()
    }
}

impl Session {
    /// The day, in UTC, as days since 1970-01-01. Kept drives have it in their file. Without it they have none: nobody can add it truthfully
    /// later.
    pub fn set_today(&mut self, days: Option<u32>) {
        self.state_mut().today = days;
    }

    /// Before the drive goes: a finished one that is not kept is held.
    pub(crate) fn hold_finished(&mut self, declined: bool) {
        if let Some(last) = self.finished(declined) {
            self.state_mut().last = Some(last);
        }
    }

    pub(crate) fn finished(&self, declined: bool) -> Option<LastDrive> {
        let s = self.state();
        let time = s.persons_finish()?;
        let race = s.race.as_ref()?;
        let w = s.drive.wheel()?;
        // A finished drive can always be written.
        let file = file_of(w, s.today).ok()?;
        Some(LastDrive {
            track: race.source,
            time_raw: Some(time),
            won: race.grade(time),
            was: None,
            skin: w.skin,
            declined,
            file: file.into(),
        })
    }

    /// Makes a ghost of the project out of what is driven, as an edit of its own.
    pub(crate) fn keep(&mut self, by: By, name: Option<Arc<str>>) -> Result<GhostKey, Error> {
        let Driving::At(w) = &self.state().drive else {
            return Err(Error::needs("drive", "nobody is driving"));
        };
        if let Some(n) = w.run.filter(|n| self.state().doc.run(*n).is_some()) {
            let key = self.keep_in_run(by, n, name)?;
            if let Driving::At(w) = &mut self.state_mut().drive {
                w.is_kept = true;
            }
            return Ok(key);
        }
        let race = self.state().race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let drive = LastDrive {
            track: race.source,
            time_raw: None,
            won: None,
            was: None,
            skin: w.skin,
            declined: false,
            file: file_of(w, self.state().today)?.into(),
        };
        let key = self.keep_file(by, &drive, name)?;
        if let Driving::At(w) = &mut self.state_mut().drive {
            w.is_kept = true;
        }
        Ok(key)
    }

    pub(crate) fn keep_last(&mut self, by: By, name: Option<Arc<str>>) -> Result<GhostKey, Error> {
        let last = self.state().last.clone();
        let last = last.ok_or_else(|| Error::needs("drive", "there is no last drive"))?;
        let key = self.keep_file(by, &last, name)?;
        self.state_mut().last = None;
        Ok(key)
    }

    pub(crate) fn bring_back(&mut self, by: By) -> Result<GhostKey, Error> {
        let last = self.state().undone.clone();
        let last = last.ok_or_else(|| Error::needs("drive", "no kept drive was taken away"))?;
        let key = self.keep_file(by, &last, None)?;
        self.state_mut().undone = None;
        Ok(key)
    }

    fn keep_file(
        &mut self,
        by: By,
        drive: &LastDrive,
        name: Option<Arc<str>>,
    ) -> Result<GhostKey, Error> {
        let ghost = Ghost::decode(&drive.file);
        let ghost = ghost.map_err(|e| Error::new(Kind::Internal, e.to_string()))?;
        let race = self.state().race.as_ref();
        let race = race.filter(|r| r.source == drive.track);
        let driver = match race.and_then(|r| r.track.as_ref()) {
            Some(t) => Driver::on_track(ghost, t, Origin::Brought)
                .map_err(|e| Error::new(Kind::Internal, e))?,
            None => Driver::from(ghost, None, Origin::Brought),
        };
        // One that comes back is the same ghost: its number was never given to another.
        let (number, old_name) = match &drive.was {
            Some((n, name)) if !self.state().doc.has(*n) => (*n, Some(Arc::clone(name))),
            _ => (self.next_ghost(), None),
        };
        let words = format!("Keep {}", GhostKey::Number(number));
        let name = name.or(old_name);
        let name = name.unwrap_or_else(|| format!("Drive {number}").into());
        let hide = self.too_many(drive.track);
        let key = self.add_ghost(
            by,
            &words,
            number,
            name,
            &drive.file,
            drive.track,
            driver,
            Some(drive.skin),
            &hide,
        )?;
        self.has_drive(number);
        Ok(key)
    }

    /// A drive or a run has become the ghost with this number.
    pub(crate) fn has_drive(&mut self, number: u32) {
        self.has_ghost(number);
        let s = self.state_mut();
        s.drives.insert(number);
        s.unsaved.insert(number);
    }

    /// The kept drives of this track that are switched off when one more comes: the oldest.
    pub(crate) fn too_many(&self, track: TrackSource) -> Vec<u32> {
        let s = self.state();
        let shown = |n: &&u32| {
            let here = s.doc.file(**n).is_some_and(|f| f.track == track);
            here && s.doc.shown(**n)
        };
        let shown: Vec<u32> = s.drives.iter().filter(shown).copied().collect();
        shown[..(shown.len() + 1).saturating_sub(SHOWN)].to_vec()
    }

    /// Undo has changed the document: a kept drive that is gone by that can come back.
    pub(crate) fn look_for_undone(&mut self, was: &Document) {
        let s = self.state();
        let mut gone = s.drives.iter().filter(|n| was.has(**n) && !s.doc.has(**n));
        let Some(n) = gone.next_back().copied() else {
            return;
        };
        let Some(file) = was.file(n) else { return };
        let name = was.name(GhostKey::Number(n)).unwrap_or_default();
        let undone = LastDrive {
            track: file.track,
            time_raw: file.time_raw().and_then(|t| i32::try_from(t).ok()),
            won: None,
            was: Some((n, name.into())),
            skin: was.skin(Whose::Own(n)).unwrap_or(0),
            declined: true,
            file: Arc::clone(&file.bytes),
        };
        self.state_mut().undone = Some(undone);
    }

    /// The person has it as a file now.
    pub fn mark_saved(&mut self, number: u32) {
        self.state_mut().unsaved.remove(&number);
    }

    /// The game is closed: its kept drives are set aside.
    pub(crate) fn park(&mut self) {
        let s = self.state();
        let parked = |n: &u32| {
            let parts = s.doc.parts_of(*n);
            let parts = parts.filter_map(|p| Some((p, s.doc.get(p)?.clone())));
            Parked {
                number: *n,
                parts: parts.collect(),
            }
        };
        let there = s.drives.iter().filter(|n| s.doc.file(**n).is_some());
        let mut all: Vec<Parked> = there.map(parked).collect();
        // Of a run what it comes to: a ghost with these buttons, from which it can be edited again.
        let runs: Vec<Parked> = s
            .changed_runs()
            .filter_map(|n| self.parked_run(n))
            .collect();
        let numbers: Vec<u32> = runs.iter().map(|r| r.number).collect();
        all.extend(runs);
        self.drives.parked.append(&mut all);
        let s = self.state_mut();
        s.drives.extend(&numbers);
        s.unsaved.extend(&numbers);
    }

    fn parked_run(&self, number: u32) -> Option<Parked> {
        let file = self.run_as_ghost(number)?;
        let doc = &self.state().doc;
        let parts = doc.parts_of(number).filter_map(|p| {
            let value = match p {
                Part::Run(_) => return None,
                _ => doc.get(p)?.clone(),
            };
            Some((p, value))
        });
        let mut parts: Vec<(Part, Value)> = parts.collect();
        parts.push((Part::File(number), Value::Ghost(file.into())));
        Some(Parked { number, parts })
    }

    /// A game is open again: the drives that were set aside are back. No step of anybody: Ctrl+Z does not take them away.
    pub fn bring_drives_back(&mut self) {
        let parked = std::mem::take(&mut self.drives.parked);
        if parked.is_empty() {
            return;
        }
        let back = |cx: &mut EditCx| {
            for p in &parked {
                for (part, value) in &p.parts {
                    cx.set(*part, Some(value.clone()));
                }
            }
            Ok(())
        };
        if let Err(e) = self.edit_at_start("Drives", back) {
            debug_assert!(false, "they were sound: {e}");
        }
    }

    /// Everything is to be forgotten, drives as well.
    pub fn forget_drives(&mut self) {
        self.drives = Drives::default();
        let s = self.state_mut();
        s.last = None;
        s.undone = None;
        s.drives = BTreeSet::new();
        s.unsaved = BTreeSet::new();
    }

    /// The kept drives that wait for a game, and those of the open one.
    pub fn drive_names(&self) -> Vec<String> {
        let parked = self.drives.parked.iter().map(|p| {
            let name = p.parts.iter().find(|(p, _)| matches!(p, Part::Name(_)));
            match name {
                Some((_, Value::Text(t))) => t.to_string(),
                _ => GhostKey::Number(p.number).to_string(),
            }
        });
        let mut all: Vec<String> = parked.collect();
        let s = self.state();
        let there = s.drives.iter().filter(|n| s.doc.has(**n)).copied();
        let there: BTreeSet<u32> = there.chain(s.changed_runs()).collect();
        let names = there.into_iter().map(|n| {
            let key = GhostKey::Number(n);
            s.doc
                .name(key)
                .map_or_else(|| key.to_string(), str::to_owned)
        });
        all.extend(names);
        all
    }

    /// A program is gone: whatever it was driving is, too, and the wheel is free.
    pub fn caller_left(&mut self, who: Caller) {
        if who != Caller::Person && self.state().drive.who() == Some(who) {
            self.leave_the_wheel(true);
            self.turned();
        }
    }
}
