//! The list of what the library keeps (`docs/studio/library.md` §7.4), the same for a folder and a browser. Pure: it touches no
//! storage.
//!
//! It is ours, but it comes from outside all the same: somebody may have edited it, or a disk may have damaged it. So everything in
//! it is checked when it is read, above all [`Item::file`], which becomes the name of a file.
//!
//! No type here has `Debug`: names can be personal, and nothing may print them by accident.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tmds_session::choices::{self, Changes, Choices};

pub use super::ghost::Facts;
use super::store::Trouble;

pub const FORMAT: &str = "tmds-library";
/// Newer ones are left alone.
const VERSION: u64 = 1;
/// A list with a thousand items has 200 KB.
pub const MAX_INDEX_LEN: u64 = 4 << 20;

/// [`Item::kind`] of the game. The kinds of a newer version are kept as they are, and only counted.
pub const GAME: &str = "game";
pub const SAVE: &str = "save";
pub const GHOST: &str = "ghost";
pub const MODEL: &str = "model";
pub const SCRIPT: &str = "script";
/// Something that was in the storage when the list was lost, and is none of these.
pub const OTHER: &str = "other";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Never used again for something else.
    pub id: String,
    pub kind: String,
    pub name: String,
    /// The SHA-1 of its bytes, which are stored under this name.
    pub file: String,
    pub len: u64,
    /// In seconds since 1970.
    pub added: u64,
    /// When its bytes were last replaced by newer ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<u64>,
    /// By what a save's file is known again when it comes once more: [`super::rules::source`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What there is to say about a ghost, so that the list does not have to read them all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ghost: Option<Facts>,
    /// The race a ghost is on, by its name in the files (`sta/easy/0`), if that is known. It only decides between races that fit
    /// ([`super::ghost::Races::places`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// How a ghost looks on its track, if somebody has chosen anything (`docs/studio/ghost-list.md` 5). The session checks what is in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Value>,
    /// What a newer version has written there.
    #[serde(flatten)]
    more: Map<String, Value>,
}

/// Something to keep.
#[derive(Clone)]
pub struct NewItem {
    pub kind: &'static str,
    pub name: String,
    /// As [`Item::file`].
    pub file: String,
    pub len: u64,
    /// As [`Item::source`].
    pub source: Option<String>,
    /// As [`Item::ghost`].
    pub ghost: Option<Facts>,
    /// As [`Item::on`].
    pub on: Option<String>,
    /// As [`Item::look`].
    pub look: Option<Value>,
}

/// One change to the library. Things that are there are meant by their id **and** their bytes, so that a window that has not noticed
/// a change never changes something else.
#[derive(Clone)]
pub enum Edit {
    Keep(NewItem),
    /// Newer bytes. It stays the same thing, with its id, its name and its date.
    Replace {
        id: String,
        file: String,
        new: NewItem,
    },
    Rename {
        id: String,
        file: String,
        name: String,
    },
    /// A ghost belongs on this race: somebody has said so.
    Place {
        id: String,
        file: String,
        on: String,
    },
    Forget {
        id: String,
        file: String,
    },
    /// How ghosts look now, by the hash of their files. What is not there any more is left out.
    Look(Vec<(String, Option<Value>)>),
}

impl Edit {
    pub fn forget(item: &Item) -> Self {
        Self::Forget {
            id: item.id.clone(),
            file: item.file.clone(),
        }
    }

