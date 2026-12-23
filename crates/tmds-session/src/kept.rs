//! What becomes of a drive: how it is made a ghost of the project, and that none is lost by mistake.
//!
//! - The person's **last finished drive** that they have not kept is held ([`State::last`]), whatever took it away: a restart, going back over
//!   the finish, another track, a closed game. On the same track a slower one never takes the place of a faster one.
//! - Kept drives that Ctrl+Z has taken away can come back ([`State::undone`]), until the person lets them go.
//! - Kept drives that are nowhere but here have to be named before they go ([`State::unsaved`]). When a game is closed they are set aside, and they are
//!   back as soon as a game is open again.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use tmds_core::ghosts::Ghost;
use tmds_core::tracks::TrackSource;

use crate::document::{Document, EditCx, Part, Value, Whose};
use crate::drive::{Driving, Grade, file_of};
use crate::error::{Error, Kind};
use crate::history::{By, Caller};
use crate::names::GhostKey;
use crate::race::{Driver, Origin};
use crate::runs::Run;
use crate::session::{Session, State};

/// Kept drives of one track that stay shown. Of more, the oldest are switched off: they would fill the track, and the list still has them.
const SHOWN: usize = 5;

/// Where the host has a ghost of the project ([`Session::set_stored`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// It is being written.
    Waits,
    /// It is there the next time.
    Kept,
    /// Only here. `can`: it could be kept.
    Open { can: bool },
}

/// What a drive is called if nobody says: `Drive 7`.
const DRIVE: &str = "Drive ";

/// The number in such a name.
pub fn drive_number(name: &str) -> Option<u32> {
    name.strip_prefix(DRIVE)?.parse().ok()
}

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
    /// Those of them that do not come back with a game ([`Session::set_waiting`]).
    pub dropped: BTreeSet<u32>,
}

impl State {
    /// What would be gone with this window, in words: kept drives that are in no file and in no library, runs that were changed, undone drives,
    /// and a finished one that nobody has decided about.
    pub fn unsaved(&self) -> Vec<String> {
        let kept = self.unsaved.iter().filter(|n| self.doc.file(**n).is_some());
        let changed = self.unsaved_runs();
        let kept: BTreeSet<u32> = kept.copied().chain(changed).collect();
        let name = |n: u32| {
            let key = GhostKey::Number(n);
            let name = self.doc.name(key).map(str::to_owned);
            name.unwrap_or_else(|| key.to_string())
        };
        let mut all: Vec<String> = kept.into_iter().map(name).collect();
        all.extend(self.undone_only_here().map(str::to_owned));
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
        self.unsaved.iter().any(|n| self.doc.file(*n).is_some())
            || self.unsaved_runs().next().is_some()
            || last.is_some_and(|l| !l.declined)
            || self.persons_finish().is_some()
            || self.undone_only_here().next().is_some()
    }

    /// The names of undone drives that the person does not have as files.
    fn undone_only_here(&self) -> impl Iterator<Item = &str> {
        let was = self.undone.iter().filter_map(|u| u.was.as_ref());
        was.filter(|(n, _)| !self.saved.contains(n))
            .map(|(_, name)| &**name)
    }

    /// Where the host has this ghost, if it looks after it.
    pub fn stored(&self, number: u32) -> Option<Stored> {
        self.stored.get(&number).copied()
    }

