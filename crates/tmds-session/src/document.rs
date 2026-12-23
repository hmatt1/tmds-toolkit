//! What can be undone: a map from small keys to values, each with the step that put it there.

use std::collections::BTreeMap;
use std::sync::Arc;

use tmds_core::ghosts::Medal;

use crate::error::{Error, Kind};

/// The number of an undo step. It is kept with every value the step has put into the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StepId(pub u64);

/// A part of the document that is changed, and undone, by itself.
///
/// Whether a medal ghost is shown is one choice for the whole project, as in the app before; the project's own ghosts have it each.
/// The numbered ones are not made by any command yet: they are here because undo has to be right for things that come and go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    MedalShown(Medal),
    /// A ghost of the project exists as long as it has a name.
    Name(u32),
    Shown(u32),
}

impl Part {
    /// The thing it belongs to, if that can come and go.
    pub fn thing(self) -> Option<u32> {
        match self {
            Self::MedalShown(_) => None,
            Self::Name(n) | Self::Shown(n) => Some(n),
        }
    }

    /// What it is, in words for a person.
    pub fn words(self) -> String {
        match self {
            Self::MedalShown(m) => format!("whether the {} ghost is shown", m.name()),
            Self::Name(n) => format!("the name of ghost g{n}"),
            Self::Shown(n) => format!("whether ghost g{n} is shown"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Flag(bool),
    Text(Arc<str>),
}

impl Value {
    fn size(&self) -> usize {
        match self {
            Self::Flag(_) => 0,
            Self::Text(t) => t.len(),
        }
    }
}

/// A value and the step it is from. One that was taken away leaves its step behind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub value: Option<Value>,
    pub by: StepId,
}

/// `None`: never touched.
pub type Kept = Option<Slot>;

/// About what a kept value takes in the history.
pub fn bytes_of(kept: &Kept) -> usize {
    let value = kept.as_ref().and_then(|s| s.value.as_ref());
    std::mem::size_of::<Slot>() + value.map_or(0, Value::size)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    slots: BTreeMap<Part, Slot>,
}

impl Document {
    pub fn get(&self, part: Part) -> Option<&Value> {
        self.slots.get(&part)?.value.as_ref()
    }

    fn flag(&self, part: Part) -> Option<bool> {
        match self.get(part)? {
            Value::Flag(b) => Some(*b),
            Value::Text(_) => None,
        }
    }

    /// Gold is shown until somebody chooses otherwise.
    pub fn medal_shown(&self, m: Medal) -> bool {
        self.flag(Part::MedalShown(m)).unwrap_or(m == Medal::Gold)
    }

    pub fn shown(&self, number: u32) -> bool {
        self.flag(Part::Shown(number)).unwrap_or(true)
    }

    pub(crate) fn slot(&self, part: Part) -> Kept {
        self.slots.get(&part).cloned()
    }

    pub(crate) fn put(&mut self, part: Part, kept: Kept) {
        match kept {
            Some(slot) => self.slots.insert(part, slot),
            None => self.slots.remove(&part),
        };
    }

    /// Every part of a thing that anybody has ever set, also those that are empty again: somebody's undo may bring those back.
    pub(crate) fn parts_of(&self, thing: u32) -> impl Iterator<Item = Part> + '_ {
        let all = self.slots.keys().copied();
        all.filter(move |p| p.thing() == Some(thing))
    }

    /// Nothing is left of a thing that is not there. Checked before every change, an undo too, takes effect.
    pub(crate) fn check(&self) -> Result<(), Error> {
        let there = self.slots.iter().filter(|(_, s)| s.value.is_some());
        for part in there.map(|(p, _)| *p) {
            if part
                .thing()
                .is_some_and(|n| self.get(Part::Name(n)).is_none())
            {
                return Err(Error::new(
                    Kind::Internal,
                    "this would leave a part of a ghost that is gone",
                ));
            }
        }
        Ok(())
    }
}

/// The document as an edit changes it. Only edits get one. It notes what was there before.
pub struct EditCx {
    pub(crate) doc: Document,
    pub(crate) before: BTreeMap<Part, Kept>,
    id: StepId,
}

impl EditCx {
    pub(crate) fn new(doc: &Document, id: StepId) -> Self {
        Self {
            doc: doc.clone(),
            before: BTreeMap::new(),
            id,
        }
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    /// `None`: back to the default, or gone.
    pub fn set(&mut self, part: Part, value: Option<Value>) {
        if self.doc.get(part) == value.as_ref() {
            return;
        }
        let was = self.doc.slot(part);
        self.before.entry(part).or_insert(was);
        self.doc.put(part, Some(Slot { value, by: self.id }));
    }

    /// Takes a thing away with every part it has by now, whoever made them. Its empty parts are ours from now on as well: else an
    /// undo of whoever emptied them would bring back a part of a thing that is gone.
    pub fn remove(&mut self, thing: u32) {
        if self.doc.get(Part::Name(thing)).is_none() {
            return;
        }
        let parts: Vec<Part> = self.doc.parts_of(thing).collect();
        for p in parts {
            let was = self.doc.slot(p);
            self.before.entry(p).or_insert(was);
            let empty = Slot {
                value: None,
                by: self.id,
            };
            self.doc.put(p, Some(empty));
        }
    }
}
