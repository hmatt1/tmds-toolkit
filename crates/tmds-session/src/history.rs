//! Undo, with several people and programs changing the same document (`docs/studio/session.md` §5).
//!
//! Everybody undoes their own last step. A step can be taken back as long as every value it has put into the document is still the
//! one that is there, which its number tells: an equal value that somebody else has put there since does not count.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use crate::document::{Document, EditCx, Kept, Part, StepId, Value, bytes_of};
use crate::error::{Error, Kind};

/// Who sends a command: the person at the app, or a connection by the number we gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Caller {
    Person,
    /// The options the app was started with. What they set is how things begin, and no step.
    Start,
    Connection(u32),
}

impl fmt::Display for Caller {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Person => f.write_str("person"),
            Self::Start => f.write_str("start"),
            Self::Connection(n) => write!(f, "c{n}"),
        }
    }
}

/// Who sends a command, and the drag it is part of, if any. The edits of one drag are one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct By {
    pub who: Caller,
    pub drag: Option<u64>,
}

impl From<Caller> for By {
    fn from(who: Caller) -> Self {
        Self { who, drag: None }
    }
}

#[derive(Clone, Debug)]
struct Step {
    /// Kept with every value it has put into the document, also when it is done again.
    id: StepId,
    /// Its place among everybody's steps, which is another one once it has been done again.
    at: StepId,
    who: Caller,
    /// The drag it is part of.
    drag: Option<u64>,
    words: String,
    changes: BTreeMap<Part, (Kept, Kept)>,
}

fn value(k: &Kept) -> Option<&Value> {
    k.as_ref().and_then(|s| s.value.as_ref())
}

impl Step {
    fn size(&self) -> usize {
        let values = self.changes.values();
        let values = values.map(|(a, b)| bytes_of(a) + bytes_of(b) + std::mem::size_of::<Part>());
        std::mem::size_of::<Self>() + self.words.len() + values.sum::<usize>()
    }

    /// The things that are there after it and were not before, or the other way round.
    fn comings_and_goings(&self) -> impl Iterator<Item = u32> + '_ {
        self.changes.iter().filter_map(|(p, (a, b))| match p {
            Part::Name(n) if value(a).is_some() != value(b).is_some() => Some(*n),
            _ => None,
        })
    }
}

/// Who was the last to do something with a ghost of the project, whatever way: a command, undo, or doing again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hands {
    /// Made it, or its recording, come or go: a run gets one when it is kept, and another one when it is kept again.
    pub moved: Option<Caller>,
    /// Gave it another name.
    pub named: Option<Caller>,
}

/// What came of an undo.
#[derive(Debug, PartialEq, Eq)]
pub struct TakenBack {
    pub words: String,
    /// What others had done to the same track since, and what is gone with it: how many blocks, and whose they were.
    pub also: Option<(usize, BTreeSet<Caller>)>,
}

/// Which way the changes go does not matter.
fn note(hands: &mut BTreeMap<u32, Hands>, who: Caller, changes: &BTreeMap<Part, (Kept, Kept)>) {
    for (part, (a, b)) in changes {
        let (Part::Name(n) | Part::File(n)) = part else {
            continue;
        };
        let of = hands.entry(*n).or_default();
        let is_there = value(a).is_some() && value(b).is_some();
        if is_there && matches!(part, Part::Name(_)) {
            of.named = Some(who);
        } else {
            of.moved = Some(who);
        }
    }
}

/// Parts, and things with all their parts.
#[derive(Default)]
struct Reach {
    parts: BTreeSet<Part>,
    things: BTreeSet<u32>,
}

impl Reach {
    fn add(&mut self, s: &Step) {
        self.parts.extend(s.changes.keys());
        self.things.extend(s.comings_and_goings());
    }

    fn touches(&self, s: &Step) -> bool {
        let of_a_thing = |p: &Part| p.thing().is_some_and(|n| self.things.contains(&n));
        let hit = |p: &Part| self.parts.contains(p) || of_a_thing(p);
        // And the other way round: a step that takes away a thing we have a part of.
        let ours = |n: u32| self.parts.iter().any(|p| p.thing() == Some(n));
        s.changes.keys().any(hit) || s.comings_and_goings().any(ours)
    }
}

/// The steps that can be undone, the oldest first.
///
/// They may take a certain number of bytes together. Half of that is the person's: a program that works steadily cannot push
/// their steps out.
pub struct History {
    steps: VecDeque<Step>,
    /// What each caller has undone and can do again, the last one last. Their next edit forgets it.
    undone: BTreeMap<Caller, Vec<Step>>,
    next: u64,
    /// In bytes, about, with what was undone.
    size: usize,
    limit: usize,
    /// By the ghosts' numbers. Steps can be forgotten, this is not.
    hands: BTreeMap<u32, Hands>,
    /// See [`crate::Session::past_locks`].
    pub(crate) past_locks: bool,
    /// See [`crate::Session::revision`].
    pub(crate) revision: u64,
    /// An edit is only tried: nothing comes of it, and this says whether anything would have.
    pub(crate) only_tried: Option<bool>,
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self {
            steps: VecDeque::new(),
            undone: BTreeMap::new(),
            next: 1,
            size: 0,
            limit,
            hands: BTreeMap::new(),
            past_locks: false,
            revision: 0,
            only_tried: None,
        }
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// About how many bytes it holds.
    pub fn size(&self) -> usize {
        self.size
    }

    /// The words of the steps, the newest last.
    pub fn words(&self) -> impl Iterator<Item = (Caller, &str)> {
        self.steps.iter().map(|s| (s.who, s.words.as_str()))
    }

    /// The next number. Also for what is no step yet but will be one, to know what came first.
    pub(crate) fn number(&mut self) -> StepId {
        self.next += 1;
        StepId(self.next - 1)
    }