    /// The drive or run that was kept last, if it is there, and how many had been kept by then: the same one can be kept again.
    pub fn kept_last(&self) -> Option<(u64, u32)> {
        let there = |k: &(u64, u32)| self.doc.file(k.1).is_some();
        self.kept_last.filter(there)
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
            self.hold(last);
        }
    }

    /// A finished drive that nobody has kept. On one track the faster one stays, and of two as fast as each other the earlier one.
    pub(crate) fn hold(&mut self, new: LastDrive) {
        let held = &mut self.state_mut().last;
        match held {
            Some(old)
                if old.track == new.track
                    && old.time_raw.is_some_and(|t| Some(t) <= new.time_raw) =>
            {
                // Nobody has decided about it as long as they go on.
                old.declined &= new.declined;
            }
            _ => *held = Some(new),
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
        let last = self.state().undone.last().cloned();
        let last = last.ok_or_else(|| Error::needs("drive", "no kept drive was taken away"))?;
        let key = self.keep_file(by, &last, None)?;
        self.state_mut().undone.pop();
        Ok(key)
    }

    /// This file is there again in another way: nobody has to bring it back.
    pub fn came_back(&mut self, file: &[u8]) {
        self.state_mut().undone.retain(|u| *u.file != *file);
    }

    /// The person does not want them back.
    pub fn let_undone_go(&mut self) {
        self.state_mut().undone.clear();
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
        let name = name.unwrap_or_else(|| format!("{DRIVE}{}", self.next_name()).into());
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
        s.kept_last = Some((s.kept_last.map_or(1, |k| k.0 + 1), number));
        s.drives.insert(number);
        if !s.saved.contains(&number) {
            s.unsaved.insert(number);
        }
    }

    /// One more than the highest number that a drive has in its name, here or in the host's storage.
    fn next_name(&self) -> u32 {
        let s = self.state();
        let here = s.doc.own_ghosts().filter_map(|(n, _)| {
            let name = s.doc.name(GhostKey::Number(n))?;
            drive_number(name)
        });
        here.max().unwrap_or(0).max(s.named).saturating_add(1)
    }

    /// The host has drives with names up to this number in its storage.
    pub fn drives_are_named(&mut self, up_to: u32) {
        self.state_mut().named = up_to;
    }

    /// The kept drives of this track that are switched off when one more comes: the oldest.
    pub(crate) fn too_many(&self, track: TrackSource) -> Vec<u32> {
        let s = self.state();
        let shown = |n: &&u32| {
            let here = s.doc.file(**n).is_some_and(|f| f.track == track);
            here && s.doc.shown(**n)
        };
        let all: BTreeSet<u32> = s.drives.union(&s.brought).copied().collect();
        let shown: Vec<u32> = all.iter().filter(shown).copied().collect();
        shown[..(shown.len() + 1).saturating_sub(SHOWN)].to_vec()
    }

    /// Undo has changed the document: kept drives that are gone by that can come back.
    pub(crate) fn look_for_undone(&mut self, was: &Document) {
        let s = self.state();
        let gone = s.drives.iter().filter(|n| was.has(**n) && !s.doc.has(**n));
        let undone = gone.filter_map(|&n| {
            let file = was.file(n)?;
            let name = was.name(GhostKey::Number(n)).unwrap_or_default();
            Some(LastDrive {
                track: file.track,
                time_raw: file.time_raw().and_then(|t| i32::try_from(t).ok()),
                won: None,
                was: Some((n, name.into())),
                skin: was.skin(Whose::Own(n)).unwrap_or(0),
                declined: true,
                file: Arc::clone(&file.bytes),
            })
        });
        let undone: Vec<LastDrive> = undone.collect();
        self.state_mut().undone.extend(undone);
    }

    /// The person has it as a file now.
    pub fn mark_saved(&mut self, number: u32) {
        let s = self.state_mut();
        s.saved.insert(number);
        s.unsaved.remove(&number);
    }

    /// The person has a run as a file now, as it was when they asked for that. What the file does not hold, the buttons behind an early end, is still
    /// nowhere but here.
    pub fn mark_run_saved(&mut self, number: u32, run: &Arc<Run>) {
        let s = self.state_mut();
        if s.driven(number).is_some_and(|d| d.is_whole()) {
            s.saved_runs.insert(number, Arc::clone(run));
        }
    }

    /// The host tells where it has a ghost. `is_only_one`: if it is not kept, there is no other copy of it that anybody knows of.
    pub fn set_stored(&mut self, number: u32, stored: Stored, is_only_one: bool) {
        let s = self.state_mut();
        s.stored.insert(number, stored);
        if stored != Stored::Kept && is_only_one && !s.saved.contains(&number) {
            s.unsaved.insert(number);
        } else {
            s.unsaved.remove(&number);
        }
    }

    /// The same for a drive that waits for a game. `None`: the host has it no more, as somebody has closed or forgotten it. Then it does not come
    /// back with the game, unless the host has it again before.
    pub fn set_waiting(&mut self, number: u32, stored: Option<Stored>, is_only_one: bool) {
        let Some(stored) = stored else {
            self.drives.dropped.insert(number);
            self.state_mut().unsaved.remove(&number);
            return;
        };
        self.drives.dropped.remove(&number);
        self.set_stored(number, stored, is_only_one);
    }

    /// How many ghosts of the open track the host has besides those that are here.
    pub fn set_older(&mut self, count: usize) {
        self.state_mut().older = count;
    }

    /// The game is closed: its kept drives are set aside, but for those that the host has stored and brings again.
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
        let there = there.filter(|n| s.stored(**n) != Some(Stored::Kept));
        let mut all: Vec<Parked> = there.map(parked).collect();
        // A run as it is, with buttons that are not driven, too: it may end early now, and that is just what somebody is about to change.
        all.extend(s.changed_runs().map(|n| parked(&n)));
        self.drives.parked.append(&mut all);
    }

    /// A game is open again: the drives that were set aside are back. No step of anybody: Ctrl+Z does not take them away.
    pub fn bring_drives_back(&mut self) {
        let mut parked = std::mem::take(&mut self.drives.parked);
        let dropped = std::mem::take(&mut self.drives.dropped);
        parked.retain(|p| !dropped.contains(&p.number));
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
        // The host looks after them again.
        for p in &parked {
            self.has_ghost(p.number);
        }
    }

    /// Everything is to be forgotten, drives as well.
    pub fn forget_drives(&mut self) {
        self.drives = Drives::default();
        let s = self.state_mut();
        s.last = None;
        s.undone = Vec::new();
        s.drives = BTreeSet::new();
        s.unsaved = BTreeSet::new();
        s.saved = BTreeSet::new();
        s.stored = BTreeMap::new();
        s.brought = BTreeSet::new();
        s.named = 0;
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

    /// [`State::unsaved`], and before them the drives that wait for a game.
    pub fn unsaved(&self) -> Vec<String> {
        let names = self.drives.parked.iter().filter(|p| self.is_only_here(p));
        let names = names.map(|p| {
            let name = p
                .parts
                .iter()
                .find_map(|(part, value)| match (part, value) {
                    (Part::Name(_), Value::Text(t)) => Some(t.to_string()),
                    _ => None,
                });
            name.unwrap_or_else(|| GhostKey::Number(p.number).to_string())
        });
        names.chain(self.state().unsaved()).collect()
    }

    /// Whether [`Session::unsaved`] has anything.
    pub fn has_unsaved(&self) -> bool {
        self.state().has_unsaved() || self.drives.parked.iter().any(|p| self.is_only_here(p))
    }

    fn is_only_here(&self, p: &Parked) -> bool {
        let s = self.state();
        let run = p.parts.iter().find_map(|(_, value)| match value {
            Value::Run(run) => Some(run),
            _ => None,
        });
        match run {
            Some(run) => !s.is_run_saved(p.number, run),
            None => s.unsaved.contains(&p.number),
        }
    }

    /// A program is gone: whatever it was driving is, too, and the wheel is free.
    pub fn caller_left(&mut self, who: Caller) {
        if who != Caller::Person && self.state().drive.who() == Some(who) {
            self.leave_the_wheel(true);
            self.turned();
        }
    }
}
