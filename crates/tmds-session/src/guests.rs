//! Programs beside a person, in one project (`docs/studio/scripting.md` 8.1 and 8.3): what they may not do while somebody drives, and what they have
//! done to what is the person's.
//!
//! - **What somebody has chosen for themselves** ([`crate::choices`]) stays theirs. A program can set the speed or the lines; how it was before is
//!   held, and that is what the host remembers ([`Session::persons_choices`]) until the person changes the same thing.
//! - **What a program does to the person's ghosts and runs** is held part by part, with how the person had it ([`crate::before`]).
//!
//! The person can have both back ([`Session::put_back`]), or leave it so. Nothing here happens in a studio without a window: there is no person in it.

use std::collections::{BTreeMap, BTreeSet};

use crate::choices::{Changes, Choices, changes, is_about, say_the_music};
use crate::document::{Document, Part, Slot, StepId, Value};
use crate::drive::Driving;
use crate::error::{Error, Kind};
use crate::film::OffBy;
use crate::ghost_looks::GhostLook;
use crate::history::Caller;
use crate::jobs::{JobId, JobState};
use crate::kept::Stored;
use crate::names::GhostKey;
use crate::registry::{CommandKind, Spec};
use crate::runs::Run;
use crate::session::{Session, State};
use crate::sounds::Effect;

/// Something of the person's that a program has taken off the track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Taken {
    pub number: u32,
    pub name: String,
    /// It would be gone with this window: it is in no storage and in no file.
    pub is_only_here: bool,
}

/// What programs have done to what is the person's. The values themselves are in [`crate::before`].
#[derive(Default)]
pub(crate) struct Guests {
    /// What the person had chosen where a program has chosen something else since. `None`: it was as usual.
    pub before: Changes,
    pub taken: Vec<Taken>,
    /// The names of runs that a program has given other buttons, where nobody else has the person's.
    pub runs: Vec<String>,
    /// Ghosts that are only here for as long as whoever has brought them.
    pub visiting: BTreeMap<u32, Caller>,
    /// The same, where that one has gone and the ghost is still in somebody's hands.
    pub leaving: BTreeSet<u32>,
    /// How many ghosts a program has changed, at which revision that was counted.
    edited: (u64, usize),
}

/// What programs have changed that is the person's, for a line about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doings {
    /// Choices, by their names in [`crate::choices`].
    pub settings: Vec<String>,
    /// The names of ghosts that are not on the track any more.
    pub taken: Vec<String>,
    /// How many of those that are there are not as the person had them.
    pub edited: usize,
}

/// What **Leave it so** cannot decide by itself. All by the names that the person knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftToAsk {
    /// Ghosts and runs that would be gone for good.
    pub gone: Vec<String>,
    /// Ghosts of the host's storage that would get another name there, or another look, tags or a lock.
    pub renamed: Vec<String>,
    pub look_otherwise: Vec<String>,
    /// The numbers of those two.
    pub stored: Vec<u32>,
}

impl LeftToAsk {
    pub fn is_empty(&self) -> bool {
        self.gone.is_empty() && self.stored.is_empty()
    }
}

impl Doings {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

fn driving() -> Error {
    let text = "somebody is driving, and this would be in their way: wait until the drive is over";
    Error::new(Kind::Busy, text).with("why", "driving")
}

/// While the person drives, a program changes nothing that belongs to it: the ghost that they race against, the one that they have taken the wheel
/// from, and what is seen and heard of the race itself. `with`: those ghosts; `None`: they do not drive.
///
/// # Errors
/// `busy`.
pub(crate) fn check_driver(
    with: Option<&[GhostKey]>,
    who: Caller,
    mut parts: impl Iterator<Item = Part>,
) -> Result<(), Error> {
    let Some(with) = with.filter(|_| is_program(who)) else {
        return Ok(());
    };
    let is_of = |key: GhostKey| with.contains(&key);
    let is_in_the_way = |p: Part| match p {
        Part::MedalShown(m) => is_of(GhostKey::Medal(m)),
        Part::EffectOn(_) | Part::EffectOfAll(_) | Part::Line(None, _) => true,
        _ => p.ghost().is_some_and(is_of),
    };
    match parts.any(is_in_the_way) {
        true => Err(driving()),
        false => Ok(()),
    }
}

/// No program comes into a browser: there all of this is left out, and takes no room.
pub(crate) const IN_A_BROWSER: bool = cfg!(target_arch = "wasm32");

fn is_program(who: Caller) -> bool {
    !IN_A_BROWSER && matches!(who, Caller::Connection(_))
}

/// What takes longer than a moment, and stands still for a picture that somebody drives by.
const HEAVY: [&str; 11] = [
    "runs.try",
    "tracks.look",
    "tracks.get",
    "ghosts.get_path",
    "ghosts.export_csv",
    "ghosts.import_csv",
    "ghosts.preview_csv",
    "ghosts.import",
    "physics.explain",
    // The encoder is tried for it, and films wait while somebody drives.
    "video.get_plan",
    "video.export",
];

impl State {
    /// It plays, or is to, where nobody can see it: another page is open, or another view.
    pub fn plays_unseen(&self) -> bool {
        self.stage.transport.playing && self.is_race_unseen()
    }