    /// Runs an edit on a copy and, if it succeeds and what comes out is sound, makes it the document and a step. Whether anything
    /// has changed.
    ///
    /// # Errors
    /// The edit's own, or that the document would not be sound. Nothing has changed then.
    pub fn edit<T>(
        &mut self,
        doc: &mut Document,
        by: impl Into<By>,
        words: &str,
        run: impl FnOnce(&mut EditCx) -> Result<T, Error>,
    ) -> Result<(T, bool), Error> {
        let By { who, drag } = by.into();
        let id = self.number();
        let mut cx = EditCx::new(doc, id);
        let out = run(&mut cx)?;
        let EditCx {
            doc: mut after,
            before,
            ..
        } = cx;
        let goes = |n: u32| {
            let name = before.get(&Part::Name(n));
            name.is_some_and(|was| value(was).is_some()) && after.get(Part::Name(n)).is_none()
        };
        // Whatever goes away with a thing belongs to this step, empty parts too.
        let going: BTreeSet<u32> = before.keys().filter_map(|p| p.thing()).collect();
        let going: BTreeSet<u32> = going.into_iter().filter(|n| goes(*n)).collect();
        let mut changes = BTreeMap::new();
        for (part, was) in before {
            let now = after.slot(part);
            let with_its_thing = part.thing().is_some_and(|n| going.contains(&n));
            if value(&was) == value(&now) && !with_its_thing {
                // There and back within one edit.
                after.put(part, was);
            } else {
                changes.insert(part, (was, now));
            }
        }
        if changes.is_empty() {
            return Ok((out, false));
        }
        after.check()?;
        if who != Caller::Start && !self.past_locks {
            crate::ghost_looks::check_locks(doc, &after, changes.keys().copied(), None)?;
        }
        if let Some(would) = &mut self.only_tried {
            *would = true;
            return Ok((out, false));
        }
        *doc = after;
        self.revision += 1;
        note(&mut self.hands, who, &changes);
        if who == Caller::Start {
            let of_no_thing = changes.keys().filter(|p| p.thing().is_none());
            self.take_out(&of_no_thing.copied().collect());
            return Ok((out, true));
        }
        self.forget_undone(who);
        let step = Step {
            id,
            at: id,
            who,
            drag,
            words: words.to_owned(),
            changes,
        };
        match self.same_drag(&step) {
            Some(at) => self.merge(doc, at, step),
            None => self.push(step),
        }
        Ok((out, true))
    }

    /// The step a drag has made so far, unless somebody else has touched any of it since: then the drag goes on in a new step, or
    /// undoing it would take the other's change along.
    fn same_drag(&self, new: &Step) -> Option<usize> {
        new.drag?;
        let at = self.steps.iter().rposition(|s| s.who == new.who)?;
        let old = &self.steps[at];
        if old.drag != new.drag {
            return None;
        }
        // Somebody's step may be forgotten already, but the values it has left are not.
        let is_theirs = |(part, (was, _)): (&Part, &(Kept, Kept))| {
            old.changes.contains_key(part) && was.as_ref().is_none_or(|s| s.by != old.id)
        };
        if new.changes.iter().any(is_theirs) {
            return None;
        }
        let mut reach = Reach::default();
        reach.add(old);
        reach.add(new);
        let free = !self.steps.range(at + 1..).any(|s| reach.touches(s));
        free.then_some(at)
    }

    /// A drag goes on. If it is back where it began, there is no step.
    fn merge(&mut self, doc: &mut Document, at: usize, new: Step) {
        let old = &mut self.steps[at];
        let size = old.size();
        for (part, (was, mut now)) in new.changes {
            if let Some(slot) = &mut now {
                slot.by = old.id;
            }
            doc.put(part, now.clone());
            old.changes.entry(part).or_insert((was, None)).1 = now;
        }
        old.changes.retain(|part, (was, now)| {
            let moved = value(was) != value(now);
            if !moved {
                doc.put(*part, was.clone());
            }
            moved
        });
        let nothing_left = old.changes.is_empty();
        self.size = self.size - size + old.size();
        if nothing_left {
            drop(self.take(at));
        }
        self.trim();
    }

    fn push(&mut self, step: Step) {
        self.size += step.size();
        self.steps.push_back(step);
        self.trim();
    }

    /// The oldest steps go when there is too much, of the person's or of the others', whichever take more than their half. The newest
    /// one stays whatever its size.
    fn trim(&mut self) {
        while self.size > self.limit && self.steps.len() > 1 {
            let persons = self.steps.iter().filter(|s| s.who == Caller::Person);
            let persons: usize = persons.map(Step::size).sum();
            let is_persons = persons > self.limit / 2;
            let all_but_newest = self.steps.len() - 1;
            let mut old = self.steps.iter().take(all_but_newest);
            let at = old.position(|s| (s.who == Caller::Person) == is_persons);
            drop(self.take(at.unwrap_or(0)));
        }
    }

    fn take(&mut self, at: usize) -> Option<Step> {
        let step = self.steps.remove(at)?;
        self.size -= step.size();
        Some(step)
    }

    /// These are now as somebody likes them (`crate::choices`), whatever steps have made of them before. No step is about them any more, or none
    /// before it could ever be taken back: it would not find them as it has left them.
    fn take_out(&mut self, parts: &BTreeSet<Part>) {
        let all = self.steps.iter_mut();
        for s in all.chain(self.undone.values_mut().flatten()) {
            if s.changes.keys().any(|p| parts.contains(p)) {
                self.size -= s.size();
                s.changes.retain(|p, _| !parts.contains(p));
                self.size += s.size();
            }
        }
        let is_empty = |s: &Step| s.changes.is_empty();
        let steps = self.steps.iter().filter(|s| is_empty(s));
        let undone = self.undone.values().flatten().filter(|s| is_empty(s));
        self.size -= steps.chain(undone).map(Step::size).sum::<usize>();
        self.steps.retain(|s| !is_empty(s));
        self.undone
            .values_mut()
            .for_each(|all| all.retain(|s| !is_empty(s)));
    }