    /// What comes with bytes.
    pub fn new_item(&self) -> Option<&NewItem> {
        match self {
            Self::Keep(new) | Self::Replace { new, .. } => Some(new),
            Self::Rename { .. } | Self::Place { .. } | Self::Forget { .. } | Self::Look(_) => None,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Index {
    format: String,
    version: u64,
    /// Grows with every change: by it, windows notice what others have done.
    pub generation: u64,
    next: u64,
    pub items: Vec<Item>,
    /// Stored files that have been forgotten and are still to be removed. Empty as soon as they are gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<String>,
    #[serde(flatten)]
    more: Map<String, Value>,
}

/// Why a list cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unusable {
    Damaged,
    /// Written by a newer version of the toolkit.
    Newer,
}

/// Whether games and saves are to be kept, as the settings say. They are a record of their own, so that "Forget everything" does not
/// tick the box again on a shared computer. There are none before somebody has chosen; if they cannot be read, somebody has, and
/// nothing is kept.
pub fn keeps(settings: Option<&[u8]>) -> bool {
    let Some(json) = settings else { return true };
    match serde_json::from_slice::<Value>(json) {
        Ok(Value::Object(all)) => match all.get("keep") {
            None => true,
            Some(keep) => *keep == Value::Bool(true),
        },
        _ => false,
    }
}

/// The settings as they are stored. In them are the box (`keep`) and what somebody has chosen for themselves: `sound.volume` is `volume` in the
/// object `sound`. What a newer version has written is in them as well. Whoever uses a choice checks it (`tmds_session::choices`).
pub type Settings = Map<String, Value>;

/// What of the settings says nothing of anybody. All the rest is what somebody has chosen for themselves.
const NOBODYS: [&str; 3] = ["format", "version", "keep"];

pub fn has_choices(all: &Settings) -> bool {
    all.keys().any(|name| !NOBODYS.contains(&name.as_str()))
}

/// What cannot be read is as if nobody had chosen.
pub fn settings(json: Option<&[u8]>) -> Settings {
    let all = json.and_then(|json| serde_json::from_slice(json).ok());
    all.unwrap_or_default()
}

/// What the first version that has settings stores whatever the box says.
const ALWAYS_STORED: [&str; 2] = ["keys", "smooth"];

/// That version does not take out what it does not know when somebody unticks the box: it does not count then, and is to go.
pub fn left_behind(all: &Settings) -> Changes {
    let is_known = |name: &str| NOBODYS.contains(&name) || ALWAYS_STORED.contains(&name);
    let names = all.keys().filter(|name| !is_known(name));
    names.map(|name| (name.clone(), None)).collect()
}

/// Those of these choices that are stored, and with them all that is not the session's: the views know whether it is theirs.
pub fn chosen(all: &Settings, names: &[String]) -> Choices {
    let is_views = |group: &String| {
        !NOBODYS.contains(&group.as_str()) && !choices::GROUPS.contains(&group.as_str())
    };
    let groups = all.iter().filter(|(group, _)| is_views(group));
    let groups = groups.filter_map(|(group, v)| Some((group, v.as_object()?)));
    let views = groups.flat_map(|(group, all)| {
        let one = move |(name, v): (&String, &Value)| (format!("{group}.{name}"), v.clone());
        all.iter().map(one)
    });
    let find = |name: &String| {
        let mut parts = name.split('.');
        let first = all.get(parts.next()?);
        let found = parts.try_fold(first?, |v, part| v.as_object()?.get(part));
        Some((name.clone(), found?.clone()))
    };
    names.iter().filter_map(find).chain(views).collect()
}

/// Something that is remembered.
#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    /// Whether anything is to be kept. If not, no choice stays either.
    Keep(bool),
    /// Only what has changed: the rest may be another window's, or a newer version's.
    Choices(Changes),
}

fn put(all: &mut Settings, name: &str, value: Option<&Value>) {
    let Some((group, rest)) = name.split_once('.') else {
        match value {
            Some(v) => all.insert(name.into(), v.clone()),
            None => all.remove(name),
        };
        return;
    };
    if !all.get(group).is_some_and(Value::is_object) {
        if value.is_none() {
            // Nothing of ours is there, whatever else is.
            return;
        }
        all.insert(group.into(), Settings::new().into());
    }
    if let Some(inner) = all.get_mut(group).and_then(Value::as_object_mut) {
        put(inner, rest, value);
        if inner.is_empty() {
            all.remove(group);
        }
    }
}

impl Setting {
    pub fn put_into(&self, all: &mut Settings) {
        match self {
            Self::Keep(keep) => {
                all.insert("keep".into(), (*keep).into());
                if !keep {
                    forgotten(all);
                }
            }
            Self::Choices(changes) => {
                for (name, value) in changes {
                    put(all, name, value.as_ref());
                }
            }
        }
    }