    /// A race is open, and it is not on the screen.
    pub fn is_race_unseen(&self) -> bool {
        self.race.is_some() && self.seen.picture.is_none()
    }

    /// Whether a program has taken it off the track, and it is held for the person.
    pub fn is_taken(&self, number: u32) -> bool {
        !IN_A_BROWSER && self.guests.taken.iter().any(|t| t.number == number)
    }

    /// Those that a program has taken off the track and that are in no storage and in no file, and runs whose buttons as the person had them are nowhere else.
    pub(crate) fn only_here_by_programs(&self) -> impl Iterator<Item = String> + '_ {
        let (taken, runs): (&[Taken], &[String]) = if IN_A_BROWSER {
            (&[], &[])
        } else {
            (&self.guests.taken, &self.guests.runs)
        };
        let taken = taken.iter().filter(|t| t.is_only_here);
        let runs = runs.iter().map(|name| format!("{name}, as you had it"));
        taken.map(|t| t.name.clone()).chain(runs)
    }
}

impl Session {
    /// Whether a program may do this now. While the person drives, nothing changes what is open, played, looked at or heard; of the project
    /// [`check_driver`] keeps what belongs to their drive. Nor does anybody else move the clock while they hold it.
    ///
    /// # Errors
    /// `busy`.
    pub fn may_change(&self, who: Caller, spec: &Spec) -> Result<(), Error> {
        if !is_program(who) || self.is_without_window() {
            return Ok(());
        }
        let (method, kind) = (spec.name, spec.kind);
        let is_in_the_way =
            kind == CommandKind::View || matches!(method, "tracks.open" | "timeline.close");
        match self.state().drive.who() {
            Some(Caller::Person) if is_in_the_way => return Err(driving()),
            // Another program: its drive would be gone.
            Some(other) if other != who && method == "tracks.open" => return Err(driving()),
            _ => {}
        }
        // Nor is anything opened, turned or driven under the hands of somebody who builds a track. A program with a track of its own in the builder, or one that it was
        // let into, is in nobody's way.
        let is_theirs = self.state().drive.who() == Some(who);
        let building = &self.state().building;
        let open = building.open().and_then(|n| building.record(n));
        let block = building
            .blocks
            .open()
            .and_then(|n| building.blocks.record(n));
        let is_open = open.is_some_and(|track| !track.may_change(who))
            || block.is_some_and(|block| !block.may_change(who));
        if is_open && !is_theirs && (is_in_the_way || kind == CommandKind::Drive) {
            let text = "the person is building: wait until they have left the builder";
            return Err(Error::new(Kind::Busy, text).with("why", "building"));
        }
        if self.state().seen.held && method.starts_with("playback.") {
            let text = "the person holds the timeline";
            return Err(Error::new(Kind::Busy, text).with("why", "held"));
        }
        Ok(())
    }

    /// Whether a program may do something now that takes long, a question as well: not while the person drives.
    ///
    /// # Errors
    /// `busy`.
    pub fn may_take_long(&self, who: Caller, method: &str) -> Result<(), Error> {
        let is_persons = self.state().drive.who() == Some(Caller::Person);
        // A run that gets other buttons is driven again at once, by whatever way it gets them.
        let is_heavy = || match method {
            "edit.undo" => self.history().next_has_a_run(who, false),
            "edit.redo" => self.history().next_has_a_run(who, true),
            "runs.get" => false,
            _ => HEAVY.contains(&method) || method.starts_with("runs."),
        };
        if is_program(who) && is_persons && self.has_window() && is_heavy() {
            return Err(driving());
        }
        Ok(())
    }

