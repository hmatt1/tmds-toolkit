//! What becomes of a drive: how it is made a ghost of the project, and that none is lost by mistake.
//!
//! - The person's **last and fastest finished drive** of each track that they have not kept are held ([`hold`]), whatever took them away: a restart,
//!   going back over the finish, another track, a closed game. Those that they have left on purpose, too: they are offered, but nobody is asked about them.
//! - Kept drives that Ctrl+Z has taken away can come back ([`State::undone`]), until the person lets them go.
//! - Kept drives that are nowhere but here have to be named before they go ([`State::unsaved`]). When a game is closed they are set aside, and they are
//!   back as soon as a game is open again.
//! - A test drive on the track in the builder is none of all these ([`crate::build::TestDrive`]), but for the finish of a puzzle where finished drives are
//!   stored by themselves ([`Wheel::solves`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use tmds_core::ghosts::Ghost;
use tmds_core::tracks::TrackSource;

use crate::document::{Document, EditCx, Part, Value, Whose};
use crate::drive::{Driving, Grade, Wheel, file_of};
use crate::error::{Error, Kind};
use crate::history::{By, Caller};
use crate::names::{GhostKey, track_title};
use crate::race::{Driver, Origin, Race};
use crate::runs::Run;
use crate::score::{Retries, Score};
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
    /// In the recycle bin: not there the next time, and not lost.
    Binned,
    /// Only here. `can`: it could be kept.
    Open { can: bool },
}

/// What a drive is called if nobody says: `Drive 7`.
pub(crate) const DRIVE: &str = "Drive ";

/// The number in such a name.
pub fn drive_number(name: &str) -> Option<u32> {
    name.strip_prefix(DRIVE)?.parse().ok()
}

/// A drive that is over and is no ghost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastDrive {
    pub track: TrackSource,
    pub time_raw: Option<i32>,
    /// On a platform track, where they count.
    pub retries: Option<u32>,
    pub won: Option<Grade>,
    /// It has been a ghost, with this number and name.
    pub was: Option<(u32, Arc<str>)>,
    pub skin: u8,
    /// Its driver has seen its end and left it without keeping it.
    pub declined: bool,
    /// See [`LastDrive::id`].
    pub(crate) id: u64,
    pub(crate) file: Arc<[u8]>,
}

/// For tests.
#[cfg(any(test, feature = "made-up"))]
impl LastDrive {
    pub(crate) fn like(s: &State, number: u32) -> Option<Self> {
        let file = s.doc.file(number)?;
        Some(Self {
            track: file.track,
            time_raw: None,
            retries: None,
            won: None,
            was: None,
            skin: 0,
            declined: false,
            id: 0,
            file: Arc::clone(&file.bytes),
        })
    }

    /// As if it had been driven there.
    #[must_use]
    pub fn on(mut self, track: TrackSource) -> Self {
        self.track = track;
        self
    }

    pub(crate) fn once(mut self, number: u32, name: &str) -> Self {
        self.was = Some((number, name.into()));
        self
    }
}

/// Where and how good, and whether nobody has decided about it.
#[derive(Clone, Copy)]
struct Finish {
    track: TrackSource,
    /// [`Score::rank`]: less is better.
    rank: (u64, i32),
    open: bool,
}

impl LastDrive {
    fn finish(&self) -> Finish {
        Finish {
            track: self.track,
            rank: Score {
                time_raw: self.time_raw.unwrap_or(i32::MAX),
                retries: Retries::on(&self.track, self.retries),
            }
            .rank(),
            open: !self.declined,
        }
    }

    /// Tells one that is held from all others in this window, also from those that are gone: a running number.
    pub fn id(&self) -> u64 {
        self.id
    }
}

/// What a closed game leaves behind: the parts of a kept drive.
pub(crate) struct Parked {
    number: u32,
    parts: Vec<(Part, Value)>,
    /// What of it a program has changed, and how the person had that.
    before: Vec<(Part, Option<Value>)>,
}

/// The drives of this session.
#[derive(Default)]
pub(crate) struct Drives {
    pub parked: Vec<Parked>,
    /// Those of them that do not come back with a game ([`Session::set_waiting`]).
    pub dropped: BTreeSet<u32>,
}

