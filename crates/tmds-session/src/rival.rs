//! Whom somebody races, and what a finish is worth beside their own best (`docs/studio/hunting.md` 6).
//!
//! The session does not know the person's drives, only those that are on the track. So the host says which is the best ([`Session::set_best`]) and where each
//! ghost is from ([`Session::tell_whence`]). It brings the best onto the track, also while somebody drives.
//!
//! **A new best is raced from the next start on,** never in the middle of a drive. And what is said of a finish is about the best there was before it: that
//! is noted when the line is crossed, since the host soon knows better.

use std::collections::{BTreeMap, BTreeSet};

use tmds_core::ghosts::Medal;
use tmds_core::tracks::TrackSource;
use tmds_sim::ghost::is_one_go;

use crate::document::{Document, Part, Value};
use crate::drive::{Driving, Grade, Wheel};
use crate::history::Caller;
use crate::names::GhostKey;
use crate::race::{Entry, Race};
use crate::score::Score;
use crate::session::{Session, State};

/// Whom the person wants to race. Theirs, whatever track is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Against {
    /// Their own best drive here, or gold as long as there is none.
    #[default]
    MyBest,
    Gold,
    /// Nobody is on the track, and no time is compared.
    Nobody,
}

/// The person's best drive on a track, of those that were driven in one go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Best {
    pub score: Score,
    /// Its number, if it is on the track.
    pub ghost: Option<u32>,
}

/// Where a ghost is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whence {
    /// The person has driven it.
    Mine,
    /// Somebody has added its file.
    File,
    Program,
    /// Nobody has said so.
    Unknown,
}

/// What a finish is beside the best that there was before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    First,
    /// The best until then.
    Better(Score),
    /// To the last bit. The earlier one stays the best.
    AsGood,
    /// The best, which it stays.
    Worse(Score),
    /// Not driven in one go: why, as [`tmds_sim::ghost::Block::not_in_one_go`] has it. That is no best time.
    Apart(u32),
}

/// What there was before a drive has finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Before {
    /// The host has not said.
    Unknown,
    Nothing,
    Best(Score),
}

#[derive(Default)]
pub(crate) struct Rivals {
    choice: Against,
    /// The followed ghost was to be raced, and the person has chosen somebody else.
    not_this: Option<GhostKey>,
    /// Of the track that the host has spoken of last.
    best: Option<(TrackSource, Option<Best>)>,
    whence: BTreeMap<u32, Whence>,
    /// What the host has switched on, and the person has not touched. That is for watching: only whom one races drives along.
    by_host: BTreeSet<u32>,
    /// How many finished ghosts of the open track nobody has said anything of.
    unknown: usize,
}

impl Rivals {
    /// Whom somebody wants to race stays.
    pub fn forget(&mut self) {
        (self.best, self.unknown, self.not_this) = (None, 0, None);
        self.whence.clear();
        self.by_host.clear();
    }
}

/// Who is on the track with somebody who drives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Along {
    raced: Option<GhostKey>,
    /// Nobody else either.
    alone: bool,
    /// Gold is shown as long as nobody has said anything about it. Beside one's own drive that is one too many.
    without_usual_gold: bool,
    /// Switched on by the host alone.
    by_host: BTreeSet<u32>,
}

impl Along {
    pub fn has(&self, e: &Entry, doc: &Document) -> bool {
        if self.alone {
            return false;
        }
        let is_by_host = matches!(e.key, GhostKey::Number(n) if self.by_host.contains(&n));
        let is_usual_gold = e.key == Medal::Gold.into()
            && !matches!(
                doc.get(Part::MedalShown(Medal::Gold)),
                Some(Value::Flag(true))
            );
        let is_wanted = !is_by_host && !(self.without_usual_gold && is_usual_gold);
        Some(e.key) == self.raced || is_wanted && Race::is_on(doc, e.key)
    }
}

impl State {
    pub fn against(&self) -> Against {
        self.rivals.choice
    }

    /// The person's best drive on the open track. `None` also if the host does not know.
    pub fn my_best(&self) -> Option<Best> {
        let here = self.race.as_ref()?.source;
        let (track, best) = self.rivals.best?;
        best.filter(|_| track == here)
    }

    /// Whether the host has said which is the person's best drive here, or that there is none. Else nobody may claim either.
    pub fn knows_my_best(&self) -> bool {
        self.before() != Before::Unknown
    }

    fn before(&self) -> Before {
        let here = self.race.as_ref().map(|r| r.source);
        match self.rivals.best {
            Some((track, best)) if Some(track) == here => {
                best.map_or(Before::Nothing, |b| Before::Best(b.score))
            }
            _ => Before::Unknown,
        }
    }