    /// Whether a ghost is switched on, as the person had it before any program came.
    pub(crate) fn is_shown_for_the_person(&self, number: u32) -> bool {
        let doc = &self.state().doc;
        match self.history().before.of(doc, Part::Shown(number)) {
            None => doc.shown(number),
            // Without a word about it, it is.
            Some(had) => !matches!(
                had.as_ref().and_then(|s| s.value.as_ref()),
                Some(Value::Flag(false))
            ),
        }
    }

    /// Calls off a job that this caller has begun. What is done stays done. A film is still being made then, until whoever makes it has taken it away.
    ///
    /// # Errors
    /// There is no such job, or it is not theirs to call off.
    pub fn cancel_job(&mut self, who: Caller, job: JobId) -> Result<(), Error> {
        match self.job(job) {
            None => Err(Error::new(Kind::NotFound, "there is no such job")),
            Some(JobState::Running) if self.imports_for(job) == Some(who) => {
                self.call_off_import(job);
                Ok(())
            }
            Some(JobState::Running) if self.films_of(who).contains(&job) => {
                self.call_off_film(job, OffBy::Caller);
                Ok(())
            }
            Some(JobState::Running) => {
                let text = "this job is not one that you can call off";
                Err(Error::new(Kind::NotAllowed, text).with("why", "not_yours"))
            }
            Some(_) => Ok(()),
        }
    }

    /// What is about the person's own drives is theirs alone.
    pub(crate) fn only_for_the_person(&self, who: Caller) -> Result<(), Error> {
        if is_program(who) && self.has_window() {
            let text = "this is about the person's own drives: only they can do it, in the app";
            return Err(Error::new(Kind::NotAllowed, text).with("why", "the_persons"));
        }
        Ok(())
    }

    /// Runs something for `who`, and notes what it does to what is the person's.
    pub(crate) fn noting<T>(&mut self, who: Caller, run: impl FnOnce(&mut Self) -> T) -> T {
        let is_guest = is_program(who);
        // Of the start nobody has chosen anything.
        if IN_A_BROWSER
            || who == Caller::Start
            || self.is_without_window()
            || !is_guest && !self.has_guests_changes()
        {
            return run(self);
        }
        let driven_with = self.driven_with().filter(|_| is_guest);
        self.guard_drive(driven_with);
        let before = self.choices();
        let out = run(self);
        self.guard_drive(None);
        if is_guest {
            self.note_guest(&before);
        } else {
            self.note_person(&before);
        }
        self.look_at_guests();
        out
    }

    /// The ghosts that belong to the person's drive, if they drive.
    fn driven_with(&self) -> Option<Vec<GhostKey>> {
        let (against, over) = match &self.state().drive {
            Driving::At(w) if w.who == Caller::Person => (w.against, w.run),
            Driving::Preparing(p) if p.who == Caller::Person => (p.against, p.over.map(|o| o.0)),
            _ => return None,
        };
        let all = against.into_iter().chain(over.map(GhostKey::Number));
        Some(all.collect())
    }

    fn note_guest(&mut self, before: &Choices) {
        let now = self.choices();
        let guests = &mut self.state_mut().guests;
        for name in changes(before, &now).into_keys() {
            let was = before.get(&name).cloned();
            guests.before.entry(name).or_insert(was);
        }
        // It has put it back itself.
        guests
            .before
            .retain(|name, was| now.get(name) != was.as_ref());
    }

    /// What the person has changed is their choice, whoever has changed it before.
    fn note_person(&mut self, before: &Choices) {
        let news = changes(before, &self.choices());
        let guests = &mut self.state_mut().guests;
        guests.before.retain(|name, _| !news.contains_key(name));
    }