impl State {
    /// What would be gone with this window, in words: kept drives that are in no file and in no library, copies that are all that is left of one, runs
    /// that were changed, undone drives, and a finished one that nobody has decided about.
    pub fn unsaved(&self) -> Vec<String> {
        let kept = self.unsaved.iter().filter(|n| self.doc.file(**n).is_some());
        let changed = self.unsaved_runs();
        let kept = kept.copied().chain(changed).chain(self.lone_copies());
        let kept: BTreeSet<u32> = kept.collect();
        let name = |n: u32| {
            let key = GhostKey::Number(n);
            let name = self.doc.name(key).map(str::to_owned);
            name.unwrap_or_else(|| key.to_string())
        };
        let mut all: Vec<String> = kept.into_iter().map(name).collect();
        all.extend(self.undone_only_here().map(str::to_owned));
        let finishes = self.finishes();
        let newest_open = finishes.iter().rposition(|f| f.open);
        for i in (0..finishes.len()).filter(|i| finishes[*i].open).rev() {
            let track = finishes[i].track;
            let (last, fastest) = offered(&finishes, track);
            if last == Some(i) {
                all.push(match newest_open == Some(i) {
                    true => "your last drive".into(),
                    false => format!("your last drive on {}", track_title(&track)),
                });
            } else if fastest == Some(i) {
                let best = crate::score::best_is_called(&track);
                all.push(format!("your {best} drive on {}", track_title(&track)));
            }
        }
        match self.finished_only_here() {
            0 => {}
            1 => all.push("a finished drive".into()),
            n => all.push(format!("{n} finished drives")),
        }
        // What the person has done comes first, then what programs have.
        all.extend(self.only_here_by_programs());
        all
    }

    /// Whether [`State::unsaved`] has anything.
    pub fn has_unsaved(&self) -> bool {
        self.unsaved.iter().any(|n| self.doc.file(*n).is_some())
            || self.unsaved_runs().next().is_some()
            || self.finishes().iter().any(|f| f.open)
            || self.undone_only_here().next().is_some()
            || self.only_here_by_programs().next().is_some()
            || self.lone_copies().next().is_some()
            || self.finished_only_here() > 0
    }

    /// Whether the person is in the middle of a drive that would be gone with this window: they have driven some of it themselves, and it is not finished.
    /// Closing a window that everybody sees needs no question; a phone's "back" can leave a page by mistake.
    pub fn is_on_the_way(&self) -> bool {
        self.drive.wheel().is_some_and(|w| {
            let is_theirs = w.who == Caller::Person && w.has_begun() && w.has_been_driven();
            is_theirs && w.step_now() > 0 && w.finish_raw().is_none() && !w.is_kept
        })
    }

    /// The names of undone drives that the person does not have as files.
    fn undone_only_here(&self) -> impl Iterator<Item = &str> {
        let was = self.undone.iter().filter_map(|u| u.was.as_ref());
        let is_safe =
            |n: &u32| self.saved.contains(n) || self.is_binned(*n) || self.still_kept.contains(n);
        was.filter(move |(n, _)| !is_safe(n))
            .map(|(_, name)| &**name)
    }

    /// Whether the host still has this undone drive in its library: it could not move it, or a program has undone it.
    pub fn is_still_kept(&self, number: u32) -> bool {
        self.still_kept.contains(&number)
    }

    /// Whether this undone drive is in the host's recycle bin ([`Session::set_safe`]).
    pub fn is_binned(&self, number: u32) -> bool {
        self.binned.contains(&number)
    }

    /// Copies of ghosts whose file is nowhere else: neither on a track, nor in the host's storage, nor on the person's disk.
    fn lone_copies(&self) -> impl Iterator<Item = u32> + '_ {
        let is_lone = |n: &u32| {
            let Some(file) = self.doc.file(*n) else {
                return false;
            };
            let same = |bytes: &Arc<[u8]>| Arc::ptr_eq(bytes, &file.bytes) || *bytes == file.bytes;
            let mut others = self.doc.own_ghosts();
            !others.any(|(o, f)| !self.copies.contains_key(&o) && same(&f.bytes))
        };
        let copies = self.copies.keys().copied();
        copies
            .filter(|n| self.is_copy_only_here(*n))
            .filter(is_lone)
    }

    /// Whether this is a copy of whose file nobody outside this session knows.
    fn is_copy_only_here(&self, number: u32) -> bool {
        self.copies.get(&number) == Some(&false) && !self.saved.contains(&number)
    }

    /// The finished drives that are not kept, the one at the wheel last.
    fn finishes(&self) -> Vec<Finish> {
        let held = self.earlier.iter().chain(&self.last);
        let race = self.race.as_ref();
        let now = race.zip(self.persons_finish()).map(|(r, score)| Finish {
            track: r.source,
            rank: score.rank(),
            open: true,
        });
        held.map(LastDrive::finish).chain(now).collect()
    }

    /// The person's last finished drive that is held, and the fastest one there, if that is another ([`offered`]). Of the open track, or else of the
    /// track of the last one.
    pub fn held(&self) -> (Option<&LastDrive>, Option<&LastDrive>) {
        let all: Vec<&LastDrive> = self.earlier.iter().chain(&self.last).collect();
        let here = self.race.as_ref().map(|r| r.source);
        let of_here = all.iter().rfind(|d| Some(d.track) == here);
        let Some(there) = of_here.or(all.last()).map(|d| d.track) else {
            return (None, None);
        };
        let finishes: Vec<Finish> = all.iter().map(|d| d.finish()).collect();
        let (last, fastest) = offered(&finishes, there);
        (last.map(|i| all[i]), fastest.map(|i| all[i]))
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

    /// Whether the finish of the drive at the wheel is stored by itself, or will be as soon as there is one.
    pub fn stores_this_drive(&self) -> bool {
        let w = self.drive.wheel();
        self.stores_finished() && w.is_some_and(|w| w.counts() || w.solves())
    }

    /// The person is at the wheel, has finished, and has not kept it.
    fn persons_finish(&self) -> Option<Score> {
        persons_finish(self.drive.wheel()?, self.stores_finished())
    }
}

