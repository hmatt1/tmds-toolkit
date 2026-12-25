//! Many ghosts (`docs/studio/ghost-list.md`): what each of them has besides its drive, which of them are selected, their order, copies, and
//! how far two of them are apart.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use tmds_core::ghosts::{Medal, Split, SplitDifference, TICK, split_difference};
use tmds_core::tracks::TrackSource;
use tmds_sim::ghost::Extra;

use crate::clock::Sight;
use crate::commands::{
    Around, Edit, GhostsDuplicate, GhostsGetGaps, GhostsMove, GhostsSelect, GhostsSet, LinesSet,
    Meant, PointIs, View, ViewCx, given, meant, names, resolve, within,
};
use crate::document::{Document, EditCx, Part, StepId, Value, Whose};
use crate::drive::Check;
use crate::error::{Error, Kind};
use crate::history::{By, Caller};
use crate::lines::{LineColour, LineField, LineValue, Rgb};
use crate::names::{Change, GhostKey, seconds};
use crate::own::{MAX_NAME, MAX_OFFSET, SKINS, clean_name};
use crate::race::Recording;
use crate::session::{Session, State};

/// How solid a car can be: weaker than this nobody would find it again.
pub const SOLID: (f64, f64) = (0.05, 1.0);
/// Tags of a ghost, and letters of a tag.
pub const MAX_TAGS: usize = 8;
pub const MAX_TAG: usize = 24;
/// How far apart two ghosts are in the order while nobody has moved them: room for others in between.
const APART: i64 = 1 << 20;
/// How far apart those are that are put behind the last one. Whoever comes later is behind them still.
const CLOSE: i64 = 1 << 10;

/// What a ghost is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GhostKind {
    /// One of the game's, or a copy of one.
    Medal,
    /// Driven with this toolkit, here or elsewhere: its file has more than the game writes.
    Drive,
    /// A file as the game writes it.
    File,
    /// Its buttons can be changed.
    Run,
}

impl GhostKind {
    pub const ALL: [Self; 4] = [Self::Medal, Self::Drive, Self::File, Self::Run];

    pub fn name(self) -> &'static str {
        match self {
            Self::Medal => "medal",
            Self::Drive => "drive",
            Self::File => "file",
            Self::Run => "run",
        }
    }
}

/// Ghosts of the open track for which all of this is so.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct GhostFilter {
    pub kind: Option<GhostKind>,
    /// It has this tag, whether its letters are large or small.
    pub tag: Option<String>,
    /// Its name has this in it, whether its letters are large or small.
    pub name: Option<String>,
    pub shown: Option<bool>,
    pub locked: Option<bool>,
    pub finished: Option<bool>,
    /// Written in seconds.
    #[serde(rename = "faster_than_s", deserialize_with = "raw_of_seconds")]
    pub faster_than_raw: Option<u32>,
    /// On a platform track: known to have no more than so many.
    pub retries_at_most: Option<u32>,
}

/// The first whole number of the game's units that is not below so many seconds: whoever is faster than the one is faster than the other.
fn raw_of_seconds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    let raw = (f64::deserialize(d)? * 4096.0).ceil();
    let fits = (0.0..=f64::from(u32::MAX)).contains(&raw);
    let no = || serde::de::Error::custom("a time in seconds is 0 or more");
    fits.then_some(Some(raw as u32)).ok_or_else(no)
}

impl GhostFilter {
    fn fits(&self, s: &Sight<'_>, key: GhostKey) -> bool {
        let Some(race) = s.race else { return false };
        let whose = Whose::of(race.source, key);
        let is = |want: Option<bool>, now: bool| want.is_none_or(|w| w == now);
        let time = || race.driver(key).and_then(|d| d.time_raw());
        let has_name = |part: &String| {
            let name = s
                .doc
                .name(key)
                .map_or_else(|| key.to_string(), str::to_owned);
            name.to_lowercase().contains(&part.trim().to_lowercase())
        };
        let has_tag = |tag: &String| {
            let tag = tag.to_lowercase();
            s.doc.tags(whose).iter().any(|t| t.to_lowercase() == tag)
        };
        self.kind.is_none_or(|k| s.doc.kind(key) == k)
            && is(self.shown, crate::race::Race::is_on(s.doc, key))
            && is(self.locked, s.doc.locked(whose))
            && self.tag.as_ref().is_none_or(has_tag)
            && self.name.as_ref().is_none_or(has_name)
            && self.finished.is_none_or(|f| time().is_some() == f)
            && self
                .faster_than_raw
                .is_none_or(|t| time().is_some_and(|own| own < t))
            && self.retries_at_most.is_none_or(|most| {
                let driver = race.driver(key).map(AsRef::as_ref);
                let own = crate::score::retries_of(s.doc, driver, key);
                own.is_some_and(|n| n <= most) && time().is_some()
            })
    }