    /// What of the person's is not there any more, as programs have done something since.
    pub(crate) fn look_at_guests(&mut self) {
        if IN_A_BROWSER {
            return;
        }
        let (held, s) = (&self.history().before, self.state());
        let gone = held.gone(&s.doc);
        // In the recycle bin it is not lost either.
        let is_stored = |n: u32| matches!(s.stored(n), Some(Stored::Kept | Stored::Binned));
        let is_safe = |n: u32| is_stored(n) || s.saved.contains(&n);
        let runs = held.runs(&s.doc);
        // As without programs: a run that is still as what it was copied from can be made again.
        let is_lost = |n: u32, run: &Run| run.changed_from().is_some() && !s.is_run_saved(n, run);
        let taken = gone.into_iter().map(|(number, name)| Taken {
            number,
            name,
            is_only_here: match runs.iter().find(|(n, _)| *n == number) {
                Some((_, run)) => is_lost(number, run),
                None => held.had_file(&s.doc, number) && !is_safe(number),
            },
        });
        let taken: Vec<Taken> = taken.collect();
        let there = runs
            .iter()
            .filter(|(n, run)| s.doc.has(*n) && is_lost(*n, run));
        // As the person calls it, whatever a program calls it now.
        let name = |n: u32| {
            let name = self.persons_name_of(n);
            name.unwrap_or_else(|| "A run".to_owned())
        };
        let runs = there.map(|(n, _)| name(*n)).collect();
        let guests = &mut self.state_mut().guests;
        (guests.taken, guests.runs) = (taken, runs);
    }

    /// Whether a program has ever changed anything that is held.
    fn has_guests_changes(&self) -> bool {
        !self.state().guests.before.is_empty() || !self.history().before.is_empty()
    }

    /// What there is to be put back.
    pub fn doings(&mut self) -> Doings {
        if IN_A_BROWSER {
            return Doings::default();
        }
        let (at, count) = self.state().guests.edited;
        let now = self.revision();
        let count = if at == now {
            count
        } else {
            let doc = &self.state().doc;
            let parts = self.history().before.now(doc).map(|(p, _)| p);
            let is_there = |k: &GhostKey| !matches!(k, GhostKey::Number(n) if !doc.has(*n));
            let ghosts: BTreeSet<GhostKey> = parts.filter_map(Part::ghost).collect();
            let count = ghosts.into_iter().filter(is_there).count();
            self.state_mut().guests.edited = (now, count);
            count
        };
        let guests = &self.state().guests;
        Doings {
            settings: guests.before.keys().cloned().collect(),
            taken: guests.taken.iter().map(|t| t.name.clone()).collect(),
            edited: count,
        }
    }

    /// Everything that is not as usual, as the person has chosen it: for a host that remembers it. What programs have chosen is not in it.
    pub fn persons_choices(&self) -> Choices {
        let mut all = self.choices();
        if IN_A_BROWSER {
            return all;
        }
        for (name, was) in &self.state().guests.before {
            match was {
                Some(v) => all.insert(name.clone(), v.clone()),
                None => all.remove(name),
            };
        }
        say_the_music(&mut all);
        all
    }

    /// The person wants it back as it was before programs came: what they had chosen, their ghosts with all they had, and the buttons of their runs. No step of
    /// anybody, and their own steps are in reach again. What programs have made stays. If there is no room for some of it, everything else is back, and those are named.
    pub fn put_back(&mut self) {
        // As undo does: what was kept there may go by it.
        let was = self.state().doc.clone();
        if self.take_programs_back(|_| true).is_err() {
            self.put_back_what_can_be();
        }
        self.look_for_undone(&was);
        // What is no part of the project.
        let before = std::mem::take(&mut self.state_mut().guests.before);
        let now = self.choices();
        let left = before
            .into_iter()
            .filter(|(name, was)| now.get(name) != was.as_ref());
        self.set_choices(&left.collect());
        self.look_at_guests();
    }

    /// One after the other, since not all of it fits. The rest is held on.
    fn put_back_what_can_be(&mut self) {
        let mut left = Vec::new();
        let mut why = self.take_programs_back(|p| p.thing().is_none()).err();
        let held = self.history().before.now(&self.state().doc);
        let things: BTreeSet<u32> = held.filter_map(|(p, _)| p.thing()).collect();
        for n in things {
            let name = self.persons_name_of(n);
            if let Err(e) = self.take_programs_back(|p| p.thing() == Some(n)) {
                left.push(name.unwrap_or_else(|| GhostKey::Number(n).to_string()));
                why = Some(e);
            }
        }
        if let Some(e) = why {
            let text = match &left[..] {
                [] => format!("Not everything could be put back: {}.", e.message),
                all => format!(
                    "{} could not be put back: {}. Remove some ghosts, and try again.",
                    all.join(", "),
                    e.message
                ),
            };
            self.trouble(Error { message: text, ..e });
        }
    }