    pub fn whence(&self, number: u32) -> Whence {
        let known = self.rivals.whence.get(&number);
        known.copied().unwrap_or(Whence::Unknown)
    }

    /// How many finished ghosts of this track are in the host's storage of which nobody has said whose they are.
    pub fn unknown_here(&self) -> usize {
        self.rivals.unknown
    }

    /// The followed ghost, if somebody has chosen it to look at or to race, and it is not their own: a friend's, silver, a program's.
    pub fn followed_rival(&self) -> Option<GhostKey> {
        let key = self.stage.followed;
        let race = self.race.as_ref()?;
        race.driver(key).filter(|_| Race::is_on(&self.doc, key))?;
        let is_own = match key {
            GhostKey::Medal(m) => m == Medal::Gold,
            GhostKey::Number(n) => self.whence(n) == Whence::Mine || self.drives.contains(&n),
        };
        (!is_own).then_some(key)
    }

    /// Whom a drive that begins now is raced against.
    pub fn rival(&self) -> Option<GhostKey> {
        let race = self.race.as_ref()?;
        if self.rivals.choice == Against::Nobody {
            return None;
        }
        let followed = self.followed_rival();
        if let Some(key) = followed.filter(|k| Some(*k) != self.rivals.not_this) {
            return Some(key);
        }
        let there = |key: &GhostKey| race.entry(*key).is_some();
        let gold = Some(GhostKey::Medal(Medal::Gold)).filter(there);
        // Whoever drives sees fewer than are switched on, so it is not the focus.
        let on = || {
            let on = race
                .ghosts
                .iter()
                .filter(|e| Race::is_on(&self.doc, e.key))
                .map(|e| e.key);
            on.filter(|k| race.driver(*k).is_some())
        };
        let usual = || {
            let followed = on().find(|k| *k == self.stage.followed);
            followed.or_else(|| on().next())
        };
        match self.rivals.choice {
            Against::Gold => gold.or_else(usual),
            _ => {
                let best = self.my_best().and_then(|b| b.ghost);
                let best = best.map(GhostKey::Number).filter(there);
                best.or_else(usual)
            }
        }
    }

    /// Whether the person has driven this one, as far as anybody has said.
    fn is_mine(&self, key: GhostKey) -> bool {
        matches!(key, GhostKey::Number(n) if self.whence(n) == Whence::Mine)
    }

    /// Whether whoever drives races their best, which is another one as soon as they have beaten it.
    pub fn races_my_best(&self) -> bool {
        let raced = self.drive.wheel().filter(|w| !w.is_fixed);
        let raced = raced.and_then(|w| w.against);
        raced.is_some_and(|k| self.is_mine(k) && Some(k) != self.followed_rival())
    }

    /// Whether this is the person's best drive here.
    pub fn is_my_best(&self, key: GhostKey) -> bool {
        let best = self.my_best().and_then(|b| b.ghost);
        best.map(GhostKey::Number) == Some(key)
    }

    pub(crate) fn along(&self) -> Option<Along> {
        let (who, raced, is_fixed) = match &self.drive {
            Driving::No => return None,
            Driving::Preparing(p) => (p.who, p.against, p.is_fixed),
            Driving::At(w) => (w.who, w.against, w.is_fixed),
        };
        // One that somebody has named with the command is compared with, and is there only if it is switched on.
        let raced = raced.filter(|_| !is_fixed);
        let is_nobody = self.rivals.choice == Against::Nobody;
        (who == Caller::Person).then_some(Along {
            raced,
            alone: raced.is_none() && is_nobody && !is_fixed,
            without_usual_gold: raced.is_some_and(|k| self.is_mine(k)),
            by_host: self.rivals.by_host.clone(),
        })
    }

    /// What the finish at the wheel is worth, and the medal if it is the first of that kind here. `None`: there is no finish, or nobody knows of the
    /// person's other drives.
    pub fn verdict(&self) -> Option<(Verdict, Option<Grade>)> {
        let w = self.drive.wheel()?;
        let now = w.score()?;
        // Once it is handed over, the best that the host tells of can be this very drive.
        let now_known = || (!w.is_handed).then(|| self.before());
        let before = match w.best_before.or_else(now_known)? {
            Before::Unknown => return None,
            Before::Nothing => None,
            Before::Best(b) => Some(b),
        };
        if !is_one_go(w.not_in_one_go) {
            return Some((Verdict::Apart(w.not_in_one_go), None));
        }
        let grade = |s: Score| self.race.as_ref()?.grade_of(s);
        let verdict = match before {
            None => Verdict::First,
            Some(b) => match now.rank().cmp(&b.rank()) {
                std::cmp::Ordering::Less => Verdict::Better(b),
                std::cmp::Ordering::Equal => Verdict::AsGood,
                std::cmp::Ordering::Greater => Verdict::Worse(b),
            },
        };
        let won = grade(now).filter(|g| before.and_then(grade) < Some(*g));
        Some((verdict, won))
    }
}