    /// Those of the open track, in the list's order.
    pub(crate) fn find(&self, s: &Sight<'_>) -> Vec<GhostKey> {
        let all = s.race.into_iter().flat_map(|r| &r.ghosts);
        all.map(|e| e.key).filter(|k| self.fits(s, *k)).collect()
    }
}

// --- in the document ----------------------------------------------------------------------------------------

impl Document {
    pub fn tags(&self, whose: Whose) -> &[Arc<str>] {
        match self.get(Part::Tags(whose)) {
            Some(Value::Tags(t)) => t,
            _ => &[],
        }
    }

    /// The colour somebody has chosen for a ghost.
    pub fn colour(&self, whose: Whose) -> Option<Rgb> {
        match self.get(Part::Colour(whose)) {
            Some(Value::Colour(c)) => Some(*c),
            _ => None,
        }
    }

    /// How solid its car is, in percent.
    pub fn solid(&self, whose: Whose) -> u8 {
        match self.get(Part::Opacity(whose)) {
            Some(Value::Number(n)) => u8::try_from(*n).unwrap_or(100).min(100),
            _ => 100,
        }
    }

    /// Whether its name is over its car, if names are.
    pub fn name_tag(&self, whose: Whose) -> bool {
        !matches!(self.get(Part::NameTag(whose)), Some(Value::Flag(false)))
    }

    /// Nobody changes it, but for whether it is shown.
    pub fn locked(&self, whose: Whose) -> bool {
        matches!(self.get(Part::Locked(whose)), Some(Value::Flag(true)))
    }

    /// Where it is in the list: the lower, the earlier. The medals first and then the others by their age, until somebody moves one.
    pub(crate) fn place(&self, whose: Whose) -> i64 {
        match self.get(Part::Place(whose)) {
            Some(Value::Place(p)) => *p,
            _ => match whose {
                Whose::Medal(_, m) => -APART * (m.index() as i64 + 1),
                Whose::Own(n) => APART * i64::from(n),
            },
        }
    }

    /// The medal that a ghost of the project is a copy of.
    pub fn copy_of(&self, number: u32) -> Option<(TrackSource, Medal)> {
        match self.get(Part::Copy(number))? {
            Value::Medal(track, medal) => Some((*track, *medal)),
            _ => None,
        }
    }

    pub(crate) fn copies(&self) -> impl Iterator<Item = (u32, TrackSource)> {
        self.range(Part::Copy(0)..=Part::Copy(u32::MAX))
            .filter_map(|(p, v)| match (p, v) {
                (Part::Copy(n), Value::Medal(track, _)) => Some((n, *track)),
                _ => None,
            })
    }

    pub fn kind(&self, key: GhostKey) -> GhostKind {
        let GhostKey::Number(n) = key else {
            return GhostKind::Medal;
        };
        match self.file(n) {
            Some(f) if f.extra == Extra::None => GhostKind::File,
            Some(_) => GhostKind::Drive,
            None if self.run(n).is_some() => GhostKind::Run,
            None => GhostKind::Medal,
        }
    }
}

/// A locked ghost takes no edit. `after` is what the edit has made of `before`; `changed`: the parts it has changed. `since`: for a step that is taken
/// back or done again, only locks that are newer than it count, or nobody could take back what the library has done to a locked one.
pub(crate) fn check_locks(
    before: &Document,
    after: &Document,
    changed: impl Iterator<Item = Part>,
    since: Option<StepId>,
) -> Result<(), Error> {
    let is_older = |whose| {
        let lock = before.slot(Part::Locked(whose));
        since.is_some_and(|step| lock.is_some_and(|l| l.by <= step))
    };
    let mut last = None;
    for whose in changed.filter_map(Part::locked_with) {
        if last.replace(whose) == Some(whose) || !before.locked(whose) || is_older(whose) {
            continue;
        }
        let is_gone = matches!(whose, Whose::Own(n) if !after.has(n));
        if after.locked(whose) || is_gone {
            let key = match whose {
                Whose::Medal(_, m) => GhostKey::Medal(m),
                Whose::Own(n) => GhostKey::Number(n),
            };
            let text = format!("{key} is locked: unlock it first");
            return Err(Error::needs("unlocked", text).with("ghost", key.to_string()));
        }
    }
    Ok(())
}