    /// The person has brought this one back in another way, such as out of the host's library: it is the same ghost, as they had it. Whether there was one.
    pub fn put_this_back(&mut self, number: u32) -> bool {
        if !self.state().is_taken(number) {
            return false;
        }
        let done = self.take_programs_back(|p| p.thing() == Some(number));
        self.look_at_guests();
        done.is_ok() && self.state().doc.has(number)
    }

    /// Whether **Put back** has brought this one onto its track, or its recording, and nobody has moved it since. Only that was asked for: a host stores nothing by
    /// it, and takes nothing out of its recycle bin.
    pub fn is_only_put_back(&self, number: u32) -> bool {
        !IN_A_BROWSER && self.history().has_returned(number)
    }

    /// The person is content with how it is now: that is their choice from here on. The settings at once; ghosts and runs only if there is nothing to ask about them
    /// ([`Session::left_to_ask`]). Else nothing of them is decided. Whether that is all.
    pub fn leave_it_so(&mut self) -> bool {
        self.state_mut().guests.before.clear();
        self.adopt(|p| p.thing().is_none());
        let is_all = self.left_to_ask().is_empty();
        if is_all {
            self.leave_all_of_it_so();
        }
        is_all
    }

    /// What the person has to say something about before it can stay as programs have made it.
    pub fn left_to_ask(&self) -> LeftToAsk {
        let mut out = LeftToAsk::default();
        if IN_A_BROWSER {
            return out;
        }
        out.gone = self.state().only_here_by_programs().collect();
        let s = self.state();
        let held = self.history().before.now(&s.doc);
        let things: BTreeSet<u32> = held.filter_map(|(p, _)| p.thing()).collect();
        let is_stored = |n: &u32| matches!(s.stored(*n), Some(Stored::Kept | Stored::Waits));
        for n in things
            .into_iter()
            .filter(|n| s.doc.has(*n))
            .filter(is_stored)
        {
            let name = self.persons_name_of(n).unwrap_or_default();
            let is_renamed = s.doc.name(GhostKey::Number(n)) != Some(&name);
            let looks_otherwise = self.persons_look_of(n) != s.look_of(n);
            if is_renamed || looks_otherwise {
                out.stored.push(n);
            }
            if is_renamed {
                out.renamed.push(name.clone());
            }
            if looks_otherwise {
                out.look_otherwise.push(name);
            }
        }
        out
    }

    /// The person wants these ghosts as they are now.
    pub fn leave_ghosts_so(&mut self, numbers: &[u32]) {
        self.adopt(|p| p.thing().is_some_and(|n| numbers.contains(&n)));
    }

    /// All of it stays as it is, and what was before is gone.
    pub fn leave_all_of_it_so(&mut self) {
        self.state_mut().guests.before.clear();
        self.adopt(|_| true);
    }

    fn adopt(&mut self, which: impl Fn(Part) -> bool) {
        self.adopt_parts(which);
        self.look_at_guests();
        self.turned();
    }

    /// The person has chosen all of these effects at once, by a preset. That is their choice also where a program had left the same.
    pub(crate) fn effects_are_mine(&mut self, which: impl Fn(Effect) -> bool + Copy) {
        if IN_A_BROWSER || !self.has_guests_changes() {
            return;
        }
        let guests = &mut self.state_mut().guests;
        guests.before.retain(|name, _| !is_about(name, which));
        self.adopt(|p| matches!(p, Part::EffectOn(e) | Part::EffectOfAll(e) if which(e)));
    }

    /// The person has set all of their choices at once: none of them is a program's any more.
    pub fn choices_are_mine(&mut self) {
        if !IN_A_BROWSER {
            self.state_mut().guests.before.clear();
        }
    }

    /// The person keeps this ghost, with the name and the looks that it has now, whoever has made it so.
    pub fn take_on(&mut self, number: u32) {
        if IN_A_BROWSER {
            return;
        }
        // First whose it is: what is a program's own keeps that one's steps, and it could take away again what the person has just kept.
        self.is_kept(number);
        self.adopt(|p| p.thing() == Some(number));
    }

