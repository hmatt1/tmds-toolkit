//! How the person had what programs have changed since, part by part: buttons, names, looks, locks, and ghosts that were taken off the track. **Put back** is made of
//! this, what the host may store for the person, and what has to be asked about before it goes ([`crate::guests`]).
//!
//! A program's step leaves its number with every value it has put into the document. Here is, for each such value, what the person had there before any program
//! came. So it does not matter how often programs have changed a thing, in which order, or whether their steps are still known.
//!
//! What a program has made itself is nobody's until the person works on it or keeps it: no way back is held for that.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::document::{Document, Kept, Part, Slot, StepId, Value};
use crate::guests::IN_A_BROWSER;
use crate::history::Caller;
use crate::runs::Run;

type Changed = BTreeMap<Part, (Kept, Kept)>;

fn value(k: &Kept) -> Option<&Value> {
    k.as_ref().and_then(|s| s.value.as_ref())
}

#[derive(Default)]
pub(crate) struct Before {
    /// By the part, and the program's step that has left a value there.
    slots: BTreeMap<(Part, StepId), Kept>,
    /// What programs have made, until the person keeps it. It outlives a closed game, as those ghosts do.
    made: BTreeSet<u32>,
    /// Of these, what the person has worked on.
    touched: BTreeSet<u32>,
    /// How many were left when it was tidied up last.
    left: usize,
}

impl Before {
    /// A program has made this, and the person has not kept it: nothing stores it by itself.
    pub fn is_made_by_a_program(&self, thing: u32) -> bool {
        !IN_A_BROWSER && self.made.contains(&thing)
    }

    /// And the person has not even worked on it.
    fn is_nobodys(&self, thing: u32) -> bool {
        self.made.contains(&thing) && !self.touched.contains(&thing)
    }

    pub fn is_nobodys_now(&self, thing: u32) -> bool {
        !IN_A_BROWSER && self.is_nobodys(thing)
    }

    /// Whether a program has changed anything of it.
    pub fn has_changed(&self, doc: &Document, thing: u32) -> bool {
        let mut parts = doc.parts_of(thing);
        !IN_A_BROWSER && !self.slots.is_empty() && parts.any(|p| self.of(doc, p).is_some())
    }

    /// Whether the person had this one with a recording.
    pub fn had_file(&self, doc: &Document, thing: u32) -> bool {
        let had = self.of(doc, Part::File(thing));
        had.is_some_and(|k| value(k).is_some())
    }

    pub fn is_the_programs_own(&self, part: Part) -> bool {
        !IN_A_BROWSER && part.thing().is_some_and(|n| self.is_nobodys(n))
    }

    /// An edit has just become a step.
    pub fn note(&mut self, who: Caller, id: StepId, changes: &Changed) {
        if IN_A_BROWSER {
            return;
        }
        let things = || changes.keys().filter_map(|p| p.thing());
        match who {
            Caller::Start => {}
            Caller::Person => {
                let worked_on: Vec<u32> = things().filter(|n| self.made.contains(n)).collect();
                self.touched.extend(worked_on);
            }
            Caller::Connection(_) => {
                for (part, (was, now)) in changes {
                    let Part::Name(n) = part else { continue };
                    let is_new = value(was).is_none() && value(now).is_some();
                    // One that comes back is no new one.
                    if is_new && self.under(*part, was).is_none() {
                        self.made.insert(*n);
                    }
                }
                for (part, (was, _)) in changes {
                    if !self.is_the_programs_own(*part) {
                        let had = self.under(*part, was).unwrap_or(was).clone();
                        self.slots.insert((*part, id), had);
                    }
                }
            }
        }
    }

    /// What the person had where a program has left this.
    fn under(&self, part: Part, left: &Kept) -> Option<&Kept> {
        self.slots.get(&(part, left.as_ref()?.by))
    }

    /// The same for what is there now. `None`: it is as the person has it.
    pub fn of(&self, doc: &Document, part: Part) -> Option<&Kept> {
        if IN_A_BROWSER {
            return None;
        }
        self.under(part, &doc.slot(part))
    }

