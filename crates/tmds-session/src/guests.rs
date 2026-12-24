//! Programs beside a person, in one project (`docs/studio/scripting.md` 8.1 and 8.3): what they may not do while somebody drives, and what they have
//! done to what is the person's.
//!
//! - **What somebody has chosen for themselves** ([`crate::choices`]) stays theirs. A program can set the speed or the lines; how it was before is
//!   held, and that is what the host remembers ([`Session::persons_choices`]) until the person changes the same thing.
//! - **What a program takes off the track** and has not made itself is held with all it had.
//!
//! The person can have both back ([`Session::put_back`]), or leave it so. Nothing here happens in a studio without a window: there is no person in it.

use std::collections::BTreeSet;

use crate::choices::{Changes, Choices, changes};
use crate::document::{Document, Part, Value, Whose};
use crate::drive::Driving;
use crate::error::{Error, Kind};
use crate::ghost_looks::GhostLook;
use crate::history::{Caller, Hands, ProgramsPart};
use crate::kept::Stored;
use crate::lines::LineField;
use crate::names::GhostKey;
use crate::registry::{CommandKind, Spec};
use crate::session::{Session, State};

/// Something of the person's that a program has taken off the track.
#[derive(Clone)]
pub(crate) struct Taken {
    pub number: u32,
    pub name: String,
    pub parts: Vec<(Part, Value)>,
    /// What of it a program had made so before, and the person not: it is still so when it comes back.
    pub theirs: ProgramsPart,
}

#[derive(Default)]
pub(crate) struct Guests {
    /// What the person had chosen where a program has chosen something else since. `None`: it was as usual.
    pub before: Changes,
    pub taken: Vec<Taken>,
    /// The numbers of what programs have made. All else is the person's, whoever has taken it away and brought it back since.
    pub made: BTreeSet<u32>,
}

impl Guests {
    fn is_empty(&self) -> bool {
        self.before.is_empty() && self.taken.is_empty()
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

/// Everything of the project that has a number: its ghosts, its runs, and copies.
fn things(doc: &Document) -> impl Iterator<Item = u32> + '_ {
    doc.numbers().into_keys()
}

/// How things were before a program did something.
struct Before {
    choices: Choices,
    /// The project, and what of it is the person's, if this can take anything away.
    doc: Option<(Document, Vec<(u32, ProgramsPart)>)>,
}

impl State {
    /// The names of what programs have taken off the track, as the person knows them, for as long as the person has not decided about it.
    pub fn taken_by_programs(&self) -> impl Iterator<Item = &str> {
        self.guests.taken.iter().map(|t| t.name.as_str())
    }

    /// The choices that are others now than the person has made them, by their names in [`crate::choices`].
    pub fn changed_by_programs(&self) -> impl Iterator<Item = &str> {
        self.guests.before.keys().map(String::as_str)
    }

    /// Whether a program has taken this one off the track, and it is held for the person.
    pub fn is_taken(&self, number: u32) -> bool {
        !IN_A_BROWSER && self.guests.taken.iter().any(|t| t.number == number)
    }

    /// Whether there is anything to be put back.
    pub fn has_guests_changes(&self) -> bool {
        !self.guests.is_empty()
    }