    /// Takes a thing that is gone out of all steps, whoever's they are: nobody brings it back.
    pub(crate) fn forget_thing(&mut self, thing: u32) {
        let steps = self.steps.iter().chain(self.undone.values().flatten());
        let parts = steps.flat_map(|s| s.changes.keys().copied());
        let its = parts.filter(|p| p.thing() == Some(thing)).collect();
        self.take_out(&its);
    }

    /// The same for one part.
    pub(crate) fn forget_part(&mut self, part: Part) {
        self.take_out(&BTreeSet::from([part]));
    }

    /// Whether the newest step of somebody is about this part.
    pub(crate) fn is_last_about(&self, who: Caller, part: Part) -> bool {
        let at = self.newest_of(who);
        at.is_some_and(|at| self.steps[at].changes.contains_key(&part))
    }

    /// Whether the last step that somebody has undone was about this part.
    pub(crate) fn is_redo_about(&self, who: Caller, part: Part) -> bool {
        let last = self.undone.get(&who).and_then(|all| all.last());
        last.is_some_and(|s| s.changes.contains_key(&part))
    }

    /// The same but for steps that have only switched it on or off.
    pub(crate) fn is_about_more_than_a_tick(&self, thing: u32) -> bool {
        let mut steps = self.steps.iter().chain(self.undone.values().flatten());
        let is_it = |p: &Part| p.thing() == Some(thing) && *p != Part::Shown(thing);
        steps.any(|s| s.changes.keys().any(is_it))
    }

    /// Whether any step is about this thing, also one that was undone and can be done again.
    pub(crate) fn is_about(&self, thing: u32) -> bool {
        let mut steps = self.steps.iter().chain(self.undone.values().flatten());
        steps.any(|s| s.changes.keys().any(|p| p.thing() == Some(thing)))
    }

    pub(crate) fn hands(&self, thing: u32) -> Hands {
        self.hands.get(&thing).copied().unwrap_or_default()
    }

    fn forget_undone(&mut self, who: Caller) {
        for s in self.undone.remove(&who).into_iter().flatten() {
            self.size -= s.size();
        }
    }

    /// Whether there is something to do again.
    pub fn can_redo(&self, who: Caller) -> bool {
        self.undone.get(&who).is_some_and(|all| !all.is_empty())
    }

    /// Whether anybody has undone something about this thing that they can do again.
    pub(crate) fn has_undone(&self, thing: u32) -> bool {
        let mut steps = self.undone.values().flatten();
        steps.any(|s| s.changes.keys().any(|p| p.thing() == Some(thing)))
    }

    /// The number of somebody's newest step.
    pub(crate) fn last_of(&self, who: Caller) -> Option<StepId> {
        Some(self.steps[self.newest_of(who)?].at)
    }

    /// Whether the newest step of `who` has made this thing.
    pub(crate) fn has_just_made(&self, who: Caller, thing: u32) -> bool {
        let step = self.newest_of(who).map(|at| &self.steps[at]);
        step.is_some_and(|s| s.comings_and_goings().any(|n| n == thing))
    }

    /// Brings back a thing that a step of `who` has taken away, with all it had, whatever they have done since. The step has nothing to do with it any
    /// more, so undoing that does not bring it a second time; a step in which nothing else is left goes. Whether there was one.
    ///
    /// # Errors
    /// `too_large` if it does not fit any more. Nothing has changed then.
    pub(crate) fn bring_back(
        &mut self,
        doc: &mut Document,
        who: Caller,
        thing: u32,
    ) -> Result<bool, Error> {
        let took = |s: &Step| {
            let name = s.changes.get(&Part::Name(thing));
            s.who == who
                && name.is_some_and(|(was, now)| value(was).is_some() && value(now).is_none())
        };
        let at = self.steps.iter().rposition(took);
        let Some(at) = at.filter(|_| doc.get(Part::Name(thing)).is_none()) else {
            return Ok(false);
        };
        let mut back = doc.clone();
        let its = |p: &Part| p.thing() == Some(thing);
        for (part, (was, _)) in self.steps[at].changes.iter().filter(|(p, _)| its(p)) {
            back.put(*part, was.clone());
        }
        back.check()?;
        *doc = back;
        self.revision += 1;
        self.hands.entry(thing).or_default().moved = Some(who);
        let step = &mut self.steps[at];
        let before = step.size();
        step.changes.retain(|p, _| !its(p));
        let nothing_left = step.changes.is_empty();
        self.size = self.size - before + step.size();
        if nothing_left {
            drop(self.take(at));
        }
        Ok(true)
    }

    fn newest_of(&self, who: Caller) -> Option<usize> {
        self.steps.iter().rposition(|s| s.who == who)
    }

    /// Takes back the newest step of `who`. Its words, or `None` when there is none.
    ///
    /// # Errors
    /// `conflict` if somebody has changed any of it since, or a thing that would go away with it; `too_large` if what comes back does not
    /// fit any more beside what others have added; `not_now` if a ghost of it has been locked since. Nothing has changed then.
    ///
    /// **A track goes back to its state from before the person's step, whoever has changed it since:** that state was whole, and a program
    /// can't keep the person from their own undo. What the others did goes with it, and comes back with redo. For a program it stays a
    /// conflict.
    pub fn undo(&mut self, doc: &mut Document, who: Caller) -> Result<Option<TakenBack>, Error> {
        let Some(at) = self.newest_of(who) else {
            return Ok(None);
        };
        let also = (who == Caller::Person)
            .then(|| self.take_over(doc, at))
            .flatten();
        let step = &self.steps[at];
        let ours = |p: Part| doc.slot(p).is_some_and(|s| s.by == step.id);
        let changed = step.changes.keys().copied().find(|p| !ours(*p));
        // A thing it has made has got more since, even if that is empty again.
        let gone = step.comings_and_goings();
        let more = gone.flat_map(|n| doc.parts_of(n)).find(|p| !ours(*p));
        if let Some(part) = changed.or(more) {
            return Err(self.conflict(doc, part, at));
        }
        let mut back = doc.clone();
        for (part, (was, _)) in &step.changes {
            back.put(*part, was.clone());
        }
        back.check()?;
        let changed = step.changes.keys().copied();
        crate::ghost_looks::check_locks(doc, &back, changed, Some(step.at))?;
        let words = step.words.clone();
        *doc = back;
        self.revision += 1;
        note(&mut self.hands, who, &step.changes);
        if let Some(step) = self.take(at) {
            self.size += step.size();
            self.undone.entry(who).or_default().push(step);
        }
        Ok(Some(TakenBack { words, also }))
    }