    /// Everything that is not as the person has it, with how they had it.
    pub fn now<'a>(&'a self, doc: &'a Document) -> impl Iterator<Item = (Part, &'a Kept)> {
        let is_there = |(part, by): (Part, StepId)| doc.slot(part).is_some_and(|s| s.by == by);
        let all = self.slots.iter().filter(move |(at, _)| is_there(**at));
        all.map(|((part, _), had)| (*part, had))
    }

    /// Of one kind of parts, which are beside each other.
    fn some<'a>(
        &'a self,
        doc: &'a Document,
        kind: fn(u32) -> Part,
    ) -> impl Iterator<Item = (Part, &'a Kept)> {
        let from = (kind(0), StepId(0));
        let all = self.slots.range(from..=(kind(u32::MAX), StepId(u64::MAX)));
        let is_there = |(part, by): (Part, StepId)| doc.slot(part).is_some_and(|s| s.by == by);
        let all = all.filter(move |(at, _)| is_there(**at));
        all.map(|((part, _), had)| (*part, had))
    }

    /// The person's ghosts and runs that a program has taken off the track, with their names.
    pub fn gone(&self, doc: &Document) -> Vec<(u32, String)> {
        let names = self.some(doc, Part::Name);
        let gone = names.filter_map(|(part, had)| match (part, value(had)) {
            (Part::Name(n), Some(Value::Text(t))) if !doc.has(n) => Some((n, t.to_string())),
            _ => None,
        });
        gone.collect()
    }

    /// The runs whose buttons a program has changed, as the person had them. Also those that are gone.
    pub fn runs(&self, doc: &Document) -> Vec<(u32, Arc<Run>)> {
        let runs = self.some(doc, Part::Run);
        let all = runs.filter_map(|(part, had)| match (part, value(had)) {
            (Part::Run(n), Some(Value::Run(r))) => Some((n, Arc::clone(r))),
            _ => None,
        });
        all.collect()
    }

    /// The parts of a thing as the person had them: with `all` also those that no program has changed.
    pub fn parts_of(&self, doc: &Document, thing: u32, all: bool) -> Vec<(Part, Value)> {
        let parts = doc.parts_of(thing).filter_map(|p| {
            let had = match self.of(doc, p) {
                Some(had) => value(had).cloned(),
                None => doc.get(p).filter(|_| all).cloned(),
            };
            Some((p, had?))
        });
        parts.collect()
    }

    /// What is not as the person has it of one thing, with how they had it.
    pub fn changed_of(&self, doc: &Document, thing: u32) -> Vec<(Part, Option<Value>)> {
        if IN_A_BROWSER {
            return Vec::new();
        }
        let parts = doc.parts_of(thing);
        let all = parts.filter_map(|p| Some((p, value(self.of(doc, p)?).cloned())));
        all.collect()
    }

    /// A thing is there again, and this of it is still a program's.
    pub fn hold(&mut self, doc: &Document, part: Part, had: Option<Value>) {
        if let Some(slot) = doc.slot(part) {
            // The steps from before are gone.
            let by = StepId(0);
            let had = had.map(|v| Slot { value: Some(v), by });
            self.slots.insert((part, slot.by), had);
        }
    }

    /// Something that a step remembers as it was. If a program had left it, it is what the person had now.
    pub fn rebase(&self, part: Part, was: &mut Kept) {
        if let Some(had) = self.under(part, was) {
            *was = had.clone();
        }
    }

    /// A drag goes on: what this step has left is that one's now.
    pub fn is_part_of(&mut self, part: Part, new: StepId, old: StepId) {
        if IN_A_BROWSER {
            return;
        }
        if let Some(had) = self.slots.remove(&(part, new)) {
            self.slots.entry((part, old)).or_insert(had);
        }
    }

    /// Nobody asks for these any more.
    pub fn forget(&mut self, which: impl Fn(Part) -> bool) {
        self.slots.retain(|(p, _), _| !which(*p));
    }

    pub fn is_made(&mut self, thing: u32) {
        if !IN_A_BROWSER {
            self.made.insert(thing);
        }
    }

    /// The things of which something is held.
    pub fn things(&self) -> impl Iterator<Item = u32> + '_ {
        self.slots.keys().filter_map(|(p, _)| p.thing())
    }

    /// The person keeps it: it is theirs from here on.
    pub fn is_kept(&mut self, thing: u32) {
        if !IN_A_BROWSER {
            self.made.remove(&thing);
            self.touched.remove(&thing);
        }
    }

    /// The game is closed. What programs have made is so still.
    pub fn close(&mut self) {
        if !IN_A_BROWSER {
            self.slots.clear();
            self.left = 0;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Whether there may be much in it that nothing leads to any more.
    pub fn is_untidy(&self) -> bool {
        !IN_A_BROWSER && self.slots.len() > 1000 + 2 * self.left
    }

    /// Keeps only what the document or a step still leads to.
    pub fn tidy(&mut self, is_known: impl Fn(Part, StepId) -> bool) {
        self.slots.retain(|(p, by), _| is_known(*p, *by));
        self.left = self.slots.len();
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.slots.len()
    }
}