/// Which finished drives of a track can still be kept, of all there are, the newest last: the last one, also if it was left on purpose, and the fastest if
/// that is another.
fn offered(all: &[Finish], track: TrackSource) -> (Option<usize>, Option<usize>) {
    let there = || (0..all.len()).filter(|i| all[*i].track == track);
    // Of two that are as good, the earlier one: whoever is only as fast as the best has not beaten it.
    let fastest = there().min_by_key(|i| all[*i].rank);
    let last = there().next_back();
    (last, fastest.filter(|i| Some(*i) != last))
}

/// Holds one more finished drive. Of each track those stay that can be offered.
pub(crate) fn hold(last: &mut Option<LastDrive>, earlier: &mut Vec<LastDrive>, new: LastDrive) {
    let track = new.track;
    earlier.extend(last.take());
    earlier.push(new);
    let all: Vec<Finish> = earlier.iter().map(LastDrive::finish).collect();
    let (one, other) = offered(&all, track);
    let mut i = 0;
    earlier.retain(|d| {
        i += 1;
        d.track != track || [one, other].contains(&Some(i - 1))
    });
    *last = earlier.pop();
}

/// `are_stored`: finished drives are stored by themselves.
fn persons_finish(w: &Wheel, are_stored: bool) -> Option<Score> {
    // Whoever tries their own track twenty times is not asked twenty times what is to become of it.
    // Nor does it go into the library: this is what everything asks that stores, holds or names a finished drive.
    // A puzzle's goes there, but nobody is asked about it either.
    let counts = w.counts() || are_stored && w.solves();
    let open = counts && !w.is_kept && !w.is_handed;
    open.then(|| w.score()).flatten()
}

/// The person's finished drive, if it is not kept. `score`: its finish.
fn finished(
    race: &Race,
    w: &Wheel,
    score: Score,
    today: Option<u32>,
    declined: bool,
) -> Option<LastDrive> {
    // A finished drive can always be written.
    let file = file_of(w, today).ok()?;
    Some(LastDrive {
        track: race.source,
        time_raw: Some(score.time_raw),
        retries: score.retries.known(),
        won: race.grade_of(score),
        was: None,
        skin: w.skin,
        declined,
        id: 0,
        file: file.into(),
    })
}

impl Session {
    /// The day, in UTC, as days since 1970-01-01. Kept drives have it in their file. Without it they have none: nobody can add it truthfully
    /// later.
    pub fn set_today(&mut self, days: Option<u32>) {
        self.state_mut().today = days;
    }

    /// Before the drive goes: a finished one that is not kept is held.
    pub(crate) fn hold_finished(&mut self, declined: bool) {
        if let Some(new) = self.finished(declined) {
            self.hold(new);
        }
    }

    /// Its number. Whoever stores them by themselves holds all of them.
    pub(crate) fn hold(&mut self, new: LastDrive) -> u64 {
        let new = self.numbered(new);
        let id = new.id;
        if self.state().stores_finished() {
            self.state_mut().finished.last = Some(id);
            self.wait_to_be_written(new);
        } else {
            let s = self.state_mut();
            hold(&mut s.last, &mut s.earlier, new);
        }
        id
    }

    pub(crate) fn numbered(&mut self, new: LastDrive) -> LastDrive {
        let s = self.state_mut();
        s.held_so_far += 1;
        LastDrive {
            id: s.held_so_far,
            ..new
        }
    }