impl State {
    /// Whose looks a ghost of the open track has.
    pub fn whose(&self, key: GhostKey) -> Option<Whose> {
        match key {
            GhostKey::Number(n) => Some(Whose::Own(n)),
            GhostKey::Medal(_) => Some(Whose::of(self.race.as_ref()?.source, key)),
        }
    }

    /// How far a ghost is behind another one at a place; below 0 is ahead. `on_the_timeline`: who is there first when both are seen
    /// together, and not whose own time is better.
    pub fn gap(
        &self,
        s: &Split,
        (key, other): (GhostKey, GhostKey),
        on_the_timeline: bool,
    ) -> Option<SplitDifference> {
        let race = self.race.as_ref()?;
        let theirs = race.driver(other)?.ghost.time_at(s.point)?;
        let offset = |k| race.entry(k).map_or(0, |e| e.offset);
        let later = match on_the_timeline {
            true => offset(key) - offset(other),
            false => 0,
        };
        let by = u32::try_from(TICK)
            .unwrap_or_default()
            .saturating_mul(later.unsigned_abs());
        let (mine, theirs) = if later > 0 {
            (s.time_raw.saturating_add(by), theirs)
        } else {
            (s.time_raw, theirs.saturating_add(by))
        };
        Some(split_difference(mine, theirs))
    }

    /// Whether two ghosts start at different moments, so that it matters which of the two is meant.
    pub fn start_apart(&self, a: GhostKey, b: GhostKey) -> bool {
        let offset = |k| self.race.as_ref()?.entry(k).map(|e| e.offset);
        offset(a) != offset(b)
    }
}

// --- changing them ------------------------------------------------------------------------------------------

/// A tag as it is kept: one word, so that several can stand beside each other.
fn clean_tag(tag: &str) -> Result<Arc<str>, Error> {
    let tag = clean_name(tag).map_err(|_| bad_tag())?;
    let is_word = !tag.contains(|c: char| c.is_whitespace() || matches!(c, ',' | ';'));
    let fits = is_word && tag.chars().count() <= MAX_TAG;
    fits.then_some(tag).ok_or_else(bad_tag)
}

fn bad_tag() -> Error {
    Error::invalid("a tag is one word of 1 to 24 letters, without commas").with("field", "tags")
}

/// Without doubles, in the order of the letters.
fn tags_value(tags: impl IntoIterator<Item = Arc<str>>) -> Result<Option<Value>, Error> {
    let mut all: Vec<Arc<str>> = tags.into_iter().collect();
    all.sort_by_cached_key(|t| t.to_lowercase());
    all.dedup_by_key(|t| t.to_lowercase());
    if all.len() > MAX_TAGS {
        return Err(Error::too_large("tags of one ghost", MAX_TAGS));
    }
    Ok((!all.is_empty()).then(|| Value::Tags(all.into())))
}

fn clean_tags(tags: Option<Vec<String>>) -> Result<Vec<Arc<str>>, Error> {
    let tags = tags.unwrap_or_default();
    tags.iter().map(|t| clean_tag(t)).collect()
}

fn whole(what: &str, v: i32, (min, max): (i32, i32)) -> Result<Value, Error> {
    within(what, f64::from(v), (f64::from(min), f64::from(max)))?;
    Ok(Value::Number(v))
}

impl Edit for GhostsSet {
    type Out = Meant;