    /// Whether it leaves everything as it is where nothing is stored.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_usual(&self) -> bool {
        match self {
            Self::Keep(keep) => *keep,
            Self::Choices(changes) => changes.values().all(Option::is_none),
        }
    }
}

/// What is left of the settings when everything is forgotten: the box, if somebody has chosen that, as it says nothing of anybody.
pub fn forgotten(all: &mut Settings) {
    all.retain(|name, _| NOBODYS.contains(&name.as_str()));
}

/// The same for the stored ones. `None`: nothing.
pub fn settings_without_choices(old: Option<&[u8]>) -> Option<Vec<u8>> {
    let was_kept = keeps(old);
    let mut all = settings(Some(old?));
    forgotten(&mut all);
    if !was_kept {
        // Damaged ones, too.
        all.insert("keep".into(), false.into());
    }
    all.contains_key("keep").then(|| written(all))
}

fn written(mut all: Settings) -> Vec<u8> {
    all.entry("version").or_insert_with(|| 1.into());
    all.insert("format".into(), "tmds-settings".into());
    serde_json::to_vec_pretty(&all).unwrap_or_default()
}

/// The settings with this choice. What a newer version has written there stays.
pub fn settings_with(old: Option<&[u8]>, choice: &Setting) -> Vec<u8> {
    // Of damaged ones nobody knows whether something is to be kept. It is not, until somebody says so.
    let was_kept = keeps(old);
    let old = old.map(|json| serde_json::from_slice::<Map<String, Value>>(json).ok());
    let is_damaged = matches!(old, Some(None));
    let mut all = old.flatten().unwrap_or_default();
    if is_damaged {
        all.insert("keep".into(), was_kept.into());
    }
    choice.put_into(&mut all);
    written(all)
}

/// Whether this is a SHA-1 as we write it. Nothing else may become the name of a file.
pub fn is_hash(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Default for Index {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            generation: 0,
            next: 1,
            items: Vec::new(),
            gone: Vec::new(),
            more: Map::new(),
        }
    }
}