    pub(crate) fn finished(&self, declined: bool) -> Option<LastDrive> {
        let s = self.state();
        let score = s.persons_finish()?;
        finished(s.race.as_ref()?, s.drive.wheel()?, score, s.today, declined)
    }

    /// Makes a ghost of the project out of what is driven, as an edit of its own.
    pub(crate) fn keep(&mut self, by: By, name: Option<Arc<str>>) -> Result<GhostKey, Error> {
        let Driving::At(w) = &self.state().drive else {
            return Err(Error::needs("drive", "nobody is driving"));
        };
        let who = w.who;
        if let Some(n) = w.run.filter(|n| self.state().doc.run(*n).is_some()) {
            // What goes into the run is the run's. The finished drive is stored besides.
            self.hand_over();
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
            retries: None,
            won: None,
            was: None,
            skin: w.skin,
            declined: false,
            id: 0,
            file: file_of(w, self.state().today)?.into(),
        };
        let key = self.keep_file(by, &drive, name)?;
        if let GhostKey::Number(n) = key {
            self.is_driven_by(n, who);
        }
        if let Driving::At(w) = &mut self.state_mut().drive {
            w.is_kept = true;
        }
        Ok(key)
    }

    /// Whoever keeps a drive need not have driven it: the person can keep what a program has at the wheel.
    pub(crate) fn is_driven_by(&mut self, number: u32, who: Caller) {
        if matches!(who, Caller::Connection(_)) {
            self.state_mut().by_program.insert(number);
        }
    }