    fn words(&self) -> String {
        let is_offset = self.offset_steps != Change::Keep
            || self.offset_by_steps.is_some()
            || self.offset_each_steps.is_some();
        let is_tags =
            self.tags != Change::Keep || self.add_tags.is_some() || self.remove_tags.is_some();
        let fields = [
            (self.name != Change::Keep, "Rename"),
            (self.skin != Change::Keep, "Repaint"),
            (is_offset, "Move the start of"),
            (self.colour != Change::Keep, "Change the colour of"),
            (
                self.opacity != Change::Keep,
                "Change how solid the car is of",
            ),
            (self.name_tag != Change::Keep, "Change the name tag of"),
            (is_tags, "Change the tags of"),
            (self.locked == Change::To(true), "Lock"),
            (
                !matches!(self.locked, Change::Keep | Change::To(true)),
                "Unlock",
            ),
        ];
        let mut given = fields.iter().filter(|(given, _)| *given);
        let what = match (self.shown, given.next(), given.next()) {
            (Change::To(true), None, _) => "Show",
            (Change::To(false), None, _) => "Hide",
            (Change::Keep, Some((_, what)), None) => what,
            _ => "Change",
        };
        format!("{what} {}", names(&self.ghosts))
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Meant, Error> {
        let sight = &around.0;
        let keys = meant(&self.ghosts, sight)?;
        let flag = |v: Change<bool>| given(v, |on| Ok(Value::Flag(on)));
        let shown = flag(self.shown)?;
        let name = given(self.name, |n| Ok(Value::Text(clean_name(&n)?)))?;
        let skin = given(self.skin, |v| whole("skin", v, (0, i32::from(SKINS) - 1)))?;
        let colour = given(self.colour, |c| Ok(Value::Colour(c)))?;
        let opacity = given(self.opacity, |v| {
            let v = within("opacity", v, SOLID)?;
            Ok(Value::Number((v * 100.0).round() as i32))
        })?;
        let name_tag = flag(self.name_tag)?;
        let locked = flag(self.locked)?;
        let limits = (-MAX_OFFSET, MAX_OFFSET);
        let offset = given(self.offset_steps, |v| {
            whole("offset_steps", v, limits)?;
            Ok(v)
        })?;
        let by = self.offset_by_steps.unwrap_or(0);
        whole("offset_by_steps", by, (2 * limits.0, 2 * limits.1))?;
        let each = self.offset_each_steps;
        whole("offset_each_steps", each.unwrap_or(0), limits)?;
        let moves_start = offset.is_some() || by != 0 || each.is_some();
        let tags = given(self.tags, |t| clean_tags(Some(t)))?;
        let (add, remove) = (clean_tags(self.add_tags)?, clean_tags(self.remove_tags)?);
        let changes_tags = tags.is_some() || !add.is_empty() || !remove.is_empty();
        let looks = [skin, colour, opacity, name_tag, locked];
        let has_looks = moves_start || changes_tags || looks.iter().any(Option::is_some);
        let mut first = None;
        let count = keys.len();
        for (i, key) in keys.into_iter().enumerate() {
            if let Some(v) = &shown {
                let part = match key {
                    GhostKey::Medal(m) => Part::MedalShown(m),
                    GhostKey::Number(n) => Part::Shown(n),
                };
                cx.set(part, v.clone());
            }
            if let Some(v) = &name {
                let GhostKey::Number(n) = key else {
                    return Err(Error::invalid("a medal keeps its name"));
                };
                // Without a name it would be gone.
                let number = || Value::Text(key.to_string().into());
                cx.set(Part::Name(n), Some(v.clone().unwrap_or_else(number)));
            }
            if !has_looks {
                continue;
            }
            let whose = match (key, sight.race) {
                (GhostKey::Number(n), _) => Whose::Own(n),
                (_, Some(r)) => Whose::of(r.source, key),
                (_, None) => return Err(Error::needs("track", "no track with ghosts is open")),
            };
            for (field, value) in looks.iter().enumerate() {
                let part = [
                    Part::Skin,
                    Part::Colour,
                    Part::Opacity,
                    Part::NameTag,
                    Part::Locked,
                ][field];
                if let Some(v) = value {
                    cx.set(part(whose), v.clone());
                }
            }
            if moves_start {
                let own = match offset {
                    Some(to) => to.unwrap_or(0),
                    None => cx.doc().offset(whose),
                };
                let mut to = i64::from(own) + i64::from(by);
                if let Some(each) = each {
                    // In a row behind the first one, wherever they were.
                    to = *first.get_or_insert(to) + i64::from(each) * i as i64;
                }
                let to = i32::try_from(to).unwrap_or(i32::MAX);
                let v = whole("the start of a ghost", to, limits)?;
                let is_usual = to == 0 && offset != Some(Some(0));
                cx.set(Part::Offset(whose), (!is_usual).then_some(v));
            }
            if changes_tags {
                let now = match &tags {
                    Some(t) => t.clone().unwrap_or_default(),
                    None => cx.doc().tags(whose).to_vec(),
                };
                let goes = |t: &Arc<str>| {
                    let t = t.to_lowercase();
                    remove.iter().any(|r| r.to_lowercase() == t)
                };
                let now = now.into_iter().filter(|t| !goes(t));
                cx.set(Part::Tags(whose), tags_value(now.chain(add.clone()))?);
            }
        }
        Ok(Meant { count })
    }
}

/// What becomes of those that are selected already.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectHow {
    /// These alone.
    #[default]
    Set,
    Add,
    Remove,
}

