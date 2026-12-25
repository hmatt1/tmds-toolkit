//! What can be undone: a map from small keys to values, each with the step that put it there.

use std::collections::BTreeMap;
use std::sync::Arc;

use tmds_core::ghosts::Medal;
use tmds_core::tracks::TrackSource;

use crate::build::BuiltTrack;
use crate::error::{Error, Kind};
use crate::lines::{LineField, LineValue, Rgb};
use crate::names::GhostKey;
use crate::own::{GhostFile, MAX_GHOSTS, MAX_MEMORY, MAX_SHOWN};
use crate::own_blocks::MadeBlock;
use crate::runs::{MAX_RUNS, Run};
use crate::sounds::Effect;

/// The number of an undo step. It is kept with every value the step has put into the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StepId(pub u64);

/// Whose skin or offset it is. A medal's is that of one track; that it is shown holds for all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Whose {
    Medal(TrackSource, Medal),
    Own(u32),
}

impl Whose {
    /// The ghost `key` in the list of `track`.
    pub fn of(track: TrackSource, key: GhostKey) -> Self {
        match key {
            GhostKey::Medal(m) => Self::Medal(track, m),
            GhostKey::Number(n) => Self::Own(n),
        }
    }

    fn words(self) -> String {
        match self {
            Self::Medal(_, m) => format!("the {} ghost", m.name()),
            Self::Own(n) => format!("ghost g{n}"),
        }
    }
}

/// A part of the document that is changed, and undone, by itself.
///
/// Whether a medal ghost is shown is one choice for the whole project, as in the app before; the project's own ghosts have it each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    MedalShown(Medal),
    /// A ghost of the project exists as long as it has a name.
    Name(u32),
    /// Its recording, which never changes.
    File(u32),
    /// Its buttons, if it is a run. It has these or a recording.
    Run(u32),
    /// Or it is a copy of a medal, whose recording is the game's.
    Copy(u32),
    Shown(u32),
    Skin(Whose),
    /// How many steps after the race clock it starts; below 0 before it.
    Offset(Whose),
    /// The colour that tells it from the others.
    Colour(Whose),
    /// How solid its car is, in percent.
    Opacity(Whose),
    NameTag(Whose),
    Tags(Whose),
    Locked(Whose),
    /// Where it is in the list.
    Place(Whose),
    /// How the line of a ghost looks where it differs, or without one that of all others, on every track.
    Line(Option<Whose>, LineField),
    EffectOn(Effect),
    /// Whether it is heard of all ghosts, and not only of the followed one.
    EffectOfAll(Effect),
    /// A track that is built here, all of it. Its number is one of the ghosts', but it is no thing with parts: undo has a rule of its own for it
    /// ([`crate::history::History::undo`]).
    Track(u32),
    /// A block of the game that is changed here, all of it. As with a track, its number is one of the ghosts', and it is no thing with parts.
    Block(u32),
}

impl Part {
    /// The thing it belongs to, if that can come and go.
    pub fn thing(self) -> Option<u32> {
        match self {
            Self::Shown(n) => Some(n),
            Self::Name(n) | Self::File(n) | Self::Run(n) | Self::Copy(n) => Some(n),
            _ => match self.whose() {
                Some(Whose::Own(n)) => Some(n),
                _ => None,
            },
        }
    }

    /// The ghost that it is something of.
    pub(crate) fn ghost(self) -> Option<GhostKey> {
        match self.whose() {
            Some(Whose::Medal(_, m)) => Some(GhostKey::Medal(m)),
            _ => self.thing().map(GhostKey::Number),
        }
    }

    /// Whose looks it is one of.
    fn whose(self) -> Option<Whose> {
        match self {
            Self::Skin(w) | Self::Offset(w) | Self::Colour(w) | Self::Opacity(w) => Some(w),
            Self::NameTag(w) | Self::Tags(w) | Self::Locked(w) | Self::Place(w) => Some(w),
            Self::Line(w, _) => w,
            Self::MedalShown(_) | Self::EffectOn(_) | Self::EffectOfAll(_) => None,
            Self::Track(_) | Self::Block(_) => None,
            Self::Name(_) | Self::File(_) | Self::Run(_) | Self::Copy(_) | Self::Shown(_) => None,
        }
    }