    /// `fastest`: that one, if it is not the last anyway.
    pub(crate) fn keep_last(
        &mut self,
        by: By,
        name: Option<Arc<str>>,
        fastest: bool,
    ) -> Result<GhostKey, Error> {
        let (last, best) = self.state().held();
        let held = best.filter(|_| fastest).or(last).cloned();
        let held = held.ok_or_else(|| Error::needs("drive", "there is no last drive"))?;
        let key = self.keep_file(by, &held, name)?;
        let s = self.state_mut();
        s.last.take_if(|d| d.id() == held.id());
        s.earlier.retain(|d| d.id() != held.id());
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

    /// The host has these undone drives in its recycle bin, or still in its library: they are not lost, and nobody is asked about them.
    pub fn set_safe(&mut self, binned: BTreeSet<u32>, still_kept: BTreeSet<u32>) {
        let s = self.state_mut();
        (s.binned, s.still_kept) = (binned, still_kept);
    }

    /// The host has deleted a ghost for good, as the person wanted. If it is still in the project it stays there. If not, neither undo nor anything
    /// else brings it back.
    pub fn is_gone_for_good(&mut self, number: u32) {
        if self.state().doc.has(number) {
            return;
        }
        self.forget_steps_of(number);
        let of_another = |u: &LastDrive| u.was.as_ref().is_none_or(|w| w.0 != number);
        self.state_mut().undone.retain(of_another);
        self.look_at_guests();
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
    pub(crate) fn next_name(&self) -> u32 {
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
                retries: None,
                won: None,
                was: Some((n, name.into())),
                skin: was.skin(Whose::Own(n)).unwrap_or(0),
                declined: true,
                id: 0,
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
        self.look_at_guests();
    }

    /// The person has a run as a file now, as it was when they asked for that. What the file does not hold, the buttons behind an early end, is still
    /// nowhere but here.
    pub fn mark_run_saved(&mut self, number: u32, run: &Arc<Run>) {
        let s = self.state_mut();
        if s.driven(number).is_some_and(|d| d.is_whole()) {
            s.saved_runs.insert(number, Arc::clone(run));
        }
        self.look_at_guests();
    }

    /// The host tells where it has a ghost. `is_only_one`: if it is not kept, there is no other copy of it that anybody knows of.
    pub fn set_stored(&mut self, number: u32, stored: Stored, is_only_one: bool) {
        let s = self.state_mut();
        let is_new = s.stored.insert(number, stored) != Some(stored);
        if stored != Stored::Kept && is_only_one && !s.saved.contains(&number) {
            s.unsaved.insert(number);
        } else {
            s.unsaved.remove(&number);
        }
        // The host says it again in every frame.
        if is_new {
            self.look_at_guests();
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

    /// The copies of ghosts that are here, also while no game is open, with their files. The host says of each whether it knows of that file
    /// ([`Session::set_copy_known`]).
    pub fn copies(&self) -> Vec<(u32, Arc<[u8]>)> {
        let s = self.state();
        let there = s.doc.own_ghosts();
        let parts = self.drives.parked.iter();
        let waiting = parts.filter_map(|p| {
            let mut files = p.parts.iter().filter_map(|(_, v)| match v {
                Value::Ghost(f) => Some((p.number, f)),
                _ => None,
            });
            files.next()
        });
        let all = there.chain(waiting);
        all.filter(|(n, _)| s.copies.contains_key(n))
            .map(|(n, f)| (n, Arc::clone(&f.bytes)))
            .collect()
    }

    /// The host has the file of this copy, or the person has it.
    pub fn set_copy_known(&mut self, number: u32, known: bool) {
        if let Some(k) = self.state_mut().copies.get_mut(&number) {
            *k = known;
        }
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
                before: self.history().before.changed_of(&s.doc, *n),
            }
        };
        let there = s.drives.iter().filter(|n| s.doc.file(**n).is_some());
        let there = there.filter(|n| s.stored(**n) != Some(Stored::Kept));
        let mut all: Vec<Parked> = there.map(parked).collect();
        // A run as it is, with buttons that are not driven, too: it may end early now, and that is just what somebody is about to change.
        all.extend(s.changed_runs().map(|n| parked(&n)));
        all.extend(s.lone_copies().map(|n| parked(&n)));
        if !crate::guests::IN_A_BROWSER {
            let held = &self.history().before;
            // What a program has taken off the track, as the person had it, if nobody else has it.
            let taken = s.guests.taken.iter().filter(|t| t.is_only_here);
            let taken = taken.map(|t| Parked {
                number: t.number,
                parts: held.parts_of(&s.doc, t.number, false),
                before: Vec::new(),
            });
            let taken: Vec<Parked> = taken.collect();
            // And runs to which it has given the buttons of what they were copied from.
            let runs = held.runs(&s.doc).into_iter().map(|(n, _)| n);
            let there = |n: &u32| s.doc.has(*n) && all.iter().all(|p| p.number != *n);
            let runs: Vec<Parked> = runs.filter(there).map(|n| parked(&n)).collect();
            all.extend(runs);
            self.state_mut()
                .unsaved
                .extend(taken.iter().map(|t| t.number));
            all.extend(taken);
        }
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
        if !crate::guests::IN_A_BROWSER {
            for p in &mut parked {
                for (part, had) in std::mem::take(&mut p.before) {
                    self.hold_before(part, had);
                }
            }
            self.look_at_guests();
        }
        // The host looks after them again, but for copies.
        for p in &parked {
            if self.state().copies.contains_key(&p.number) {
                self.took_number(p.number);
            } else {
                self.has_ghost(p.number);
            }
        }
    }

    /// Everything is to be forgotten, drives as well.
    pub fn forget_drives(&mut self) {
        self.drives = Drives::default();
        let s = self.state_mut();
        s.last = None;
        s.earlier.clear();
        s.finished.forget();
        s.rivals.forget();
        s.tries.forget();
        s.undone = Vec::new();
        s.drives = BTreeSet::new();
        s.unsaved = BTreeSet::new();
        s.saved = BTreeSet::new();
        s.stored = BTreeMap::new();
        s.binned = BTreeSet::new();
        s.still_kept = BTreeSet::new();
        s.brought = BTreeSet::new();
        s.copies = BTreeMap::new();
        s.by_program = BTreeSet::new();
        s.same_drive = BTreeMap::new();
        s.named = 0;
        s.guests = crate::guests::Guests::default();
        self.forget_programs();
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
        let there = there.chain(s.changed_runs()).chain(s.lone_copies());
        let there: BTreeSet<u32> = there.collect();
        let names = there.into_iter().map(|n| {
            let key = GhostKey::Number(n);
            s.doc
                .name(key)
                .map_or_else(|| key.to_string(), str::to_owned)
        });
        all.extend(names);
        all
    }

    /// Whether this drive waits for a game, and comes back with it.
    pub fn is_parked(&self, number: u32) -> bool {
        self.drives.parked.iter().any(|p| p.number == number)
    }

    /// [`Session::unsaved`] without finished drives that are on their way to the host: those do not go with the game.
    pub fn goes_with_the_game(&self) -> Vec<String> {
        let mut all = self.unsaved();
        let on_their_way = self.state().finished_only_here();
        all.truncate(all.len() - usize::from(on_their_way > 0));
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
            None => s.unsaved.contains(&p.number) || s.is_copy_only_here(p.number),
        }
    }

    /// A program is gone: whatever it was driving is, too, and the wheel is free.
    pub fn caller_left(&mut self, who: Caller) {
        if who != Caller::Person && self.state().drive.who() == Some(who) {
            self.leave_the_wheel(true);
            self.turned();
        }
        if who != Caller::Person {
            self.guest_left(who);
        }
    }
}