#[derive(Serialize)]
pub struct Selected {
    /// All that are selected now, in the list's order.
    pub selected: Vec<String>,
}

impl View for GhostsSelect {
    type Out = Selected;

    fn run(self, cx: &mut ViewCx<'_>) -> Result<Selected, Error> {
        let race = cx.sight.race;
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let mut keys = BTreeSet::new();
        if let Some(ghosts) = &self.ghosts {
            for key in meant(ghosts, &cx.sight)? {
                // One of another track is in no list.
                keys.insert(resolve(&cx.sight, key.into())?);
            }
        }
        let now = &mut cx.stage.selected;
        match self.how {
            SelectHow::Set => *now = keys,
            SelectHow::Add => now.extend(keys),
            SelectHow::Remove => now.retain(|k| !keys.contains(k)),
        }
        let selected = race.ghosts.iter().map(|e| e.key);
        let selected = selected.filter(|k| now.contains(k));
        Ok(Selected {
            selected: selected.map(|k| k.to_string()).collect(),
        })
    }
}

// --- order --------------------------------------------------------------------------------------------------

/// Places for so many between two others; `None` if there is no room for them.
fn places_between(before: Option<i64>, after: Option<i64>, count: usize) -> Option<Vec<i64>> {
    let n = count as i64;
    let (from, step) = match (before, after) {
        (Some(a), Some(b)) => (a, (b - a) / (n + 1)),
        (Some(a), None) => (a, CLOSE),
        (None, Some(b)) => (b - APART * (n + 1), APART),
        (None, None) => (0, APART),
    };
    (step > 0).then(|| (1..=n).map(|i| from + step * i).collect())
}

impl Edit for GhostsMove {
    type Out = Meant;

    fn words(&self) -> String {
        format!("Move {} in the list", names(&self.ghosts))
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Meant, Error> {
        let sight = &around.0;
        let race = sight.race;
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let mut moved = Vec::new();
        for key in meant(&self.ghosts, sight)? {
            moved.push(resolve(sight, key.into())?);
        }
        let count = moved.len();
        let (anchor, is_after) = match (self.before, self.after) {
            (Some(b), None) => (b, false),
            (None, Some(a)) => (a, true),
            _ => return Err(Error::invalid("say either before or after which ghost")),
        };
        let anchor = resolve(sight, anchor)?;
        if moved.contains(&anchor) {
            return Err(Error::invalid("a ghost cannot be moved beside itself"));
        }
        let is_moved: BTreeSet<GhostKey> = moved.iter().copied().collect();
        let others = race.ghosts.iter().map(|e| e.key);
        let mut all: Vec<GhostKey> = others.filter(|k| !is_moved.contains(k)).collect();
        let at = all.iter().position(|k| *k == anchor);
        let at = at.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost"))?;
        let at = at + usize::from(is_after);
        let whose = |k: GhostKey| Whose::of(race.source, k);
        let place = |cx: &EditCx, k: &GhostKey| cx.doc().place(whose(*k));
        let before = at.checked_sub(1).and_then(|i| all.get(i));
        let before = before.map(|k| place(cx, k));
        let after = all.get(at).map(|k| place(cx, k));
        let set = |cx: &mut EditCx, k, p| cx.set(Part::Place(whose(k)), Some(Value::Place(p)));
        if let Some(places) = places_between(before, after, moved.len()) {
            for (k, p) in moved.into_iter().zip(places) {
                set(cx, k, p);
            }
            return Ok(Meant { count });
        }
        // Too often between the same two: everybody gets room again.
        all.splice(at..at, moved);
        for (i, k) in all.into_iter().enumerate() {
            set(cx, k, (i as i64 - 3) * APART);
        }
        Ok(Meant { count })
    }
}

// --- copies -------------------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct Copies {
    /// In the order of what they are copies of.
    pub ghosts: Vec<String>,
}