    /// The ghost whose lock keeps this from being changed. Whether it is shown and where it is in the list are no part of the ghost itself.
    pub(crate) fn locked_with(self) -> Option<Whose> {
        match self {
            Self::Name(n) | Self::File(n) | Self::Run(n) | Self::Copy(n) => Some(Whose::Own(n)),
            Self::Locked(_) | Self::Place(_) => None,
            _ => self.whose(),
        }
    }

    /// What it is, in words for a person.
    pub fn words(self) -> String {
        match self {
            Self::MedalShown(m) => format!("whether the {} ghost is shown", m.name()),
            Self::Name(n) => format!("the name of ghost g{n}"),
            Self::File(n) => format!("the recording of ghost g{n}"),
            Self::Run(n) => format!("the buttons of g{n}"),
            Self::Copy(n) => format!("what g{n} is a copy of"),
            Self::Shown(n) => format!("whether ghost g{n} is shown"),
            Self::Colour(w) => format!("the colour of {}", w.words()),
            Self::Opacity(w) => format!("how solid the car of {} is", w.words()),
            Self::NameTag(w) => format!("the name tag of {}", w.words()),
            Self::Tags(w) => format!("the tags of {}", w.words()),
            Self::Locked(w) => format!("whether {} is locked", w.words()),
            Self::Place(w) => format!("the place of {} in the list", w.words()),
            Self::Skin(w) => format!("the skin of {}", w.words()),
            Self::Offset(w) => format!("the start of {}", w.words()),
            Self::Line(w, f) => {
                let line = if f.is_of_a_trail() { "trail" } else { "line" };
                match w {
                    Some(w) => format!("{} of the {line} of {}", f.words(), w.words()),
                    None => format!("{} of the {line}s", f.words()),
                }
            }
            Self::EffectOn(e) if !e.is_sound() => format!("\"{}\"", e.title()),
            Self::EffectOn(e) => format!("the sound \"{}\"", e.title()),
            Self::Track(n) => format!("track {}", crate::build::track_key(n)),
            Self::Block(n) => format!("block {}", crate::own_blocks::block_key(n)),
            Self::EffectOfAll(e) => format!("whose sound \"{}\" is", e.title()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Flag(bool),
    Text(Arc<str>),
    Number(i32),
    Ghost(Arc<GhostFile>),
    Run(Arc<Run>),
    Line(LineValue),
    Colour(Rgb),
    Tags(Arc<[Arc<str>]>),
    /// See [`Document::place`].
    Place(i64),
    Medal(TrackSource, Medal),
    Track(Arc<BuiltTrack>),
    Block(Arc<MadeBlock>),
}

impl Value {
    fn size(&self) -> usize {
        match self {
            Self::Flag(_) | Self::Number(_) => 0,
            Self::Text(t) => t.len(),
            Self::Ghost(g) => g.size(),
            // The original is somebody else's.
            Self::Run(r) => size_of_val(&*r.buttons),
            Self::Line(l) => l.size(),
            Self::Track(t) => t.size(),
            Self::Block(b) => b.size(),
            Self::Tags(t) => t.iter().map(|t| t.len() + size_of::<Arc<str>>()).sum(),
            Self::Colour(_) | Self::Place(_) | Self::Medal(..) => 0,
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

    /// The parts between two that have a value.
    pub(crate) fn range(
        &self,
        parts: std::ops::RangeInclusive<Part>,
    ) -> impl Iterator<Item = (Part, &Value)> {
        let all = self.slots.range(parts);
        all.filter_map(|(p, s)| Some((*p, s.value.as_ref()?)))
    }

    fn flag(&self, part: Part) -> Option<bool> {
        match self.get(part)? {
            Value::Flag(b) => Some(*b),
            _ => None,
        }
    }

    fn number(&self, part: Part) -> Option<i32> {
        match self.get(part)? {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// The skin somebody has chosen for a ghost.
    pub fn skin(&self, whose: Whose) -> Option<u8> {
        self.number(Part::Skin(whose))
            .and_then(|n| u8::try_from(n).ok())
    }

    pub fn offset(&self, whose: Whose) -> i32 {
        self.number(Part::Offset(whose)).unwrap_or(0)
    }

    pub fn file(&self, number: u32) -> Option<&Arc<GhostFile>> {
        match self.get(Part::File(number))? {
            Value::Ghost(g) => Some(g),
            _ => None,
        }
    }

    /// The project's own ghosts with their recordings, by their numbers.
    pub fn own_ghosts(&self) -> impl Iterator<Item = (u32, &Arc<GhostFile>)> {
        let files = self.slots.range(Part::File(0)..=Part::File(u32::MAX));
        files.filter_map(|(p, s)| match (p, &s.value) {
            (Part::File(n), Some(Value::Ghost(g))) => Some((*n, g)),
            _ => None,
        })
    }

    /// The project's runs, by their numbers.
    pub fn runs(&self) -> impl Iterator<Item = (u32, &Arc<Run>)> {
        let runs = self.slots.range(Part::Run(0)..=Part::Run(u32::MAX));
        runs.filter_map(|(p, s)| match (p, &s.value) {
            (Part::Run(n), Some(Value::Run(r))) => Some((*n, r)),
            _ => None,
        })
    }

    /// The numbers of all recordings and runs, each with its track, in order.
    pub(crate) fn numbers(&self) -> BTreeMap<u32, TrackSource> {
        let files = self.own_ghosts().map(|(n, f)| (n, f.track));
        files
            .chain(self.runs().map(|(n, r)| (n, r.track)))
            .chain(self.copies())
            .collect()
    }

    /// Whether one of the project's own ghosts is there, on whatever track.
    pub fn has(&self, number: u32) -> bool {
        self.get(Part::Name(number)).is_some()
    }

    /// Gold is shown until somebody chooses otherwise.
    pub fn medal_shown(&self, m: Medal) -> bool {
        self.flag(Part::MedalShown(m)).unwrap_or(m == Medal::Gold)
    }

    pub fn shown(&self, number: u32) -> bool {
        self.flag(Part::Shown(number)).unwrap_or(true)
    }

    /// The name of one of the project's own ghosts.
    pub fn name(&self, key: GhostKey) -> Option<&str> {
        let GhostKey::Number(n) = key else {
            return None;
        };
        match self.get(Part::Name(n))? {
            Value::Text(t) => Some(t),
            _ => None,
        }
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

    /// How many of the project's own ghosts are switched on, on one track.
    pub(crate) fn shown_on(&self, track: TrackSource) -> usize {
        let on = |(n, on): &(u32, TrackSource)| *on == track && self.shown(*n);
        self.numbers().into_iter().filter(on).count()
    }

    /// The limits, and that nothing is left of a thing that is not there. Checked before every change, an undo too, takes effect.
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
        let (mut count, mut memory) = (0, 0);
        let mut shown: BTreeMap<TrackSource, usize> = BTreeMap::new();
        for (_, file) in self.own_ghosts() {
            count += 1;
            memory += file.memory();
        }
        for (n, track) in self.numbers() {
            *shown.entry(track).or_default() += usize::from(self.shown(n));
        }
        memory += self.runs().map(|(_, r)| r.memory()).sum::<usize>();
        if self.runs().count() > MAX_RUNS {
            return Err(Error::too_large("runs in a project", MAX_RUNS));
        }
        count += self.copies().count();
        if count > MAX_GHOSTS {
            return Err(Error::too_large("ghosts in a project", MAX_GHOSTS));
        }
        if memory > MAX_MEMORY {
            return Err(Error::too_large("bytes of ghosts in a project", MAX_MEMORY));
        }
        if shown.values().any(|n| *n > MAX_SHOWN) {
            return Err(Error::too_large("ghosts shown on one track", MAX_SHOWN));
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