    /// Those of [`State::taken_by_programs`] that are in no storage and in no file.
    pub(crate) fn taken_only_here(&self) -> impl Iterator<Item = &Taken> {
        let is_safe = |n: u32| self.stored(n) == Some(Stored::Kept) || self.saved.contains(&n);
        let taken: &[Taken] = if IN_A_BROWSER {
            &[]
        } else {
            &self.guests.taken
        };
        taken.iter().filter(move |t| !is_safe(t.number))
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
        if self.state().seen.held && method.starts_with("playback.") {
            let text = "the person holds the timeline";
            return Err(Error::new(Kind::Busy, text).with("why", "held"));
        }
        Ok(())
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
    pub(crate) fn noting<T>(
        &mut self,
        who: Caller,
        kind: CommandKind,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let is_guest = is_program(who);
        // Of the start nobody has chosen anything.
        if IN_A_BROWSER
            || who == Caller::Start
            || self.is_without_window()
            || !is_guest && self.state().guests.is_empty()
        {
            return run(self);
        }
        let driven_with = self.driven_with().filter(|_| is_guest);
        self.guard_drive(driven_with);
        let takes = is_guest
            && matches!(
                kind,
                CommandKind::Edit | CommandKind::Run | CommandKind::Undo
            );
        let doc = takes.then(|| {
            let doc = self.state().doc.clone();
            let state = self.state();
            // What the person has kept is theirs, too.
            let is_persons =
                |n: &u32| !state.guests.made.contains(n) || state.stored(*n) == Some(Stored::Kept);
            let persons = things(&doc).filter(is_persons);
            let persons = persons.map(|n| (n, self.history().programs_part(n)));
            let persons = persons.collect();
            (doc, persons)
        });
        let before = Before {
            choices: self.choices(),
            doc,
        };
        let out = run(self);
        self.guard_drive(None);
        if is_guest {
            self.note_guest(before);
        } else {
            self.note_person(&before.choices);
        }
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

    fn note_guest(&mut self, before: Before) {
        let now = self.choices();
        let mut made = Vec::new();
        let taken = before.doc.map(|(doc, persons)| {
            let there = &self.state().doc;
            made.extend(things(there).filter(|n| !doc.has(*n)));
            let gone = persons.into_iter().filter(|(n, _)| !there.has(*n));
            let held = gone.map(|(n, theirs)| Taken {
                number: n,
                theirs,
                name: doc
                    .name(GhostKey::Number(n))
                    .map_or_else(|| GhostKey::Number(n).to_string(), str::to_owned),
                parts: doc
                    .parts_of(n)
                    .filter_map(|p| Some((p, doc.get(p)?.clone())))
                    .collect(),
            });
            held.collect::<Vec<_>>()
        });
        let state = self.state_mut();
        let guests = &mut state.guests;
        for name in changes(&before.choices, &now).into_keys() {
            let was = before.choices.get(&name).cloned();
            guests.before.entry(name).or_insert(was);
        }
        // It has put it back itself.
        guests
            .before
            .retain(|name, was| now.get(name) != was.as_ref());
        // One that comes back is no new one.
        made.retain(|n| guests.taken.iter().all(|t| t.number != *n));
        guests.made.extend(made);
        guests.taken.extend(taken.into_iter().flatten());
        guests.taken.retain(|t| !state.doc.has(t.number));
    }

    /// What the person has changed is their choice, whoever has changed it before.
    fn note_person(&mut self, before: &Choices) {
        let news = changes(before, &self.choices());
        let state = self.state_mut();
        state
            .guests
            .before
            .retain(|name, _| !news.contains_key(name));
        state.guests.taken.retain(|t| !state.doc.has(t.number));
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
        all
    }

    /// The person wants it back as it was before programs came: what they had chosen, and what was taken off the track. No step of anybody.
    pub fn put_back(&mut self) {
        let guests = &mut self.state_mut().guests;
        let before = std::mem::take(&mut guests.before);
        let taken = std::mem::take(&mut guests.taken);
        self.set_choices(&before);
        let back = |cx: &mut crate::document::EditCx| {
            for t in &taken {
                for (part, value) in &t.parts {
                    cx.set(*part, Some(value.clone()));
                }
            }
            Ok(())
        };
        if taken.is_empty() {
            return;
        }
        if let Err(e) = self.edit_at_start("Put back", back) {
            // Others have filled the project since. It is held on.
            self.state_mut().guests.taken = taken;
            self.trouble(e);
            return;
        }
        for t in taken {
            self.is_still_theirs(t.number, t.theirs);
        }
    }

    /// The person is content with how it is now: that is their choice from here on, and what was taken off the track is let go.
    pub fn leave_it_so(&mut self) {
        let guests = &mut self.state_mut().guests;
        guests.before.clear();
        guests.taken.clear();
        self.turned();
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
        self.take_on_looks(number);
        self.state_mut().guests.made.remove(&number);
        self.turned();
    }

    /// Who has made this ghost of the project come or go last, and who has named it.
    pub fn hands(&self, number: u32) -> Hands {
        self.history().hands(number)
    }

    /// Whether a program has made this ghost come or go last: then nobody's storage follows that by itself.
    pub fn moved_by_a_program(&self, number: u32) -> bool {
        self.hands(number).moved.is_some_and(is_program)
    }

    pub fn named_by_a_program(&self, number: u32) -> bool {
        self.hands(number).named.is_some_and(is_program)
    }

    /// How a ghost looks as far as the person has chosen it. Where a program was the last to change something, it is as in `kept`, which the host has.
    pub fn persons_look_of(&self, number: u32, kept: &GhostLook) -> GhostLook {
        let mut look = self.state().look_of(number);
        if IN_A_BROWSER {
            return look;
        }
        let whose = Whose::Own(number);
        let is_theirs = |part: Part| self.history().is_a_programs(part);
        let line = |field| Part::Line(Some(whose), field);
        if is_theirs(Part::Skin(whose)) {
            look.skin = kept.skin;
        }
        if is_theirs(Part::Colour(whose)) {
            look.colour = kept.colour;
        }
        if is_theirs(Part::Opacity(whose)) {
            look.opacity = kept.opacity;
        }
        if is_theirs(Part::NameTag(whose)) {
            look.name_tag = kept.name_tag;
        }
        if is_theirs(Part::Offset(whose)) {
            look.offset_steps = kept.offset_steps;
        }
        if is_theirs(Part::Tags(whose)) {
            look.tags.clone_from(&kept.tags);
        }
        if is_theirs(Part::Locked(whose)) {
            look.locked = kept.locked;
        }
        if is_theirs(line(LineField::Shown)) {
            look.line_shown = kept.line_shown;
        }
        if is_theirs(line(LineField::Colour)) {
            look.line_colour = kept.line_colour;
        }
        look
    }
}