/// A name that nobody has yet: this one, or with a number behind it.
fn free_name(base: &str, taken: &mut BTreeSet<String>) -> Result<Arc<str>, Error> {
    const COPY: &str = ", copy";
    // Behind it comes a number of up to four digits.
    let most = MAX_NAME - COPY.len() - 5;
    let base = base.split(COPY).next().unwrap_or(base);
    let base: String = base.chars().take(most).collect();
    let base = format!("{}{COPY}", base.trim_end());
    let numbered = (2..).map(|n| format!("{base} {n}"));
    let mut all = std::iter::once(base.clone()).chain(numbered);
    let name = all.find(|n| !taken.contains(n)).unwrap_or(base);
    taken.insert(name.clone());
    clean_name(&name)
}

impl GhostsDuplicate {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Copies, Error> {
        let state = s.state();
        let race = state.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let track = race.source;
        let sight = state.sight();
        let doc = &state.doc;
        let mut taken: BTreeSet<String> = doc
            .numbers()
            .keys()
            .filter_map(|n| Some(doc.name(GhostKey::Number(*n))?.to_owned()))
            .collect();
        // What each new one gets, and what is known of it already.
        let mut parts: Vec<(Part, Value)> = Vec::new();
        let mut known = Vec::new();
        let mut number = s.next_ghost();
        for key in meant(&self.ghosts, &sight)? {
            let key = resolve(&sight, key.into())?;
            let whose = Whose::of(track, key);
            let new = Whose::Own(number);
            let name = match key {
                GhostKey::Medal(Medal::Gold) => "Gold",
                GhostKey::Medal(Medal::Silver) => "Silver",
                GhostKey::Medal(Medal::Bronze) => "Bronze",
                GhostKey::Number(_) => doc.name(key).unwrap_or_default(),
            };
            parts.push((
                Part::Name(number),
                Value::Text(free_name(name, &mut taken)?),
            ));
            let drive = match key {
                GhostKey::Medal(m) => (Part::Copy(number), Value::Medal(track, m)),
                GhostKey::Number(n) => {
                    let of = [
                        (Part::File(n), Part::File(number)),
                        (Part::Run(n), Part::Run(number)),
                        (Part::Copy(n), Part::Copy(number)),
                    ];
                    let found = of
                        .iter()
                        .find_map(|(p, to)| Some((*to, doc.get(*p)?.clone())));
                    found.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost"))?
                }
            };
            parts.push(drive);
            // As it is seen, also where nobody has chosen.
            let entry = race.entry(key);
            let skin = entry.map_or(0, |e| e.skin);
            parts.push((Part::Skin(new), Value::Number(skin.into())));
            let looks = [
                Part::Offset,
                Part::Colour,
                Part::Opacity,
                Part::NameTag,
                Part::Tags,
            ];
            for part in looks {
                if let Some(v) = doc.get(part(whose)) {
                    parts.push((part(new), v.clone()));
                }
            }
            for field in LineField::OF_A_GHOST {
                if let Some(v) = doc.get(Part::Line(Some(whose), field)) {
                    parts.push((Part::Line(Some(new), field), v.clone()));
                }
            }
            if !crate::race::Race::is_on(doc, key) {
                parts.push((Part::Shown(number), Value::Flag(false)));
            }
            let is_same = matches!(key, GhostKey::Number(n) if matches!(state.checks.get(&n), Some(Check::Same)));
            let is_run = matches!(key, GhostKey::Number(n) if doc.run(n).is_some());
            let is_saved = matches!(key, GhostKey::Number(n) if state.saved.contains(&n));
            let recording = entry.map(|e| &e.recording).and_then(|r| match r {
                Recording::Ready(d) if !is_run => Some(Arc::clone(d)),
                _ => None,
            });
            known.push((number, recording, is_same, is_saved));
            number += 1;
        }
        s.edit_as(by, &format!("Copy {}", names(&self.ghosts)), |cx| {
            for (part, value) in parts {
                cx.set(part, Some(value));
            }
            Ok(())
        })?;
        s.took_number(number - 1);
        for (n, recording, is_same, is_saved) in &known {
            let state = s.state_mut();
            if state.doc.file(*n).is_some() {
                state.copies.insert(*n, false);
                // A file of that one is a file of this one.
                state.saved.extend(is_saved.then_some(*n));
            }
            if *is_same {
                s.state_mut().checks.insert(*n, Check::Same);
            }
            if let Some(d) = recording
                && let Some(race) = s.race_to_change()
                && let Some(e) = race.entry_mut(GhostKey::Number(*n))
            {
                e.recording = Recording::Ready(Arc::clone(d));
            }
        }
        let names = known.iter().map(|(n, ..)| GhostKey::Number(*n).to_string());
        Ok(Copies {
            ghosts: names.collect(),
        })
    }
}