impl Session {
    /// The person's best drive on this track. A drive that goes on keeps the one it has begun with.
    pub fn set_best(&mut self, track: TrackSource, best: Option<Best>) {
        let s = self.state_mut();
        if s.rivals.best != Some((track, best)) {
            s.rivals.best = Some((track, best));
            s.revision += 1;
        }
    }

    /// The host cannot say any more which is the best on this track: nothing is claimed until it can.
    pub fn best_is_unclear(&mut self, track: TrackSource) {
        let s = self.state_mut();
        if s.rivals.best.take_if(|b| b.0 == track).is_some() {
            s.revision += 1;
        }
    }

    /// Where the ghosts on the track are from, by their numbers, and how many of its finished ones in the storage nobody has said anything of.
    pub fn tell_whence(&mut self, whence: BTreeMap<u32, Whence>, unknown: usize) {
        let s = self.state_mut();
        if s.rivals.whence != whence || s.rivals.unknown != unknown {
            (s.rivals.whence, s.rivals.unknown) = (whence, unknown);
            s.revision += 1;
        }
    }

    /// As it was chosen another time.
    pub fn set_against(&mut self, choice: Against) {
        if self.state().rivals.choice != choice {
            self.state_mut().rivals.choice = choice;
            self.race_the_chosen();
        }
    }

    /// The person wants to race this one: it counts at once, and for this drive also instead of a ghost that is followed. `None`: the followed one.
    pub fn race_against(&mut self, choice: Option<Against>) {
        let followed = self.state().followed_rival();
        let rivals = &mut self.state_mut().rivals;
        match choice {
            Some(choice) => (rivals.choice, rivals.not_this) = (choice, followed),
            None => {
                rivals.not_this = None;
                if rivals.choice == Against::Nobody {
                    rivals.choice = Against::MyBest;
                }
            }
        }
        self.race_the_chosen();
    }

    fn race_the_chosen(&mut self) {
        let rival = self.state().rival();
        match &mut self.state_mut().drive {
            Driving::At(w) if w.who == Caller::Person && !w.is_test() => {
                (w.against, w.is_fixed) = (rival, false);
            }
            Driving::Preparing(p) if p.who == Caller::Person && !p.is_test() => {
                (p.against, p.is_fixed) = (rival, false);
            }
            _ => {}
        }
        self.turned();
    }

    /// The line has been crossed: what was best until then is what counts for this drive.
    pub(crate) fn note_best_before(&mut self) {
        let known = self.state().before();
        if let Driving::At(w) = &mut self.state_mut().drive {
            if w.finish_raw().is_none() {
                w.best_before = None;
            } else if w.best_before.is_none() && known != Before::Unknown && !w.is_handed {
                w.best_before = Some(known);
            }
        }
    }

    /// Whether the person has switched this one on or off themselves, and which of the two it is now for them: what a program has switched is not their choice.
    pub fn ticked(&mut self, number: u32) -> Option<bool> {
        let is_by_hand =
            self.history().is_about_by_the_person(number) && self.state().doc.has(number);
        if is_by_hand && self.state().rivals.by_host.contains(&number) {
            self.state_mut().rivals.by_host.remove(&number);
        }
        is_by_hand.then(|| self.is_shown_for_the_person(number))
    }

    /// Switches a ghost on or off that the host has brought, as long as nobody has done anything with it. That is no step.
    pub fn tick_brought(&mut self, number: u32, on: bool) {
        let s = self.state();
        let is_free = s.brought.contains(&number) && !self.history().is_about(number);
        if !is_free || !s.doc.has(number) {
            return;
        }
        let by_host = &mut self.state_mut().rivals.by_host;
        let is_new = match on {
            true => by_host.insert(number),
            false => by_host.remove(&number),
        };
        if self.state().doc.shown(number) == on {
            if is_new {
                self.turned();
            }
            return;
        }
        let done = self.past_locks(|s| {
            s.edit_at_start("Ghosts", |cx| {
                cx.set(Part::Shown(number), Some(Value::Flag(on)));
                Ok(())
            })
        });
        debug_assert!(done.is_ok(), "it was there");
    }
}

impl Wheel {
    /// Before each new attempt: whoever is raced by choice may be another one by now.
    pub(crate) fn begin_against(&mut self, rival: Option<GhostKey>) {
        if !self.is_fixed {
            self.against = rival;
        }
    }
}