    /// Makes what others have done to a track since a step of the person a part of that step. How many blocks it was about, and whose.
    fn take_over(&mut self, doc: &Document, at: usize) -> Option<(usize, BTreeSet<Caller>)> {
        let step = &self.steps[at];
        let mut parts = step.changes.keys().copied();
        let (Some(part @ Part::Track(_)), None) = (parts.next(), parts.next()) else {
            return None;
        };
        let now = doc.slot(part);
        if now.as_ref().is_none_or(|s| s.by == step.id) {
            return None;
        }
        let old = step.changes.get(&part).and_then(|(_, left)| value(left));
        let blocks = match (old, value(&now)) {
            (Some(Value::Track(a)), Some(Value::Track(b))) => crate::build::blocks_between(a, b),
            _ => 0,
        };
        let mut whose = BTreeSet::new();
        for i in (at + 1..self.steps.len()).rev() {
            if !self.steps[i].changes.contains_key(&part) {
                continue;
            }
            whose.insert(self.steps[i].who);
            let size = self.steps[i].size();
            self.steps[i].changes.remove(&part);
            self.size = self.size - size + self.steps[i].size();
            if self.steps[i].changes.is_empty() {
                drop(self.take(i));
            }
        }
        // It has left what is there now. Undoing it asks for its own number.
        let id = now.as_ref().map(|s| s.by);
        let step = &mut self.steps[at];
        let size = step.size();
        if let Some((_, left)) = step.changes.get_mut(&part) {
            *left = now;
        }
        if let Some(id) = id {
            step.id = id;
        }
        self.size = self.size - size + self.steps[at].size();
        Some((blocks, whose))
    }

    /// The same for a step that is not to be done again: it leaves no trace.
    pub(crate) fn undo_for_good(&mut self, doc: &mut Document, who: Caller) -> Result<(), Error> {
        self.undo(doc, who)?;
        if let Some(step) = self.undone.get_mut(&who).and_then(Vec::pop) {
            self.size -= step.size();
        }
        Ok(())
    }

    /// Does again what `who` has undone last. Its words, or `None` when there is nothing.
    ///
    /// # Errors
    /// `conflict` if somebody has changed any of it since; `too_large` if it does not fit any more. Nothing has changed then.
    pub fn redo(&mut self, doc: &mut Document, who: Caller) -> Result<Option<String>, Error> {
        let Some(step) = self.undone.get(&who).and_then(|all| all.last()) else {
            return Ok(None);
        };
        // Everything has to be as undoing it has left it.
        let left = |p: Part| {
            step.changes
                .get(&p)
                .is_some_and(|(was, _)| doc.slot(p) == *was)
        };
        let changed = step.changes.keys().copied().find(|p| !left(*p));
        // A thing that would go away has got more since.
        let gone = step.comings_and_goings();
        let more = gone.flat_map(|n| doc.parts_of(n)).find(|p| !left(*p));
        if let Some(part) = changed.or(more) {
            return Err(self.cannot(doc, part, step, 0, "done again"));
        }
        let mut again = doc.clone();
        for (part, (_, now)) in &step.changes {
            again.put(*part, now.clone());
        }
        again.check()?;
        let changed = step.changes.keys().copied();
        crate::ghost_looks::check_locks(doc, &again, changed, Some(step.at))?;
        *doc = again;
        self.revision += 1;
        note(&mut self.hands, who, &step.changes);
        let at = self.number();
        let step = self.undone.get_mut(&who).and_then(Vec::pop);
        Ok(step.map(|s| {
            let words = s.words.clone();
            self.steps.push_back(Step { at, ..s });
            self.trim();
            words
        }))
    }

    fn conflict(&self, doc: &Document, part: Part, at: usize) -> Error {
        self.cannot(doc, part, &self.steps[at], at + 1, "undone")
    }

    /// `from`: the first of the steps that can be to blame.
    fn cannot(&self, doc: &Document, part: Part, step: &Step, from: usize, be: &str) -> Error {
        let by = doc.slot(part).map(|s| s.by);
        let later = self.steps.range(from..);
        // The one who left the value that is there now, or took the whole thing away.
        let by = later.rev().find(|s| Some(s.id) == by).map(|s| s.who);
        let e = Error::new(
            Kind::Conflict,
            format!(
                "\"{}\" cannot be {be}: {} has been changed since.",
                step.words,
                part.words()
            ),
        );
        match by {
            Some(who) => e.with("by", who.to_string()),
            None => e,
        }
    }