// --- comparing ----------------------------------------------------------------------------------------------

/// What a difference is counted in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapsBy {
    /// Each from its own start.
    #[default]
    Race,
    /// Both on the one timeline, where one may start later than the other.
    Timeline,
}

#[derive(Serialize)]
pub struct GapAt {
    pub place: PointIs,
    /// Below 0 the ghost is ahead.
    pub gap_raw: i32,
    pub gap_s: f64,
    /// How much of it has come since the place before this one, or since the start: where the time was lost.
    pub section_gap_raw: i32,
    pub section_gap_s: f64,
}

#[derive(Serialize)]
pub struct Gaps {
    pub ghost: String,
    pub against: String,
    pub by: GapsBy,
    pub gaps: Vec<GapAt>,
}

impl GhostsGetGaps {
    pub(crate) fn get(self, s: &Session) -> Result<Gaps, Error> {
        let s = s.state();
        let [key, against] = [self.ghost, self.against].map(|g| resolve(&s.sight(), g));
        let (key, against) = (key?, against?);
        let race = s.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let not_read = || Error::new(Kind::NotReady, "this ghost is still being read");
        let d = race.driver(key).ok_or_else(not_read)?;
        race.driver(against).ok_or_else(not_read)?;
        // Whoever starts later on the timeline is behind before anything is driven.
        let offset = |k| race.entry(k).map_or(0, |e| e.offset);
        let mut before = match self.by {
            GapsBy::Race => 0,
            GapsBy::Timeline => (offset(key) - offset(against)).saturating_mul(TICK),
        };
        let gap = |split: &Split| {
            let gap = s.gap(split, (key, against), self.by == GapsBy::Timeline)?;
            let section = gap.raw.saturating_sub(before);
            before = gap.raw;
            Some(GapAt {
                place: split.point.into(),
                gap_raw: gap.raw,
                gap_s: seconds(gap.raw),
                section_gap_raw: section,
                section_gap_s: seconds(section),
            })
        };
        Ok(Gaps {
            ghost: key.to_string(),
            against: against.to_string(),
            by: self.by,
            gaps: d.splits.iter().filter_map(gap).collect(),
        })
    }
}

// --- for the host's storage ---------------------------------------------------------------------------------

/// What is chosen for a ghost, for a host that keeps it for longer than the project lives. Only what differs from how every ghost begins.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GhostLook {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<Rgb>,
    /// In percent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_tag: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset_steps: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_shown: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_colour: Option<Rgb>,
}

/// Each field by itself, as JSON has it.
type Fields = serde_json::Map<String, Json>;

impl GhostLook {
    fn fields(&self) -> Fields {
        match serde_json::to_value(self) {
            Ok(Json::Object(all)) => all,
            _ => Fields::new(),
        }
    }

    /// What is kept, field by field: one that cannot be read costs nothing but itself.
    pub fn read(kept: &Json) -> Self {
        let Json::Object(all) = kept else {
            return Self::default();
        };
        let is_sound = |(name, value): &(&String, &Json)| {
            let alone = Json::Object([((*name).clone(), (*value).clone())].into_iter().collect());
            Self::deserialize(alone).is_ok()
        };
        let sound = all.iter().filter(is_sound);
        let sound: Fields = sound.map(|(n, v)| (n.clone(), v.clone())).collect();
        Self::deserialize(Json::Object(sound)).unwrap_or_default()
    }

    /// What is to be kept now that this is what is chosen. Only what is another than in `before`, which was read out of `kept`, is written; everything else
    /// stays as it is there, also what only a newer version understands. `None`: nothing is chosen at all.
    pub fn write_over(&self, before: &Self, kept: Option<&Json>) -> Option<Json> {
        let mut all = match kept {
            Some(Json::Object(all)) => all.clone(),
            _ => Fields::new(),
        };
        let (now, was) = (self.fields(), before.fields());
        let names: BTreeSet<&String> = now.keys().chain(was.keys()).collect();
        for name in names {
            match now.get(name) {
                same if same == was.get(name) => {}
                Some(v) => {
                    all.insert(name.clone(), v.clone());
                }
                None => {
                    all.remove(name);
                }
            }
        }
        (!all.is_empty()).then_some(Json::Object(all))
    }
}