impl Index {
    pub fn parse(json: &[u8]) -> Result<Self, Unusable> {
        // The version first: a newer one may look different everywhere else.
        let value: Value = serde_json::from_slice(json).map_err(|_| Unusable::Damaged)?;
        if value.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(Unusable::Damaged);
        }
        match value.get("version").and_then(Value::as_u64) {
            Some(VERSION) => {}
            Some(v) if v > VERSION => return Err(Unusable::Newer),
            _ => return Err(Unusable::Damaged),
        }
        let mut index: Self = serde_json::from_value(value).map_err(|_| Unusable::Damaged)?;
        let mut ids = std::collections::HashSet::new();
        let sound = |i: &Item| is_hash(&i.file) && !i.id.is_empty();
        let known = index.items.iter().all(|i| sound(i) && ids.insert(&i.id));
        if !known || !index.gone.iter().all(|g| is_hash(g)) {
            return Err(Unusable::Damaged);
        }
        // Whatever `next` says, no id is given twice.
        let numbers = index.items.iter().filter_map(|i| {
            let digits = i.id.trim_start_matches(|c: char| !c.is_ascii_digit());
            digits.parse::<u64>().ok()
        });
        let highest = numbers.max().unwrap_or(0);
        index.next = index.next.max(highest.saturating_add(1));
        Ok(index)
    }

    pub fn to_json(&self) -> Vec<u8> {
        // Only maps with keys that are no text can fail, and there are none.
        serde_json::to_vec_pretty(self).unwrap_or_default()
    }

    /// The game, if it is kept.
    pub fn game(&self) -> Option<&Item> {
        self.items.iter().find(|i| i.kind == GAME)
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// The item with these bytes. There is one at most.
    pub fn with_file(&self, file: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.file == file)
    }

    /// How many bytes all items have together.
    pub fn len(&self) -> u64 {
        self.items
            .iter()
            .fold(0, |sum, i| sum.saturating_add(i.len))
    }

    fn changed(&mut self, now: u64) {
        // By the clock, so that a list made anew after "Forget everything" is not taken for an older one.
        self.generation = (self.generation + 1).max(now.saturating_mul(1000));
    }

    /// Makes a change. `now`: in seconds since 1970.
    ///
    /// # Errors
    /// [`Trouble::Changed`]: the thing that was meant is not as it was. Nothing has happened then.
    pub fn apply(&mut self, edit: &Edit, now: u64) -> Result<(), Trouble> {
        match edit {
            Edit::Keep(new) => self.keep(new, now),
            Edit::Replace { id, file, new } => {
                // Two things never have the same bytes.
                if self.with_file(&new.file).is_some() {
                    return Err(Trouble::Changed);
                }
                let item = self.meant(id, file)?;
                item.file.clone_from(&new.file);
                item.len = new.len;
                item.source.clone_from(&new.source);
                item.updated = Some(now);
                self.gone.retain(|g| *g != new.file);
                self.gone.push(file.clone());
                self.changed(now);
            }
            Edit::Rename { id, file, name } => {
                self.meant(id, file)?.name.clone_from(name);
                self.changed(now);
            }
            Edit::Place { id, file, on } => {
                self.meant(id, file)?.on = Some(on.clone());
                self.changed(now);
            }
            Edit::Look(looks) => {
                for (file, look) in looks {
                    if let Some(i) = self.items.iter_mut().find(|i| i.file == *file) {
                        i.look.clone_from(look);
                    }
                }
                self.changed(now);
            }
            Edit::Forget { id, file } => {
                let before = self.items.len();
                self.items.retain(|i| !(i.id == *id && i.file == *file));
                if self.items.len() < before {
                    self.gone.push(file.clone());
                    self.changed(now);
                } else if self.item(id).is_some() || self.with_file(file).is_some() {
                    // It has newer bytes, or another window has added the same ones again: they are not forgotten.
                    return Err(Trouble::Changed);
                }
            }
        }
        Ok(())
    }

    fn meant(&mut self, id: &str, file: &str) -> Result<&mut Item, Trouble> {
        let mut items = self.items.iter_mut();
        let item = items.find(|i| i.id == id && i.file == file);
        item.ok_or(Trouble::Changed)
    }

    /// What is there already, by its bytes, stays as it is.
    fn keep(&mut self, new: &NewItem, now: u64) {
        self.changed(now);
        self.gone.retain(|g| *g != new.file);
        if self.with_file(&new.file).is_some() {
            return;
        }
        let number = self.next;
        self.next += 1;
        // As in docs/studio/session.md 2. There is one game, and no letter for it.
        let id = match new.kind {
            GAME => format!("{GAME}{number}"),
            SAVE => format!("s{number}"),
            // A file, not a ghost of an open project: those are `g1`.
            GHOST => format!("gf{number}"),
            _ => format!("f{number}"),
        };
        self.items.push(Item {
            id,
            kind: new.kind.into(),
            name: new.name.clone(),
            file: new.file.clone(),
            len: new.len,
            added: now,
            updated: None,
            source: new.source.clone(),
            ghost: new.ghost,
            on: new.on.clone(),
            look: new.look.clone(),
            more: Map::new(),
        });
    }

    /// A list of these things, whose own is lost.
    pub fn of(things: impl IntoIterator<Item = NewItem>, now: u64) -> Self {
        let mut index = Self::default();
        for new in things {
            index.keep(&new, now);
        }
        index
    }

    /// A list of these things only, for a file that may be passed on: it does not say when anything was added or changed,
    /// nor what a newer version has written there, whatever that is.
    pub fn only(&self, wanted: impl Fn(&Item) -> bool) -> Self {
        let items = self.items.iter().filter(|i| wanted(i));
        let items = items.map(|i| Item {
            added: 0,
            updated: None,
            look: None,
            more: Map::new(),
            ..i.clone()
        });
        Self {
            next: self.next,
            items: items.collect(),
            ..Self::default()
        }
    }

    /// Takes everything out. A browser empties its storage instead.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn forget_all(&mut self, now: u64) {
        let files = self.items.drain(..).map(|i| i.file);
        self.gone.extend(files);
        self.changed(now);
    }
}