    /// Somebody has gone and never comes back. What they have brought only for their visit goes with them, unless the person has done anything with it, or a run
    /// was made of it; and what they have begun and not waited for is called off.
    pub(crate) fn guest_left(&mut self, who: Caller) {
        self.call_off_imports(who);
        for film in self.films_of(who) {
            self.call_off_film(film, OffBy::Caller);
        }
        let guests = &mut self.state_mut().guests;
        let theirs = guests.visiting.iter().filter(|(_, w)| **w == who);
        let theirs: Vec<u32> = theirs.map(|(n, _)| *n).collect();
        guests.visiting.retain(|_, w| *w != who);
        guests.leaving.extend(theirs);
        self.see_visits_out();
        self.forget_caller(who);
        self.look_at_guests();
    }

    /// Takes away the ghosts that were only here with somebody who has gone, but not out of anybody's hands: one that is raced, followed or selected goes when it is not
    /// any more. By their numbers, and not by their files: the same recording can be in the host's storage, and that is another ghost.
    pub(crate) fn see_visits_out(&mut self) {
        if IN_A_BROWSER || self.state().guests.leaving.is_empty() {
            return;
        }
        for n in std::mem::take(&mut self.state_mut().guests.leaving) {
            let s = self.state();
            let is_used = s.doc.runs().any(|(_, r)| r.of == n);
            if !self.history().before.is_nobodys_now(n) || is_used || !s.doc.has(n) {
                // The person has done something with it, or a run is about it.
                continue;
            }
            if self.is_in_use(n) {
                self.state_mut().guests.leaving.insert(n);
            } else {
                self.take_away_for_good(n);
            }
        }
    }

    fn is_in_use(&self, number: u32) -> bool {
        let key = GhostKey::Number(number);
        let s = self.state();
        let raced = match &s.drive {
            Driving::At(w) => [w.against, w.run.map(GhostKey::Number)],
            Driving::Preparing(p) => [p.against, p.over.map(|o| GhostKey::Number(o.0))],
            _ => [None, None],
        };
        let stage = &s.stage;
        raced.contains(&Some(key))
            || stage.followed == key
            || stage.timeline == Some(key)
            || stage.selected.contains(&key)
    }

    /// Whether a program has made this ghost come or go last: then nobody's storage follows that by itself.
    pub fn moved_by_a_program(&self, number: u32) -> bool {
        self.hands(number).moved.is_some_and(is_program)
    }

    /// Whether nobody's storage may take this one by itself: a program has made it, or its recording, however long ago, and the person has not kept it.
    pub fn waits_for_the_person(&self, number: u32) -> bool {
        let held = &self.history().before;
        let is_other = || held.of(&self.state().doc, Part::File(number)).is_some();
        held.is_made_by_a_program(number) || self.moved_by_a_program(number) || is_other()
    }

    /// The host has it from before, when a program had made it: that is so still.
    pub fn is_a_programs_still(&mut self, number: u32) {
        self.history_mut().before.is_made(number);
    }

    /// Whether a program has made it and the person has not even worked on it. If a program takes it away, nobody has lost anything.
    pub fn is_only_a_programs(&self, number: u32) -> bool {
        self.history().before.is_nobodys_now(number)
    }

    /// What the person calls a ghost, whatever programs have called it since.
    pub fn persons_name_of(&self, number: u32) -> Option<String> {
        let s = self.state();
        match self.history().before.of(&s.doc, Part::Name(number)) {
            Some(Some(Slot {
                value: Some(Value::Text(t)),
                ..
            })) => Some(t.to_string()),
            _ => s.doc.name(GhostKey::Number(number)).map(str::to_owned),
        }
    }

    /// How a ghost looks as far as the person has chosen it, whatever programs have changed since.
    pub fn persons_look_of(&self, number: u32) -> GhostLook {
        let s = self.state();
        let held = &self.history().before;
        if IN_A_BROWSER || !held.has_changed(&s.doc, number) {
            return s.look_of(number);
        }
        let mut doc = Document::default();
        for (part, value) in held.parts_of(&s.doc, number, true) {
            let by = StepId(0);
            let value = Some(value);
            doc.put(part, Some(Slot { value, by }));
        }
        crate::ghost_looks::look_in(&doc, number)
    }
}