impl State {
    /// A sentence of ours for a person. It names ghosts by their numbers, since a name is somebody else's text and has no place in what a program or an
    /// assistant reads. Here each of them gets its name.
    pub fn for_people(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let is_part = |c: char| c.is_alphanumeric() || c == '_';
        let mut rest = text;
        while let Some(at) = rest.find(is_part) {
            let (before, from) = rest.split_at(at);
            out.push_str(before);
            let end = from.find(|c| !is_part(c)).unwrap_or(from.len());
            let (word, after) = from.split_at(end);
            let number = word.strip_prefix('g').and_then(|n| n.parse().ok());
            match number.map(|n| self.doc.name(GhostKey::Number(n))) {
                Some(Some(name)) => out.push_str(name),
                Some(None) if out.ends_with("ghost ") => {
                    out.truncate(out.len() - "ghost ".len());
                    out.push_str("a ghost that is gone");
                }
                Some(None) => out.push_str("a ghost that is gone"),
                None if out.is_empty() => {
                    let mut letters = word.chars();
                    out.extend(letters.next().into_iter().flat_map(char::to_uppercase));
                    out.push_str(letters.as_str());
                }
                None => out.push_str(word),
            }
            rest = after;
        }
        out.push_str(rest);
        out
    }

    /// What is chosen for one of the project's ghosts.
    pub fn look_of(&self, number: u32) -> GhostLook {
        look_in(&self.doc, number)
    }
}

pub(crate) fn look_in(doc: &Document, number: u32) -> GhostLook {
    let whose = Whose::Own(number);
    // The paint that its file names needs no other place.
    let file = doc.file(number).and_then(|f| f.block()?.about.skin);
    let line = |field| doc.get(Part::Line(Some(whose), field));
    GhostLook {
        skin: doc.skin(whose).filter(|s| *s != file.unwrap_or(0)),
        colour: doc.colour(whose),
        opacity: Some(doc.solid(whose)).filter(|o| *o != 100),
        name_tag: Some(doc.name_tag(whose)).filter(|on| !on),
        offset_steps: Some(doc.offset(whose)).filter(|o| *o != 0),
        tags: doc.tags(whose).iter().map(|t| t.to_string()).collect(),
        locked: doc.locked(whose),
        line_shown: match line(LineField::Shown) {
            Some(Value::Flag(on)) => Some(*on),
            _ => None,
        },
        line_colour: match line(LineField::Colour) {
            Some(Value::Line(LineValue::Colour(LineColour::One(c)))) => Some(*c),
            _ => None,
        },
    }
}

impl Session {
    /// The host has kept this look of a ghost that it has just brought. That is how things are, and no step of anybody. What of it cannot be is left out:
    /// it comes from a file.
    pub fn bring_look(&mut self, number: u32, look: &GhostLook) {
        let key = GhostKey::Number(number);
        let of = || GhostsSet::of(key);
        let to = |v: Option<bool>| v.map_or(Change::Keep, Change::To);
        let sets = [
            GhostsSet {
                skin: look.skin.map_or(Change::Keep, |s| Change::To(s.into())),
                ..of()
            },
            GhostsSet {
                colour: look.colour.map_or(Change::Keep, Change::To),
                name_tag: to(look.name_tag),
                ..of()
            },
            GhostsSet {
                opacity: look
                    .opacity
                    .map_or(Change::Keep, |o| Change::To(f64::from(o) / 100.0)),
                ..of()
            },
            GhostsSet {
                offset_steps: look.offset_steps.map_or(Change::Keep, Change::To),
                ..of()
            },
            GhostsSet {
                add_tags: {
                    let sound = look.tags.iter().filter(|t| clean_tag(t).is_ok());
                    Some(sound.take(MAX_TAGS).cloned().collect())
                },
                ..of()
            },
            GhostsSet {
                locked: if look.locked {
                    true.into()
                } else {
                    Change::Keep
                },
                ..of()
            },
        ];
        let line = LinesSet {
            ghosts: Some(key.into()),
            shown: to(look.line_shown),
            colour: look
                .line_colour
                .map_or(Change::Keep, |c| Change::To(LineColour::One(c))),
            ..LinesSet::of()
        };
        let by = By::from(Caller::Start);
        let mut done = vec![self.run(by, line.into())];
        done.extend(sets.map(|set| self.run(by, set.into())));
        if done.iter().any(Result::is_err) {
            // Whoever wrote it, nothing depends on it.
            debug_assert!(self.state().doc.has(number), "it was brought just now");
        }
    }
}