    /// Another project: nothing of the old one can come back.
    pub fn clear(&mut self) {
        self.revision += 1;
        self.steps.clear();
        self.undone.clear();
        self.hands.clear();
        self.size = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tmds_core::ghosts::Medal;

    const ME: Caller = Caller::Person;
    const SCRIPT: Caller = Caller::Connection(3);

    struct Both {
        h: History,
        doc: Document,
    }

    impl Both {
        fn new() -> Self {
            Self {
                h: History::new(1 << 20),
                doc: Document::default(),
            }
        }

        fn drag(&mut self, who: Caller, drag: Option<u64>, f: impl Fn(&mut EditCx)) {
            let run = |cx: &mut EditCx| {
                f(cx);
                Ok(())
            };
            let by = By { who, drag };
            let r = self.h.edit(&mut self.doc, by, "an edit", run);
            r.expect("edits");
        }

        fn edit(&mut self, who: Caller, f: impl Fn(&mut EditCx)) {
            self.drag(who, None, f);
        }

        fn undo(&mut self, who: Caller) -> Result<Option<String>, Error> {
            let undone = self.h.undo(&mut self.doc, who)?;
            Ok(undone.map(|t| t.words))
        }

        fn conflicts(&mut self, who: Caller) {
            let before = (self.doc.clone(), self.h.len());
            let e = self.undo(who).expect_err("a conflict");
            assert_eq!(e.kind, Kind::Conflict, "{e}");
            assert_eq!((self.doc.clone(), self.h.len()), before, "nothing changed");
        }

        fn name(&self, n: u32) -> Option<&str> {
            match self.doc.get(Part::Name(n))? {
                Value::Text(t) => Some(t),
                _ => None,
            }
        }
    }

    fn name(n: u32, text: &str) -> impl Fn(&mut EditCx) + use<> {
        let text = Value::Text(text.into());
        move |cx| cx.set(Part::Name(n), Some(text.clone()))
    }

    fn show(n: u32, on: bool) -> impl Fn(&mut EditCx) {
        move |cx| cx.set(Part::Shown(n), Some(Value::Flag(on)))
    }

    fn medal(m: Medal, on: bool) -> impl Fn(&mut EditCx) {
        move |cx| cx.set(Part::MedalShown(m), Some(Value::Flag(on)))
    }

    #[test]
    fn everybody_undoes_their_own() {
        let mut b = Both::new();
        b.edit(ME, medal(Medal::Silver, true));
        b.edit(SCRIPT, medal(Medal::Bronze, true));
        assert!(b.undo(ME).expect("undoes").is_some());
        assert!(!b.doc.medal_shown(Medal::Silver) && b.doc.medal_shown(Medal::Bronze));
        assert_eq!(b.undo(ME), Ok(None), "nothing left of mine");
        assert!(b.undo(SCRIPT).expect("undoes").is_some());
        assert_eq!(b.doc, Document::default());
        assert_eq!(b.h.len(), 0);
        assert!(b.h.size() > 0, "they can be done again");
    }

    #[test]
    fn what_somebody_else_has_changed_since_stays() {
        let mut b = Both::new();
        b.edit(ME, medal(Medal::Silver, true));
        b.edit(SCRIPT, medal(Medal::Silver, false));
        b.conflicts(ME);
        // Also when the value is the same again: it is the script's now.
        b.edit(SCRIPT, medal(Medal::Silver, true));
        b.conflicts(ME);
        // Once the script has taken its own back, it is mine again.
        for _ in 0..2 {
            b.undo(SCRIPT).expect("undoes");
        }
        assert!(b.undo(ME).expect("undoes").is_some());
        assert_eq!(b.doc, Document::default());
    }

    /// B1, first case: a thing goes only with nothing of anybody else's in it.
    #[test]
    fn a_thing_with_something_new_in_it_does_not_go() {
        // I add a ghost with a name alone. The script then hides it: a part that my step knows nothing of.
        let mut b = Both::new();
        b.edit(ME, name(1, "Anna"));
        b.edit(SCRIPT, show(1, false));
        b.conflicts(ME);
        assert_eq!((b.name(1), b.doc.shown(1)), (Some("Anna"), false));
        b.undo(SCRIPT).expect("undoes");
        b.undo(ME).expect("undoes");
        assert_eq!(b.name(1), None);

        // Removed, it comes back with everything, whoever that was from; and what is gone cannot be undone in part.
        b.edit(ME, name(2, "Berta"));
        b.edit(SCRIPT, show(2, false));
        b.edit(ME, |cx| cx.remove(2));
        assert_eq!((b.name(2), b.doc.shown(2)), (None, true));
        b.conflicts(SCRIPT);
        b.undo(ME).expect("undoes");
        assert_eq!((b.name(2), b.doc.shown(2)), (Some("Berta"), false));
        b.undo(SCRIPT).expect("undoes");
        assert!(b.doc.shown(2));
    }

    /// B1, second case: a drag is one step, but not across somebody else's change of the same thing.
    #[test]
    fn a_drag_is_one_step_unless_somebody_came_between() {
        let mut b = Both::new();
        b.edit(ME, name(1, "Anna"));
        for i in 0..20 {
            b.drag(ME, Some(7), name(1, &format!("Anna {i}")));
        }
        assert_eq!(b.h.len(), 2);
        // Somewhere else does no harm.
        b.edit(SCRIPT, medal(Medal::Silver, true));
        b.drag(ME, Some(7), name(1, "Anna 20"));
        assert_eq!(b.h.len(), 3);
        // The same part does: the drag goes on in a new step, and undoing it leaves the script's name.
        b.edit(SCRIPT, name(1, "Script"));
        b.drag(ME, Some(7), name(1, "Anna 21"));
        b.drag(ME, Some(7), name(1, "Anna 22"));
        assert_eq!(b.h.len(), 5);
        b.undo(ME).expect("undoes");
        assert_eq!(b.name(1), Some("Script"));
        b.conflicts(ME);
        b.undo(SCRIPT).expect("undoes");
        assert_eq!(b.name(1), Some("Anna 20"));
        b.undo(ME).expect("undoes");
        assert_eq!(b.name(1), Some("Anna"));
        // Another drag is another step.
        b.drag(ME, Some(8), name(1, "x"));
        b.drag(ME, Some(9), name(1, "y"));
        b.undo(ME).expect("undoes");
        assert_eq!(b.name(1), Some("x"));
    }

    fn clear_shown(n: u32) -> impl Fn(&mut EditCx) {
        move |cx| cx.set(Part::Shown(n), None)
    }

    /// Somebody else has set a part and emptied it again. That is a change, too: their undo may bring it back.
    #[test]
    fn an_emptied_part_is_not_forgotten() {
        let mut b = Both::new();
        b.edit(ME, name(1, "Anna"));
        b.edit(SCRIPT, show(1, false));
        b.edit(SCRIPT, clear_shown(1));
        b.conflicts(ME);
        // The script is not stuck, and after it neither am I.
        b.undo(SCRIPT).expect("undoes");
        assert!(!b.doc.shown(1));
        b.undo(SCRIPT).expect("undoes");
        b.undo(ME).expect("undoes");
        assert_eq!(b.doc, Document::default());

        // The same when the ghost is removed meanwhile.
        b.edit(ME, name(2, "Berta"));
        b.edit(SCRIPT, show(2, false));
        b.edit(SCRIPT, clear_shown(2));
        b.edit(ME, |cx| cx.remove(2));
        b.conflicts(SCRIPT);
        b.undo(ME).expect("undoes");
        assert_eq!((b.name(2), b.doc.shown(2)), (Some("Berta"), true));
        b.undo(SCRIPT).expect("undoes");
        assert!(!b.doc.shown(2));
        for who in [SCRIPT, ME] {
            b.undo(who).expect("undoes");
        }
        assert_eq!((b.doc, b.h.len()), (Document::default(), 0));
    }

    #[test]
    fn a_drag_back_to_where_it_began_is_no_step() {
        let mut b = Both::new();
        b.edit(ME, name(1, "Anna"));
        let before = (b.doc.clone(), b.h.len(), b.h.size());
        for text in ["B", "C", "Anna"] {
            b.drag(ME, Some(1), name(1, text));
        }
        assert_eq!((b.doc.clone(), b.h.len(), b.h.size()), before);
        // It can go on from there.
        b.drag(ME, Some(1), name(1, "D"));
        assert_eq!(b.h.len(), 2);
        b.undo(ME).expect("undoes");
        assert_eq!(b.name(1), Some("Anna"));
        b.undo(ME).expect("undoes");
        assert_eq!(b.doc, Document::default());
    }

    /// Whoever it was, by a command, by undo and by doing again; also when the step itself is forgotten.
    #[test]
    fn who_did_it_is_known() {
        let mut b = Both::new();
        let is = |b: &Both, moved, named| {
            assert_eq!(b.h.hands(1), Hands { moved, named });
        };
        is(&b, None, None);
        b.edit(ME, name(1, "Anna"));
        is(&b, Some(ME), None);
        b.edit(SCRIPT, name(1, "Berta"));
        is(&b, Some(ME), Some(SCRIPT));
        b.edit(ME, name(1, "Clara"));
        is(&b, Some(ME), Some(ME));
        b.undo(ME).expect("undoes");
        b.undo(SCRIPT).expect("undoes");
        is(&b, Some(ME), Some(SCRIPT));
        // Its looks are nobody's coming or going.
        b.edit(ME, show(1, false));
        is(&b, Some(ME), Some(SCRIPT));
        b.edit(SCRIPT, |cx| cx.remove(1));
        is(&b, Some(SCRIPT), Some(SCRIPT));
        b.undo(SCRIPT).expect("undoes");
        b.edit(ME, |cx| cx.remove(1));
        is(&b, Some(ME), Some(SCRIPT));
        b.undo(ME).expect("undoes");
        b.h.redo(&mut b.doc, ME).expect("again");
        assert_eq!(b.name(1), None);
        b.edit(SCRIPT, medal(Medal::Silver, true));
        is(&b, Some(ME), Some(SCRIPT));
        b.h.bring_back(&mut b.doc, ME, 1).expect("fits");
        assert_eq!(b.name(1), Some("Anna"));
        b.h.clear();
        is(&b, None, None);
    }

    /// Deleted for good, it is in no step any more. The rest of those steps stays, and nobody is stuck.
    #[test]
    fn a_thing_can_be_taken_out_of_all_steps() {
        let mut b = Both::new();
        b.edit(ME, name(1, "Anna"));
        b.edit(ME, name(2, "Berta"));
        b.edit(SCRIPT, show(1, false));
        b.edit(ME, |cx| {
            cx.remove(1);
            cx.remove(2);
        });
        b.h.forget_thing(1);
        let size: usize = b.h.steps.iter().map(Step::size).sum();
        assert_eq!((b.h.len(), b.h.size()), (2, size));
        assert_eq!(b.undo(SCRIPT), Ok(None));
        b.undo(ME).expect("undoes").expect("the other one");
        assert_eq!((b.name(1), b.name(2)), (None, Some("Berta")));
        // Nor by doing again.
        b.h.forget_thing(2);
        assert!(!b.h.can_redo(ME));
        assert_eq!(b.undo(ME), Ok(None));
    }

    /// The step that came between can be forgotten before the drag goes on. What it has set is still theirs.
    #[test]
    fn a_drag_does_not_take_over_what_a_forgotten_step_has_set() {
        let mut b = Both::new();
        b.edit(ME, name(1, "Anna"));
        b.drag(ME, Some(1), name(1, "B"));
        b.edit(SCRIPT, name(1, "Script"));
        let script = b.h.newest_of(SCRIPT).expect("a step");
        b.h.take(script);
        b.drag(ME, Some(1), name(1, "C"));
        assert_eq!(b.h.len(), 3);
        b.undo(ME).expect("undoes");
        assert_eq!(b.name(1), Some("Script"));
        b.conflicts(ME);
    }

    #[test]
    fn a_busy_program_does_not_push_out_the_persons_steps() {
        let mut b = Both::new();
        b.h.limit = 6000;
        for i in 0..5 {
            b.edit(ME, name(1, &format!("mine {i}")));
        }
        for i in 0..500 {
            b.edit(SCRIPT, name(2, &format!("{i} {}", "x".repeat(100))));
            assert!(b.h.size() <= 6000);
        }
        let of = |b: &Both, who| b.h.words().filter(|w| w.0 == who).count();
        assert_eq!(of(&b, ME), 5);
        assert!(of(&b, SCRIPT) > 3);
        for _ in 0..5 {
            assert!(b.undo(ME).expect("undoes").is_some());
        }
        assert_eq!(b.name(1), None);
        // Nor the other way round.
        for i in 0..500 {
            b.edit(ME, name(1, &format!("{i} {}", "x".repeat(100))));
        }
        assert!(of(&b, ME) > 3 && of(&b, SCRIPT) > 3);
    }

    /// The options of the command line are how things begin.
    #[test]
    fn what_the_start_has_set_is_no_step() {
        let mut b = Both::new();
        b.edit(Caller::Start, medal(Medal::Silver, true));
        assert_eq!((b.h.len(), b.undo(ME)), (0, Ok(None)));
        b.edit(ME, medal(Medal::Silver, false));
        b.undo(ME).expect("undoes");
        assert!(b.doc.medal_shown(Medal::Silver));
    }

    /// What is set for everybody in between is in nobody's way: only that is out of reach, not what was done before it, nor the rest of its step.
    #[test]
    fn what_the_start_sets_later_blocks_no_step() {
        let mut b = Both::new();
        b.edit(ME, name(1, "mine"));
        b.edit(ME, |cx| {
            medal(Medal::Silver, true)(cx);
            name(1, "mine, too")(cx);
        });
        b.edit(ME, medal(Medal::Silver, false));
        b.edit(SCRIPT, medal(Medal::Bronze, true));
        b.edit(Caller::Start, medal(Medal::Silver, true));
        let size: usize = b.h.steps.iter().map(Step::size).sum();
        assert_eq!((b.h.len(), b.h.size()), (3, size));
        b.undo(ME).expect("undoes").expect("the name");
        assert_eq!(b.name(1), Some("mine"));
        assert!(
            b.doc.medal_shown(Medal::Silver),
            "it stays as it was chosen"
        );
        // Doing again: the same.
        b.undo(SCRIPT).expect("undoes").expect("bronze");
        b.edit(Caller::Start, |cx| {
            medal(Medal::Silver, false)(cx);
            medal(Medal::Bronze, true)(cx);
        });
        assert!(!b.h.can_redo(SCRIPT) && b.h.can_redo(ME));
        b.h.redo(&mut b.doc, ME).expect("again").expect("the name");
        assert_eq!(b.name(1), Some("mine, too"));
        assert!(!b.doc.medal_shown(Medal::Silver));
        let size: usize = b.h.steps.iter().map(Step::size).sum();
        assert_eq!(b.h.size(), size);
        b.undo(ME).expect("undoes");
        b.undo(ME).expect("undoes").expect("the first");
        assert_eq!(b.name(1), None);
        assert_eq!(b.undo(ME), Ok(None));
    }

    #[test]
    fn what_is_not_sound_never_becomes_the_document() {
        let mut b = Both::new();
        let r = b.h.edit(&mut b.doc, ME, "bad", |cx| {
            show(5, true)(cx);
            Ok(())
        });
        assert_eq!(r.map(|r| r.1).map_err(|e| e.kind), Err(Kind::Internal));
        assert_eq!((b.doc, b.h.len()), (Document::default(), 0));
    }

    #[test]
    fn there_and_back_is_no_step() {
        let mut b = Both::new();
        b.edit(ME, |cx| {
            medal(Medal::Silver, true)(cx);
            medal(Medal::Silver, false)(cx);
            medal(Medal::Gold, true)(cx);
        });
        // Written out, they are what they were by default: that is a choice, and a step.
        assert_eq!(b.h.len(), 1);
        b.edit(ME, medal(Medal::Gold, true));
        assert_eq!(b.h.len(), 1, "nothing new");
    }

    #[test]
    fn the_history_has_a_size() {
        let mut b = Both::new();
        b.h.limit = 4000;
        b.edit(ME, name(1, "a"));
        for i in 0..500 {
            b.edit(ME, name(1, &format!("{i} {}", "x".repeat(100))));
            assert!(b.h.size() <= 4000);
        }
        let steps = b.h.len();
        assert!((3..40).contains(&steps), "{steps}");
        for _ in 0..steps {
            assert!(b.undo(ME).expect("undoes").is_some());
        }
        assert_eq!(b.undo(ME), Ok(None));
        assert!((1..=4000).contains(&b.h.size()), "to be done again");
        assert!(
            b.name(1).is_some_and(|n| n.len() > 100),
            "as far as it goes"
        );
        // One that is too large by itself can still be undone.
        b.edit(ME, name(1, &"y".repeat(9000)));
        assert_eq!(b.h.len(), 1);
        b.h.clear();
        assert_eq!((b.undo(ME), b.h.size()), (Ok(None), 0));
    }

    /// Things in one round of the random test.
    const THINGS: u32 = 12;

    fn parts() -> Vec<Part> {
        let things = (1..=THINGS).flat_map(|n| [Part::Name(n), Part::Shown(n)]);
        things.chain([Part::MedalShown(Medal::Silver)]).collect()
    }

    fn values(d: &Document) -> Vec<Option<Value>> {
        parts().into_iter().map(|p| d.get(p).cloned()).collect()
    }

    /// Whatever two callers do in whatever order, compared with a list of what each step did: an undo puts back exactly what its step
    /// had changed. And nobody is ever stuck: the newest step of all can always be undone, down to the empty document.
    #[test]
    fn random_edits_and_undos_give_back_what_was_there() {
        let mut seed = 0x1234_5678_u32;
        let mut random = move |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let (mut undone, mut conflicts, mut drained, mut redone) = (0, 0, 0, 0);
        for _ in 0..400 {
            let mut b = Both::new();
            // By step: what each part was before it.
            let mut was: BTreeMap<StepId, BTreeMap<usize, Option<Value>>> = BTreeMap::new();
            // A number is never used again, so a thing that is gone comes back only by undo.
            let mut made = 0;
            for i in 0..60u32 {
                let who = [ME, SCRIPT][random(2) as usize];
                let is_new = made == 0 || made < THINGS && random(6) == 0;
                let n = if is_new {
                    made += 1;
                    made
                } else {
                    made - random(made.min(3))
                };
                let there = b.name(n).is_some();
                let before = values(&b.doc);
                match random(10) {
                    _ if is_new => b.edit(who, name(n, &format!("{who} {i}"))),
                    0 if there => b.edit(who, name(n, &format!("{who} {i}"))),
                    1..=2 if there => b.edit(who, show(n, random(2) == 0)),
                    3..=4 if there => b.edit(who, clear_shown(n)),
                    5 if there => b.edit(who, |cx| cx.remove(n)),
                    6 if there => {
                        let text = ["a", "b"][random(2) as usize];
                        b.drag(who, Some(u64::from(i) / 8), name(n, text));
                    }
                    7 => b.edit(who, |cx| cx.set(Part::MedalShown(Medal::Silver), None)),
                    8 => b.edit(who, medal(Medal::Silver, random(2) == 0)),
                    _ => {
                        let whole = b.doc.clone();
                        let mine = b.h.newest_of(who).map(|at| b.h.steps[at].id);
                        match b.undo(who) {
                            Ok(None) => assert_eq!(mine, None),
                            Ok(Some(_)) => {
                                let step = mine.expect("a step");
                                let mut want = before.clone();
                                let before_it = was.remove(&step).expect("known");
                                for (k, v) in &before_it {
                                    want[*k] = v.clone();
                                }
                                assert_eq!(values(&b.doc), want);
                                undone += 1;
                                // Done again at once it is as if nothing had been.
                                if random(2) == 0 {
                                    let r = b.h.redo(&mut b.doc, who);
                                    assert!(r.expect("nobody was between").is_some());
                                    assert_eq!(b.doc, whole);
                                    was.insert(step, before_it);
                                    redone += 1;
                                }
                            }
                            Err(e) => {
                                assert_eq!(e.kind, Kind::Conflict, "{e}");
                                assert_eq!(values(&b.doc), before);
                                conflicts += 1;
                            }
                        }
                        continue;
                    }
                }
                // What the step did. A drag's step keeps what was before its first change; one that is back where it began is gone,
                // and the newest step is an older one, which has nothing to do with it.
                let after = values(&b.doc);
                let known: BTreeSet<StepId> = b.h.steps.iter().map(|s| s.id).collect();
                was.retain(|id, _| known.contains(id));
                if let Some(at) = b.h.newest_of(who).filter(|_| after != before) {
                    let step = &b.h.steps[at];
                    let w = was.entry(step.id).or_default();
                    for (k, part) in parts().iter().enumerate() {
                        if before[k] != after[k] && step.changes.contains_key(part) {
                            w.entry(k).or_insert_with(|| before[k].clone());
                        }
                    }
                }
                assert_eq!(b.doc.check(), Ok(()));
                let all = b.h.steps.iter().chain(b.h.undone.values().flatten());
                let size: usize = all.map(Step::size).sum();
                assert_eq!(size, b.h.size());
            }
            while let Some(newest) = b.h.steps.back().map(|s| s.who) {
                let r = b.undo(newest).expect("the newest step of all");
                assert!(r.is_some());
                drained += 1;
            }
            assert_eq!(b.doc, Document::default());
        }
        assert!(
            undone > 1000 && conflicts > 200 && drained > 5000 && redone > 500,
            "{undone} {conflicts} {drained} {redone}"
        );
    }

    /// The caller's own steps, one after the other, until their next edit; somebody else's edit elsewhere does not matter.
    #[test]
    fn undone_steps_can_be_done_again() {
        let mut b = Both::new();
        b.edit(ME, name(1, "one"));
        b.edit(ME, name(1, "two"));
        b.edit(ME, show(1, false));
        let last = b.doc.clone();
        let size = b.h.size();
        for _ in 0..3 {
            b.undo(ME).expect("undoes");
        }
        assert_eq!(b.name(1), None);
        b.edit(SCRIPT, name(2, "theirs"));
        assert!(!b.h.can_redo(SCRIPT) && b.h.can_redo(ME));
        for _ in 0..3 {
            let done = b.h.redo(&mut b.doc, ME).expect("does it again");
            assert_eq!(done.as_deref(), Some("an edit"));
        }
        assert_eq!(b.h.redo(&mut b.doc, ME), Ok(None));
        b.undo(SCRIPT).expect("theirs");
        assert_eq!(b.doc, last, "to the last number of a step");
        b.h.redo(&mut b.doc, SCRIPT).expect("theirs again");
        // Back and forth again, and then another edit: what was undone is forgotten.
        b.undo(ME).expect("undoes");
        b.edit(ME, name(1, "three"));
        assert_eq!(b.h.redo(&mut b.doc, ME), Ok(None));
        assert_eq!(b.name(1), Some("three"));
        assert!(b.h.size() > size);
        b.h.clear();
        assert_eq!(b.h.size(), 0);
    }

    /// Whoever has changed the same thing meanwhile keeps that.
    #[test]
    fn doing_again_overwrites_nobody() {
        let mut b = Both::new();
        b.edit(ME, name(1, "one"));
        b.edit(ME, name(1, "mine"));
        b.undo(ME).expect("undoes");
        b.edit(SCRIPT, name(1, "theirs"));
        let before = (b.doc.clone(), b.h.len());
        let e = b.h.redo(&mut b.doc, ME).expect_err("a conflict");
        assert_eq!(e.kind, Kind::Conflict, "{e}");
        assert!(e.message.contains("cannot be done again"), "{e}");
        assert_eq!((b.doc.clone(), b.h.len()), before);
        // One that takes a thing away, which has got more since.
        let mut b = Both::new();
        b.edit(ME, name(1, "one"));
        b.edit(ME, |cx| cx.remove(1));
        b.undo(ME).expect("undoes");
        b.edit(SCRIPT, show(1, false));
        let e = b.h.redo(&mut b.doc, ME).expect_err("a conflict");
        assert_eq!(e.kind, Kind::Conflict, "{e}");
    }
}
